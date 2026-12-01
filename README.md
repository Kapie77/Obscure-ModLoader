# Obscure Mod Loader

**English** | [Português](README.pt.md)

Loads modified files straight from a `~mods` folder, **without extracting,
editing and repacking the `.hvp` archives**, for **Obscure 1 and Obscure 2**.
Each mod lives in its own folder, mirroring the game's file structure.

It works with textures, fonts, sounds, screens, **`.bik` videos** (intros, logo,
menu background, cutscenes) and **loose textures** (`.png`/`.tga`/`.bmp`)
extracted from `.dic`/`.dip` — no need to repack the container.

No game file is modified. The only thing installed is a `dinput8.dll` in the
game folder (acting as a proxy for the original DirectInput8). The same DLL
works for both games and picks the right profile from the executable name.

---

## Supported Versions

| Game                     | PC     |
|--------------------------|:------:|
| Obscure 1                |   ✅   |
| Obscure 2                |   ✅   |

## Installation

### Windows - graphical installer (easiest)

Double-click **`ObscureModLoader.exe`** (release ZIP or repository).

![Installer](docs/gui.png)

- the game folder is found automatically in every Steam library (Obscure 2
  first, then Obscure 1); use **Browse...** or drag the folder onto the window
  to install into the other game;
- **INSTALL** copies `dinput8.dll` and creates `~mods`;
- **Uninstall** removes the DLL and keeps `~mods` (tick the checkbox to delete
  the mods too);
- **Open ~mods** opens the mods folder.

Windows asks for administrator permission when the game is inside
`Program Files`; the installer requests it automatically. The EXE uses the
.NET Framework that already ships with Windows 10/11, so there is nothing else
to install.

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
the `~mods` folder. The game is detected automatically (Obscure 2 first, then
Obscure 1); to point somewhere else:

```powershell
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure2"
.\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure"
```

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
install `dist\dinput8.dll` instead of building.

### By hand

Copy `dist\dinput8.dll` (release ZIP) or
`target\i686-pc-windows-msvc\release\dinput8.dll` (own build) to the folder that
contains the game executable, and create a `~mods` folder next to it:

```
...\steamapps\common\Obscure2\     (Obscure2.exe)
...\steamapps\common\Obscure\      (Obscure.exe)
```

> Obscure 2 already uses `d3d9.dll` (dxwrapper). There is no conflict:
> `dinput8.dll` is a separate file and dxwrapper is configured with
> `EnableDinput8Wrapper = 0`.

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
```

> The release ZIP keeps the executable bit of the `.sh` files. If your unzip
> drops it, run `chmod +x install*.sh uninstall.sh build.sh` once.

`install.sh`:

- searches for `Obscure2` and `Obscure` in every Steam Library (including those
  listed in `libraryfolders.vdf`, and the Flatpak/Snap paths);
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

> If the game does not start with the DLL, check that `dxwrapper` has
> `EnableDinput8Wrapper = 0` in `dxwrapper.ini` (Obscure 2 already ships that way)
> and that you pasted the `WINEDLLOVERRIDES` option correctly.

---

## How to use

**Every subfolder of `~mods` is one mod.** Inside it you mirror the game's file
structure — exactly the path inside the `.hvp`, **without** the `data\` prefix
the engine uses internally.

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

The internal path is exactly the file's path inside the `.hvp` — what
`tools/hvp1.py` (Obscure 1) or `tools/hvp.py` (Obscure 2) shows. If you
extracted the whole archive and got an `extracted\_common\...`,
`extracted\menus\...` folder, just **drag that whole folder** into `~mods` and
it becomes a mod.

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
```

The recognized archive folder names are `datapack`, `cachpack`, `loadpack`,
`strmpack` and `kinepack`.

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
```

The mod path is that one without `data\` (or with it, either works).

---

## `modloader.ini`

Lives at `~mods\modloader.ini` (optional — without it everything stays enabled).
The same file works for both games.

```ini
; 0 disables the mod loader entirely
enabled = 1

; 0 does not write modloader.log
log     = 1

; 1 logs EVERY file the game opens (useful to discover paths)
trace   = 0

; 0 disables only .bik video replacement (the rest of the mod keeps working)
videos  = 1

; 0 disables only loose .png/.tga/.bmp textures (the rest of the mod keeps working)
textures = 1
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
2. **Edit** the file.
3. **Copy** it to `~mods\<Mod Name>\<same path>` — done, no repacking needed.

### Loose textures (`.png`, `.tga`, `.bmp`) — recommended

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

### Videos (`.bik`)

Videos are opened by handle, so only the file name matters (the folder is
ignored). Obscure 2 stores them under `kines/videospc`; Obscure 1 stores them
under `_videopc`:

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

---

## How it works (technical)

Both executables import **only** `DirectInput8Create` from `DINPUT8.dll` (and
`_BinkOpen@8` from `binkw32.dll`), so the proxy is trivial and needs no `.ini`
or launcher.

When the DLL loads, it picks the game profile from the host executable name
(`Obscure.exe` → Obscure 1, `Obscure2.exe` → Obscure 2). **Any other host is
ignored**: the loader stays inert, without hooks or logging.

Then it:

1. scans `~mods` and builds an `internal path -> file` index (each subfolder is
   one mod; conflicts are resolved by the last one in alphabetical order);
2. installs a 5-byte *inline hook* at `CZFile::Open`:

   | Game       | Executable     | `CZFile::Open` VA |
   |------------|----------------|:-----------------:|
   | Obscure 1  | `Obscure.exe`  | `0x00570410`      |
   | Obscure 2  | `Obscure2.exe` | `0x005935E0`      |

For every read open (`mode == 1`):

1. the path is normalized to the internal key (`data\menus\pause_pc.xmc` →
   `menus\pause_pc.xmc`);
2. if the key exists in the index, the argument pointer is swapped for the
   absolute path of the mod file;
3. the engine cannot find that key in the `.hvp` directory tree and falls back
   to `_fopen(path)`, which opens the mod file.

The image base is read from the loaded PE (not assumed to be `0x400000`), and
the RVA is subtracted with overflow checks. If the hard-coded address does not
match the prologue `55 8B EC 6A FF`, the loader scans `.text` with a per-game
masked signature (unique in each executable) and uses the match instead.

Everything is done with a trampoline + thunk generated in memory; the game's
original bytes are never written to disk. The index is built once per run —
add/remove mods and restart the game.

### Archive formats

| Game      | Format                                                        |
|-----------|---------------------------------------------------------------|
| Obscure 1 | `HV PackFile\0`, **big-endian**, named tree, **zlib** payloads |
| Obscure 2 | little-endian CRC-keyed directory, raw or **LZO1X** payloads   |

For Obscure 1 the directory size stored in the header is relative to the end of
the header (+ 8-byte checksums when minor version is 1). The loader parses it
into a lower-case path map and inflates entries with the Rust `flate2` backend.

### Video hook (`.bik`)

Video does not go through `CZFile::Open`: the engine opens `KINEPACK.HVP`, seeks
to the video entry and calls `BinkOpen(handle, 0x804000)`. That is why the mod
loader also patches the IAT of `binkw32.dll!BinkOpen`:

1. at startup it reads the `kinepack.hvp` directory and builds `file offset ->
   CRC32 of the basename` (Obscure 2 indexes by CRC32 of the lowercase name;
   Obscure 1 indexes by name, and the loader maps it to the same CRC32);
2. when Bink receives a *handle*, the loader asks for the current position
   (`SetFilePointer(..., FILE_CURRENT)`) and finds out which `.bik` it is;
3. if some mod has that `.bik`, Bink is called with the **path** of the mod file
   (handle flags removed) instead of the `.hvp` handle.

If nothing matches, the original handle is passed through — the archive's video
plays normally. With `videos = 0` the Bink hook is not installed at all.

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

### Compatibility

The hook validates the prologue (`55 8B EC 6A FF`) before patching. If Steam
updates an executable and the address changes, the loader tries the per-game
signature first. If neither works, the log shows:

```
hook      : FAILED (prologue mismatch or alloc failure)
```

and the game runs normally, just without mods. In that case the `CZFile::Open`
function must be located again and `czfile_open_va()` / `signature()` updated in
`src/lib.rs`.

---

## Limitations

- You can only **replace** files the game requests. It is not possible to add
  new content the engine does not reference.
- Files opened by other means (Steam, saves, `options.xml`) are not intercepted.
- The index is built at startup: **restart the game** after adding or removing
  mods.
- Videos are identified by their position in `KINEPACK.HVP`; if a game ever
  opens video from another `.hvp`, the hook needs to be extended.
- Loose textures only replace **mip 0**; the smaller mips stay original (same
  behavior as the tool). Since the mip 0 size is fixed, the image is resized to
  the original dimensions.
- **Obscure 2:** only folders ending in `_pc` (or `texpc`) are recognized as
  texture packages. A container with another name must be shipped whole
  (`.dic`). Obscure 1 accepts any container folder.
- The rebuilt container is written to `~mods\.cache\` the first time the game
  opens it; if you edit the image, restart the game (the cache is rewritten).

---

## Project structure

```
src/lib.rs          implementation (game profiles, mod scan + hooks + dinput8 proxy)
src/texture.rs      .dic/.dip containers: parse, mip 0, PNG/TGA/BMP, LZO1X
Cargo.toml
ObscureModLoader.exe  Windows GUI installer (self-contained, no .cmd)
gui/Installer.cs      GUI source (C# WinForms)
gui/app.manifest      Windows manifest (DPI, no forced UAC)
gui/app.ico           EXE icon
gui/background.jpg    installer background artwork
gui/icon.png          icon used by the Linux dialogs
docs/gui.png          GUI screenshot used in this README
install.ps1         Windows command line installer
uninstall.ps1       Windows command line uninstaller
install.sh          Linux installer (Proton/Wine)
uninstall.sh        Linux uninstaller
install-gui.sh      Linux GUI installer (zenity/kdialog)
build.sh            cross-compiles for 32-bit Windows (Linux, mingw-w64)
dist/dinput8.dll    ready-made DLL (no build needed)
tools/hvp.py        Obscure 2 .hvp reader + LZO1X decompressor (list/extract/dump)
tools/hvp1.py       Obscure 1 .hvp reader + zlib (list/extract/dump/info)
tools/parse_hvp.py  raw inspection of an .hvp header
tools/imports.py    PE import table dump
tools/exports.py    PE export table dump
tools/build-gui.ps1 builds ObscureModLoader.exe (uses the .NET Framework csc)
tools/detect-game.ps1 / detect-game.sh  find Obscure 1 / Obscure 2 in the Steam libraries
tools/make_release.ps1    builds the release ZIP (Windows + Linux)
```

The installer background is an Obscure 2 artwork; all game assets remain the
property of their respective owners.

Manual build (Windows):

```powershell
rustup target add i686-pc-windows-msvc
cargo build --release --target i686-pc-windows-msvc
```

Manual build (Linux, cross-compile):

```bash
sudo apt install mingw-w64
rustup target add i686-pc-windows-gnu
./build.sh
```
