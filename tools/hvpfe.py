"""Minimal Final Exam HVP (version 5) reader + LZO1X decompressor.

Final Exam (the Zoe engine) stores its assets in `data.hvp` (~815 MB),
`load.hvp` and `cache.hvp`. This tool reads those archives directly so you can
pull out just the file you want to edit, without extracting everything.

Usage:
    python tools/hvpfe.py info    <archive.hvp>
    python tools/hvpfe.py list    <archive.hvp> [prefix]
    python tools/hvpfe.py extract <archive.hvp> <path> <out-file>
    python tools/hvpfe.py dump    <archive.hvp> <out-dir> [prefix]

Paths use forward slashes, in lowercase, for example:
    python tools/hvpfe.py extract "data.hvp" common/shaders/glass.zfx glass.zfx

Note: the loose file you drop into `~mods\\<mod>\\` must be the *decompressed*
data (what this tool writes), not the raw LZO stream inside the archive.
"""

import os
import struct
import sys

MAGIC = b'\x00\x00\x05\x00'
KIND_RAW = 0
KIND_LZO = 1
KIND_DIR = 4


# --- LZO1X -----------------------------------------------------------------
# Same decompressor as tools/hvp.py (Obscure 2 uses the same LZO1X variant).

M2_MAX_OFFSET = 0x0800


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


# --- archive ---------------------------------------------------------------

def _name_at(names, off):
    if off >= len(names):
        return ''
    end = names.find(b'\x00', off)
    if end < 0:
        end = len(names)
    return names[off:end].decode('latin-1')


def parse(path):
    """Return (data, names blob, entries) for one Final Exam .hvp."""
    data = open(path, 'rb').read()
    magic, _zero, count, _crc = struct.unpack_from('<4sIII', data, 0)
    if magic != MAGIC:
        raise SystemExit(f'{path}: not a Final Exam HVP (magic {magic!r})')
    names_len = struct.unpack_from('<I', data, 16)[0]
    pos = 20
    names = data[pos:pos + names_len]
    pos += names_len
    entries = []
    for _ in range(count):
        ncrc, kind = struct.unpack_from('<II', data, pos)
        if kind == KIND_DIR:
            _a, _b, name_off, child_count, child_index = struct.unpack_from('<IIIII', data, pos + 8)
            entries.append(dict(kind=KIND_DIR, crc=ncrc, name=name_off,
                                count=child_count, index=child_index))
        else:
            checksum, usize, name_off, off, csize = struct.unpack_from('<iIIII', data, pos + 8)
            entries.append(dict(kind=kind, crc=ncrc, name=name_off, checksum=checksum,
                                usize=usize, off=off, csize=csize))
        pos += 28
    return data, names, entries


def tree(names, entries):
    """Rebuild the path -> entry map (forward slashes, lowercase)."""
    paths = {}

    def walk(index, prefix, depth):
        if depth > 32 or index >= len(entries):
            return
        root = entries[index]
        for i in range(root['index'], min(root['index'] + root['count'], len(entries))):
            e = entries[i]
            name = _name_at(names, e['name']).lower()
            if e['kind'] == KIND_DIR:
                walk(i, prefix + name + '/' if name else prefix, depth + 1)
            elif name:
                paths[prefix + name] = e

    walk(0, '', 0)
    return paths


def read_file(data, entry):
    raw = data[entry['off']:entry['off'] + entry['csize']]
    if entry['kind'] == KIND_LZO:
        return lzo1x_decompress(raw, entry['usize'])
    if entry['kind'] == KIND_RAW:
        return raw
    # Unknown kind: keep the bytes if they are already the right size.
    if len(raw) == entry['usize']:
        return raw
    raise ValueError(f'unsupported entry kind {entry["kind"]}')


def cmd_info(archive):
    data, _names, entries = parse(archive)
    dirs = sum(1 for e in entries if e['kind'] == KIND_DIR)
    files = len(entries) - dirs
    raw = sum(1 for e in entries if e['kind'] == KIND_RAW)
    lzo = sum(1 for e in entries if e['kind'] == KIND_LZO)
    print(f'archive : {archive}')
    print(f'size    : {len(data)} bytes')
    print(f'entries : {len(entries)} ({dirs} directories, {files} files)')
    print(f'files   : {raw} raw, {lzo} lzo')


def cmd_list(archive, prefix=''):
    data, names, entries = parse(archive)
    paths = tree(names, entries)
    prefix = prefix.lower().replace('\\', '/')
    for p in sorted(paths):
        if not p.startswith(prefix):
            continue
        e = paths[p]
        tag = {KIND_RAW: 'raw', KIND_LZO: 'lzo'}.get(e['kind'], f'kind{e["kind"]}')
        print(f'{e["usize"]:>10}  {tag}  {p}')
    print(f'--- {len(paths)} files, {len(data)} bytes archive', file=sys.stderr)


def cmd_extract(archive, name, dest):
    data, names, entries = parse(archive)
    key = name.lower().replace('\\', '/')
    paths = tree(names, entries)
    # Accept the full path, or just the basename when it is unambiguous.
    entry = paths.get(key)
    if entry is None:
        matches = [p for p in paths if p.rsplit('/', 1)[-1] == key]
        if len(matches) > 1:
            listing = '\n  '.join(sorted(matches)[:20])
            raise SystemExit(f'{name}: ambiguous, use the full path:\n  {listing}')
        if matches:
            entry = paths[matches[0]]
    if entry is None:
        raise SystemExit(f'{name}: not found in {archive}')
    out = read_file(data, entry)
    os.makedirs(os.path.dirname(os.path.abspath(dest)), exist_ok=True)
    open(dest, 'wb').write(out)
    print(f'{name}: {len(out)} bytes -> {dest}')


def cmd_dump(archive, out_dir, prefix=''):
    data, names, entries = parse(archive)
    paths = tree(names, entries)
    prefix = prefix.lower().replace('\\', '/')
    n = 0
    for p, e in sorted(paths.items()):
        if not p.startswith(prefix):
            continue
        out = read_file(data, e)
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
    if cmd == 'info':
        cmd_info(sys.argv[2])
    elif cmd == 'list':
        cmd_list(sys.argv[2], *sys.argv[3:4])
    elif cmd == 'extract':
        cmd_extract(sys.argv[2], sys.argv[3], sys.argv[4])
    elif cmd == 'dump':
        cmd_dump(sys.argv[2], sys.argv[3], *sys.argv[4:5])
    else:
        raise SystemExit(__doc__)
