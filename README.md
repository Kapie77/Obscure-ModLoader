# Obscure Mod Loader

**English** | [Português](README.pt.md)

Loads modified files straight from a `~mods` folder, **without extracting,
editing and repacking the `.hvp` archives**, for **Obscure 1, Obscure 2 and
Final Exam**. Each mod lives in its own folder, mirroring the game's file
structure.

It works with textures, fonts, sounds, screens, videos (`.bik` for the Obscure
games, `.ogv` for Final Exam) and **loose textures** (`.png`/`.tga`/`.bmp`):
drop an image next to the `.dic`/`.dip` container or the Final Exam `.hvt` it
replaces — no need to repack anything.

No game file is modified. The only thing installed is a `dinput8.dll` in the
game folder (acting as a proxy for the original DirectInput8). The same DLL
works for all three games and picks the right profile from the executable name.

---

## Supported Versions

| Game / release                                | PC         |
|-----------------------------------------------|:----------:|
| Obscure 1 - GOG, Steam, Russian retail (1C CD) | ✅         |
| Obscure 1 - retail (R.G. Mechanics)           | ✅         |
| Obscure 1 - US demo (Dreamcatcher)            | ✅         |
| Obscure 1 - Chinese retail (SafeDisc)         | ✅ XP only |
| Obscure 2 - Steam                             | ✅         |
| Obscure 2 - retail (R.G. Mechanics)           | ✅         |
| Final Exam - Steam (full game)                | ✅         |
| Final Exam - Steam demo                       | ✅         |

Every PC build above accepts the optional **widescreen fix (16:9)**, except
Final Exam, which already renders Hor+ at 16:9 and needs nothing. The exact
per-version status is in
[Widescreen support by version](#widescreen-support-by-version).

The **GOG, Steam and Russian retail (1C CD) releases of Obscure 1** use the same
`Obscure.exe` profile and `HV PackFile` archives. Two builds exist (with and
without the frame pointer), so the loader carries a signature and prologue for
each and picks whichever matches.

The **US demo of Obscure 1** (installed by the Dreamcatcher demo) is also
supported. StarForce only delays the hook until the executable is unpacked (see
[Compatibility](#compatibility)).

The Direct3D 8 builds are reached without the d3d8to9 wrapper: when no engine
profile matches (Russian retail 1C CD, US demo), the loader patches
`Direct3DCreate8` inside `d3d8.dll` in memory and applies the generic Hor+
projection hook. The US demo already renders a Hor+ 3D image at 16:9 on its own,
so on that build the option leaves the 3D scene unchanged. It still fixes the
quick-item HUD, which the demo draws partly below the bottom of a 1920x1080
frame (see [Widescreen](#widescreen-169)).

The **GOG release of Obscure 1** ships the same `Obscure.exe` as the R.G.
Mechanics retail build (byte-for-byte), so it needs no separate profile: game
detection, the mod hooks and the engine-native widescreen patch all match the
retail build described below.

The **R.G. Mechanics retail builds of Obscure 1 and Obscure 2** are also
supported. Obscure 1 retail matches the existing no-frame-pointer signature
(`hook_target: 0x0053DF70`) and reads the same `HV PackFile` archives. Obscure 2
retail needs its own no-frame-pointer signature (`SIG_OBSCURE2_NOFP`,
`hook_target: 0x00572760`). Both retail executables import `d3d8.dll`. The
optional widescreen fix has a dedicated engine-native patch set for Obscure 1
retail, for the Obscure 2 Steam build and for the Obscure 2 retail build (which
is anamorphic - see [Widescreen](#widescreen-169)).

The **Chinese retail release of Obscure 1** (SafeDisc) is supported **on
Windows XP only, for now**, with the separate XP-compatible DLL described in
[Windows XP (Chinese retail release)](#windows-xp-chinese-retail-release).


## Installation

### Windows - graphical installer (easiest)

Double-click **`ObscureModLoader.exe`** (release ZIP or repository).

![Installer](docs/gui.png)

- the path field starts **empty**, showing a hint such as
  `Game folder (e.g. C:\Program Files\Obscure)`: type the folder, use
  **Browse...** or drag the game folder onto the window. Detection (Steam
  libraries, GOG Galaxy, "App Paths", uninstall records and common folders) only
  opens **Browse...** in the folder it found, so the window never looks tied to
  Obscure 2;
- the background changes with the selected folder: `default.png` while nothing
  is selected, then the artwork of Obscure 1, Obscure 2 or Final Exam;
- **INSTALL** copies `dinput8.dll` and creates `~mods`; it takes the colour of
  the selected game (Obscure 1 blue, Obscure 2 purple, Final Exam green). When
  the loader is already installed and matches the bundled build, the button is
  disabled; if the release ZIP carries a newer `dinput8.dll`, it turns back on
  so the folder can be updated;
- **Widescreen fix (16:9)** enables the optional Hor+ projection fix for
  Obscure 1 (Steam, GOG, Russian retail, R.G. Mechanics retail and the US demo)
  and for Obscure 2 (Steam and R.G. Mechanics retail). It is off by default and
  disabled for Final Exam (see the
  [widescreen notes](#widescreen-169)). Changing it after installation
  re-enables INSTALL, so the new setting can be applied;
- the optional **D3D8 -> D3D9 wrapper** is indented right below the widescreen
  option (it is an extra for the same builds, not a second fix) and only shown
  for the Direct3D 8 build of Obscure 1. It installs `d3d8to9` (crosire, BSD
  2-Clause) to remove the stutter of the legacy `d3d8thk` path on modern
  Windows. Unchecked, no `d3d8.dll` is installed (an existing one is removed)
  and the game keeps its native Direct3D 8 renderer; it is not needed for the
  widescreen fix (see the
  [wrapper notes](#stutter-on-the-direct3d-8-retail-build)). The small **i**
  icons explain each option on hover;
- **Uninstall** (red) removes the DLL and keeps `~mods`; the checkbox next to
  it also deletes `~mods` and every installed mod;
- **Open ~mods** opens the mods folder.

Windows asks for administrator permission when the game is inside
`Program Files`; the installer requests it automatically. The installer also
gives normal users write access to `~mods`, so mods can be dropped in and the
log is written there (otherwise Windows may redirect it to
`%LOCALAPPDATA%\VirtualStore\...`). The EXE uses the .NET Framework that already
ships with Windows 10/11, so there is nothing else to install.

> The EXE is not code-signed, so SmartScreen may show a warning: choose
> **More info** > **Run anyway**.

### Windows - command line

From the release ZIP (no Rust needed):

1. Download the ZIP from [Releases](https://github.com/Kapie77/Obscure-ModLoader/releases) and extract it anywhere.
2. Run `install.ps1` in a terminal:

```powershell
.\install.ps1
```

It copies the ready-made `dist\dinput8.dll` into the game folder and creates
the `~mods` folder. The game is detected automatically (Steam libraries, GOG
Galaxy and common folders; Obscure 2 first, then Obscure 1, then Final Exam);
to point somewhere else:

```powershell
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure2"
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure"
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Final Exam"
```

For the Direct3D 8 R.G. Mechanics build of Obscure 1 the script also copies the
optional `dist\d3d8.dll` (d3d8to9) next to the game; use `-NoWrapper` to skip it.
On Windows XP and in the Linux installers the wrapper is not used.

To uninstall:

```powershell
.\uninstall.ps1
```

### From the source code (needs Rust)

```powershell
.\install.ps1
```

The script builds with `cargo` (target `i686-pc-windows-msvc`), copies the fresh
`dinput8.dll` into the game folder and creates `~mods`. Use `-SkipBuild` to
install `dist\dinput8.dll` instead of building. The normal build targets Windows
Vista or newer; Windows XP always uses the prebuilt `dist\dinput8_xp.dll`.

### By hand

Copy `dist\dinput8.dll` (release ZIP) or
`target\i686-pc-windows-msvc\release\dinput8.dll` (own build) to the folder that
contains the game executable, and create a `~mods` folder next to it:

```
...\steamapps\common\Obscure2\     (Obscure2.exe)
...\steamapps\common\Obscure\      (Obscure.exe)
...\steamapps\common\Final Exam\   (final_exam.exe)
```

> Obscure 2 already uses `d3d9.dll` (dxwrapper). There is no conflict:
> `dinput8.dll` is a separate file and dxwrapper is configured with
> `EnableDinput8Wrapper = 0`.

### Windows XP (Chinese retail release)

The Chinese retail release of Obscure 1 is a SafeDisc-packed Windows XP build.
The normal DLL imports Vista+ APIs, so the release ZIP also ships an
XP-compatible pair:

```
dist\dinput8_xp.dll     XP-compatible proxy
dist\xpcompat.dll       helper DLL loaded by the XP proxy
```

On Windows XP, `install.ps1` detects the OS and uses them automatically:

```powershell
.\install.ps1 -GamePath "C:\Program Files\Obscure"
```

To install by hand, copy both files into the game folder and rename the proxy:

```
C:\Program Files\Obscure\dinput8.dll    <- dist\dinput8_xp.dll
C:\Program Files\Obscure\xpcompat.dll   <- dist\xpcompat.dll
```

Notes:

- Keep the original CD mounted. The loader does not bypass SafeDisc; it waits
  for the packer to unpack `Obscure.exe` and then installs the file hook.
- The graphical `ObscureModLoader.exe` targets modern Windows. On XP use
  `install.ps1` or copy the two files by hand.
- The XP DLL also loads on later Windows versions, but the normal
  `dist\dinput8.dll` is smaller and is what the installer uses there.
- Textures and regular loose-file mods work on the Chinese build. Cutscenes are
  stored in `datapack.hvp` instead of `kinepack.hvp`, so `.bik` video overrides
  are not part of the tested path for this release.

### Linux (Proton/Wine)

The games are Windows-only, so on Linux they run through **Proton**. The DLL is
exactly the same — Wine loads the `dinput8.dll` from the game folder instead of
its own.

```bash
cd Obscure-ModLoader
chmod +x install-gui.sh install.sh uninstall.sh build.sh
./install-gui.sh        # zenity (GNOME/Steam Deck) or kdialog (KDE)
```

If no dialog toolkit is available it falls back to the terminal installer.
Command line:

```bash
./install.sh            # finds the game automatically (native Steam, Flatpak, Snap, extra libraries)
# or: ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure2"
# or: ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure"
# or: ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Final Exam"
```

> The release ZIP keeps the executable bit of the `.sh` files. If your unzip
> drops it, run `chmod +x install*.sh uninstall.sh build.sh` once.

`install.sh`:

- searches for `Obscure2`, `Obscure`, `Final Exam` and `Final Exam Demo` in
  every Steam Library (including those listed in `libraryfolders.vdf`, and the
  Flatpak/Snap paths);
- copies `dist/dinput8.dll` (or builds/uses the build in `target/`), backs up the
  existing `dinput8.dll` and creates `~mods` + `modloader.ini`;
- prints the launch option you need to paste into Steam at the end.

**In Steam, add this to the game's launch options:**

```
WINEDLLOVERRIDES="dinput8=n,b" %command%
```

Without it Proton may use its native `dinput8` and ignore ours. If you don't
want to build anything, use the ready-made DLL in `dist/dinput8.dll`
(`./install.sh --dll dist/dinput8.dll`).

To uninstall:

```bash
./uninstall.sh              # keeps the ~mods folder
./uninstall.sh --remove-mods
```

`modloader.log` is written to `~mods/modloader.log` (inside the game folder,
which on Linux lives in the Steam Library). `~mods` is looked up
**case-insensitively**, so `~Mods`/`~MODS` also work — and the real file names are
preserved, which matters on case-sensitive filesystems.

On Windows, a game installed under `Program Files` may have an old virtualized
copy of the log at
`%LOCALAPPDATA%\VirtualStore\Program Files (x86)\...\~mods\modloader.log`. The
installer grants write access to the real `~mods`, but an existing VirtualStore
copy can shadow it; delete that copy if the log looks stale.

> If the game does not start with the DLL, check that `dxwrapper` has
> `EnableDinput8Wrapper = 0` in `dxwrapper.ini` (Obscure 2 already ships that way)
> and that you pasted the `WINEDLLOVERRIDES` option correctly.

---

## How to use

**Every subfolder of `~mods` is one mod.** Inside it you mirror the game's file
structure — exactly the path inside the `.hvp`, **without** the `data\` prefix
the engine uses internally (Final Exam stores the paths with forward slashes,
which also work).

Two names are reserved: `modloader_cache` (created automatically for rebuilt
Final Exam `.hvt` files) and any folder starting with `.` are skipped by the mod
scan — do not put a mod there.

### Obscure 2

```
Obscure2\
├─ Obscure2.exe
├─ datapack.hvp
└─ ~mods\
    ├─ modloader.ini
    ├─ modloader.log
    ├─ HD Textures\
    │   ├─ menus\pause_pc.xmc
    │   └─ menus\font_mkabel12.xmc
    ├─ My Mod\
    │   ├─ characters\human.hoe
    │   └─ projects\game.xmc
    └─ Another Mod\
        └─ menus\font_nonserif12.xmc
```

### Obscure 1

```
Obscure\
├─ Obscure.exe
├─ datapack.hvp
├─ kinepack.hvp
└─ ~mods\
    ├─ modloader.ini
    ├─ My Mod\
    │   ├─ _common\gdatas.ini
    │   ├─ _levels\a\a000\a000_npc\bark01.png
    │   └─ _videopc\cin01.bik
    └─ Another Mod\
        └─ _texts\en.lng
```

The US demo (`Dreamcatcher\Obscure`) uses the same layout and profile:
`~mods` goes next to its `obscure.exe`, and the demo archives
(`datapack.hvp`, `datacach.hvp`, `strmpack_pc.hvp`) are read the same way. It
already renders its 3D scene Hor+ at 16:9; the widescreen option is still
accepted and the loader installs the inline Direct3D 8 hook used by builds
without an engine profile. With `widescreen = 1` it also moves the quick-item
slots back inside the frame, so the HUD is no longer clipped at the bottom (see
[Widescreen](#widescreen-169)).

### Final Exam

```
Final Exam\
├─ final_exam.exe
├─ data.hvp
├─ load.hvp
├─ cache.hvp
└─ ~mods\
    ├─ modloader.ini
    ├─ My Mod\
    │   ├─ common\fonts\carton_six.ttf
    │   ├─ common\shaders\glass.zfx
    │   └─ common\ui\textures_hd\arrow.hvt
    └─ Another Mod\
        └─ common\videos\dash.ogv
```

The **Steam demo** (`Steam\steamapps\common\Final Exam Demo`) uses the same
`final_exam.exe` profile, `~mods` layout and `.hvp` archives, so mods work
exactly the same way. Its executable is SteamStub-packed: the hook is installed
on the retry after the stub decrypts `.text`, and the file factory resolves to
`0x00C4F0D0` instead of `0x00C505F0`.

Final Exam (the Zoe engine) uses forward-slash paths internally, but a mod can
use `\` or `/` — both are normalized. Use `tools/hvpfe.py` to see the exact
paths and extract files.

After the game is killed, crashes or is closed by the Task Manager, Final Exam
shows its own dialog: *"The application was not correctly closed when last
executed. The graphics options could be the cause..."*. It comes from the game
(not the loader) and simply asks whether the video options should be reset —
answering **No** keeps them, **Yes** restores the defaults.

The internal path is exactly the file's path inside the `.hvp` — what
`tools/hvp1.py` (Obscure 1), `tools/hvp.py` (Obscure 2) or `tools/hvpfe.py`
(Final Exam) shows. If you extracted the whole archive and got an
`extracted\_common\...`, `extracted\menus\...` or `extracted\common\...`
folder, just **drag that whole folder** into `~mods` and it becomes a mod.

### Names with the `.hvp` (optional)

If you prefer to organize by source archive, you can include the `.hvp` name as
the first level — it is ignored during lookup:

```
~mods\My Mod\datapack\menus\pause_pc.xmc     ==  ~mods\My Mod\menus\pause_pc.xmc
~mods\My Mod\kinepack\_videopc\cin01.bik     ==  ~mods\My Mod\_videopc\cin01.bik
```

The `data\` prefix the engine uses internally also works:

```
~mods\My Mod\data\menus\pause_pc.xmc         ==  ~mods\My Mod\menus\pause_pc.xmc
~mods\My Mod\data\_common\gdatas.ini         ==  ~mods\My Mod\_common\gdatas.ini
~mods\My Mod\data\common\fonts\carton_six.ttf ==  ~mods\My Mod\common\fonts\carton_six.ttf
```

The recognized archive folder names are `datapack`, `cachpack`, `loadpack`,
`strmpack`, `kinepack`, plus `data`/`load`/`cache` for Final Exam.

### Priority and conflicts

Mods are applied in **alphabetical order**, and **the last one wins**. That is,
if two mods have the same file, the one later in alphabetical order wins:

```
~mods\01_Base\menus\x.xmc      <- loses
~mods\02_HD\menus\x.xmc        <- wins
```

Use numeric prefixes (`01_`, `02_`, …) to control the order. `modloader.log`
shows the effective order and warns about conflicts:

```
mods      : 2 (2 files) - priority from top to bottom
  [1] 02_HD                    1 file(s)
  [2] 01_Base                  1 file(s)
conflict  : menus\x.xmc  ->  02_HD beats 01_Base
```

To **disable** a mod without deleting it, rename the folder with a leading dot
(`.My Mod`) — hidden folders are ignored.

### Where to find the right path

The easiest way: enable `trace` in `modloader.ini`, launch the game and look in
`modloader.log` at exactly which paths the engine requests:

```
    open: data\menus\font_mkabel12.xmc
    open: data\_common\gdatas.ini
    open: common\fonts\carton_six.ttf  (flags 0)
```

The mod path is that one without `data\` (or with it, either works). For Final
Exam the loader also strips the `load\`/`cache\` archive names.

---

## Widescreen (16:9)

Obscure 1 and Obscure 2 were built around a fixed projection, so only changing
the resolution in the game options stretches the image: the 3D scene keeps the
original field of view and everything looks wider. The loader can optionally fix
this with a Hor+ camera: the vertical field of view is preserved and the
horizontal one grows to fill the screen.

The engine-native fix builds on **Killer-M's community widescreen patch**,
credited as the source of the patch sites and the intended engine behaviour. The
implementation is our own on both games: our own instruction sequences, code
caves built at startup in a `VirtualAlloc` page, and base-relative addresses
(RVAs), so nothing is written into executable padding and the fix does not
depend on the image loading at a fixed base. Both Obscure 1 builds and both
Obscure 2 builds use this approach.

On Obscure 1 the Steam build unlocks its internal 3D frame to the back buffer;
the R.G. Mechanics retail build (also shipped unchanged by GOG) already draws
the frame at full width. Both pin the vertical FOV to the 4:3 reference,
recompute the horizontal FOV from the real aspect, and keep 4:3 pre-rendered
videos at 4:3. Because the horizontal FOV also feeds the engine's culling frustum,
props in the extra side bands are no longer culled — chairs, tables and doors
stay visible instead of appearing only when the player walks up to them. The
HUD, world-item markers and darkness overlay keep their normal size and
position.

The one exception is the quick-item HUD. The engine anchors the two slots below
the 4:3 reference frame, so their lower part falls outside a short 16:9 frame
(at 1920x1080 the slots reach y = 1128). The loader detects those 2D draws
(screen-space `XYZRHW` triangles, stride 28) whose bottom edge lies below the
back buffer, copies only those vertices into a stack buffer, shifts them up by
the overflow plus 1/90 of the frame height and submits them through
`DrawPrimitiveUP`. The game's own vertex buffers are never modified, every other
element keeps its exact pixel position, and the step is skipped at 4:3 or
whenever a draw already fits. It is hooked into both the native Direct3D 8 path
and the `d3d8to9` Direct3D 9 path and only runs while the widescreen option is
on.

The **Obscure 2 Steam build** gets the same behaviour with its own profile: the
frame is unlocked, the vertical FOV is pinned to 4:3, the horizontal FOV and the
culling frustum follow the real aspect, and the HUD is scaled from the viewport
height so it stays at its 4:3 size. The result is a true full-width 16:9 image
for the world and the menus.

The **Obscure 2 R.G. Mechanics retail build (Direct3D 8)** is anamorphic: the
engine always builds a 4:3 projection (`m[0]/m[5] = 0.75`) and the GPU stretches
that frame to the configured back buffer. The fix repoints the numerator of
`m[0]` to a runtime float, `(height/width) * 4/3`, so the frame reaches the back
buffer with square pixels: at 1920x1080 the factor is 0.75, at 4:3 it is 1.0.
The vertical FOV, the 2D layers, the HUD and the Bink cutscenes are untouched.

This is **off by default**. Enable it with the **Widescreen fix (16:9)**
checkbox in the installer, or by adding this line to `~mods\modloader.ini`:

```ini
widescreen = 1
```

Notes:

- set the game itself to a 16:9 resolution (for example 1920x1080) in its video
  options; the fix uses the aspect of the current viewport;
- the fix patches the executable in memory (no file is changed). The Obscure 1
  Steam and retail (R.G. Mechanics and GOG, same executable) builds, the
  Obscure 2 Steam build and the Obscure 2 retail build each have their own
  verified byte signatures. Nothing is
  written unless every site of the build matches (original or already patched),
  and the runtime cave is only used when a 32-bit jump can reach it. If no
  signature matches, the loader falls back to a generic projection hook: on a
  Direct3D 9 build it patches the `Direct3DCreate9` import in the main module
  (or in the `d3d8to9` wrapper), and on a native Direct3D 8 build it patches
  `Direct3DCreate8` inside `d3d8.dll` in memory. That is how the **Russian
  retail (1C CD)** build of Obscure 1 gets widescreen, and the **US demo**
  already renders Hor+ by itself (the hook is installed, but the demo never
  sends a projection through it). The d3d8to9 wrapper is not required for the
  widescreen fix. Final Exam already renders Hor+ at 16:9 (its world projection
  is a fixed 9/16 ratio, exactly 16:9), so it needs no fix and the checkbox is
  disabled there;
- on Linux/Proton nothing extra is needed beyond the DLL override: both fixes use
  only the module base reported by `GetModuleHandleW` and a page from
  `VirtualAlloc`, so they do not rely on the executable loading at `0x400000`
  nor on a writable padding region inside the image;
- on Obscure 1 the 3D scene fills the screen and the 2D HUD, item icons and
  world-item markers keep their normal size and placement; room fades and 4:3
  pre-rendered videos stay at 4:3. On the Steam build the startup logo splash
  (`mrs.bik`) fills the screen: its source is a square 512x512 video that the
  engine always stretches into a 16:9 band (the original 4:3 frame showed it as
  a letterboxed band); with the frame unlocked to 16:9 the loader widens that
  band to the whole screen, so the image keeps its original 16:9 proportions.
  Obscure 2's splash is natively 1024x576 (16:9) and already fills the screen.
  The US demo already renders Hor+ and is unchanged by the option;
- on Obscure 2 Steam the world and the menus fill the screen and the HUD stays
  at its original 4:3 size. The cutscenes are separate 16:9 Bink videos and the
  patch does not touch the movie player: they already play full-screen before
  the fix, at their own (low) source resolution;
- on Obscure 2 retail the world and the background art become square-pixel
  16:9; the 4:3 menus, HUD and subtitles keep their original size and stay
  centred, and the cutscenes keep playing exactly as before;
- turning the option off restores the original rendering exactly (the in-memory
  patches are only applied while the option is on);
- if the engine patch and the fallback hook cannot be installed, the game runs
  exactly as before and the log shows `widescreen: engine patch not applied ...`
  and/or `widescreen: NOT installed ...`;
- command-line installs accept `--widescreen` and `--no-widescreen`.

### Widescreen support by version

| Game / release                            | Widescreen (16:9)                    |
|-------------------------------------------|--------------------------------------|
| Obscure 1 - Steam                         | ✅ engine patch + HUD fix            |
| Obscure 1 - retail / GOG (R.G. Mechanics) | ✅ engine patch + HUD fix            |
| Obscure 1 - Russian retail (1C CD)        | ✅ generic Direct3D 8 hook + HUD fix |
| Obscure 1 - US demo (Dreamcatcher)        | ✅ Hor+ natively + HUD fix           |
| Obscure 1 - Chinese retail (SafeDisc)     | ✅ Windows XP only                   |
| Obscure 2 - Steam                         | ✅ engine patch                      |
| Obscure 2 - retail (R.G. Mechanics)       | ✅ engine patch                      |
| Final Exam - Steam (full game and demo)   | ✅ native 16:9, nothing to enable    |
| PS2, PSP and Wii versions                 | ❌ not supported                     |

The console versions are not reached by the loader: there is no `dinput8.dll`
injection on those platforms, so the widescreen fix (and the D3D wrapper) only
exist for the PC builds above.

### Stutter on the Direct3D 8 retail build

The R.G. Mechanics retail build (and the GOG release, which ships the same
executable) of Obscure 1 renders through Direct3D 8 and reaches the GPU through
the legacy `d3d8thk` path, which stutters and hitches on modern Windows — running,
turning or opening a room could drop frames even though the frame time was
otherwise fine. The engine-native widescreen fix was measured separately and does
not cause it.

The optional **D3D8 -> D3D9 wrapper** checkbox copies `d3d8to9` 1.9.2 by Patrick
Mours (crosire) as `d3d8.dll` next to `Obscure.exe`. The checkbox is checked by
default for the Direct3D 8 build of Obscure 1 (it can be unchecked to skip the
wrapper). The wrapper converts the
Direct3D 8 calls to Direct3D 9, which is what the Steam build already does
natively. In-game present timing then stays at 60 fps (vsync) without sustained
drops.

The wrapper is independent from the widescreen fix: builds without an engine
profile are reached by patching `Direct3DCreate8` in `d3d8.dll` directly, with
or without d3d8to9.

- it is only handled for the Direct3D 8 build of **Obscure 1**; the Steam build
  and Obscure 2 are untouched (Obscure 2 keeps its own `d3d8.dll`/wrapper, if
  any);
- the installer writes `d3d8.dll.modloader` next to it, so **Uninstall** removes
  only the copy it added; an existing `d3d8.dll` is backed up to
  `d3d8.dll.modloader-bak` and restored on uninstall;
- command-line installs use `-NoWrapper` to skip it, and `--no-wrapper` for the
  GUI's headless mode; Linux/Proton installs do not ship it;
- license: BSD 2-Clause, see `dist\d3d8to9-LICENSE.txt`
  ([github.com/crosire/d3d8to9](https://github.com/crosire/d3d8to9)).

---

## `modloader.ini`

Lives at `~mods\modloader.ini` (optional — without it everything stays enabled).
The same file works for all three games.

```ini
; 0 disables the mod loader entirely
enabled = 1

; 0 does not write modloader.log
log     = 1

; 1 logs EVERY file the game opens (useful to discover paths)
trace   = 0

; 0 disables only video replacement (Bink for Obscure, .ogv for Final Exam)
videos  = 1

; 0 disables only loose .png/.tga/.bmp textures
textures = 1

; 1 enables the optional 16:9 Hor+ projection fix (Obscure 1/2 only)
widescreen = 0
```

The log is written to `~mods\modloader.log` (if it cannot be written there, it
falls back to `%LOCALAPPDATA%\ObscureModLoader\modloader.log`).

---

## How to edit the files

Normal flow:

1. **Extract** the archive or grab a single file:
   - Obscure 2 (`datapack.hvp` is ~885 MB):
     ```
     python tools\hvp.py list    "C:\...\Obscure2\datapack.hvp" "menus/"
     python tools\hvp.py extract "C:\...\Obscure2\datapack.hvp" pause_pc.xmc out\menus\pause_pc.xmc
     ```
   - Obscure 1 (zlib, big-endian `HV PackFile`):
     ```
     python tools\hvp1.py list    "C:\...\Obscure\datapack.hvp" "_levels/"
     python tools\hvp1.py extract "C:\...\Obscure\datapack.hvp" "_levels/a/a000/a000_npc.dip" out\a000_npc.dip
     ```
   - Or use [obscure-hvp](https://github.com/YouKnow-sys/obscure-hvp) to extract
     a whole archive (`obscure-hvp extract datapack.hvp extracted`). Note that
     obscure-hvp currently targets the Obscure 2 format; for Obscure 1 use
     `tools/hvp1.py`.
   - Final Exam (HVP version 5, `data.hvp` is ~815 MB, LZO or raw entries):
     ```
     python tools\hvpfe.py info    "C:\...\Final Exam\data.hvp"
     python tools\hvpfe.py list    "C:\...\Final Exam\data.hvp" "common/shaders/"
     python tools\hvpfe.py extract "C:\...\Final Exam\data.hvp" common/shaders/glass.zfx out\glass.zfx
     ```
     The extracted file is already decompressed — that is what goes in `~mods`.
2. **Edit** the file.
3. **Copy** it to `~mods\<Mod Name>\<same path>` — done, no repacking needed.

### Loose textures (`.png`, `.tga`, `.bmp`) — Obscure 1 and 2

The *Obscure Texture Tool* extracts each texture from a `.dic`/`.dip` as
`<name>.png` inside a folder named after the container. Drop that folder
straight into `~mods` — no need to rebuild the container:

```
Obscure 2:
~mods\My Mod\datapack\texpc_pc\font_nonserif12.png
~mods\My Mod\texpc_pc\font_nonserif12.png            <- also works
~mods\My Mod\levels\a\a000\lvl_pc\wall.png

Obscure 1:
~mods\My Mod\_levels\a\a000\a000_npc\bark01.png
~mods\My Mod\a000_npc\bark01.png                     <- also works
```

Rules:

- the folder name (without extension) is the container: `texpc_pc\` →
  `texpc_pc.dic`, `_levels\a\a000\a000_npc\` → `_levels\a\a000\a000_npc.dip`;
- **Obscure 2:** only folders ending in `_pc` (or `texpc`) are treated as
  texture packages. **Obscure 1:** any folder is treated as a texture package;
- the file name (without extension) is the texture name inside the container;
- the image can have any size: it is resized to the original dimensions;
- only **mip 0** is replaced (the smaller mips stay original), same as the tool
  does;
- supported formats: **PNG** (8-bit, including palette/grayscale), **TGA**
  (24/32 bpp, with or without RLE) and **BMP** (24/32 bpp, uncompressed).

The loader takes the original container from the mod itself (if you also shipped
a `.dic`/`.dip`) or from the game's `.hvp`, applies the images in memory and
writes the result to `~mods\.cache\`. The `.hvp` is never modified. The log shows
every applied texture and the generated file.

If you prefer the old flow, it still works: rebuild the whole `.dic`/`.dip` in
the tool and drop the finished file into the mod folder.

> **Final Exam** does not use `.dic`/`.dip`: its textures are `.hvt`
> dictionaries. You can bake an image into a `.hvt` exactly the same way —
> see the next section — or ship a complete `.hvt` file, which still takes
> precedence as the base texture.

### Loose textures — Final Exam (`.hvt`)

Final Exam stores each texture in its own `.hvt` inside `data.hvp`. Drop an
image with the **same path and name** as the `.hvt`, changing only the
extension, and the loader rebuilds mip 0 in memory:

```
~mods\MenuBackgroundAndTitle\data\common\ui\menu\textures_hd\background.png
~mods\MenuBackgroundAndTitle\data\common\ui\menu\textures_hd\title.png
```

Those two images override `common\ui\menu\textures_hd\background.hvt` and
`...\title.hvt`. The `data\` prefix is optional (both forms work), and the
image can sit in `textures\` too if that is the variant the game loads.

Rules:

- the `.hvt` may come from the mod (whole-file replacement) or from
  `data.hvp`; the loader reads it, replaces **mip 0** and keeps every other
  mip and the header untouched;
- the image can have any size: it is resized to the `.hvt` dimensions;
- supported `.hvt` pixel formats: **BGRA**, **BGRX**, **DXT1** (`1TXD`) and
  **DXT5** (`5TXD`);
- supported image formats are the same: PNG (8-bit, including palette and
  grayscale), TGA (24/32 bpp, RLE or not) and BMP (24/32 bpp);
- the rebuilt texture keeps the original path and name inside
  `~mods\modloader_cache\<crc>\data\common\...\name.hvt`, because Final Exam
  identifies the texture by that path; the `.hvp` is never modified. The log
  lists every rebuilt texture.

If the game is configured to load the non-HD variants, ship images in both
`textures\` and `textures_hd\` — each one overrides only its own `.hvt`.

### Videos

**Obscure 1 / 2 (`.bik`)** — opened by handle, so only the file name matters
(the folder is ignored). Obscure 2 stores them under `kines/videospc`; Obscure 1
stores them under `_videopc`:

```
Obscure 2:
~mods\My Mod\kinepack\kines\videospc\menu.bik
~mods\My Mod\kines\videospc\menu.bik        <- also works (without "kinepack\")

Obscure 1:
~mods\My Mod\_videopc\cin01.bik
```

To list what exists:

```
python tools\hvp.py  list "C:\...\Obscure2\kinepack.hvp" "kines/videospc"
python tools\hvp1.py list "C:\...\Obscure\kinepack.hvp"  "_videopc/"
```

The video must be **Bink 1** (`BIKi`/`BIKb` at the start of the file), which is
the game's format — the Wii version's `.bik` files, for example, work.

**Final Exam (`.ogv`)** — the videos are ordinary `.ogv` files inside
`data.hvp` and are opened through the normal path, so the Bink hook is not used
at all. Replace them like any other file:

```
~mods\My Mod\common\videos\dash.ogv
```

List them with `python tools\hvpfe.py list "C:\...\Final Exam\data.hvp" common/videos/`.
The file must be a Theora `.ogv` (the engine's format).

---

## How it works (technical)

The executables import **only** `DirectInput8Create` from `DINPUT8.dll` (and,
for the Obscure games, `_BinkOpen@8` from `binkw32.dll`), so the proxy is
trivial and needs no `.ini` or launcher.

When the DLL loads, it picks the game profile from the host executable name
(`Obscure.exe` → Obscure 1, `Obscure2.exe` → Obscure 2, `final_exam.exe` →
Final Exam). **Any other host is ignored**: the loader stays inert, without
hooks or logging.

Then it:

1. scans `~mods` and builds an `internal path -> file` index (each subfolder is
   one mod; conflicts are resolved by the last one in alphabetical order);
2. installs an *inline hook* at the engine's file-open function:

   | Game       | Executable      | Hook target   | Stolen prologue               |
   |------------|-----------------|:-------------:|-------------------------------|
   | Obscure 1  | `Obscure.exe`   | `0x00570410` (retail: `0x0053DF70`) | `55 8B EC 6A FF` (5 bytes, Steam) or `64 A1 00 00 00 00 6A FF` (8 bytes, retail/GOG) |
   | Obscure 2  | `Obscure2.exe`  | `0x005935E0` (retail: `0x00572760`) | `55 8B EC 6A FF` (5 bytes, Steam) or `64 A1 00 00 00 00 6A FF` (8 bytes, retail) |
   | Final Exam | `final_exam.exe`| `0x00C505F0` (demo: `0x00C4F0D0`) | `55 8B EC 81 EC 08 01 00 00` (9 bytes) |

   The Russian retail (1C)/GOG build of Obscure 1 was compiled without a frame
   pointer and puts the code in a `.sforce`/`.sforce3` section; the loader
   validates both prologues and scans the section for its own signature.

   The **R.G. Mechanics retail build of Obscure 2** was also compiled without a
   frame pointer. It uses `SIG_OBSCURE2_NOFP` and resolves to `0x00572760`; its
   `.text` is not packed, so the first install attempt already succeeds.

   The **US demo** is StarForce-packed: the code only matches
   `SIG_OBSCURE1_NOFP` after the packer unpacks it, which happens after
   `DllMain`. The loader therefore retries the install from
   `DirectInput8Create`; in the demo the resolved target is `0x00538410`.

   The **Final Exam Steam demo** is SteamStub-packed and uses the same retry.
   After decryption its factory sits at `0x00C4F0D0`; the full game uses
   `0x00C505F0`. The two builds differ only in the absolute path-buffer operand
   (`push imm32`), which `SIG_FINAL_EXAM` wildcards, so one DLL covers both.

For every **read** open:

1. the path is normalized to the internal key (`data\menus\pause_pc.xmc` →
   `menus\pause_pc.xmc`);
2. if the key exists in the index, the path pointer is swapped for the absolute
   path of the mod file;
3. the engine cannot find that key in the `.hvp` directory tree and opens the
   mod file with `CreateFileA`.

Obscure 1/2 call `CZFile::Open` with the path on the stack and `mode == 1` for
reads. Final Exam's file factory (`0x00C505F0`, or `0x00C4F0D0` in the Steam
demo) receives the path in `eax`, an open kind (`1` = file) and a flags mask on
the stack; `flags & 1` marks write/read-write opens, so only read opens
(`kind == 1`, `flags & 1 == 0`) are substituted. The path then reaches
`CreateFileA` through the physical (`FUN_00C60DF0`, flags 4) or buffered
(`FUN_00C61420`, flags 2) reader — an absolute path works in both.

The image base is read from the loaded PE (not assumed to be `0x400000`), and
the RVA is subtracted with overflow checks. If the hard-coded address does not
match the prologue above, the loader scans `.text` with a per-game masked
signature (unique in each executable) and uses the match instead.

Everything is done with a trampoline + thunk generated in memory; the game's
original bytes are never written to disk. The index is built once per run —
add/remove mods and restart the game.

### Archive formats

| Game        | Format                                                              |
|-------------|---------------------------------------------------------------------|
| Obscure 1   | `HV PackFile\0`, **big-endian**, named tree, **zlib** payloads       |
| Obscure 2   | little-endian CRC-keyed directory, raw or **LZO1X** payloads         |
| Final Exam  | version 5 (LE magic `00 00 05 00`): names blob + 28-byte entries, raw or **LZO1X**, directories as kind 4 |

For Obscure 1 the directory size stored in the header is relative to the end of
the header (+ 8-byte checksums when minor version is 1). The loader parses it
into a lower-case path map and inflates entries with the Rust `flate2` backend.
`tools/hvpfe.py` implements the Final Exam directory walk (root entry is a
directory; each child points at its first child index).

### Video hook (`.bik`, Obscure only)

Video does not go through `CZFile::Open`: the engine opens `KINEPACK.HVP`, seeks
to the video entry and calls `BinkOpen(handle, 0x804000)`. That is why the mod
loader also patches the IAT of `binkw32.dll!BinkOpen`:

1. at startup it reads the `kinepack.hvp` directory and builds `file offset ->
   CRC32 of the basename` (Obscure 2 indexes by CRC32 of the lowercase name;
   Obscure 1 indexes by name, and the loader maps it to the same CRC32);
2. when Bink receives a *handle*, the loader asks for the current position
   (`SetFilePointer(..., FILE_CURRENT)`) and finds out which `.bik` it is;
3. if some mod has that `.bik`, Bink is called with the **path** of the mod file
   instead of the `.hvp` handle. Only the handle bit (`0x800000`) is cleared: the
   `0x4000` bit means "keep the sound-track list selected by
   `BinkSetSoundTrack`", and dropping it made Bink reset the list to track id 0,
   which matched nothing and left the replacement video silent.

If nothing matches, the original handle is passed through — the archive's video
plays normally. With `videos = 0` the Bink hook is not installed at all.

The US demo's StarForce-rebuilt import table has no name table
(`OriginalFirstThunk == 0`), so the loader also locates the slot by matching the
address returned by `GetProcAddress(binkw32.dll, "BinkOpen")`.

### Widescreen fix (Obscure, optional)

With `widescreen = 1`, the loader first tries the engine-native fix. Obscure 1
Steam and the retail executable (shared by R.G. Mechanics and GOG) are
recognised, each with its own byte-for-byte verified site list; only after a full
match are the patches written in memory. Steam uses four sites: unlock the
internal 3D frame to the back buffer, pin the vertical FOV to 4/3, recompute the
horizontal FOV from the real aspect (this value also feeds the culling frustum),
and keep 4:3 FMVs at 4:3. Retail uses three sites (its frame is already full
width): the vertical-FOV multiply, the horizontal FOV and the FMV blit. Both
builds generate the horizontal-FOV and FMV caves at startup into a `VirtualAlloc`
page (`0x60000000` when free, otherwise the first reachable address), with the
original addresses encoded as module-relative RVAs; nothing is written into
executable padding. The Steam horizontal-FOV cave returns the two values the
original `fld 0.5` left for its tail, and the retail one returns `H'/2`; both
compute `H' = 2*atan(tan(H/2) * 0.75 * width/height)`. The FMV cave shrinks the
rectangle of 4:3 videos to a centred 4:3 one
(`W' = (bottom - top) * 4/3`), leaving the side bands black. On Steam the cave
also recognises the engine's `[esi+4] == 0x3c` movie class (the startup
`mrs.bik` splash): the engine computes a centred 16:9 band for it inside its 4:3
frame, so on the unlocked 16:9 back buffer the cave widens that case to the full
frame instead of pillarboxing it. The horizontal-FOV cave guards the renderer
pointer and the frame height and falls back to the original 4:3 value when the
engine is not ready.
The Obscure 2 Steam build has its own four-site
profile that follows the same engine semantics: unlock the frame, pin the
vertical FOV to 4/3, recompute the horizontal FOV and culling frustum, and scale
the HUD from the viewport height so it stays at its 4:3 size; it uses the same
runtime-cave approach. The Obscure 2 R.G. Mechanics retail build uses a
two-site profile: it verifies the projection builder and the horizontal-scale
load, then repoints the numerator of `m[0]` to a runtime float,
`(height/width) * 4/3`. The engine therefore stops compensating for the 4:3
frame and the anamorphic image reaches the back buffer with square pixels; the
vertical FOV and the 2D layers are not changed.
Nothing is written to disk; the patches only exist in the running process. If no
profile matches, the engine patch is skipped and the generic projection hook is
installed instead. On a Direct3D 9 build the hook patches the
`Direct3DCreate9` import (main module, or the `d3d8to9` wrapper). On a native
Direct3D 8 build it patches `Direct3DCreate8` inside `d3d8.dll` in memory, so
the Russian retail (1C CD) build is reached too. The US demo also gets the hook;
its engine never sends a projection through the device, so it keeps its own
natively Hor+ image.

The fallback hook patches the main module's IAT entry for
`d3d9.dll!Direct3DCreate9`, or the first bytes of `d3d8.dll!Direct3DCreate8`
on a native Direct3D 8 build (a jump to a runtime trampoline; the packed
executables can rebuild the import table, so the IAT cannot be used there). It
then patches `IDirect3D9::CreateDevice` (`IDirect3D8::CreateDevice`),
`SetTransform` and `SetViewport` in the returned object's vtable. Every
`D3DTS_PROJECTION` matrix is copied and its horizontal scale is set to
`m[5] / aspect` (Hor+); the vertical scale is untouched. Orthographic
projections (`m[15] != 0`), non-finite matrices and the caller's matrix are
left alone. The aspect comes from `GetViewport`, with the back-buffer and the
focus window as fallbacks. A full-height, centered 4:3 viewport is widened to
the back buffer and the current projection is re-applied.

The hook only changes what the GPU draws: the engine keeps culling the world
against its own field of view, so props that only become visible in the extra
side bands can be dropped until the player walks them into the old view. That is
why the engine patch above is preferred on Obscure 1 - it fixes the culling
frustum as well. The hook remains the fallback for other Direct3D 9 builds and
for native Direct3D 8 builds (Russian retail), where it gives a correct Hor+
image but keeps this culling limitation. Final Exam is skipped: its world
projection is already a fixed 16:9 Hor+ value, so there is nothing to correct.

On Obscure 2 Steam the engine-level patch makes the world and menus fill the
screen with a correct Hor+ image, and the HUD stays at its original 4:3 size.
The cutscenes are independent 16:9 Bink videos played by a separate movie
player, so the patch leaves them alone: they already fill the screen before the
fix and keep their native 512x288 resolution (a higher-resolution `.bik` in
`~mods` would be the way to improve them).

On Obscure 2 retail the projection builder is left intact and only the
horizontal-scale numerator is redirected: the world reaches the back buffer with
square pixels at any aspect (at 4:3 the factor is 1.0, so the original image is
restored), while the 4:3 HUD/menus and the Bink cutscenes behave exactly as
before.

### Loose textures (`.dic`/`.dip`)

The engine opens the container through the normal path (`data\texpc_pc.dic`),
so no new hook is needed. Before the normal lookup, the loader:

1. checks whether the key is a `.dic`/`.dip` and whether a matching
   loose-texture folder exists (e.g. `texpc_pc\`);
2. gets the container bytes: from the mod (if it also shipped the container) or
   from the game's `.hvp` (decompressing LZO1X or zlib when needed);
3. walks the container's texture list and, for each loose image with the same
   name, encodes **mip 0** in the original format (BGRA8, RGB565 or A1R5G5B5),
   resizing if needed;
4. writes the resulting container to `~mods\.cache\<crc>.dic` and hands that
   path to the engine (the `.hvp` lookup fails and `_fopen` opens the cache).

The format is `u32 count` followed, per texture, by name + dimensions + format +
size/data of each mip. `.dic` is big-endian; `.dip` is little-endian (with an
extra `u32` at the start). Only mip 0 changes, so the container size is
preserved. Both games use the same `src/texture.rs` parser.

### Loose textures (`.hvt`, Final Exam)

Same idea, one texture per file. Before the normal lookup the loader:

1. checks whether the key is a `.hvt` and whether a loose image maps to it
   (`...\name.png`/`.tga`/`.bmp` -> `...\name.hvt`);
2. gets the `.hvt` bytes from the mod (whole-file replacement) or from
   `data.hvp` (raw or LZO1X);
3. encodes **mip 0** in the original format (BGRA, BGRX, DXT1 or DXT5),
   resizing the image to the stored dimensions;
4. writes the rebuilt `.hvt` to
   `~mods\modloader_cache\<crc>\data\<original path>` and hands that path to the
   engine. The path must keep the original `data\common\...\name.hvt` layout:
   Final Exam derives the texture identity from it and shows a debug
   placeholder if only the CRC name is used. `modloader_cache` is skipped by
   the mod scan.

The `.hvt` is a chunked file: 64-byte header (`"HVI "`, format, dimensions,
mip count), then one `DATA` chunk per mip (`u32 size`, `"DATA"`, index, zero,
data size, pixels) and an `END\0` trailer. Only the first chunk's data is
rewritten, so every offset and the file size stay identical. `src/hvt.rs`
implements both the parser and the DXT1/DXT5 encoder.

### Compatibility

The hook validates the game's prologue (`55 8B EC 6A FF` for the Steam builds,
`64 A1 00 00 00 00 6A FF` for the retail/GOG/R.G. Mechanics builds of
Obscure 1/2, and `55 8B EC 81 EC 08 01 00 00` for Final Exam) before patching.
If Steam updates an executable and the address changes, the loader tries the
per-game signatures first (Obscure 1 has one for the Steam build and one for the
retail/GOG build; Obscure 2 has one for Steam and one for the R.G. Mechanics
retail build). If neither works, the log shows:

```
hook      : FAILED (prologue mismatch or alloc failure)
```

and the game runs normally, just without mods. In that case the file-open
function must be located again and `hook_va()` / `signature()` / `prologue()`
updated in `src/lib.rs`.

The US demo is a special case: StarForce hides the real code during `DllMain`,
so the first install attempt is expected to fail and is retried from
`DirectInput8Create`. The log then shows the normal `hook : installed` line with
`hook_target: 0x00538410`; there is no separate configuration.

The Final Exam Steam demo is also packed (SteamStub): the first attempt fails
while `.text` is encrypted and is retried the same way. The log shows
`hook_target: 0x00C4F0D0`; the full game reports `0x00C505F0`.

The Chinese retail release uses the same retry mechanism: SafeDisc unpacks
`Obscure.exe` during startup, so the first attempt fails and the second one
(from `DirectInput8Create`) finds `hook_target: 0x0053D170`. No extra signature
is needed. Windows XP additionally needs `xpcompat.dll`, because the modern Rust
runtime asks `FindFirstFileExW` for `FindExInfoBasic`, which XP rejects with
`ERROR_INVALID_PARAMETER`; the shim falls back to `FindExInfoStandard` so
`~mods` is scanned correctly.

Unknown executables are ignored on purpose: the DLL only acts when the host is
`Obscure.exe`, `Obscure2.exe` or `final_exam.exe`, so dropping it next to
another game does nothing.

---

## Limitations

- You can only **replace** files the game requests. It is not possible to add
  new content the engine does not reference.
- Files opened by other means (Steam, saves, `options.xml`) are not intercepted.
- The index is built at startup: **restart the game** after adding or removing
  mods.
- Videos are identified by their position in `KINEPACK.HVP`; if a game ever
  opens video from another `.hvp`, the hook needs to be extended. This applies
  to the Obscure `.bik` hook only — Final Exam `.ogv` videos go through the
  normal path hook. The Chinese retail release stores cutscenes in
  `datapack.hvp`, so `.bik` overrides are not available there.
- Loose textures only replace **mip 0**; the smaller mips stay original (same
  behavior as the tool). Since the mip 0 size is fixed, the image is resized to
  the original dimensions.
- **Obscure 2:** only folders ending in `_pc` (or `texpc`) are recognized as
  texture packages. A container with another name must be shipped whole
  (`.dic`). Obscure 1 accepts any container folder.
- The rebuilt `.dic`/`.dip` is written to `~mods\.cache\` and the rebuilt
  `.hvt` to `~mods\modloader_cache\`, the first time the game opens it; if you
  edit the image, restart the game (the cache is rewritten).
- **Final Exam:** each loose image overrides exactly one `.hvt` (same folder
  and name). Only **mip 0** is replaced, with the original dimensions and
  format; `.hvt` formats other than BGRA/BGRX/DXT1/DXT5 are skipped and logged.
- **Final Exam:** only read opens (`kind == 1`, `flags & 1 == 0`) are
  redirected; write/read-write opens keep the original path. Assets are mostly
  loaded lazily, so a full `trace = 1` log only appears after the game finishes
  its (long) boot.
- **Widescreen:** the engine-native Hor+ fix is applied on the Obscure 1 Steam
  and retail (R.G. Mechanics/GOG) builds, on the Obscure 2 Steam build and on
  the anamorphic Obscure 2 retail build (VFOV 4:3, wide HFOV that also fixes
  culling; the Steam builds additionally unlock their internal frame; retail
  Obscure 2 becomes square-pixel without touching the VFOV), giving a true
  full-width picture. On Obscure 1 the HUD, item icons and world-item markers
  keep their normal size and are not clipped, and 4:3 pre-rendered videos stay
  4:3 while the Steam startup `mrs.bik` splash fills the screen;
  on Obscure 2 the HUD stays at its 4:3 reference size, while the cutscenes are
  separate 16:9 videos that the patch does not touch. Other builds fall back to
  the projection/viewport hook (Direct3D 9 IAT or the native Direct3D 8
  `Direct3DCreate8` hook), with the hook's culling caveat. The US demo already
  renders Hor+; the only thing the option changes there is the quick-item HUD,
  whose slots are moved back inside the frame (see the widescreen section).

---

## Project structure

```
src/lib.rs          implementation (game profiles, mod scan + hooks + dinput8 proxy)
src/hvt.rs          Final Exam .hvt: parse + mip 0 encode (BGRA/BGRX/DXT1/DXT5)
src/texture.rs      .dic/.dip containers: parse, mip 0, PNG/TGA/BMP, LZO1X
src/widescreen.rs   optional 16:9 Hor+ fix: engine patches (Obscure 1 and Obscure 2 runtime caves) + D3D9/D3D8 hook fallback + Obscure 1 HUD shift
Cargo.toml
ObscureModLoader.exe  Windows GUI installer (self-contained, no .cmd)
gui/Installer.cs      GUI source (C# WinForms)
gui/app.manifest      Windows manifest (DPI, no forced UAC)
gui/app.ico           EXE icon
gui/default.png       installer background when no game is selected
gui/obscure.png       installer background for Obscure 1
gui/background.jpg    installer background for Obscure 2
gui/finalexam.png     installer background for Final Exam
gui/icon.png          icon used by the Linux dialogs
docs/gui.png          GUI screenshot used in this README
install.ps1         Windows command line installer
uninstall.ps1       Windows command line uninstaller
install.sh          Linux installer (Proton/Wine)
uninstall.sh        Linux uninstaller
install-gui.sh      Linux GUI installer (zenity/kdialog)
build.sh            cross-compiles for 32-bit Windows (Linux, mingw-w64)
dist/dinput8.dll    ready-made DLL (no build needed)
dist/dinput8_xp.dll ready-made XP-compatible DLL (Chinese retail / SafeDisc)
dist/xpcompat.dll   XP shim required by dinput8_xp.dll
dist/d3d8.dll       d3d8to9 wrapper for the Direct3D 8 Obscure 1 retail build
dist/d3d8to9-LICENSE.txt  BSD 2-Clause license of d3d8to9
xpcompat/xpcompat.c XP shim source (no C runtime, forwards to KERNEL32)
tools/build_xp.ps1  builds dist/dinput8_xp.dll + dist/xpcompat.dll
tools/patch_xp_imports.py  redirects the DLL's KERNEL32 imports to xpcompat
tools/make_xpcompat_def.py generates xpcompat.def from the built DLL
tools/hvp.py        Obscure 2 .hvp reader + LZO1X decompressor (list/extract/dump)
tools/hvp1.py       Obscure 1 .hvp reader + zlib (list/extract/dump/info)
tools/hvpfe.py      Final Exam .hvp (v5) reader + LZO1X (info/list/extract/dump)
tools/parse_hvp.py  raw inspection of an .hvp header
tools/imports.py    PE import table dump
tools/exports.py    PE export table dump
tools/build-gui.ps1 builds ObscureModLoader.exe (uses the .NET Framework csc)
tools/detect-game.ps1 / detect-game.sh  find Obscure 1 / Obscure 2 / Final Exam (full game or demo) in the Steam libraries
tools/make_release.ps1    builds the release ZIP (Windows + Linux)
```

The loader is one DLL with three game profiles; the GUI installer detects all
three and swaps the wallpaper to match: `default.png` when no game is selected,
`obscure.png` for Obscure 1, `background.jpg` for Obscure 2 and `finalexam.png`
for Final Exam. All game assets remain the property of their respective owners.

Manual build (Windows):

```powershell
rustup target add i686-pc-windows-msvc
cargo build --release --target i686-pc-windows-msvc
```

Windows XP build (static CRT + xpcompat shim; needs MSVC Build Tools and Python
with `pefile`):

```powershell
.\tools\build_xp.ps1
```

Manual build (Linux, cross-compile):

```bash
sudo apt install mingw-w64
rustup target add i686-pc-windows-gnu
./build.sh
```
