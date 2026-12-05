"""Generate xpcompat.def from the imports of the XP-compatible main DLL.

The main DLL's KERNEL32 import descriptor is redirected to xpcompat.dll by
tools/patch_xp_imports.py.  Every kernel32 entry the loader still needs must be
exported by the shim: either implemented locally (see `implemented`) or
forwarded to the real KERNEL32.

Usage:
    python tools/make_xpcompat_def.py [dinput8.dll] [xpcompat.def]

Defaults to target_xp/i686-pc-windows-msvc/release/dinput8.dll and
xpcompat/xpcompat.def relative to the repository root.
"""

import os
import sys

import pefile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DLL = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    ROOT, "target_xp", "i686-pc-windows-msvc", "release", "dinput8.dll")
OUT = sys.argv[2] if len(sys.argv) > 2 else os.path.join(
    ROOT, "xpcompat", "xpcompat.def")

# Entry points that xpcompat.c implements itself.  Everything else imported
# from KERNEL32 is forwarded to the real DLL.
implemented = {
    "InitializeCriticalSectionEx",
    "FlsAlloc", "FlsGetValue", "FlsSetValue", "FlsFree",
    "SetFileInformationByHandle", "GetFileInformationByHandleEx",
    "FindFirstFileExW",
    "ProcessPrng",
    "WaitOnAddress", "WakeByAddressSingle", "WakeByAddressAll",
}
alias = {name: "Xp" + name for name in implemented}

pe = pefile.PE(DLL)
lines = ["LIBRARY xpcompat", "EXPORTS"]
seen = set()
for d in pe.DIRECTORY_ENTRY_IMPORT:
    dll = d.dll.decode().lower()
    for imp in d.imports:
        name = imp.name.decode() if imp.name else None
        if not name or name in seen:
            continue
        seen.add(name)
        if name in implemented:
            lines.append("    %s=%s" % (name, alias[name]))
        elif dll.startswith("kernel32"):
            lines.append("    %s=KERNEL32.%s" % (name, name))
        elif dll.startswith("bcryptprimitives") or dll.startswith("api-ms-win-core-synch"):
            # These should all be implemented; if not, don't forward to a DLL
            # that does not exist on XP.
            if name in implemented:
                lines.append("    %s=%s" % (name, alias[name]))
            else:
                print("WARNING: unhandled import", dll, name)
        elif dll.startswith("ntdll"):
            # ntdll exports these on XP; the main DLL keeps its ntdll
            # descriptor, so they are not part of this shim.
            pass
        else:
            print("WARNING: unhandled dll", dll, name)

with open(OUT, "w", newline="\n") as f:
    f.write("\n".join(lines) + "\n")
print("wrote", OUT, len(lines) - 2, "exports")
