//! `SMOKE_CAREER=3`: three career events in a row on a fresh profile (frontend's check of the garage and the career
//! progression). The ai drives the player car (`PlayerAIControl`); the post race menu takes its default (A);
//! DummyGameScreen (later races of a multi-race event) gets the debug result 1ST. After event 1 the garage buys a
//! part (CarCustomisationScreen: front bumper style 2, shot `<prefix>_garage_buy`), after event 2 the profile is
//! reloaded from its autosave, and event 3 must show the part on the race car. Each step is logged as
//! `smoke-test: career3 ...`; the run ends once the hangout settles after event 3.

use super::{crc, press, shot, Script};
use bevy::prelude::*;
use velocity_frontend::frontend::Frontend;
use velocity_game::game_mode::career::CareerMessage;
use velocity_game::GameManager;
use visos::input::input_device::key;

pub fn enabled() -> bool {
    std::env::var("SMOKE_CAREER").is_ok_and(|v| v == "3")
}

#[derive(Default)]
pub struct C3 {
    /// EventStarted / ReturnedFromRace seen
    pub events: u32,
    pub returned: u32,
    /// garage: 0 not yet, 1 on the customisation screen, 2 bought, 3 back in the hangout
    pub bought: u8,
    pub buy_step: usize,
    pub cash_before: i32,
    /// 0, 1 reload asked (after event 2), 2 reloaded
    pub reload: u8,
    /// time the post race menu came up
    pub post_at: Option<f32>,
    pub dialog_step: u8,
    /// last logged hangout after-race step
    pub step: u32,
    pub prepped: bool,
    pub started: bool,
    /// post race menus seen / time the race after the first one was entered (shot 10 s in)
    pub posts: u32,
    pub later_at: Option<f32>,
}

const LATER: [&str; 3] = ["c3_next_race1", "c3_next_race2", "c3_next_race3"];

const POST: [&str; 4] = ["c3_post_race1", "c3_post_race2", "c3_post_race3", "c3_post_race4"];
const RACE: [&str; 4] = ["c3_race1", "c3_race2", "c3_race3", "c3_race4"];
const BACK: [&str; 4] = ["c3_hangout1", "c3_hangout2", "c3_hangout3", "c3_hangout4"];

fn bodyparts(s: Option<&velocity_physics::vehicle_database::vehicle_database::VehicleSetup>) -> String {
    s.map_or("none".into(), |s| {
        let v: Vec<String> =
            s.fitted_bodyparts.iter().enumerate().filter_map(|(t, p)| p.map(|p| format!("{t}:{}/{}", p.set, p.index))).collect();
        format!("vehicle {:?} parts [{}]", s.vehicle, v.join(" "))
    })
}

fn summary(gm: &GameManager) -> String {
    let done = gm.event_db.events.iter().filter(|e| e.flags & 2 != 0).count();
    let open = gm.event_db.events.iter().filter(|e| e.flags & 3 == 0).count();
    let list: Vec<String> = gm
        .event_db
        .events
        .iter()
        .filter(|e| e.flags & 3 == 0 && e.category == 1)
        .map(|e| format!("{:08x}(t{} o{})", e.crc, e.tier, e.order))
        .collect();
    format!(
        "cash {} prestige {} team {:08x} completed {done} open {open} tiers {:?} open ug [{}]",
        gm.vars.cash, gm.vars.prestige, gm.vars.team, gm.vars.unlocked_tiers, list.join(" ")
    )
}

/// `SMOKE_C3_SKIP=<n>`: the first n underground tier 1 events (by `order`) count as completed (once, in the hangout),
/// so the walk starts at event n+1; `SMOKE_C3_EVENTS=<n>` ends the run after n events (default 3).
pub fn prep(c3: &mut C3, gm: &mut GameManager) {
    let Some(skip) = std::env::var("SMOKE_C3_SKIP").ok().and_then(|v| v.parse::<u8>().ok()) else { return };
    if std::mem::replace(&mut c3.prepped, true) {
        return;
    }
    for e in gm.event_db.events.iter_mut().filter(|e| e.category == 1 && (e.tier == 0 || e.tier == 1 && e.order <= skip)) {
        e.flags = (e.flags | 2) & !1;
    }
    let g = &mut *gm;
    g.event_db.evaluate_unlocks(&g.vars, false);
    // the event after the skipped ones is open whatever its unlock conditions say
    for e in g.event_db.events.iter_mut().filter(|e| e.category == 1 && e.tier == 1 && e.order == skip + 1) {
        e.flags &= !1;
    }
    log::info!("smoke-test: career3 skipped the first {skip} events");
}

fn want_events() -> u32 {
    std::env::var("SMOKE_C3_EVENTS").ok().and_then(|v| v.parse().ok()).unwrap_or(3)
}

/// career messages (from `run`'s reader)
pub fn on_message(s: &mut Script, m: &CareerMessage, gm: &GameManager, flow: &mut MessageWriter<velocity_game::GameFlowRequest>) {
    match m {
        CareerMessage::EventStarted { event } => {
            s.c3.events += 1;
            // keep the plain career smoke's reload / second race branches out of the way
            s.career = 20;
            s.race_t = None;
            s.intro_t = None;
            log::info!("smoke-test: career3 event {} started {event:08x}: {}", s.c3.events, summary(gm));
        }
        CareerMessage::ReturnedFromRace { saved } => {
            s.c3.returned += 1;
            s.c3.post_at = None;
            let ev = gm.vars.current_event(&gm.event_db).map(|e| (e.crc, e.flags));
            log::info!("smoke-test: career3 back from event {} saved={saved} event {ev:08x?}: {}", s.c3.returned, summary(gm));
            log::info!("smoke-test: career3 garage slot {} {}", gm.vars.garage_slot, bodyparts(gm.vars.garage_setup(gm.vars.garage_slot as usize)));
            // events that list the one just raced among their required events, with their flags (bit 0 locked, 1 completed)
            if let Some((crc, _)) = ev {
                let dep: Vec<String> = gm
                    .event_db
                    .events
                    .iter()
                    .filter(|e| e.unlock.as_ref().is_some_and(|u| u.event_crcs.contains(&crc)))
                    .map(|e| format!("{:08x}(cat {} t{} o{} flags {:#x})", e.crc, e.category, e.tier, e.order, e.flags))
                    .collect();
                log::info!("smoke-test: career3 events requiring {crc:08x}: [{}]", dep.join(" "));
                let locked: Vec<String> = gm
                    .event_db
                    .events
                    .iter()
                    .filter(|e| e.category == 1 && e.tier <= 1 && e.flags & 3 != 0 && e.flags & 2 == 0)
                    .map(|e| {
                        let u = e.unlock.as_ref();
                        format!(
                            "{:08x}(t{} o{} flags {:#x} prestige {:?} in_tier {:?} events {:?})",
                            e.crc,
                            e.tier,
                            e.order,
                            e.flags,
                            u.map(|u| u.prestige),
                            u.map(|u| u.completed_in_tier),
                            u.map(|u| u.event_crcs.iter().map(|c| format!("{c:08x}")).collect::<Vec<_>>())
                        )
                    })
                    .collect();
                log::info!("smoke-test: career3 locked ug t0/1: [{}]", locked.join(" "));
                // the required events of the locked ones that are not themselves in the list above
                let req: Vec<String> = gm
                    .event_db
                    .events
                    .iter()
                    .filter(|e| {
                        gm.event_db.events.iter().any(|l| {
                            l.category == 1 && l.tier <= 1 && l.flags & 2 == 0 && l.unlock.as_ref().is_some_and(|u| u.event_crcs.contains(&e.crc))
                        })
                    })
                    .map(|e| {
                        let u = e.unlock.as_ref();
                        format!(
                            "{:08x}(cat {} kind {} t{} o{} flags {:#x} prestige {:?} in_tier {:?} events {:?} races {:?})",
                            e.crc,
                            e.category,
                            e.kind,
                            e.tier,
                            e.order,
                            e.flags,
                            u.map(|u| u.prestige),
                            u.map(|u| u.completed_in_tier),
                            u.map(|u| u.event_crcs.iter().map(|c| format!("{c:08x}")).collect::<Vec<_>>()),
                            e.races.as_ref().map(|r| r.rounds.len())
                        )
                    })
                    .collect();
                log::info!("smoke-test: career3 required events: [{}]", req.join(" "));
            }
        }
        CareerMessage::Loaded { ok, .. } if s.c3.reload == 1 => {
            s.c3.reload = 2;
            log::info!("smoke-test: career3 reloaded ok={ok}: {}", summary(gm));
            log::info!("smoke-test: career3 reloaded garage slot {} {}", gm.vars.garage_slot, bodyparts(gm.vars.garage_setup(gm.vars.garage_slot as usize)));
        }
        _ => {}
    }
    // after event 2 (bought part, autosaved): reload the profile, the hangout comes back with the loaded garage
    if matches!(m, CareerMessage::ReturnedFromRace { .. }) && s.c3.returned == 2 && s.c3.reload == 0 {
        let name = s.profile.clone().unwrap_or_else(|| gm.vars.profile_name.clone());
        s.c3.reload = 1;
        flow.write(velocity_game::GameFlowRequest::LoadProfile { name });
    }
}

/// the ai takes the player car once the race runs (the review switch's `PlayerHumanControl`, applied on GameTick;
/// `PlayerAIControl` is only read at the race vehicle's reset, before the smoke can set it), again after a restart
pub fn ai_drive(
    mode: Res<State<velocity_game::EGameMode>>,
    mut session: ResMut<velocity_game::game_mode::race_session::RaceSession>,
    ai: Option<Res<velocity_ai::plugin::AiState>>,
    mut w: MessageWriter<velocity_game::replays::cameras::replay_camera_manager::PlayerHumanControl>,
    mut checked: Local<bool>,
    mut won: Local<bool>,
    mut progress: ResMut<velocity_game::game_mode::race_session::RaceProgress>,
) {
    use velocity_game::game_mode::race_session::ESessionState as S;
    // SMOKE_C3_FINISH=<s>: the race manager reports the end after s race seconds (walks the cup rounds quickly)
    if let Some(t) = std::env::var("SMOKE_C3_FINISH").ok().and_then(|v| v.parse::<f32>().ok())
        && session.state == S::Racing
        && session.race_time > t
        && !session.race_finished
    {
        log::info!("smoke-test: career3 forcing the race end at {:.1}", session.race_time);
        session.race_finished = true;
    }
    // SMOKE_C3_WIN: the player takes 1st in the finishing order (debug result for the cup walk)
    if matches!(session.state, S::Countdown | S::Go) {
        *won = false;
    }
    if std::env::var_os("SMOKE_C3_WIN").is_some()
        && !*won
        && matches!(session.state, S::Racing | S::Finished)
        && (session.race_finished || session.state == S::Finished)
        && let Some(w) = ai.as_ref().and_then(|a| a.world.as_ref())
        && let Some(i) = w.race.race_order.iter().position(|r| matches!(r, velocity_ai::ai::vs_ai_race_vehicle::VehicleRef::Player(0)))
        && i < progress.order.len()
    {
        *won = true;
        let o = progress.order.remove(i);
        progress.order.insert(0, o);
        if i < progress.order_ids.len() {
            let id = progress.order_ids.remove(i);
            progress.order_ids.insert(0, id);
        }
        progress.player_position = 1;
        log::info!("smoke-test: career3 player forced to 1st (was place {}), order {:?}", i + 1, progress.order);
    }
    if *mode.get() != velocity_game::EGameMode::InGame || !matches!(session.state, S::Countdown | S::Go | S::Racing) {
        return;
    }
    let human = ai.as_ref().and_then(|a| a.world.as_ref()).and_then(|w| w.race.players.first()).is_some_and(|p| p.human_control);
    // every race of the walk (also a cup's later rounds): the ai world exists with a route, the countdown ran, the
    // player car is moving and counts laps
    if session.state != S::Racing {
        *checked = false;
    } else if !*checked && session.race_time > 12.0 {
        *checked = true;
        let world = ai.as_ref().and_then(|a| a.world.as_ref());
        let sections = world.map_or(0, |w| w.world.race_sections().len());
        let p = world.and_then(|w| w.race.players.first());
        let (speed, lap, dist) = p.map_or((0.0, 0, 0.0), |p| (p.base.speed, p.lap, p.race_distance));
        let ok = sections > 0 && p.is_some() && speed > 1.0 && session.started;
        log::info!("smoke-test: career3 race check ok={ok}: route sections {sections}, player speed {speed:.1} lap {lap} dist {dist:.0}, started {}", session.started);
        if !ok {
            log::error!("smoke-test: career3 race check FAILED (no route / player not racing)");
        }
    }
    if human {
        w.write(velocity_game::replays::cameras::replay_camera_manager::PlayerHumanControl { player: 0, human: false });
    }
}

/// in the race: the current car the race was built from, one shot 8 s in
pub fn in_race(commands: &mut Commands, s: &mut Script, choice: Option<&velocity_game::game_mode::race_cars::PlayerCarChoice>) {
    s.c3.post_at = None;
    // a race entered after a post race menu (cup round 2, the final): one shot 10 s in
    if s.c3.posts > 0 {
        let now = s.t;
        let at = *s.c3.later_at.get_or_insert(now);
        if now - at > 10.0 {
            shot(commands, s, LATER[(s.c3.posts as usize - 1).min(2)]);
        }
    }
    let i = (s.c3.events.max(1) - 1).min(3) as usize;
    if s.race_t.is_some_and(|t| s.t - t > 8.0) && !s.shots.contains(&RACE[i]) {
        log::info!("smoke-test: career3 race {} car {}", i + 1, bodyparts(choice.and_then(|c| c.setup.as_ref())));
        shot(commands, s, RACE[i]);
    }
}

/// the post race menu (CRaceOverMenu): its default entry (restart a failed event, continue, return to the FE)
pub fn post_race(commands: &mut Commands, s: &mut Script, ready: bool) {
    let now = s.t;
    if s.c3.post_at.is_none() {
        log::info!("smoke-test: career3 post race at {now:.1}");
        s.c3.posts += 1;
        s.c3.later_at = None;
    }
    let at = *s.c3.post_at.get_or_insert(now);
    let i = (s.c3.events.max(1) - 1).min(3) as usize;
    if now - at > 2.0 {
        shot(commands, s, POST[i]);
    }
    if ready && now - at > 3.0 && now - s.last > 4.0 {
        log::info!("smoke-test: career3 post race menu A at {now:.1}");
        press(s, key::A);
    }
}

/// the front end screens of the walk; false = not ours (profile select, plate, main menu stay with `run`)
pub fn fe(commands: &mut Commands, s: &mut Script, f: &Frontend, cur: u32, ready: bool, gm: &GameManager) -> bool {
    let settled = ready && s.t - s.screen.1 > 1.5;
    if cur == crc("RaceCompleteScreen") || cur == crc("TipsScreen") || cur == crc("LoadingScreen") {
        return true; // they leave by themselves
    }
    if cur == crc("DummyGameScreen") {
        if settled {
            let sel = f.dummy_game.lock().map(|d| d.selection).unwrap_or(0);
            if sel == 0 {
                press(s, key::DOWN);
            } else {
                log::info!("smoke-test: career3 dummy result {sel}");
                press(s, key::A);
            }
        }
        return true;
    }
    if cur == crc("CarCustomisationScreen") {
        garage(commands, s, f, settled);
        return true;
    }
    if cur != crc("HangoutScreen") {
        return false;
    }
    if s.c3.bought == 2 {
        s.c3.bought = 3;
        log::info!(
            "smoke-test: career3 back from the garage: cash {} (fe {}), slot {} {}",
            gm.vars.cash,
            f.fe.garage.cash,
            gm.vars.garage_slot,
            bodyparts(gm.vars.garage_setup(gm.vars.garage_slot as usize))
        );
    }
    let Ok(h) = f.hangout.lock() else { return true };
    let p = &h.progression;
    let o = f.fe.overlay.as_ref();
    let dialog = o.is_some_and(|o| o.dialog_active);
    let message = o.is_some_and(|o| o.message_time >= 0.0);
    if p.step != s.c3.step {
        s.c3.step = p.step;
        log::info!("smoke-test: career3 hangout step {} message {message} dialog {dialog} page {}", p.step, p.page);
    }
    // leaving (an event started, a character's screen picked)
    if !settled || !h.started || h.move_timer > 0.0 || h.exit_screen != 0 {
        return true;
    }
    let returned = s.c3.returned.min(4) as usize;
    if returned > 0 {
        shot(commands, s, BACK[returned - 1]);
    }
    if dialog {
        // the team invite (after-race step 4 / browser): NO is first, take YES
        if p.page == 8 {
            shot(commands, s, "c3_team_invite");
            if s.c3.dialog_step == 0 {
                log::info!("smoke-test: career3 team invite {:08x?}: DOWN, A (yes)", p.invite_team);
                press(s, key::DOWN);
                s.c3.dialog_step = 1;
            } else {
                press(s, key::A);
                s.c3.dialog_step = 0;
            }
        } else {
            log::warn!("smoke-test: career3 unexpected dialog, B");
            press(s, key::B);
        }
        return true;
    }
    // after-race steps still running (m_pEvent set) or Tory talking
    if f.fe.career.event.is_some() && !p.active || message {
        return true;
    }
    if s.c3.returned >= want_events() {
        if s.done_at.is_none() {
            log::info!("smoke-test: career3 done: {}", summary(gm));
            shot(commands, s, "c3_done");
            let now = s.t;
            s.done_at = Some(now + 2.0);
        }
        return true;
    }
    if s.c3.returned == 1 && s.c3.bought == 0 {
        // the garage character, its menu, GARAGE_CUSTOMISE
        if p.active {
            press(s, key::B);
        } else if h.character == 0 {
            press(s, key::RIGHT);
        } else if h.character != 1 {
            press(s, key::LEFT);
        } else {
            press(s, key::A);
        }
        return true;
    }
    if s.c3.reload == 1 {
        return true;
    }
    // Tory's browser: the first open event that is not completed
    if h.character != 0 {
        press(s, if h.menu_open { key::B } else { key::LEFT });
        return true;
    }
    if !p.active {
        log::info!("smoke-test: career3 open Tory's browser: {}", summary(gm));
        press(s, key::A);
        return true;
    }
    let sel = o.map_or(0, |o| o.menu_selected);
    let c = &f.fe.career;
    let open = |tier: u8, cat: u32| (0..64u32).map_while(|i| c.nth(tier, cat, i, 0, false)).position(|e| e.flags & 3 == 0);
    let want = match p.page {
        3 => (0..5u8).position(|t| open(t + 1, c.category).is_some()).map(|t| t as i32),
        4 => open(p.tier as u8 + 1, c.category).map(|i| i as i32),
        _ => Some(sel),
    };
    match want {
        Some(w) if w > sel => press(s, key::DOWN),
        Some(w) if w < sel => press(s, key::UP),
        Some(_) => {
            if p.page == 5 {
                log::info!("smoke-test: career3 start event {:08x?} (category {} tier {})", p.browse, c.category, p.tier + 1);
            }
            press(s, key::A);
        }
        None => {
            log::warn!("smoke-test: career3 nothing open on page {} (category {} tier {}), back", p.page, c.category, p.tier + 1);
            press(s, key::B);
        }
    }
    true
}

/// CarCustomisationScreen: RIGHT A A RIGHT A RIGHT RIGHT A (buy dialog) A (yes) — the fecapture `custom` walk — then
/// B until the screen is left
fn garage(commands: &mut Commands, s: &mut Script, f: &Frontend, settled: bool) {
    const BUY: [usize; 9] = [key::RIGHT, key::A, key::A, key::RIGHT, key::A, key::RIGHT, key::RIGHT, key::A, key::A];
    if s.c3.bought == 0 {
        s.c3.bought = 1;
        s.c3.buy_step = 0;
        s.c3.cash_before = f.fe.garage.cash;
        log::info!(
            "smoke-test: career3 garage: cash {} slot {} vehicle {:08x}",
            f.fe.garage.cash,
            f.fe.garage.custom_slot,
            f.fe.garage.custom_vehicle
        );
    }
    if !settled || s.t - s.last < 1.0 {
        return;
    }
    if s.c3.bought == 1 && s.c3.buy_step < BUY.len() {
        if s.c3.buy_step == BUY.len() - 1 {
            shot(commands, s, "c3_garage_dialog");
        }
        press(s, BUY[s.c3.buy_step]);
        s.c3.buy_step += 1;
        return;
    }
    if s.c3.bought == 1 {
        let shown = f.fe.foyer_vehicles.slots.first().and_then(|v| v.setup.as_ref());
        log::info!(
            "smoke-test: career3 bought: cash {} -> {} shown {}",
            s.c3.cash_before,
            f.fe.garage.cash,
            bodyparts(shown)
        );
        shot(commands, s, "garage_buy");
        s.c3.bought = 2;
        return;
    }
    press(s, key::B);
}
