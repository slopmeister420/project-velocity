import idc,idaapi
a=0x685434
for i in range(8):
    p=idc.get_wide_dword(a+4*i)
    print(i,hex(p),idc.get_strlen_type if False else idc.get_strlit_contents(p) if p else None)
