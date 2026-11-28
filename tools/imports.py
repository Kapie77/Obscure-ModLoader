import struct, sys

def u16(b,o): return struct.unpack_from('<H',b,o)[0]
def u32(b,o): return struct.unpack_from('<I',b,o)[0]

def imports(path):
    b=open(path,'rb').read()
    pe=u32(b,0x3c)
    assert b[pe:pe+4]==b'PE\0\0'
    nsec=u16(b,pe+6); opt=pe+24
    magic=u16(b,opt)
    ddoff = opt + (96 if magic==0x10b else 112)
    imp_rva=u32(b,ddoff+8); imp_size=u32(b,ddoff+8+4)
    secs=[]
    so=opt+u16(b,pe+20)
    for i in range(nsec):
        s=so+i*40
        name=b[s:s+8].rstrip(b'\0').decode('latin1')
        vsize=u32(b,s+8); va=u32(b,s+12); rawsize=u32(b,s+16); rawptr=u32(b,s+20)
        secs.append((name,va,vsize,rawptr,rawsize))
    def r2o(rva):
        for name,va,vsize,rawptr,rawsize in secs:
            if va<=rva<va+max(vsize,rawsize):
                return rawptr+(rva-va)
        raise Exception('rva %x not mapped'%rva)
    out={}
    o=r2o(imp_rva)
    while True:
        oft=u32(b,o); ts=u32(b,o+4); fc=u32(b,o+8); name_rva=u32(b,o+12); ft=u32(b,o+16)
        if name_rva==0: break
        no=r2o(name_rva)
        end=b.index(b'\0',no)
        dll=b[no:end].decode('latin1')
        names=[]
        thunk=oft or ft
        to=r2o(thunk)
        while True:
            v=u32(b,to)
            if v==0: break
            if v & 0x80000000:
                names.append('#%d'%(v&0xffff))
            else:
                fo=r2o(v)+2
                e=b.index(b'\0',fo)
                names.append(b[fo:e].decode('latin1'))
            to+=4
        out[dll]=names
        o+=20
    return out

if __name__=='__main__':
    for dll,names in sorted(imports(sys.argv[1]).items()):
        print(dll, len(names))
        print('   ', ', '.join(names))
