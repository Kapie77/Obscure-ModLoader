"""Minimal Obscure 2 HVP reader + LZO1X decompressor.

Reads .hvp archives directly so you can pull out just the file you want to
edit (datapack.hvp is ~885 MB, so full extraction is usually unnecessary).

Usage:
    python tools/hvp.py list   <archive.hvp> [prefix]
    python tools/hvp.py extract <archive.hvp> <basename> <out-file>
    python tools/hvp.py dump   <archive.hvp> <out-dir> [prefix]

`extract` takes the file's *basename* (e.g. font_mkabel12.xmc), because the
archives key entries by CRC32 of the lowercase basename.
"""

import os
import struct
import sys
import zlib

M2_MAX_OFFSET = 0x0800
HASHES = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    '..', 'obscure-hvp-x86_64-pc-windows-msvc', 'hashes', 'obscure2_hashes.txt')


def lzo1x_decompress(src, out_len=None):
    """LZO1X decompression (port of the reference lzo1x_decompress_safe)."""
    out = bytearray()
    ip = 0

    def lit(count):
        nonlocal ip
        out.extend(src[ip:ip + count])
        ip += count

    def copy(pos, count):
        for _ in range(count):
            out.append(out[pos])
            pos += 1

    def match(t):
        nonlocal ip
        if t >= 64:
            m_pos = len(out) - 1 - ((t >> 2) & 7) - (src[ip] << 3)
            ip += 1
            copy(m_pos, (t >> 5) + 1)
        elif t >= 32:
            t &= 31
            if t == 0:
                while src[ip] == 0:
                    t += 255
                    ip += 1
                t += 31 + src[ip]
                ip += 1
            m_pos = len(out) - 1 - ((src[ip] >> 2) + (src[ip + 1] << 6))
            ip += 2
            copy(m_pos, t + 2)
        elif t >= 16:
            m_pos = len(out) - ((t & 8) << 11)
            t &= 7
            if t == 0:
                while src[ip] == 0:
                    t += 255
                    ip += 1
                t += 7 + src[ip]
                ip += 1
            m_pos -= (src[ip] >> 2) + (src[ip + 1] << 6)
            ip += 2
            if m_pos == len(out):
                return ('eof', None)
            m_pos -= 0x4000
            copy(m_pos, t + 2)
        else:
            m_pos = len(out) - 1 - (t >> 2) - (src[ip] << 2)
            ip += 1
            copy(m_pos, 2)

        count = src[ip - 2] & 3
        if count == 0:
            return ('main', None)
        lit(count)
        token = src[ip]
        ip += 1
        return ('next', token)

    state = 'init'
    t = 0
    while True:
        if state == 'init':
            t = src[ip]
            if t > 17:
                ip += 1
                t -= 17
                if t < 4:
                    state = 'match_next'
                else:
                    lit(t)
                    state = 'first_literal_run'
            else:
                state = 'main'
        elif state == 'main':
            t = src[ip]
            ip += 1
            if t >= 16:
                state = 'match'
                continue
            if t == 0:
                while src[ip] == 0:
                    t += 255
                    ip += 1
                t += 15 + src[ip]
                ip += 1
            lit(t + 3)
            state = 'first_literal_run'
        elif state == 'first_literal_run':
            t = src[ip]
            ip += 1
            if t >= 16:
                state = 'match'
                continue
            m_pos = len(out) - (1 + M2_MAX_OFFSET) - (t >> 2) - (src[ip] << 2)
            ip += 1
            copy(m_pos, 3)
            state = 'match_done'
        elif state == 'match':
            result, token = match(t)
            if result == 'eof':
                break
            if result == 'next':
                t = token
            else:
                state = 'main'
        elif state == 'match_next':
            lit(t)
            t = src[ip]
            ip += 1
            state = 'match'
        elif state == 'match_done':
            count = src[ip - 2] & 3
            if count == 0:
                state = 'main'
            else:
                lit(count)
                t = src[ip]
                ip += 1
                state = 'match'

    if out_len is not None and len(out) != out_len:
        raise ValueError(f'decompressed {len(out)} bytes, expected {out_len}')
    return bytes(out)


def parse(path):
    data = open(path, 'rb').read()
    magic, _zero, count, ecrc = struct.unpack_from('<4sIII', data, 0)
    assert magic == b'\x00\x00\x04\x00', magic
    entries = []
    off = 16
    for _ in range(count):
        crc, kind = struct.unpack_from('<IH', data, off)
        if kind in (0, 1):
            _z, checksum, usize, foff, csize = struct.unpack_from('<HiIII', data, off + 6)
            entries.append(dict(crc=crc, kind=kind, checksum=checksum,
                                usize=usize, off=foff, csize=csize))
        else:
            _z, _z2, _z3, cnt, idx = struct.unpack_from('<HIIII', data, off + 6)
            entries.append(dict(crc=crc, kind=4, count=cnt, index=idx))
        off += 24
    return data, entries


def load_names():
    """Optional basename -> crc map, for readable listings."""
    names = {}
    if os.path.exists(HASHES):
        with open(HASHES, encoding='utf-8', errors='replace') as f:
            for n in f.read().split():
                names[zlib.crc32(n.encode()) & 0xffffffff] = n
    return names


def tree(entries, names):
    """Rebuild relative paths from the directory index."""
    paths = {}

    def walk(index, prefix, depth):
        if depth > 24:
            return
        e = entries[index]
        count, first = e.get('count', 0), e.get('index', 0)
        for i in range(first, min(first + count, len(entries))):
            child = entries[i]
            name = names.get(child['crc'])
            if name is None:
                name = f'crc_{child["crc"]:08x}'
            if child['kind'] == 4:
                walk(i, f'{prefix}{name}/', depth + 1)
            else:
                paths[f'{prefix}{name}'] = child

    walk(0, '', 0)
    return paths


def cmd_list(archive, prefix=''):
    data, entries = parse(archive)
    names = load_names()
    paths = tree(entries, names)
    for p in sorted(paths):
        if p.lower().startswith(prefix.lower()):
            e = paths[p]
            tag = 'raw' if e['kind'] == 0 else 'lzo'
            print(f'{e["usize"]:>10}  {tag}  {p}')
    print(f'--- {len(paths)} files, {os.path.getsize(archive)} bytes archive', file=sys.stderr)


def cmd_extract(archive, name, dest):
    data, entries = parse(archive)
    want = zlib.crc32(name.lower().encode()) & 0xffffffff
    for e in entries:
        if e['crc'] == want and e.get('kind') in (0, 1):
            raw = data[e['off']:e['off'] + e['csize']]
            out = raw if e['kind'] == 0 else lzo1x_decompress(raw, e['usize'])
            os.makedirs(os.path.dirname(os.path.abspath(dest)), exist_ok=True)
            open(dest, 'wb').write(out)
            print(f'{name}: {len(out)} bytes -> {dest}')
            return
    raise SystemExit(f'{name}: not found in {archive}')


def cmd_dump(archive, out_dir, prefix=''):
    data, entries = parse(archive)
    names = load_names()
    paths = tree(entries, names)
    n = 0
    for p, e in sorted(paths.items()):
        if not p.lower().startswith(prefix.lower()):
            continue
        raw = data[e['off']:e['off'] + e['csize']]
        out = raw if e['kind'] == 0 else lzo1x_decompress(raw, e['usize'])
        dest = os.path.join(out_dir, *p.split('/'))
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        open(dest, 'wb').write(out)
        n += 1
        if n % 200 == 0:
            print(f'  {n} files...', file=sys.stderr)
    print(f'extracted {n} files -> {out_dir}', file=sys.stderr)


if __name__ == '__main__':
    if len(sys.argv) < 3:
        raise SystemExit(__doc__)
    cmd = sys.argv[1]
    if cmd == 'list':
        cmd_list(sys.argv[2], *sys.argv[3:4])
    elif cmd == 'extract':
        cmd_extract(sys.argv[2], sys.argv[3], sys.argv[4])
    elif cmd == 'dump':
        cmd_dump(sys.argv[2], sys.argv[3], *sys.argv[4:5])
    else:
        raise SystemExit(__doc__)
