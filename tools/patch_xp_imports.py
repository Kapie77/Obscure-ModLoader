"""Point the mod loader's modern-Windows imports at xpcompat.dll.

The loader is built with a current Rust toolchain.  Its std imports a few
entry points that do not exist on Windows XP (FLS, InitializeCriticalSectionEx,
WaitOnAddress, ProcessPrng, SetFileInformationByHandle, ...).  xpcompat.dll
implements those and forwards the rest of kernel32.

The PE import table has three descriptors we need to redirect:
  KERNEL32.dll
  bcryptprimitives.dll
  api-ms-win-core-synch-l1-2-0.dll

We overwrite the (long) bcryptprimitives name with "xpcompat.dll" and point
all three descriptors at that string.  No new section or RVA is needed.
"""

import argparse
import os
import pefile
import struct

TARGET_DLLS = {
    "kernel32.dll",
    "bcryptprimitives.dll",
    "api-ms-win-core-synch-l1-2-0.dll",
}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src")
    ap.add_argument("dst")
    args = ap.parse_args()

    data = bytearray(open(args.src, "rb").read())
    pe = pefile.PE(data=data, fast_load=True)
    pe.parse_data_directories(
        directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"]]
    )

    import_rva = pe.OPTIONAL_HEADER.DATA_DIRECTORY[
        pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"]
    ].VirtualAddress
    import_off = pe.get_offset_from_rva(import_rva)

    descriptors = []
    off = import_off
    while True:
        oft, tds, fc, name_rva, ft = struct.unpack_from("<IIIII", data, off)
        if oft == 0 and name_rva == 0 and ft == 0:
            break
        name_off = pe.get_offset_from_rva(name_rva)
        name = bytes(data[name_off:data.index(0, name_off)]).decode("ascii", "replace")
        descriptors.append((off, name_rva, name, name_off))
        off += 20

    print("import descriptors:")
    for d in descriptors:
        print("  ", d[2], "name_rva", hex(d[1]))

    # Find the bcryptprimitives name string and reuse its storage.
    anchor = next((d for d in descriptors if d[2].lower() == "bcryptprimitives.dll"), None)
    if anchor is None:
        raise SystemExit("bcryptprimitives.dll import descriptor not found")
    anchor_off = anchor[3]
    anchor_rva = anchor[1]
    new_name = b"xpcompat.dll\x00"
    if len(new_name) > 64:
        raise SystemExit("name too long")
    # Clear the old string's tail so the new name is clean.
    old_len = data.index(0, anchor_off) - anchor_off
    data[anchor_off:anchor_off + max(old_len + 1, len(new_name))] = (
        new_name + b"\x00" * (max(old_len + 1, len(new_name)) - len(new_name))
    )

    for off, name_rva, name, name_off in descriptors:
        if name.lower() in TARGET_DLLS:
            struct.pack_into("<I", data, off + 12, anchor_rva)
            print("redirect", name, "-> xpcompat.dll")

    open(args.dst, "wb").write(data)

    # Verify.
    pe2 = pefile.PE(args.dst)
    for d in pe2.DIRECTORY_ENTRY_IMPORT:
        print("verify:", d.dll.decode())
    print("wrote", args.dst, os.path.getsize(args.dst), "bytes")


if __name__ == "__main__":
    main()
