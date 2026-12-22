import idautils,idc
for x in idautils.XrefsTo(0xBDB50):
    print(hex(x.frm), idc.get_func_name(x.frm))
