import sys, struct, zlib, os

def parse(path):
    with open(path, 'rb') as f:
        data = f.read()
    magic, zero, count, ecrc = struct.unpack_from('<4sIII', data, 0)
    assert magic in (b'\x00\x00\x04\x00', b'\x00\x04\x00\x00'), magic
    entries = []
    off = 16
    for i in range(count):
        crc, kind = struct.unpack_from('<IH', data, off)
        if kind == 0 or kind == 1:
            z, checksum, usize, foff, csize = struct.unpack_from('<HiIII', data, off + 6)
            entries.append(dict(i=i, crc=crc, kind=kind, checksum=checksum, usize=usize, off=foff, csize=csize))
        elif kind == 4:
            z, z2, z3, cnt, index = struct.unpack_from('<HIIII', data, off + 6)
            entries.append(dict(i=i, crc=crc, kind=4, count=cnt, index=index))
        else:
            raise Exception('bad kind %d at %d' % (kind, off))
        off += 24
    return dict(path=path, size=len(data), entries=entries, header_end=off, ecrc=ecrc)

if __name__ == '__main__':
    a = parse(sys.argv[1])
    print('file', a['path'], 'size', a['size'], 'entries', len(a['entries']), 'header_end', a['header_end'])
    for e in a['entries'][:15]:
        print(e)
