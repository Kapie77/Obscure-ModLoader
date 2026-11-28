import struct, sys

def u16(b,o): return struct.unpack_from('<H',b,o)[0]
def u32(b,o): return struct.unpack_from('<I',b,o)[0]

def sections(b):
    pe=u32(b,0x3c)
    nsec=u16(b,pe+6); opt=pe+24
    magic=u16(b,opt)
    so=opt+u16(b,pe+20)
    out=[]
    for i in range(nsec):
        s=so+i*40
        name=b[s:s+8].rstrip(b'\0').decode('latin1')
        vsize=u32(b,s+8); va=u32(b,s+12); rawsize=u32(b,s+16); rawptr=u32(b,s+20)
        out.append((name,va,vsize,rawptr,rawsize))
    return pe,opt,magic,out

def exports(path):
    b=open(path,'rb').read()
    pe,opt,magic,secs=sections(b)
    ddoff=opt+(96 if magic==0x10b else 112)
    exp_rva=u32(b,ddoff); exp_size=u32(b,ddoff+4)
    def r2o(rva):
        for name,va,vsize,rawptr,rawsize in secs:
            if va<=rva<va+max(vsize,rawsize):
                return rawptr+(rva-va)
        raise Exception('rva %x not mapped'%rva)
    if exp_rva==0: return []
    o=r2o(exp_rva)
    nnames=u32(b,o+24); names_rva=u32(b,o+32)
    no=r2o(names_rva)
    out=[]
    for i in range(nnames):
        nr=u32(b,no+i*4)
        p=r2o(nr); e=b.index(b'\0',p)
        out.append(b[p:e].decode('latin1'))
    return out

if __name__=='__main__':
    p=sys.argv[1]
    b=open(p,'rb').read()
    pe,opt,magic,secs=sections(b)
    print('machine  : 0x%04x (%s)' % (u16(b,pe+4), 'i386' if u16(b,pe+4)==0x14c else 'other'))
    print('magic    : 0x%x (%s)' % (magic, 'PE32' if magic==0x10b else 'PE32+'))
    print('subsystem: %d' % u16(b,opt+68))
    print('imagebase: 0x%x' % u32(b,opt+28))
    print('dllchar  : 0x%x' % u16(b,opt+70))
    print('exports  :', exports(p))
