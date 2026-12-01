"""Minimal Obscure 1 HVP reader (big-endian `HV PackFile` archives).

Reads the `.hvp` archives of Obscure 1 (datapack.hvp, kinepack.hvp,
cachpack.hvp, strmpack.hvp) so you can pull out just the file you want before
turning it into a loose mod under `~mods`.

The archive is big-endian, has a named directory tree and stores most payloads
zlib-compressed. Payload offsets are absolute file offsets.

Usage:
    python tools/hvp1.py list    <archive.hvp> [prefix]
    python tools/hvp1.py extract <archive.hvp> <path-or-basename> <out-file>
    python tools/hvp1.py dump    <archive.hvp> <out-dir> [prefix]
    python tools/hvp1.py info    <archive.hvp>

Paths inside the archive look like `_common/gdatas.ini`,
`_levels/a/a000/a000_npc.dip` or `kines/videospc/cin01.bik`. The game asks the
engine for `data\\...`; the `data\\` prefix is not stored in the archive and
must be omitted from `~mods` as well.
"""

import os
import struct
import sys
import zlib

NUM = '<I'


def read_string(data, pos):
    (length,) = struct.unpack_from('>I', data, pos)
    pos += 4
    if length > 4096:
        raise ValueError('suspicious name length %d at %#x' % (length, pos - 4))
    end = pos + length
    if end > len(data):
        raise ValueError('name runs past the end of the directory')
    return data[pos:end].decode('latin-1'), end


def read_entry(data, pos, depth=0):
    """Return (entry, next_pos); directories carry a list of children."""
    if depth > 64:
        raise ValueError('directory tree too deep')
    (size,) = struct.unpack_from('>I', data, pos)
    if size < 5:
        raise ValueError('invalid entry size %d at %#x' % (size, pos))
    end = pos + size
    if end > len(data):
        raise ValueError('entry runs past the end of the directory')
    kind = data[pos + 4]
    cur = pos + 5

    if kind == 0:  # directory
        _unused, count = struct.unpack_from('>II', data, cur)
        cur += 8
        name, cur = read_string(data, cur)
        if cur != end:
            raise ValueError('directory header size mismatch at %#x' % pos)
        children = []
        for _ in range(count):
            child, cur = read_entry(data, cur, depth + 1)
            children.append(child)
        return ('dir', name, children), cur

    if kind == 1:  # file
        compressed, csize, usize, checksum, offset = struct.unpack_from(
            '>IIIII', data, cur)
        cur += 20
        name, cur = read_string(data, cur)
        if cur != end:
            raise ValueError('file header size mismatch at %#x' % pos)
        return ('file', name, compressed > 0, csize, usize, checksum, offset), end

    raise ValueError('unknown entry kind %r at %#x' % (kind, pos))


def parse(path):
    data = open(path, 'rb').read()
    magic, major, minor, roots, total, files, data_offset = struct.unpack_from(
        '>12sHHIIII', data, 0)
    if magic != b'HV PackFile\0':
        raise SystemExit('%s: not an Obscure 1 HVP archive' % path)

    pos = 32
    checksums = None
    if minor == 1:
        checksums = struct.unpack_from('>II', data, pos)
        pos += 8

    entries = []
    for _ in range(roots):
        entry, pos = read_entry(data, pos)
        entries.append(entry)

    return dict(
        path=path, data=data, major=major, minor=minor, roots=roots,
        total=total, files=files, data_offset=data_offset,
        checksums=checksums, entries=entries, dir_end=pos,
    )


def walk(nodes, prefix=''):
    out = []
    for node in nodes:
        if node[0] == 'dir':
            out.extend(walk(node[2], prefix + node[1] + '/'))
        else:
            _, name, compressed, csize, usize, checksum, offset = node
            out.append((prefix + name, compressed, csize, usize, checksum, offset))
    return out


def norm(path):
    return path.replace('\\', '/').strip('/').lower()


def find(files, want):
    want = norm(want)
    matches = [f for f in files if norm(f[0]) == want]
    if not matches:
        base = want.rsplit('/', 1)[-1]
        matches = [f for f in files if norm(f[0]).rsplit('/', 1)[-1] == base]
    if not matches:
        return None
    if len(matches) > 1:
        print('warning: %d matches, using %s' % (len(matches), matches[0][0]),
              file=sys.stderr)
    return matches[0]


def payload(archive, entry):
    name, compressed, csize, usize, _checksum, offset = entry
    raw = archive['data'][offset:offset + csize]
    if len(raw) != csize:
        raise SystemExit('%s: truncated payload at %#x' % (name, offset))
    if not compressed:
        return raw
    out = zlib.decompress(raw)
    if len(out) != usize:
        raise SystemExit('%s: inflated %d bytes, expected %d'
                         % (name, len(out), usize))
    return out


def cmd_info(archive):
    files = walk(archive['entries'])
    compressed = sum(1 for f in files if f[1])
    print('file       :', archive['path'])
    print('version    : %d.%d' % (archive['major'], archive['minor']))
    print('roots      :', archive['roots'])
    print('entries    :', archive['total'])
    print('files      :', len(files), '(%d compressed)' % compressed)
    print('data offset: %#x' % archive['data_offset'])
    print('dir end    : %#x' % archive['dir_end'])
    print('checksums  :', archive['checksums'])
    top = {}
    for name, _, _, usize, _, _ in files:
        key = name.split('/')[0]
        top[key] = top.get(key, 0) + 1
    for key in sorted(top):
        print('  %-16s %d file(s)' % (key, top[key]))


def cmd_list(archive, prefix=''):
    files = walk(archive['entries'])
    prefix = norm(prefix)
    shown = 0
    for name, compressed, csize, usize, _checksum, offset in sorted(files):
        if prefix and not norm(name).startswith(prefix):
            continue
        tag = 'zlib' if compressed else 'raw '
        print('%10d  %s  %-10s %#010x  %s' % (usize, tag, csize, offset, name))
        shown += 1
    print('--- %d/%d files' % (shown, len(files)), file=sys.stderr)


def cmd_extract(archive, want, dest):
    entry = find(walk(archive['entries']), want)
    if entry is None:
        raise SystemExit('%s: not found in %s' % (want, archive['path']))
    out = payload(archive, entry)
    parent = os.path.dirname(os.path.abspath(dest))
    if parent:
        os.makedirs(parent, exist_ok=True)
    with open(dest, 'wb') as f:
        f.write(out)
    print('%s: %d bytes -> %s' % (entry[0], len(out), dest))


def cmd_dump(archive, out_dir, prefix=''):
    files = walk(archive['entries'])
    prefix = norm(prefix)
    count = 0
    for entry in sorted(files):
        name = entry[0]
        if prefix and not norm(name).startswith(prefix):
            continue
        out = payload(archive, entry)
        dest = os.path.join(out_dir, *name.split('/'))
        parent = os.path.dirname(os.path.abspath(dest))
        if parent:
            os.makedirs(parent, exist_ok=True)
        with open(dest, 'wb') as f:
            f.write(out)
        count += 1
        if count % 200 == 0:
            print('  %d files...' % count, file=sys.stderr)
    print('extracted %d files -> %s' % (count, out_dir), file=sys.stderr)


if __name__ == '__main__':
    if len(sys.argv) < 3:
        raise SystemExit(__doc__)
    command = sys.argv[1]
    game_archive = parse(sys.argv[2])
    if command == 'info':
        cmd_info(game_archive)
    elif command == 'list':
        cmd_list(game_archive, *sys.argv[3:4])
    elif command == 'extract':
        if len(sys.argv) < 5:
            raise SystemExit(__doc__)
        cmd_extract(game_archive, sys.argv[3], sys.argv[4])
    elif command == 'dump':
        if len(sys.argv) < 4:
            raise SystemExit(__doc__)
        cmd_dump(game_archive, sys.argv[3], *sys.argv[4:5])
    else:
        raise SystemExit(__doc__)
