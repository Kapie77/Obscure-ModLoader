//! Obscure 1 / Obscure 2 / Final Exam loose-file mod loader.
//!
//! Installed as a `dinput8.dll` proxy. It patches the engine's file-open
//! function inside the game executable so that any asset the engine requests is
//! first looked up in `<game>\~mods\<mod>\<same relative path>`. When a mod file
//! exists, its absolute path is handed to the engine instead. The archive
//! lookup then fails (the `~mods` component is not in any `.hvp` directory
//! tree) and the engine falls back to a plain `CreateFileA` on the path we
//! supplied.
//!
//! * Obscure 1 / 2 hook `CZFile::Open` (path on the stack, mode 1 = read).
//! * Final Exam hooks its file factory (`0x00C505F0`): the path arrives in
//!   `eax`, the open kind/flags on the stack, and every open ends up in
//!   `CreateFileA` (verified in `FUN_00C60DF0` / `FUN_00C61420`). Final Exam
//!   stores its videos as `.ogv` inside `data.hvp`, so the normal path hook
//!   already covers them; there is no Bink hook for that game.
//!
//! Layout:
//!
//! ```text
//! ~mods\
//!   CoolTextures\            <- one folder per mod
//!     menus\pause_pc.xmc
//!   MyMod\
//!     datapack\menus\x.xmc   <- optional archive-name level is ignored
//! ```
//!
//! Mods are applied in alphabetical order; on a conflict the folder that sorts
//! last wins. No archive is ever rewritten and no game file is modified.
//!
//! Videos need a second hook: `.bik` files never reach `CZFile::Open` (the
//! engine seeks inside `KINEPACK.HVP` and hands Bink a file handle). The
//! `BinkOpen` import is patched instead and the entry is identified by its
//! offset in the archive directory.
//!
//! Loose textures need no extra hook. Images dropped in a `*_pc` folder (the
//! layout produced by the Obscure Texture Tool) are baked into the `.dic`/`.dip`
//! that owns them: the container is read from the mod or from the game archives,
//! mip 0 of each matching texture is overwritten, and the result is served from
//! `~mods\.cache`. The archive on disk is never touched.

#![allow(non_snake_case, non_camel_case_types)]

mod hvt;
mod texture;
mod widescreen;

use std::collections::{HashMap, HashSet};
use std::ffi::{c_void, CStr, CString};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

type HModule = *mut c_void;

// ---------------------------------------------------------------------------
// Win32
// ---------------------------------------------------------------------------

const MEM_COMMIT: u32 = 0x0000_1000;
const MEM_RESERVE: u32 = 0x0000_2000;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
const INVALID_FILE_ATTRIBUTES: u32 = 0xFFFF_FFFF;

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HModule;
    fn GetModuleFileNameW(module: HModule, buf: *mut u16, size: u32) -> u32;
    fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
    fn GetProcAddress(module: HModule, name: *const u8) -> *mut c_void;
    fn LoadLibraryW(name: *const u16) -> HModule;
    fn GetCurrentProcess() -> HModule;
    fn VirtualProtect(addr: *mut c_void, size: usize, new_protect: u32, old: *mut u32) -> i32;
    fn VirtualAlloc(addr: *mut c_void, size: usize, ty: u32, protect: u32) -> *mut c_void;
    fn FlushInstructionCache(process: HModule, addr: *const c_void, size: usize) -> i32;
    fn GetFileAttributesW(path: *const u16) -> u32;
}

// ---------------------------------------------------------------------------
// Game profiles
// ---------------------------------------------------------------------------
//
// Obscure 1 / 2 share the same engine generation: `CZFile::Open` is a
// __thiscall with the path in `[ebp+8]` (or on the stack, for the hook) and
// mode 1 = read. Final Exam is the Zoe engine: its file factory takes the path
// in `eax`, an open kind (1 = file) plus flags on the stack, and reads use
// flags 2 (buffered) or 4 (streamed). Addresses, calling conventions and
// archive formats differ, so they are selected by the executable name.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Game {
    Obscure1,
    Obscure2,
    FinalExam,
}

impl Game {
    /// Pick the profile from the host executable (the DLL is loaded by it).
    /// Returns `None` for unrelated hosts so the loader stays inert.
    fn detect(exe: Option<&Path>) -> Option<Game> {
        let stem = exe
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().to_ascii_lowercase());
        match stem.as_deref() {
            Some("obscure") => Some(Game::Obscure1),
            Some("obscure2") => Some(Game::Obscure2),
            Some("final_exam") | Some("finalexam") => Some(Game::FinalExam),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Game::Obscure1 => "Obscure 1",
            Game::Obscure2 => "Obscure 2",
            Game::FinalExam => "Final Exam",
        }
    }

    fn exe_name(self) -> &'static str {
        match self {
            Game::Obscure1 => "Obscure.exe",
            Game::Obscure2 => "Obscure2.exe",
            Game::FinalExam => "final_exam.exe",
        }
    }

    fn is_final_exam(self) -> bool {
        self == Game::FinalExam
    }

    /// Virtual address of the patched file-open function in the preferred
    /// image layout (`CZFile::Open` for Obscure, the file factory for Final
    /// Exam).
    fn hook_va(self) -> usize {
        match self {
            Game::Obscure1 => 0x0057_0410,
            Game::Obscure2 => 0x0059_35E0,
            Game::FinalExam => 0x00C5_05F0,
        }
    }

    /// Masked byte patterns of the hook target, used when the hard-coded
    /// address does not match (another build of the same game). The first
    /// pattern is the Steam build; Obscure 1 and Obscure 2 also have retail
    /// builds compiled without a frame pointer.
    fn signatures(self) -> &'static [&'static str] {
        match self {
            Game::Obscure1 => &[SIG_OBSCURE1, SIG_OBSCURE1_NOFP],
            Game::Obscure2 => &[SIG_OBSCURE2, SIG_OBSCURE2_NOFP],
            Game::FinalExam => &[SIG_FINAL_EXAM],
        }
    }

    /// Bytes replaced by the detour (whole instructions, so the trampoline can
    /// copy them verbatim). A build may start with either prologue.
    fn prologues(self) -> &'static [&'static [u8]] {
        match self {
            Game::Obscure1 => PROLOGUES_O1,
            Game::Obscure2 => PROLOGUES_O1,
            Game::FinalExam => PROLOGUES_FE,
        }
    }

    /// Obscure 1 archives are `HV PackFile\0` (big-endian, named tree, zlib).
    /// Obscure 2 archives are the little-endian CRC-keyed format.
    fn uses_hvp1(self) -> bool {
        self == Game::Obscure1
    }

    /// Loose texture folders are baked into a container only when the folder
    /// looks like a texture package. Obscure 2 names them `*_pc`/`texpc`;
    /// Obscure 1 containers are plain names such as `a000_npc`. Final Exam uses
    /// `.hvt` dictionaries, which are not `.dic`/`.dip`, so loose-image baking
    /// stays disabled there.
    fn texture_folder_ok(self, leaf: &str) -> bool {
        match self {
            Game::Obscure1 => true,
            Game::Obscure2 => leaf.ends_with("_pc") || leaf == "texpc",
            Game::FinalExam => false,
        }
    }
}

/// Bytes replaced by the detour: `push ebp; mov ebp, esp; push -1`.
const PROLOGUE: [u8; 5] = [0x55, 0x8B, 0xEC, 0x6A, 0xFF];
/// Retail/GOG/Russian Obscure 1 prologue (compiled without a frame pointer):
/// `mov eax, fs:[0]; push -1`. Two whole instructions, so the trampoline can
/// copy them and resume at the `push handler` that follows. The SEH chain is
/// live in `eax`, so the detour saves and restores it.
const PROLOGUE_NOFP: [u8; 8] = [0x64, 0xA1, 0x00, 0x00, 0x00, 0x00, 0x6A, 0xFF];
/// `push ebp; mov ebp, esp; sub esp, 0x108` (Final Exam file factory).
const PROLOGUE_FINAL_EXAM: [u8; 9] = [0x55, 0x8B, 0xEC, 0x81, 0xEC, 0x08, 0x01, 0x00, 0x00];

/// Prologue sets used by `Game::prologues` (const so the returned slices are
/// `'static`).
const PROLOGUES_O1: &[&[u8]] = &[&PROLOGUE, &PROLOGUE_NOFP];
const PROLOGUES_FE: &[&[u8]] = &[&PROLOGUE_FINAL_EXAM];

/// `CZFile::Open` in the Steam build of Obscure 1.
const SIG_OBSCURE1: &str = concat!(
    "55 8B EC 6A FF 68 ?? ?? ?? ?? 64 A1 00 00 00 00 50 83 EC ?? ",
    "53 56 57 A1 ?? ?? ?? ?? 33 C5 50 8D 45 F4 64 A3 00 00 00 00 ",
    "8B F1 A1 ?? ?? ?? ?? 33 DB 3B C3 74 06 53 FF D0 83 C4 04 ",
    "8B CE E8 ?? ?? ?? ?? 8B 45 08 3B C3 75 1D C7 46 08 D1 07 00 00"
);
/// `CZFile::Open` in the retail/GOG build of Obscure 1 (no frame pointer,
/// `.sforce`/`.sforce3` section instead of `.text`).
const SIG_OBSCURE1_NOFP: &str = concat!(
    "64 A1 00 00 00 00 6A FF 68 ?? ?? ?? ?? 50 A1 ?? ?? ?? ?? ",
    "64 89 25 00 00 00 00 83 EC ?? 53 55 33 DB 3B C3 57 8B E9 ",
    "74 06 53 FF D0 83 C4 04 8B CD E8 ?? ?? ?? ?? ",
    "8B BC 24 ?? ?? ?? ?? 3B FB 89 5D 08 89 5D 10 89 5D 14 ",
    "89 5D 28 89 5D 30 89 5D 34 89 5D 38 74 19"
);
/// `CZFile::Open` in the Steam build of Obscure 2.
const SIG_OBSCURE2: &str = concat!(
    "55 8B EC 6A FF 68 ?? ?? ?? ?? 64 A1 00 00 00 00 50 83 EC ?? ",
    "53 56 57 A1 ?? ?? ?? ?? 33 C5 50 8D 45 F4 64 A3 00 00 00 00 ",
    "8B F1 A1 ?? ?? ?? ?? 33 DB 3B C3 74 06 53 FF D0 83 C4 04 ",
    "8B CE E8 ?? ?? ?? ?? 8B 7D 08 3B FB 75 22 39 5D 28 75 52 ",
    "C7 46 08 D1 07 00 00"
);
/// `CZFile::Open` in the retail build of Obscure 2 (R.G. Mechanics, 2007
/// re-release, no frame pointer). The path is `[esp+4]`, the mode `[esp+8]`
/// and the function ends with `ret 0x24`, so it uses the same thunk as the
/// other builds. Section is `.text`.
const SIG_OBSCURE2_NOFP: &str = concat!(
    "64 A1 00 00 00 00 6A FF 68 ?? ?? ?? ?? 50 A1 ?? ?? ?? ?? ",
    "64 89 25 00 00 00 00 83 EC ?? 53 55 33 DB 3B C3 56 8B E9 ",
    "74 06 53 FF D0 83 C4 04 8B CD E8 ?? ?? ?? ?? 8B 74 24"
);
/// File factory in Final Exam. The `push imm32` after the second `68` is the
/// address of the temporary path buffer: `0x01363F90` in the full game and
/// `0x01361F90` in the Steam demo, so it is masked out. Everything else is
/// byte-identical in both builds (the demo just links the function 0x1500 bytes
/// earlier, at `0x00C4F0D0` instead of `0x00C505F0`).
const SIG_FINAL_EXAM: &str = concat!(
    "55 8B EC 81 EC 08 01 00 00 F7 45 0C 40 00 00 00 53 8B 5D 18 ",
    "56 57 75 1A 68 04 01 00 00 8D 8D F8 FE FF FF 51 68 ?? ?? ?? ??"
);

/// Archive names that may show up as an extra folder inside a mod. They are
/// cosmetic: `~mods\MyMod\datapack\menus\x.xmc` == `~mods\MyMod\menus\x.xmc`.
const ARCHIVE_DIRS: [&str; 8] = [
    "datapack", "cachpack", "loadpack", "strmpack", "kinepack", "data", "load", "cache",
];

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

static HOOKED: AtomicBool = AtomicBool::new(false);
/// Guards one hook-install attempt at a time. It is released on failure so a
/// later call (e.g. `DirectInput8Create`, after a packer has unpacked the
/// executable) can retry.
static HOOK_INSTALLING: AtomicBool = AtomicBool::new(false);
/// Number of hook-install attempts. The first one runs during DLL load and can
/// legitimately fail on packed executables, so its failure is not reported.
static HOOK_ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
/// Set once a failed hook has been written to the log, to avoid repeating it.
static HOOK_REPORTED: AtomicBool = AtomicBool::new(false);
/// True when the host is Final Exam (no Bink: videos are `.ogv` files).
static FINAL_EXAM: AtomicBool = AtomicBool::new(false);
/// True when the host is Obscure 1 (retail/Steam/demo). Used by the HUD fix.
static OBSCURE1: AtomicBool = AtomicBool::new(false);
/// Resolved file-open address (preferred VA or signature match).
static HOOK_TARGET: AtomicUsize = AtomicUsize::new(0);
static CTX: OnceLock<Mutex<Ctx>> = OnceLock::new();

/// `BinkOpen` (binkw32.dll) is patched through the main module's IAT, because
/// videos are opened by Bink directly and never reach `CZFile::Open`.
static BINK_DONE: AtomicBool = AtomicBool::new(false);
static BINK_LOGGED: AtomicBool = AtomicBool::new(false);
static REAL_BINK_OPEN: AtomicUsize = AtomicUsize::new(0);
/// `videos = 1` in `modloader.ini` (default). 0 disables the Bink hook.
static VIDEOS_ENABLED: AtomicBool = AtomicBool::new(true);
/// `textures = 1` in `modloader.ini` (default). 0 disables loose-texture
/// rebuilding.
static TEXTURES_ENABLED: AtomicBool = AtomicBool::new(true);
/// `widescreen = 1` in `modloader.ini` (default 0). Enables the optional Hor+
/// projection fix (`widescreen.rs`).
static WIDESCREEN_ENABLED: AtomicBool = AtomicBool::new(false);
/// Last failure reason while installing the Bink hook (for `trace` logs).
static BINK_STATUS: AtomicUsize = AtomicUsize::new(0);
/// Set once the inline BinkOpen fallback has been attempted, so a build whose
/// prologue is not recognised is not patched over and over.
static BINK_INLINE_TRIED: AtomicBool = AtomicBool::new(false);

type FnSetFilePointer = unsafe extern "system" fn(*mut c_void, i32, *mut i32, u32) -> u32;
/// `kernel32!SetFilePointer`, used to read the archive entry offset from the
/// handle the engine hands to Bink.
static SET_FILE_POINTER: OnceLock<FnSetFilePointer> = OnceLock::new();

/// Path handed to the engine, pre-encoded for `CZFile::Open`.
struct ModPath {
    narrow: CString,
    wide: Vec<u16>,
}

struct ModFile {
    path: PathBuf,
    mod_index: usize,
    /// Built on first use (most indexed files are never requested).
    cached: Option<Box<ModPath>>,
}

struct ModInfo {
    name: String,
    files: usize,
}

/// Loose textures that belong to one `.dic`/`.dip` container. The folder name
/// (e.g. `texpc_pc`) is the container path without its extension.
struct LooseGroup {
    /// Lower-case texture name -> loose image file.
    textures: HashMap<String, PathBuf>,
}

/// One entry of an `.hvp` directory table.
#[derive(Clone, Copy)]
struct ArchiveEntry {
    crc: u32,
    kind: u16,
    /// Uncompressed size (files) or child count (directories).
    size: u32,
    /// Data offset (files) or first child index (directories).
    offset: u32,
    /// Compressed size (files only).
    csize: u32,
}

/// Directory of one `.hvp`, kept in memory so container extraction is cheap.
struct Archive {
    path: PathBuf,
    dir: Vec<u8>,
}

impl Archive {
    fn open(path: PathBuf) -> Option<Archive> {
        let mut file = std::fs::File::open(&path).ok()?;
        // Header: magic `\0\0\x04\0`, zero, entry count, directory CRC.
        let mut header = [0u8; 16];
        file.read_exact(&mut header).ok()?;
        if &header[0..4] != b"\x00\x00\x04\x00" {
            return None;
        }
        let count = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
        let count = count.min(1 << 20); // corrupt-header guard
        let mut dir = vec![0u8; count * 24];
        file.read_exact(&mut dir).ok()?;
        Some(Archive { path, dir })
    }

    fn entry(&self, index: usize) -> Option<ArchiveEntry> {
        let e = self.dir.get(index * 24..index * 24 + 24)?;
        let kind = u16::from_le_bytes([e[4], e[5]]);
        let word12 = u32::from_le_bytes([e[12], e[13], e[14], e[15]]);
        let word16 = u32::from_le_bytes([e[16], e[17], e[18], e[19]]);
        let word20 = u32::from_le_bytes([e[20], e[21], e[22], e[23]]);
        // Directories reuse +16/+20 as child count / first child index; files
        // use +12/+16/+20 as uncompressed size / data offset / compressed size.
        let (size, offset) = if kind == 4 {
            (word16, word20)
        } else {
            (word12, word16)
        };
        Some(ArchiveEntry {
            crc: u32::from_le_bytes([e[0], e[1], e[2], e[3]]),
            kind,
            size,
            offset,
            csize: word20,
        })
    }

    /// Walk the directory tree by lower-case path components. Entry 0 is the
    /// root directory; each directory stores its children as a flat range.
    fn lookup(&self, components: &[&str]) -> Option<ArchiveEntry> {
        let total = self.dir.len() / 24;
        let mut dir = 0usize;
        for (depth, component) in components.iter().enumerate() {
            let parent = self.entry(dir)?;
            if parent.kind != 4 {
                return None;
            }
            let start = parent.offset as usize;
            let end = start.saturating_add(parent.size as usize).min(total);
            let want = crc32(component.as_bytes());
            let mut found = None;
            for child in start..end {
                let e = self.entry(child)?;
                if e.crc == want {
                    found = Some((child, e));
                    break;
                }
            }
            let (child, e) = found?;
            if depth + 1 == components.len() {
                return if e.kind == 4 { None } else { Some(e) };
            }
            if e.kind != 4 {
                return None;
            }
            dir = child;
        }
        None
    }
}

fn read_archive_entry(path: &Path, entry: &ArchiveEntry) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(entry.offset as u64)).ok()?;
    let mut raw = vec![0u8; entry.csize as usize];
    file.read_exact(&mut raw).ok()?;
    if entry.kind == 1 {
        // LZO1X-compressed (datapack.hvp stores most files this way).
        texture::lzo1x_decompress(&raw, entry.size as usize)
    } else {
        Some(raw)
    }
}

// ---------------------------------------------------------------------------
// Obscure 1 archives (`HV PackFile\0`)
// ---------------------------------------------------------------------------
//
// Completely different from the Obscure 2 format: big-endian, a named directory
// tree, and zlib-compressed payloads. The directory is small (the header stores
// the absolute offset where the first payload starts), so it is parsed once and
// kept in memory.

/// One file entry of an Obscure 1 `.hvp`.
#[derive(Clone, Copy)]
struct Hvp1Entry {
    offset: u32,
    csize: u32,
    usize: u32,
    compressed: bool,
}

struct Hvp1 {
    path: PathBuf,
    /// Lower-case path with backslashes -> entry.
    files: HashMap<String, Hvp1Entry>,
}

fn be32(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

impl Hvp1 {
    fn open(path: PathBuf) -> Option<Hvp1> {
        let mut file = std::fs::File::open(&path).ok()?;
        let mut header = [0u8; 32];
        file.read_exact(&mut header).ok()?;
        if &header[0..12] != b"HV PackFile\0" {
            return None;
        }
        let minor = u16::from_be_bytes([header[14], header[15]]);
        let roots = be32(&header, 16)? as usize;
        let data_size = be32(&header, 28)? as usize;
        // Version 1.1 prepends two CRC32 words (header + entries).
        let checksums = if minor == 1 { 8 } else { 0 };
        // `data_offset` is the size of the directory *after* the header and
        // checksums, not an absolute file offset.
        if roots == 0 || roots > 65_536 || data_size > 64 * 1024 * 1024 {
            return None;
        }
        let mut dir = vec![0u8; checksums + data_size];
        file.read_exact(&mut dir).ok()?;

        let mut parser = Hvp1Parser {
            data: &dir,
            files: HashMap::new(),
            left: 1_000_000,
        };
        let mut pos = checksums;
        for _ in 0..roots {
            pos = parser.entry(pos, "", 0)?;
        }
        Some(Hvp1 {
            path,
            files: parser.files,
        })
    }

    fn read(&self, entry: &Hvp1Entry) -> Option<Vec<u8>> {
        const LIMIT: u32 = 512 * 1024 * 1024;
        if entry.csize == 0 || entry.csize > LIMIT || entry.usize > LIMIT {
            return None;
        }
        let mut file = std::fs::File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(entry.offset as u64)).ok()?;
        let mut raw = vec![0u8; entry.csize as usize];
        file.read_exact(&mut raw).ok()?;
        if !entry.compressed {
            return Some(raw);
        }
        let mut out = Vec::with_capacity(entry.usize as usize);
        flate2::read::ZlibDecoder::new(&raw[..])
            .read_to_end(&mut out)
            .ok()?;
        if out.len() != entry.usize as usize {
            return None;
        }
        Some(out)
    }
}

/// Final Exam `.hvp` (version 5): a names blob followed by 28-byte entries.
struct Hvp5Entry {
    kind: u32,
    offset: u32,
    csize: u32,
    usize: u32,
}

struct Hvp5 {
    path: PathBuf,
    /// Lower-case path with forward slashes (`common/ui/...`) -> entry.
    files: HashMap<String, Hvp5Entry>,
}

fn le32_at(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn hvp5_name(names: &[u8], off: usize) -> Option<String> {
    let rest = names.get(off..)?;
    let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    Some(String::from_utf8_lossy(&rest[..end]).to_ascii_lowercase())
}

fn hvp5_walk(
    raw: &[u8],
    names: &[u8],
    count: usize,
    index: usize,
    prefix: &str,
    depth: usize,
    out: &mut HashMap<String, Hvp5Entry>,
) -> Option<()> {
    if depth > 32 || index >= count {
        return None;
    }
    let base = index * 28;
    if le32_at(raw, base + 4)? != 4 {
        return None;
    }
    let child_count = le32_at(raw, base + 20)? as usize;
    let first = le32_at(raw, base + 24)? as usize;
    let end = first.checked_add(child_count)?.min(count);
    for child in first..end {
        let off = child * 28;
        let kind = le32_at(raw, off + 4)?;
        let name = hvp5_name(names, le32_at(raw, off + 16)? as usize)?;
        if kind == 4 {
            let nested = format!("{prefix}{name}/");
            hvp5_walk(raw, names, count, child, &nested, depth + 1, out)?;
        } else if !name.is_empty() {
            out.insert(
                format!("{prefix}{name}"),
                Hvp5Entry {
                    kind,
                    offset: le32_at(raw, off + 20)?,
                    csize: le32_at(raw, off + 24)?,
                    usize: le32_at(raw, off + 12)?,
                },
            );
        }
    }
    Some(())
}

impl Hvp5 {
    fn open(path: PathBuf) -> Option<Hvp5> {
        let mut file = std::fs::File::open(&path).ok()?;
        let mut header = [0u8; 20];
        file.read_exact(&mut header).ok()?;
        if &header[0..4] != b"\x00\x00\x05\x00" {
            return None;
        }
        let count = le32_at(&header, 8)? as usize;
        let names_len = le32_at(&header, 16)? as usize;
        if count == 0 || count > 1_000_000 || names_len > 64 * 1024 * 1024 {
            return None;
        }
        let mut names = vec![0u8; names_len];
        file.read_exact(&mut names).ok()?;
        let mut raw = vec![0u8; count.checked_mul(28)?];
        file.read_exact(&mut raw).ok()?;

        let mut files = HashMap::new();
        hvp5_walk(&raw, &names, count, 0, "", 0, &mut files)?;
        Some(Hvp5 { path, files })
    }

    fn read(&self, entry: &Hvp5Entry) -> Option<Vec<u8>> {
        const LIMIT: u32 = 512 * 1024 * 1024;
        if entry.csize == 0 || entry.csize > LIMIT || entry.usize > LIMIT {
            return None;
        }
        let mut file = std::fs::File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(entry.offset as u64)).ok()?;
        let mut raw = vec![0u8; entry.csize as usize];
        file.read_exact(&mut raw).ok()?;
        match entry.kind {
            0 => Some(raw),
            1 => texture::lzo1x_decompress(&raw, entry.usize as usize),
            _ => None,
        }
    }
}

struct Hvp1Parser<'a> {
    data: &'a [u8],
    files: HashMap<String, Hvp1Entry>,
    left: usize,
}

impl Hvp1Parser<'_> {
    /// Parse one entry at `pos` and return the position right after it. A
    /// directory's `size` covers only its own header; its children follow.
    fn entry(&mut self, pos: usize, prefix: &str, depth: usize) -> Option<usize> {
        if depth > 64 || self.left == 0 {
            return None;
        }
        self.left -= 1;
        let size = be32(self.data, pos)? as usize;
        if size < 5 {
            return None;
        }
        let end = pos.checked_add(size)?;
        if end > self.data.len() {
            return None;
        }
        let kind = *self.data.get(pos + 4)?;
        let mut at = pos + 5;
        match kind {
            0 => {
                // unused u32, child count, name
                at += 4;
                let count = be32(self.data, at)? as usize;
                at += 4;
                let (name, next) = read_hvp1_name(self.data, at)?;
                if next != end || count > 65_536 {
                    return None;
                }
                let full = join_name(prefix, &name);
                let mut child = next;
                for _ in 0..count {
                    child = self.entry(child, &full, depth + 1)?;
                }
                Some(child)
            }
            1 => {
                let compressed = be32(self.data, at)? != 0;
                at += 4;
                let csize = be32(self.data, at)?;
                at += 4;
                let usize = be32(self.data, at)?;
                at += 4;
                let _checksum = be32(self.data, at)?;
                at += 4;
                let offset = be32(self.data, at)?;
                at += 4;
                let (name, next) = read_hvp1_name(self.data, at)?;
                if next != end {
                    return None;
                }
                let full = join_name(prefix, &name);
                self.files.insert(
                    full.to_ascii_lowercase(),
                    Hvp1Entry {
                        offset,
                        csize,
                        usize,
                        compressed,
                    },
                );
                Some(next)
            }
            _ => None,
        }
    }
}

fn read_hvp1_name(data: &[u8], off: usize) -> Option<(String, usize)> {
    let len = be32(data, off)? as usize;
    if len > 1024 {
        return None;
    }
    let start = off + 4;
    let bytes = data.get(start..start + len)?;
    Some((String::from_utf8_lossy(bytes).into_owned(), start + len))
}

fn join_name(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}\\{name}")
    }
}

enum GameArchive {
    V2(Archive),
    V1(Hvp1),
    V5(Hvp5),
}

struct Ctx {
    game: Game,
    mods_dir: PathBuf,
    game_dir: PathBuf,
    /// Sorted alphabetically; the last entry has the highest priority.
    mods: Vec<ModInfo>,
    /// Lower-case relative path (backslashes) -> file.
    index: HashMap<String, ModFile>,
    /// `KINEPACK.HVP` data offset -> CRC32 of the entry basename. Videos are
    /// opened by handle, so this is how a playing `.bik` is identified.
    video_offsets: HashMap<u32, u32>,
    /// CRC32 of a modded `.bik` basename -> (archive key, absolute path).
    video_mods: HashMap<u32, (String, CString)>,
    /// Container folder (`texpc_pc`, `levels\a\a000\lvl_pc`, ...) -> loose
    /// textures that should be baked into it on first open.
    loose: HashMap<String, LooseGroup>,
    /// Final Exam: `.hvt` key -> loose image that should be baked into mip 0.
    hvt_images: HashMap<String, PathBuf>,
    /// Container key -> rebuilt file handed to the engine.
    rebuilt: HashMap<String, CString>,
    /// Lazily loaded `.hvp` directories (base containers come from here when a
    /// mod ships only loose images).
    archives: Option<Vec<GameArchive>>,
    /// Lower-case game directory with a trailing separator, backslashes.
    game_prefix: String,
    /// Same, but without the drive letter.
    game_prefix_nodrive: String,
    seen: HashSet<String>,
    log: Option<std::fs::File>,
    enabled: bool,
    trace: bool,
    applied: usize,
}

impl Ctx {
    fn init(game: Game) -> Ctx {
        let exe = module_path(std::ptr::null_mut());
        let game_dir = exe
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        // Linux (Proton/Wine) filesystems are case-sensitive: accept "~Mods",
        // "~MODS", ...
        let mods_dir = find_child(&game_dir, "~mods")
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| game_dir.join("~mods"));

        let mut enabled = true;
        let mut want_log = true;
        let mut trace = false;
        let mut videos = true;
        let mut textures = true;
        let mut widescreen = false;
        let ini_path =
            find_child(&mods_dir, "modloader.ini").unwrap_or_else(|| mods_dir.join("modloader.ini"));
        if let Ok(text) = std::fs::read_to_string(&ini_path) {
            for line in text.lines() {
                let line = line.split(['#', ';']).next().unwrap_or("").trim();
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
                match k.as_str() {
                    "enabled" => enabled = !matches!(v, "0" | "false" | "no" | "off"),
                    "log" => want_log = !matches!(v, "0" | "false" | "no" | "off"),
                    "trace" => trace = !matches!(v, "0" | "false" | "no" | "off"),
                    "videos" => videos = !matches!(v, "0" | "false" | "no" | "off"),
                    "textures" => textures = !matches!(v, "0" | "false" | "no" | "off"),
                    "widescreen" => {
                        widescreen = !matches!(v, "0" | "false" | "no" | "off")
                    }
                    _ => {}
                }
            }
        }

        let game_prefix = normalize_separators(&game_dir.to_string_lossy());
        let game_prefix = format!("{}\\", game_prefix.trim_end_matches('\\'));
        let game_prefix_nodrive = strip_drive(&game_prefix);

        let log = if want_log { open_log(&mods_dir) } else { None };
        let (mods, index, conflicts) = scan_mods(&mods_dir);
        let video_offsets = read_video_offsets(&game_dir, game);
        let video_mods = collect_video_mods(&index);
        let loose = collect_loose(&index, game);
        let hvt_images = if game.is_final_exam() {
            collect_hvt_images(&index)
        } else {
            HashMap::new()
        };
        VIDEOS_ENABLED.store(videos, Ordering::Relaxed);
        TEXTURES_ENABLED.store(textures, Ordering::Relaxed);
        WIDESCREEN_ENABLED.store(widescreen, Ordering::Relaxed);

        let mut ctx = Ctx {
            game,
            mods_dir,
            game_dir,
            mods,
            index,
            video_offsets,
            video_mods,
            loose,
            hvt_images,
            rebuilt: HashMap::new(),
            archives: None,
            game_prefix,
            game_prefix_nodrive,
            seen: HashSet::new(),
            log,
            enabled,
            trace,
            applied: 0,
        };

        let exe_text = exe
            .as_deref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let total: usize = ctx.mods.iter().map(|m| m.files).sum();
        let mut lines: Vec<String> = Vec::new();
        lines.push(format!(
            "=== Obscure Mod Loader v{} ===",
            env!("CARGO_PKG_VERSION")
        ));
        lines.push(format!("game      : {} ({})", game.label(), game.exe_name()));
        lines.push(format!("exe       : {exe_text}"));
        lines.push(format!("mods_dir  : {}", ctx.mods_dir.display()));
        lines.push(format!("enabled   : {}", ctx.enabled));
        if game.is_final_exam() {
            lines.push("widescreen: n/a (Final Exam)".to_string());
        } else {
            lines.push(format!(
                "widescreen: {}",
                if widescreen { "on" } else { "off" }
            ));
        }
        lines.push(format!(
            "mods      : {} ({} arquivos) - prioridade de cima para baixo",
            ctx.mods.len(),
            total
        ));
        if ctx.mods.is_empty() {
            lines.push("            (nenhuma pasta de mod encontrada)".to_string());
        }
        for (i, m) in ctx.mods.iter().rev().enumerate() {
            lines.push(format!(
                "  [{}] {:<24} {} arquivo(s)",
                i + 1,
                m.name,
                m.files
            ));
        }
        for c in conflicts {
            lines.push(format!("conflito  : {c}"));
        }
        if !ctx.loose.is_empty() {
            let loose_files: usize = ctx.loose.values().map(|g| g.textures.len()).sum();
            if TEXTURES_ENABLED.load(Ordering::Relaxed) {
                lines.push(format!(
                    "texturas  : {} pacote(s) com {} imagem(ns) solta(s)",
                    ctx.loose.len(),
                    loose_files
                ));
                let mut names: Vec<&String> = ctx.loose.keys().collect();
                names.sort();
                for name in names {
                    let group = &ctx.loose[name];
                    lines.push(format!("  {name}: {} textura(s)", group.textures.len()));
                }
            } else {
                lines.push(format!(
                    "texturas  : desativadas (textures = 0) - {loose_files} imagem(ns) ignorada(s)"
                ));
            }
        }
        if !ctx.hvt_images.is_empty() {
            if TEXTURES_ENABLED.load(Ordering::Relaxed) {
                lines.push(format!(
                    "texturas  : {} .hvt com imagem(ns) solta(s) (Final Exam)",
                    ctx.hvt_images.len()
                ));
            } else {
                lines.push(format!(
                    "texturas  : desativadas (textures = 0) - {} .hvt ignorado(s)",
                    ctx.hvt_images.len()
                ));
            }
        }
        if game.is_final_exam() {
            let ogv = ctx.index.keys().filter(|k| k.ends_with(".ogv")).count();
            lines.push(format!(
                "videos    : {ogv} .ogv de mod(s) (hook de caminho, data.hvp)"
            ));
        } else {
            lines.push(format!(
                "videos    : {} entrada(s) no kinepack.hvp, {} .bik de mod(s)",
                ctx.video_offsets.len(),
                ctx.video_mods.len()
            ));
        }
        for line in lines {
            ctx.log_line(line);
        }
        ctx
    }

    fn log_line(&mut self, msg: String) {
        if let Some(file) = self.log.as_mut() {
            let _ = writeln!(file, "{msg}");
            let _ = file.flush();
        }
    }

    /// Resolve a normalized archive key to an existing loose mod file.
    fn resolve(&mut self, key: &str) -> Option<&ModPath> {
        let lookup = if self.index.contains_key(key) {
            key
        } else if let Some(rest) = key.strip_prefix("data\\") {
            if self.index.contains_key(rest) {
                rest
            } else {
                return None;
            }
        } else {
            return None;
        };

        let entry = self.index.get_mut(lookup)?;
        if entry.cached.is_none() {
            let wide: Vec<u16> = entry
                .path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            // The file may have been deleted since the scan.
            if !is_file_wide(&wide) {
                return None;
            }
            let narrow = CString::new(entry.path.to_string_lossy().into_owned()).ok()?;
            entry.cached = Some(Box::new(ModPath { narrow, wide }));
        }

        // Re-validate on every hit so deleting a mod mid-session falls back to
        // the original archive instead of failing the load.
        let alive = match entry.cached.as_deref() {
            Some(p) => is_file_wide(&p.wide),
            None => false,
        };
        if !alive {
            entry.cached = None;
            return None;
        }

        let found = entry.cached.as_deref()?;
        if self.seen.insert(key.to_string()) {
            self.applied += 1;
            let n = self.applied;
            let mod_name = self.mods[entry.mod_index].name.clone();
            let shown = found.narrow.to_string_lossy().into_owned();
            if let Some(file) = self.log.as_mut() {
                let _ = writeln!(file, "[{n}] mod: {key}  ->  {shown}  ({mod_name})");
                let _ = file.flush();
            }
        }
        Some(found)
    }

    /// Lazily open every `.hvp` in the game folder. Used only when a mod ships
    /// loose textures but not the container they belong to.
    fn ensure_archives(&mut self) {
        if self.archives.is_some() {
            return;
        }
        let mut list = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.game_dir) {
            for entry in rd.flatten() {
                let path = entry.path();
                if !matches!(entry.file_type(), Ok(t) if t.is_file()) {
                    continue;
                }
                let is_hvp = path
                    .extension()
                    .map(|e| e.eq_ignore_ascii_case("hvp"))
                    .unwrap_or(false);
                if !is_hvp {
                    continue;
                }
                let archive = if self.game.uses_hvp1() {
                    Hvp1::open(path).map(GameArchive::V1)
                } else if self.game.is_final_exam() {
                    Hvp5::open(path).map(GameArchive::V5)
                } else {
                    Archive::open(path).map(GameArchive::V2)
                };
                if let Some(a) = archive {
                    list.push(a);
                }
            }
        }
        self.archives = Some(list);
    }

    /// Read a container out of the game archives, decompressing it. The engine
    /// prefixes paths with `data\`; archives store them without it.
    fn read_container(&mut self, key: &str) -> Option<Vec<u8>> {
        self.ensure_archives();
        let rel = key.strip_prefix("data\\").unwrap_or(key);
        let components: Vec<&str> = rel.split('\\').filter(|s| !s.is_empty()).collect();
        if components.is_empty() {
            return None;
        }
        for archive in self.archives.as_ref()? {
            match archive {
                GameArchive::V2(a) => {
                    if let Some(entry) = a.lookup(&components) {
                        return read_archive_entry(&a.path, &entry);
                    }
                }
                GameArchive::V1(a) => {
                    if let Some(entry) = a.files.get(rel) {
                        return a.read(entry);
                    }
                }
                GameArchive::V5(a) => {
                    // Final Exam v5 archives store forward-slash lower-case
                    // paths without the engine's `data\` prefix.
                    let path = rel.replace('\\', "/");
                    if let Some(entry) = a.files.get(&path) {
                        return a.read(entry);
                    }
                }
            }
        }
        None
    }

    /// Rebuild the `.dic`/`.dip` that owns a loose-texture folder and return
    /// the path the engine should open. `None` means "no loose texture for this
    /// container" and the caller falls back to the normal resolution.
    ///
    /// The returned pointer belongs to the `CString` stored in `self.rebuilt`,
    /// so it stays valid for the rest of the process.
    fn build_loose(&mut self, key: &str) -> Option<*const u8> {
        let ckey = key.strip_prefix("data\\").unwrap_or(key);
        let big_endian = if ckey.ends_with(".dic") {
            true
        } else if ckey.ends_with(".dip") {
            false
        } else {
            return None;
        };
        if let Some(path) = self.rebuilt.get(ckey) {
            return Some(path.as_ptr() as *const u8);
        }

        let folder = ckey.rsplit_once('.').map(|(a, _)| a).unwrap_or(ckey);
        // Clone the list so the borrow on `self.loose` ends before we touch the
        // archives or the cache below.
        let textures: Vec<(String, PathBuf)> = {
            let group = self.loose.get(folder)?;
            group
                .textures
                .iter()
                .map(|(name, path)| (name.clone(), path.clone()))
                .collect()
        };

        // Base container: the mod's own file wins, otherwise pull the original
        // out of the game archives.
        let own = self
            .index
            .get(ckey)
            .or_else(|| self.index.get(&format!("data\\{ckey}")))
            .map(|entry| entry.path.clone());
        let base = if let Some(path) = own {
            std::fs::read(&path).ok()?
        } else {
            self.read_container(ckey)?
        };

        let mut data = base;
        let container = texture::parse(&data, big_endian)?;
        let mut applied: Vec<String> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        for (name, path) in &textures {
            let Some(tex) = container.textures.iter().find(|t| &t.name == name) else {
                skipped.push(format!("{name} (nao existe no container)"));
                continue;
            };
            let Some(image) = texture::load_image(path) else {
                skipped.push(format!("{name} (imagem ilegivel)"));
                continue;
            };
            let Some(encoded) = texture::encode(&image, tex.width, tex.height, tex.fmt) else {
                skipped.push(format!("{name} (formato {} nao suportado)", tex.fmt));
                continue;
            };
            if encoded.len() != tex.mip0_size {
                skipped.push(format!(
                    "{name} (tamanho {} != {})",
                    encoded.len(),
                    tex.mip0_size
                ));
                continue;
            }
            let start = tex.mip0_offset;
            let end = start + tex.mip0_size;
            let Some(dst) = data.get_mut(start..end) else {
                skipped.push(format!("{name} (fora do arquivo)"));
                continue;
            };
            dst.copy_from_slice(&encoded);
            applied.push(name.clone());
        }

        if applied.is_empty() {
            for msg in skipped {
                self.log_line(format!("textura   : ignorada {msg}"));
            }
            return None;
        }

        // Serve the rebuilt container from a cache file; `CZFile::Open` needs a
        // real path on disk. `.cache` starts with a dot, so it is never scanned
        // as a mod.
        let cache_dir = self.mods_dir.join(".cache");
        if std::fs::create_dir_all(&cache_dir).is_err() {
            return None;
        }
        let ext = if big_endian { "dic" } else { "dip" };
        let out_path = cache_dir.join(format!("{:08x}.{ext}", crc32(ckey.as_bytes())));
        if std::fs::write(&out_path, &data).is_err() {
            return None;
        }
        let path = CString::new(out_path.to_string_lossy().into_owned()).ok()?;
        self.rebuilt.insert(ckey.to_string(), path);

        let shown = out_path.display().to_string();
        self.log_line(format!(
            "textura   : {ckey}  <-  {} textura(s) solta(s)",
            applied.len()
        ));
        for name in &applied {
            self.log_line(format!("            {name}"));
        }
        for msg in skipped {
            self.log_line(format!("            ignorada {msg}"));
        }
        self.log_line(format!("            gerado {shown}"));
        Some(self.rebuilt.get(ckey)?.as_ptr() as *const u8)
    }

    /// Rebuild a Final Exam `.hvt` with mip 0 replaced by a loose image that
    /// sits next to it (`background.png` -> `background.hvt`). `None` means no
    /// loose image for this texture and the caller falls back to the normal
    /// resolution.
    fn build_hvt(&mut self, key: &str) -> Option<*const u8> {
        let ckey = key.strip_prefix("data\\").unwrap_or(key);
        if !ckey.ends_with(".hvt") {
            return None;
        }
        if let Some(path) = self.rebuilt.get(ckey) {
            return Some(path.as_ptr() as *const u8);
        }
        let image_path = self.hvt_images.get(ckey)?.clone();

        // Whole-file replacement wins as the base; otherwise pull the original
        // `.hvt` out of `data.hvp`.
        let own = self
            .index
            .get(ckey)
            .or_else(|| self.index.get(&format!("data\\{ckey}")))
            .map(|entry| entry.path.clone());
        let mut data = if let Some(path) = own {
            std::fs::read(&path).ok()?
        } else {
            self.read_container(ckey)?
        };

        let info = hvt::parse(&data)?;
        let image = texture::load_image(&image_path)?;
        let encoded = match hvt::encode(&image, &info) {
            Some(e) => e,
            None => {
                let fmt = String::from_utf8_lossy(&info.format).into_owned();
                self.log_line(format!("textura   : ignorada {ckey} (formato {fmt} nao suportado)"));
                return None;
            }
        };
        if encoded.len() != info.mip0_size {
            self.log_line(format!(
                "textura   : ignorada {ckey} (tamanho {} != {})",
                encoded.len(),
                info.mip0_size
            ));
            return None;
        }
        let end = info.mip0_offset + info.mip0_size;
        let Some(dst) = data.get_mut(info.mip0_offset..end) else {
            self.log_line(format!("textura   : ignorada {ckey} (fora do arquivo)"));
            return None;
        };
        dst.copy_from_slice(&encoded);

        // Serve the rebuilt texture from `<crc>/data/<original path>`; the
        // engine needs a real path on disk **and** derives the resource name
        // from the path (it expects the `data\common\...` layout a mod uses).
        // A CRC-only name or a dot-folder makes it fall back to the debug
        // placeholder texture. `modloader_cache` is skipped by the mod scan.
        let cache_dir = self.mods_dir.join("modloader_cache");
        let key_dir = cache_dir.join(format!("{:08x}", crc32(ckey.as_bytes())));
        let out_path = key_dir.join("data").join(ckey);
        let Some(parent) = out_path.parent() else {
            return None;
        };
        if std::fs::create_dir_all(parent).is_err() {
            return None;
        }
        if std::fs::write(&out_path, &data).is_err() {
            return None;
        }
        let path = CString::new(out_path.to_string_lossy().into_owned()).ok()?;
        self.rebuilt.insert(ckey.to_string(), path);

        let shown = out_path.display().to_string();
        self.log_line(format!(
            "textura   : {ckey}  <-  {} ({}x{})",
            image_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            info.width,
            info.height
        ));
        self.log_line(format!("            gerado {shown}"));
        Some(self.rebuilt.get(ckey)?.as_ptr() as *const u8)
    }
}

// ---------------------------------------------------------------------------
// Mod scanning
// ---------------------------------------------------------------------------

/// Every immediate sub-directory of `~mods` is one mod.
fn scan_mods(mods_dir: &Path) -> (Vec<ModInfo>, HashMap<String, ModFile>, Vec<String>) {
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(mods_dir) {
        for entry in rd.flatten() {
            if !matches!(entry.file_type(), Ok(t) if t.is_dir()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "modloader_cache" {
                continue;
            }
            dirs.push((name, entry.path()));
        }
    }
    dirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

    let mut mods: Vec<ModInfo> = Vec::new();
    let mut index: HashMap<String, ModFile> = HashMap::new();
    let mut conflicts: Vec<String> = Vec::new();

    for (name, root) in &dirs {
        let mod_index = mods.len();
        let mut files = 0usize;
        let mut stack = vec![root.clone()];

        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let path = entry.path();
                let Ok(ft) = entry.file_type() else { continue };
                if ft.is_dir() {
                    let hidden = path
                        .file_name()
                        .map(|n| n.to_string_lossy().starts_with('.'))
                        .unwrap_or(false);
                    if !hidden {
                        stack.push(path);
                    }
                } else if ft.is_file() {
                    let Ok(rel) = path.strip_prefix(root) else {
                        continue;
                    };
                    let key = rel_key(rel);
                    if key.is_empty() {
                        continue;
                    }
                    files += 1;

                    let mut keys = vec![key.clone()];
                    if let Some((first, rest)) = key.split_once('\\') {
                        if ARCHIVE_DIRS.contains(&first) && !rest.is_empty() {
                            keys.push(rest.to_string());
                        }
                    }

                    for k in keys {
                        if let Some(prev) = index.get(&k) {
                            if prev.mod_index != mod_index {
                                conflicts.push(format!("{k}  ->  {name} vence {}", mods[prev.mod_index].name));
                            }
                        }
                        index.insert(
                            k,
                            ModFile {
                                path: path.clone(),
                                mod_index,
                                cached: None,
                            },
                        );
                    }
                }
            }
        }

        mods.push(ModInfo {
            name: name.clone(),
            files,
        });
    }

    (mods, index, conflicts)
}

fn rel_key(rel: &Path) -> String {
    let mut out = String::new();
    for part in rel.components() {
        if let Component::Normal(name) = part {
            if !out.is_empty() {
                out.push('\\');
            }
            out.push_str(&name.to_string_lossy().to_lowercase());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn open_log(mods_dir: &Path) -> Option<std::fs::File> {
    let mut candidates = vec![mods_dir.join("modloader.log")];
    if let Some(p) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(p)
                .join("ObscureModLoader")
                .join("modloader.log"),
        );
    }
    for path in candidates {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        // Keep the log from growing without bound.
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > 4 * 1024 * 1024 {
                let _ = std::fs::remove_file(&path);
            }
        }
        if let Ok(f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            return Some(f);
        }
    }
    None
}

fn is_file_wide(wide: &[u16]) -> bool {
    let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & 0x10) == 0
}

/// Case-insensitive lookup of a child entry (needed on Linux filesystems).
fn find_child(dir: &Path, want: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        if entry.file_name().to_string_lossy().to_lowercase() == want {
            return Some(entry.path());
        }
    }
    None
}

/// CRC32 (IEEE, same polynomial as zlib). The archives key entries by the
/// CRC32 of the lower-case basename.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Read `kinepack.hvp`'s directory and map each file entry's data offset to the
/// CRC32 of its basename. Videos are opened by handle, so this is the only way
/// to know which `.bik` the engine is about to play.
fn read_video_offsets(game_dir: &Path, game: Game) -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    let Some(path) = find_child(game_dir, "kinepack.hvp") else {
        return out;
    };
    if game.uses_hvp1() {
        let Some(archive) = Hvp1::open(path) else {
            return out;
        };
        for (name, entry) in &archive.files {
            if !name.ends_with(".bik") {
                continue;
            }
            let base = name.rsplit('\\').next().unwrap_or(name);
            out.entry(entry.offset)
                .or_insert_with(|| crc32(base.as_bytes()));
        }
        return out;
    }
    let Ok(mut file) = std::fs::File::open(&path) else {
        return out;
    };
    // Header: magic `\0\0\x04\0`, zero, entry count, directory CRC.
    let mut header = [0u8; 16];
    if file.read_exact(&mut header).is_err() || &header[0..4] != b"\x00\x00\x04\x00" {
        return out;
    }
    let count = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
    let count = count.min(1 << 20); // corrupt-header guard
    let mut dir = vec![0u8; count * 24];
    if file.read_exact(&mut dir).is_err() {
        return out;
    }
    for e in dir.chunks_exact(24) {
        let crc = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
        let kind = u16::from_le_bytes([e[4], e[5]]);
        if kind == 0 || kind == 1 {
            let off = u32::from_le_bytes([e[16], e[17], e[18], e[19]]);
            out.entry(off).or_insert(crc);
        }
    }
    out
}

/// Index every modded `.bik` by the CRC32 of its basename.
fn collect_video_mods(index: &HashMap<String, ModFile>) -> HashMap<u32, (String, CString)> {
    let mut out = HashMap::new();
    for (key, entry) in index {
        if !key.ends_with(".bik") {
            continue;
        }
        let Some(base) = key.rsplit('\\').next() else {
            continue;
        };
        if let Ok(narrow) = CString::new(entry.path.to_string_lossy().into_owned()) {
            out.insert(crc32(base.as_bytes()), (key.clone(), narrow));
        }
    }
    out
}

/// Group loose images by the container folder that owns them. The folder name
/// is the container path without its extension: `texpc_pc\font.png` belongs to
/// `texpc_pc.dic`, `levels\a\a000\lvl_pc\x.png` to `levels\a\a000\lvl_pc.dic`.
fn collect_loose(index: &HashMap<String, ModFile>, game: Game) -> HashMap<String, LooseGroup> {
    let mut out: HashMap<String, LooseGroup> = HashMap::new();
    for (key, entry) in index {
        // The same file is indexed with and without its archive folder; use the
        // stripped form only. Accept the engine's `data\` prefix too.
        let mut rel = key.as_str();
        loop {
            match rel.split_once('\\') {
                Some((first, rest)) if first == "data" || ARCHIVE_DIRS.contains(&first) => {
                    rel = rest;
                }
                _ => break,
            }
        }
        let Some((folder, file)) = rel.rsplit_once('\\') else {
            continue;
        };
        let ext = file.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        if !matches!(ext, "png" | "tga" | "bmp") {
            continue;
        }
        // Only folders that look like texture packages participate.
        let leaf = folder.rsplit('\\').next().unwrap_or(folder);
        if !game.texture_folder_ok(leaf) {
            continue;
        }
        let Some((stem, _)) = file.rsplit_once('.') else {
            continue;
        };
        out.entry(folder.to_string())
            .or_insert_with(|| LooseGroup {
                textures: HashMap::new(),
            })
            .textures
            .insert(stem.to_string(), entry.path.clone());
    }
    out
}

/// Final Exam: collect loose images that override one `.hvt` each. The image
/// is matched by path with the extension swapped (`...\background.png` ->
/// `...\background.hvt`), with the same `data\`/archive prefix stripping used
/// for `.dic`/`.dip`.
fn collect_hvt_images(index: &HashMap<String, ModFile>) -> HashMap<String, PathBuf> {
    let mut out: HashMap<String, PathBuf> = HashMap::new();
    for (key, entry) in index {
        let mut rel = key.as_str();
        loop {
            match rel.split_once('\\') {
                Some((first, rest)) if first == "data" || ARCHIVE_DIRS.contains(&first) => {
                    rel = rest;
                }
                _ => break,
            }
        }
        let Some((folder, file)) = rel.rsplit_once('\\') else {
            continue;
        };
        let Some((stem, ext)) = file.rsplit_once('.') else {
            continue;
        };
        if !matches!(ext, "png" | "tga" | "bmp") {
            continue;
        }
        out.entry(format!("{folder}\\{stem}.hvt"))
            .or_insert_with(|| entry.path.clone());
    }
    out
}

fn module_path(module: HModule) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 || n as usize >= buf.len() {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
}

// ---------------------------------------------------------------------------
// Path handling
// ---------------------------------------------------------------------------

fn normalize_separators(s: &str) -> String {
    s.replace('/', "\\").to_ascii_lowercase()
}

fn strip_drive(s: &str) -> String {
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        s[2..].trim_start_matches('\\').to_string()
    } else {
        s.to_string()
    }
}

/// Turn whatever the engine passed to `CZFile::Open` into an archive key such
/// as `menus\pause_pc.xmc`.
fn normalize_key(raw: &[u8], ctx: &Ctx) -> Option<String> {
    if raw.is_empty() || raw.len() > 1024 {
        return None;
    }
    let mut s: Vec<u8> = raw
        .iter()
        .map(|b| match b {
            b'/' => b'\\',
            b => b.to_ascii_lowercase(),
        })
        .collect();

    // Drop leading ".\" components.
    while s.starts_with(b".\\") {
        s.drain(0..2);
    }

    let mut text = String::from_utf8_lossy(&s).into_owned();

    if !ctx.game_prefix.is_empty() && text.starts_with(&ctx.game_prefix) {
        text = text[ctx.game_prefix.len()..].to_string();
    } else if !ctx.game_prefix_nodrive.is_empty() && text.starts_with(&ctx.game_prefix_nodrive) {
        text = text[ctx.game_prefix_nodrive.len()..].to_string();
    } else {
        text = strip_drive(&text);
    }

    let text = text.trim_start_matches('\\').to_string();
    if text.is_empty() || text.contains(':') {
        return None;
    }
    Some(text)
}

// ---------------------------------------------------------------------------
// Detour
// ---------------------------------------------------------------------------

unsafe fn emit_jmp(at: *mut u8, offset: usize, dest: usize) {
    let from = at as usize + offset;
    let rel = dest as isize - (from as isize + 5);
    *at.add(offset) = 0xE9;
    std::ptr::copy_nonoverlapping((rel as i32).to_le_bytes().as_ptr(), at.add(offset + 1), 4);
}

/// (optional header, section count, optional header size) of a loaded PE.
unsafe fn pe_layout(base: usize) -> Option<(usize, usize, usize)> {
    if base == 0 || *(base as *const u16) != 0x5A4D {
        return None; // MZ
    }
    let pe = base + *((base + 0x3C) as *const u32) as usize;
    if *(pe as *const u32) != 0x0000_4550 {
        return None; // PE\0\0
    }
    let coff = pe + 4;
    let sections = *((coff + 2) as *const u16) as usize;
    let opt_size = *((coff + 16) as *const u16) as usize;
    Some((coff + 20, sections, opt_size))
}

/// Preferred `ImageBase` from the PE optional header. The hard-coded `CZFile::Open`
/// addresses are relative to it; the module may be loaded elsewhere (ASLR).
unsafe fn preferred_image_base(base: usize) -> Option<usize> {
    let (opt, _, _) = pe_layout(base)?;
    match *(opt as *const u16) {
        0x10B => Some(*((opt + 28) as *const u32) as usize),
        0x20B => Some(*((opt + 24) as *const u64) as usize),
        _ => None,
    }
}

/// Address and size of every executable section in the loaded module. The
/// game code is not always in `.text`: the retail/GOG Obscure 1 builds name
/// their code section `.sforce` / `.sforce3` (StarForce wrapper).
unsafe fn executable_sections(base: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let Some((opt, sections, opt_size)) = pe_layout(base) else {
        return out;
    };
    let sec = opt + opt_size;
    for i in 0..sections {
        let h = sec + i * 40;
        let vsize = *((h + 8) as *const u32) as usize;
        let va = *((h + 12) as *const u32) as usize;
        let chars = *((h + 36) as *const u32) as u32;
        if vsize != 0 && chars & 0x2000_0000 != 0 {
            // IMAGE_SCN_MEM_EXECUTE
            out.push((base + va, vsize));
        }
    }
    out
}

/// Find a masked byte pattern (`??` = wildcard) in the executable sections.
unsafe fn scan_signature(base: usize, pattern: &str) -> Option<usize> {
    let mut bytes = Vec::new();
    let mut mask = Vec::new();
    for tok in pattern.split_whitespace() {
        if tok == "??" {
            bytes.push(0u8);
            mask.push(false);
        } else {
            bytes.push(u8::from_str_radix(tok, 16).ok()?);
            mask.push(true);
        }
    }
    if bytes.is_empty() {
        return None;
    }
    for (start, len) in executable_sections(base) {
        if bytes.len() > len {
            continue;
        }
        let data = std::slice::from_raw_parts(start as *const u8, len);
        if let Some(i) = (0..=len - bytes.len()).find(|&i| {
            mask.iter()
                .enumerate()
                .all(|(j, &m)| !m || data[i + j] == bytes[j])
        }) {
            return Some(start + i);
        }
    }
    None
}

/// Detour thunk for Obscure 1 / 2. Entered with `[esp]=ret, [esp+4]=path,
/// [esp+8]=mode`, `ecx=this`:
///
/// ```text
/// pushfd / push eax / push ecx / push edx
/// mov eax,[esp+0x14]   ; path
/// mov ecx,[esp+0x18]   ; mode
/// push ecx / push eax
/// call redirect
/// add esp,8
/// mov [esp+0x14],eax   ; replace the path argument
/// pop edx / pop ecx / pop eax / popfd
/// jmp trampoline
/// ```
///
/// `eax` is preserved because the retail/GOG build starts by loading the SEH
/// chain into it (`mov eax, fs:[0]`), which must reach the trampoline intact.
fn obscure_thunk(redirect: unsafe extern "C" fn(*const u8, i32) -> *const u8) -> Vec<u8> {
    let mut code: Vec<u8> = vec![
        0x9C, 0x50, 0x51, 0x52, // pushfd, push eax, push ecx, push edx
        0x8B, 0x44, 0x24, 0x14, // mov eax,[esp+0x14]
        0x8B, 0x4C, 0x24, 0x18, // mov ecx,[esp+0x18]
        0x51, 0x50, // push ecx, push eax
        0xB8, // mov eax, imm32
    ];
    code.extend_from_slice(&(redirect as *const () as usize as u32).to_le_bytes());
    code.extend_from_slice(&[
        0xFF, 0xD0, // call eax
        0x83, 0xC4, 0x08, // add esp,8
        0x89, 0x44, 0x24, 0x14, // mov [esp+0x14],eax
        0x5A, 0x59, 0x58, 0x9D, // pop edx, pop ecx, pop eax, popfd
    ]);
    code
}

/// Detour thunk for the Final Exam file factory (`0x00C505F0`). Entered with
/// `eax=path`, `[esp]=ret`, `[esp+4]=kind`, `[esp+8]=flags`:
///
/// ```text
/// pushfd / push eax / push ecx / push edx
/// mov ecx,[esp+0x14]   ; kind
/// mov edx,[esp+0x18]   ; flags
/// push edx / push ecx / push eax
/// call fe_redirect
/// add esp,0x0C
/// mov [esp+0x08],eax   ; new path -> saved eax slot
/// pop edx / pop ecx / pop eax / popfd
/// jmp trampoline
/// ```
fn final_exam_thunk(
    redirect: unsafe extern "C" fn(*const u8, u32, u32) -> *const u8,
) -> Vec<u8> {
    let mut code: Vec<u8> = vec![
        0x9C, 0x50, 0x51, 0x52, // pushfd, push eax, push ecx, push edx
        0x8B, 0x4C, 0x24, 0x14, // mov ecx,[esp+0x14]  (kind)
        0x8B, 0x54, 0x24, 0x18, // mov edx,[esp+0x18]  (flags)
        0x52, 0x51, 0x50, // push edx, push ecx, push eax
        0xB8, // mov eax, imm32
    ];
    code.extend_from_slice(&(redirect as *const () as usize as u32).to_le_bytes());
    code.extend_from_slice(&[
        0xFF, 0xD0, // call eax
        0x83, 0xC4, 0x0C, // add esp,0x0C
        0x89, 0x44, 0x24, 0x08, // mov [esp+0x08],eax
        0x5A, 0x59, 0x58, 0x9D, // pop edx, pop ecx, pop eax, popfd
    ]);
    code
}

unsafe fn install_hook(game: Game) -> bool {
    let base = GetModuleHandleW(std::ptr::null()) as usize;
    if base == 0 {
        return false;
    }
    let pref = preferred_image_base(base).unwrap_or(0x0040_0000);
    let prologues = game.prologues();

    // Prefer the hard-coded address (Steam builds). On another build, fall back
    // to the per-game signature and accept the prologue found there.
    let mut found: Option<(usize, &'static [u8])> = None;
    if let Some(rva) = game.hook_va().checked_sub(pref) {
        let addr = base + rva;
        for &prologue in prologues {
            if std::slice::from_raw_parts(addr as *const u8, prologue.len()) == prologue {
                found = Some((addr, prologue));
                break;
            }
        }
    }
    if found.is_none() {
        'outer: for pattern in game.signatures() {
            let Some(addr) = scan_signature(base, pattern) else {
                continue;
            };
            for &prologue in prologues {
                if std::slice::from_raw_parts(addr as *const u8, prologue.len()) == prologue {
                    found = Some((addr, prologue));
                    break 'outer;
                }
            }
        }
    }
    let Some((target, prologue)) = found else {
        return false;
    };
    let stolen_len = prologue.len();
    let src = target as *const u8;
    if std::slice::from_raw_parts(src, stolen_len) != prologue {
        return false;
    }
    HOOK_TARGET.store(target, Ordering::SeqCst);

    let trampoline = VirtualAlloc(
        std::ptr::null_mut(),
        64,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_EXECUTE_READWRITE,
    ) as *mut u8;
    let thunk = VirtualAlloc(
        std::ptr::null_mut(),
        64,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_EXECUTE_READWRITE,
    ) as *mut u8;
    if trampoline.is_null() || thunk.is_null() {
        return false;
    }

    // Trampoline: displaced prologue + jump back.
    std::ptr::copy_nonoverlapping(src, trampoline, stolen_len);
    emit_jmp(trampoline, stolen_len, target + stolen_len);

    let code = if game.is_final_exam() {
        final_exam_thunk(fe_redirect)
    } else {
        obscure_thunk(redirect)
    };
    std::ptr::copy_nonoverlapping(code.as_ptr(), thunk, code.len());
    emit_jmp(thunk, code.len(), trampoline as usize);

    let mut old = 0u32;
    if VirtualProtect(
        target as *mut c_void,
        stolen_len,
        PAGE_EXECUTE_READWRITE,
        &mut old,
    ) == 0
    {
        return false;
    }
    emit_jmp(target as *mut u8, 0, thunk as usize);
    VirtualProtect(target as *mut c_void, stolen_len, old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), target as *const c_void, stolen_len);

    HOOKED.store(true, Ordering::SeqCst);
    true
}

// ---------------------------------------------------------------------------
// Bink video hook (binkw32.dll!BinkOpen)
// ---------------------------------------------------------------------------
//
// The engine plays videos with Bink, which opens the `.bik` itself. That call
// never reaches `CZFile::Open`, so it has to be intercepted separately. The
// game imports `_BinkOpen@8` statically, so patching the import address table
// entry in Obscure2.exe is enough and avoids touching binkw32's code.

unsafe fn cstr_at(ptr: *const u8) -> String {
    let mut len = 0usize;
    while *ptr.add(len) != 0 && len < 512 {
        len += 1;
    }
    String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
}

/// Locate the IAT slot for `dll!func` in the module at `base`.
unsafe fn find_iat_slot(base: usize, dll: &str, names: &[&str]) -> Option<*mut usize> {
    if base == 0 || *(base as *const u16) != 0x5A4D {
        return None; // MZ
    }
    let pe = base + *((base + 0x3C) as *const u32) as usize;
    if *(pe as *const u32) != 0x0000_4550 {
        return None; // PE\0\0
    }
    let opt = pe + 24;
    let dd = match *(opt as *const u16) {
        0x10B => opt + 96,  // PE32
        0x20B => opt + 112, // PE32+
        _ => return None,
    };
    // Data directory entry 1 = import table (entry 0 is the export table).
    let import_rva = *((dd + 8) as *const u32) as usize;
    if import_rva == 0 {
        return None;
    }

    let mut desc = base + import_rva;
    for _ in 0..256 {
        let oft = *(desc as *const u32) as usize;
        let name_rva = *((desc + 12) as *const u32) as usize;
        let ft = *((desc + 16) as *const u32) as usize;
        if name_rva == 0 || ft == 0 {
            break;
        }
        if cstr_at((base + name_rva) as *const u8).eq_ignore_ascii_case(dll) {
            let mut i = 0usize;
            loop {
                let cur = *((base + ft + i * 4) as *const u32) as usize;
                if cur == 0 {
                    break;
                }
                let name_entry = if oft != 0 {
                    *((base + oft + i * 4) as *const u32) as usize
                } else {
                    0
                };
                if name_entry != 0 && (name_entry & 0x8000_0000) == 0 {
                    let fname = cstr_at((base + name_entry + 2) as *const u8);
                    if names.iter().any(|n| fname.eq_ignore_ascii_case(n)) {
                        return Some((base + ft + i * 4) as *mut usize);
                    }
                }
                i += 1;
                if i > 8192 {
                    break;
                }
            }
        }
        desc += 20;
    }
    None
}

/// Fallback for packed executables whose import table has no name table
/// (`OriginalFirstThunk == 0`, as StarForce produces). Match the DLL descriptor
/// and use the IAT slot that currently holds the resolved function address.
unsafe fn find_iat_slot_value(base: usize, dll: &str, real: usize) -> Option<*mut usize> {
    if base == 0 || *(base as *const u16) != 0x5A4D {
        return None; // MZ
    }
    let pe = base + *((base + 0x3C) as *const u32) as usize;
    if *(pe as *const u32) != 0x0000_4550 {
        return None; // PE\0\0
    }
    let opt = pe + 24;
    let dd = match *(opt as *const u16) {
        0x10B => opt + 96,  // PE32
        0x20B => opt + 112, // PE32+
        _ => return None,
    };
    let import_rva = *((dd + 8) as *const u32) as usize;
    if import_rva == 0 {
        return None;
    }

    let mut desc = base + import_rva;
    for _ in 0..256 {
        let name_rva = *((desc + 12) as *const u32) as usize;
        let ft = *((desc + 16) as *const u32) as usize;
        if name_rva == 0 || ft == 0 {
            break;
        }
        if cstr_at((base + name_rva) as *const u8).eq_ignore_ascii_case(dll) {
            let mut i = 0usize;
            loop {
                let slot = (base + ft + i * 4) as *mut usize;
                let cur = *slot;
                if cur == 0 {
                    break;
                }
                if cur == real {
                    return Some(slot);
                }
                i += 1;
                if i > 8192 {
                    break;
                }
            }
        }
        desc += 20;
    }
    None
}

/// Length of a BinkOpen prologue that can be moved wholesale into a
/// trampoline.  Only the patterns found in shipped binkw32 builds are listed;
/// an unknown prologue is left untouched instead of being cut mid-instruction.
unsafe fn bink_prologue_len(p: *const u8) -> Option<usize> {
    let h = std::slice::from_raw_parts(p, 16);
    if h[0] == 0x81 && h[1] == 0xEC {
        return Some(6); // sub esp, imm32
    }
    if h[0] == 0x8B && h[1] == 0xFF && h[2] == 0x55 && h[3] == 0x8B && h[4] == 0xEC {
        return Some(5); // mov edi, edi; push ebp; mov ebp, esp
    }
    if h[0] == 0x55 && h[1] == 0x8B && h[2] == 0xEC {
        if h[3] == 0x81 && h[4] == 0xEC {
            return Some(9); // push ebp; mov ebp, esp; sub esp, imm32
        }
        if h[3] == 0x83 && h[4] == 0xEC {
            return Some(6); // push ebp; mov ebp, esp; sub esp, imm8
        }
        if h[3] == 0x6A {
            return Some(5); // push ebp; mov ebp, esp; push imm8
        }
    }
    None
}

/// Detour `binkw32!BinkOpen` in the DLL itself.  The SafeDisc-packed Chinese
/// build rebuilds its import table at runtime, so the PE-header import
/// descriptors no longer name binkw32 and the IAT search cannot find the slot;
/// patching the export works regardless of how the game reaches it.
unsafe fn hook_bink_inline(real: usize) -> bool {
    if real == 0 {
        return false;
    }
    let p = real as *mut u8;
    let Some(stolen) = bink_prologue_len(p) else {
        BINK_STATUS.store(8, Ordering::Relaxed);
        return false;
    };

    let tramp = VirtualAlloc(
        std::ptr::null_mut(),
        64,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_EXECUTE_READWRITE,
    ) as *mut u8;
    if tramp.is_null() {
        BINK_STATUS.store(9, Ordering::Relaxed);
        return false;
    }
    std::ptr::copy_nonoverlapping(p, tramp, stolen);
    emit_jmp(tramp, stolen, real + stolen);

    let mut old = 0u32;
    if VirtualProtect(
        p as *mut c_void,
        stolen,
        PAGE_EXECUTE_READWRITE,
        &mut old,
    ) == 0
    {
        BINK_STATUS.store(9, Ordering::Relaxed);
        return false;
    }
    emit_jmp(p, 0, bink_open as *const () as usize);
    for i in 5..stolen {
        *p.add(i) = 0x90;
    }
    VirtualProtect(p as *mut c_void, stolen, old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), p as *const c_void, stolen);

    REAL_BINK_OPEN.store(tramp as usize, Ordering::SeqCst);
    BINK_DONE.store(true, Ordering::Release);
    true
}

/// Try the inline fallback once.  A failed prologue check must not be repeated
/// on every file open.
unsafe fn hook_bink_inline_once(real: usize) -> bool {
    if BINK_INLINE_TRIED.swap(true, Ordering::SeqCst) {
        return false;
    }
    hook_bink_inline(real)
}

/// Patch `binkw32.dll!BinkOpen` in the main module's IAT. Safe to call
/// repeatedly: returns `false` while binkw32/the IAT is not ready yet.
unsafe fn ensure_bink_hook() -> bool {
    if BINK_DONE.load(Ordering::Acquire) {
        return true;
    }
    if CTX.get().is_none() {
        // Unknown host (or `ensure_init` has not run yet).
        return false;
    }
    if FINAL_EXAM.load(Ordering::Relaxed) {
        // Final Exam plays `.ogv` files through the normal path hook.
        BINK_STATUS.store(7, Ordering::Relaxed);
        return false;
    }
    if !VIDEOS_ENABLED.load(Ordering::Relaxed) {
        BINK_STATUS.store(6, Ordering::Relaxed);
        return false;
    }

    let bink = GetModuleHandleW(wide("binkw32.dll").as_ptr());
    if bink.is_null() {
        BINK_STATUS.store(2, Ordering::Relaxed);
        return false;
    }

    let mut real = 0usize;
    for name in [c"BinkOpen", c"_BinkOpen@8", c"BinkOpen@8"] {
        let addr = GetProcAddress(bink, name.as_ptr() as *const u8) as usize;
        if addr != 0 {
            real = addr;
            break;
        }
    }
    if real == 0 {
        BINK_STATUS.store(3, Ordering::Relaxed);
        return false;
    }

    let base = GetModuleHandleW(std::ptr::null()) as usize;
    let Some(slot) = find_iat_slot(
        base,
        "binkw32.dll",
        &["BinkOpen", "_BinkOpen@8", "BinkOpen@8"],
    )
    .or_else(|| find_iat_slot_value(base, "binkw32.dll", real))
    else {
        BINK_STATUS.store(4, Ordering::Relaxed);
        return hook_bink_inline_once(real);
    };

    // Needed to read the current archive position from the handle Bink gets.
    let kernel = GetModuleHandleW(wide("kernel32.dll").as_ptr());
    if !kernel.is_null() {
        let p = GetProcAddress(kernel, c"SetFilePointer".as_ptr() as *const u8);
        if !p.is_null() {
            let _ = SET_FILE_POINTER.set(std::mem::transmute::<*mut c_void, FnSetFilePointer>(p));
        }
    }

    let page = (slot as usize) & !0xFFF;
    let mut old = 0u32;
    if VirtualProtect(page as *mut c_void, 0x1000, PAGE_READWRITE, &mut old) == 0 {
        BINK_STATUS.store(5, Ordering::Relaxed);
        return hook_bink_inline_once(real);
    }
    REAL_BINK_OPEN.store(real, Ordering::SeqCst);
    *slot = bink_open as *const () as usize;
    VirtualProtect(page as *mut c_void, 0x1000, old, &mut old);
    BINK_DONE.store(true, Ordering::Release);
    true
}

/// Replacement for `BinkOpen(const char* name, u32 flags)` (stdcall).
///
/// Videos do not go through `CZFile::Open`: the engine opens `KINEPACK.HVP`,
/// seeks to the entry offset and calls `BinkOpen(handle, 0x804000)`. There is
/// no path at that point, so we read the current position from the handle, look
/// it up in our own copy of the HVP directory and, when a mod ships that
/// `.bik`, let Bink open the loose file by name instead.
unsafe extern "system" fn bink_open(name: *const u8, flags: u32) -> *mut c_void {
    type FnBinkOpen = unsafe extern "system" fn(*const u8, u32) -> *mut c_void;

    let real = REAL_BINK_OPEN.load(Ordering::Relaxed);
    if real == 0 {
        return std::ptr::null_mut();
    }
    let f: FnBinkOpen = std::mem::transmute(real);
    if name.is_null() {
        return f(name, flags);
    }

    // 0x800000: `name` is a Win32 file handle, already positioned at the data.
    if flags & 0x0080_0000 != 0 {
        return bink_open_handle(f, name as *mut c_void, flags);
    }
    // 0x4000: "keep the sound-track list" (name-based open); nothing to do.
    if flags & 0x0000_4000 != 0 {
        return f(name, flags);
    }

    let Some(ctx_mutex) = CTX.get() else {
        return f(name, flags);
    };
    let Ok(mut ctx) = ctx_mutex.lock() else {
        return f(name, flags);
    };
    if !ctx.enabled {
        drop(ctx);
        return f(name, flags);
    }

    let raw = CStr::from_ptr(name as *const i8).to_bytes();
    let Some(key) = normalize_key(raw, &ctx) else {
        drop(ctx);
        return f(name, flags);
    };

    let out = match ctx.resolve(&key) {
        Some(found) => found.narrow.as_ptr() as *const u8,
        None => {
            if ctx.trace {
                let shown = String::from_utf8_lossy(raw).into_owned();
                if ctx.seen.insert(format!("bink:{shown}")) {
                    ctx.log_line(format!("    bink: {shown}"));
                }
            }
            name
        }
    };
    drop(ctx);
    f(out, flags)
}

/// Handle variant of `BinkOpen`: resolve the `.bik` by its offset inside
/// `KINEPACK.HVP` and hand Bink the mod file path instead.
unsafe fn bink_open_handle(
    f: unsafe extern "system" fn(*const u8, u32) -> *mut c_void,
    handle: *mut c_void,
    flags: u32,
) -> *mut c_void {
    let Some(set_ptr) = SET_FILE_POINTER.get() else {
        return f(handle as *const u8, flags);
    };
    // FILE_CURRENT with a zero distance only reports the position.
    let pos = set_ptr(handle, 0, std::ptr::null_mut(), 1);
    if pos == u32::MAX {
        return f(handle as *const u8, flags);
    }

    let Some(ctx_mutex) = CTX.get() else {
        return f(handle as *const u8, flags);
    };
    let Ok(mut ctx) = ctx_mutex.lock() else {
        return f(handle as *const u8, flags);
    };
    if !ctx.enabled {
        drop(ctx);
        return f(handle as *const u8, flags);
    }
    let Some(crc) = ctx.video_offsets.get(&pos).copied() else {
        drop(ctx);
        return f(handle as *const u8, flags);
    };
    let Some((key, path)) = ctx.video_mods.get(&crc) else {
        drop(ctx);
        return f(handle as *const u8, flags);
    };
    let key = key.clone();
    let path = path.clone();
    if ctx.seen.insert(format!("video:{key}")) {
        ctx.applied += 1;
        let n = ctx.applied;
        let shown = path.to_string_lossy().into_owned();
        ctx.log_line(format!("[{n}] mod: {key}  ->  {shown}  (video)"));
    }
    drop(ctx);
    // Strip only the handle bit (0x800000): Bink must open this one by name.
    //
    // 0x4000 must stay: in BinkOpen it means "keep the sound-track list set by
    // BinkSetSoundTrack" (without it Bink resets the list to a single track with
    // id 0, which matches nothing and leaves the video silent). The engine calls
    // BinkSetSoundTrack with the language track id (10, 20, ... for the opening)
    // right before BinkOpen, so dropping the bit muted every mod video.
    f(path.as_ptr() as *const u8, flags & !0x0080_0000)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Log the Bink hook result once, after it has been installed.
fn report_bink() {
    if BINK_DONE.load(Ordering::Acquire) && !BINK_LOGGED.swap(true, Ordering::SeqCst) {
        if let Some(m) = CTX.get() {
            if let Ok(mut ctx) = m.lock() {
                ctx.log_line("bink hook : installed (BinkOpen)".to_string());
            }
        }
    }
}

/// Called from the detour for every `CZFile::Open`.
unsafe extern "C" fn redirect(path: *const u8, mode: i32) -> *const u8 {
    if path.is_null() || mode != 1 {
        return path;
    }
    if !HOOKED.load(Ordering::Relaxed) {
        return path;
    }

    // Videos bypass CZFile::Open; patch BinkOpen as soon as binkw32 is loaded.
    if !BINK_DONE.load(Ordering::Relaxed) {
        ensure_bink_hook();
        report_bink();
    }

    let Some(ctx_mutex) = CTX.get() else {
        return path;
    };
    let Ok(mut ctx) = ctx_mutex.lock() else {
        return path;
    };
    if !ctx.enabled {
        return path;
    }

    if ctx.trace && !VIDEOS_ENABLED.load(Ordering::Relaxed) {
        if ctx.seen.insert("binkoff".to_string()) {
            ctx.log_line("bink hook : desativado (videos = 0)".to_string());
        }
    } else if ctx.trace && !BINK_DONE.load(Ordering::Relaxed) {
        let st = BINK_STATUS.load(Ordering::Relaxed);
        if ctx.seen.insert(format!("binkst:{st}")) {
            ctx.log_line(format!("bink hook : indisponivel (codigo {st})"));
        }
    }

    let raw = CStr::from_ptr(path as *const i8).to_bytes();
    let Some(key) = normalize_key(raw, &ctx) else {
        return path;
    };

    // Loose textures are baked into a rebuilt `.dic`/`.dip` before the normal
    // lookup, so a mod can ship both a container and individual images.
    if TEXTURES_ENABLED.load(Ordering::Relaxed) {
        if let Some(found) = ctx.build_loose(&key) {
            return found;
        }
    }

    if let Some(found) = ctx.resolve(&key) {
        return found.narrow.as_ptr() as *const u8;
    }

    if ctx.trace && ctx.seen.insert(key.clone()) {
        ctx.log_line(format!("    open: {key}"));
    }
    path
}

/// Called from the detour for every Final Exam file factory call.
///
/// `kind == 1` is a regular file; `flags & 1` marks write / read-write opens.
/// Only read opens are substituted so save games and config writes keep using
/// the original path.
unsafe extern "C" fn fe_redirect(path: *const u8, kind: u32, flags: u32) -> *const u8 {
    if path.is_null() || kind != 1 || flags & 1 != 0 {
        return path;
    }
    if !HOOKED.load(Ordering::Relaxed) {
        return path;
    }
    let Some(ctx_mutex) = CTX.get() else {
        return path;
    };
    let Ok(mut ctx) = ctx_mutex.lock() else {
        return path;
    };
    if !ctx.enabled {
        return path;
    }

    let raw = CStr::from_ptr(path as *const i8).to_bytes();
    let Some(key) = normalize_key(raw, &ctx) else {
        return path;
    };

    // Loose images bake into a rebuilt container/`.hvt` before the normal
    // lookup, so a mod can ship both a container and individual images.
    if TEXTURES_ENABLED.load(Ordering::Relaxed) {
        if let Some(found) = ctx.build_hvt(&key) {
            return found;
        }
    }

    if let Some(found) = ctx.resolve(&key) {
        return found.narrow.as_ptr() as *const u8;
    }

    if ctx.trace && ctx.seen.insert(key.clone()) {
        ctx.log_line(format!("    open: {key}  (flags {flags})"));
    }
    path
}

// ---------------------------------------------------------------------------
// dinput8 proxy
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct GUID {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

static REAL_DINPUT8: OnceLock<usize> = OnceLock::new();

fn real_dinput8() -> usize {
    *REAL_DINPUT8.get_or_init(|| unsafe {
        let mut buf = [0u16; 512];
        let n = GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32);
        if n == 0 || n as usize >= buf.len() {
            return 0;
        }
        let mut dir = String::from_utf16_lossy(&buf[..n as usize]);
        if !dir.ends_with('\\') {
            dir.push('\\');
        }
        let dll: Vec<u16> = format!("{dir}dinput8.dll")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let module = LoadLibraryW(dll.as_ptr());
        if module.is_null() {
            return 0;
        }
        GetProcAddress(module, c"DirectInput8Create".as_ptr() as *const u8) as usize
    })
}

#[no_mangle]
pub unsafe extern "system" fn DirectInput8Create(
    hinst: HModule,
    version: u32,
    riid: *const GUID,
    out: *mut *mut c_void,
    outer: *mut c_void,
) -> i32 {
    type FnDirectInput8Create =
        unsafe extern "system" fn(HModule, u32, *const GUID, *mut *mut c_void, *mut c_void) -> i32;

    ensure_init();
    unsafe { ensure_bink_hook() };
    report_bink();

    let addr = real_dinput8();
    if addr == 0 {
        return 0x8000_4005u32 as i32; // E_FAIL
    }
    let f: FnDirectInput8Create = std::mem::transmute(addr);
    f(hinst, version, riid, out, outer)
}

// ---------------------------------------------------------------------------
// Entry point (runs during DLL load, before the game's main)
// ---------------------------------------------------------------------------

extern "C" fn on_load() {
    ensure_init();
}

/// Initialise the context and install the hook exactly once.
///
/// Normally this runs from the `.CRT$XCU` initialiser (MSVC). With the GNU
/// toolchain that initialiser section is not guaranteed to be walked, so
/// `DirectInput8Create` calls this as a fallback — the game imports and calls
/// it during startup.
fn ensure_init() {
    let exe = module_path(std::ptr::null_mut());
    let Some(game) = Game::detect(exe.as_deref()) else {
        return;
    };
    let ctx_mutex = CTX.get_or_init(|| Mutex::new(Ctx::init(game)));
    FINAL_EXAM.store(game.is_final_exam(), Ordering::Relaxed);
    OBSCURE1.store(game == Game::Obscure1, Ordering::Relaxed);

    // Optional Hor+ widescreen fix. Obscure 1 and the Steam build of Obscure 2
    // are patched at the engine level (Steam/D3D9 and the retail R.G.
    // Mechanics/GOG executable, which is the same file, each have a verified
    // patch set) so the camera and the culling frustum use the real wide
    // aspect; that also fixes props disappearing in the side bands. Only when
    // no patch set matches the running build do we fall back to the generic
    // Direct3D9 projection hook.
    if WIDESCREEN_ENABLED.load(Ordering::Relaxed) && !game.is_final_exam() {
        let engine = (game == Game::Obscure1 || game == Game::Obscure2)
            && unsafe { widescreen::apply_engine_fix(game) };
        if !engine {
            unsafe {
                widescreen::install();
            }
            // The engine's 4:3 frame rectangle is intentionally left alone.
            // Widening it made the engine upscale the whole 1440-wide frame to
            // the screen (a uniform 1.33x zoom that cropped the top/bottom HUD
            // and the world-item markers). Only the 3D viewport is widened.
            widescreen::report();
        }
        widescreen::report_engine();
    }

    if HOOKED.load(Ordering::Relaxed) {
        return;
    }
    // The first call happens during DLL load, before a packer such as
    // StarForce has unpacked the executable. Keep the attempt guarded, but
    // release the guard on failure so DirectInput8Create can retry later.
    if HOOK_INSTALLING.swap(true, Ordering::SeqCst) {
        return;
    }

    let base = unsafe { GetModuleHandleW(std::ptr::null()) as usize };
    let ok = unsafe { install_hook(game) };
    let attempt = HOOK_ATTEMPTS.fetch_add(1, Ordering::SeqCst) + 1;
    HOOK_INSTALLING.store(false, Ordering::SeqCst);

    // The first attempt runs before a packer (StarForce) has unpacked the
    // executable, so a failure there is expected. Wait for the retry from
    // `DirectInput8Create` before reporting a failure.
    if !ok {
        if attempt == 1 || HOOK_REPORTED.swap(true, Ordering::SeqCst) {
            return;
        }
    }

    let bink = if game.is_final_exam() {
        false
    } else {
        unsafe { ensure_bink_hook() }
    };

    if let Ok(mut ctx) = ctx_mutex.lock() {
        ctx.log_line(format!(
            "image_base: 0x{base:08X}  hook_target: 0x{:08X}",
            HOOK_TARGET.load(Ordering::SeqCst)
        ));
        ctx.log_line(format!(
            "hook      : {}",
            if ok {
                "installed"
            } else {
                "FAILED (prologue mismatch or alloc failure)"
            }
        ));
        if game.is_final_exam() {
            ctx.log_line("bink hook : n/a (Final Exam usa .ogv)".to_string());
        } else {
            ctx.log_line(format!(
                "bink hook : {}",
                if bink {
                    "installed (BinkOpen)"
                } else if !VIDEOS_ENABLED.load(Ordering::Relaxed) {
                    "desativado (videos = 0)"
                } else {
                    "pending (binkw32 ainda nao carregada)"
                }
            ));
        }
    }
    if bink {
        BINK_LOGGED.store(true, Ordering::SeqCst);
    }
}

#[used]
#[link_section = ".CRT$XCU"]
static INIT: extern "C" fn() = on_load;

// ---------------------------------------------------------------------------
// Tests (run against a real installation; skipped when it is absent)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn game_dir() -> Option<PathBuf> {
        let dir = std::env::var_os("OBSCURE1_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\Obscure")
            });
        dir.is_dir().then_some(dir)
    }

    #[test]
    fn detects_game_from_executable_name() {
        assert_eq!(
            Game::detect(Some(Path::new(r"C:\Games\Obscure\Obscure.exe"))),
            Some(Game::Obscure1)
        );
        assert_eq!(
            Game::detect(Some(Path::new(r"C:\Games\Obscure2\Obscure2.exe"))),
            Some(Game::Obscure2)
        );
        assert_eq!(
            Game::detect(Some(Path::new(r"C:\Games\Final Exam\final_exam.exe"))),
            Some(Game::FinalExam)
        );
        assert_eq!(
            Game::detect(Some(Path::new(r"C:\Games\Other\Something.exe"))),
            None
        );
    }

    #[test]
    fn reads_obscure1_directory_and_inflates_a_dip() {
        let Some(dir) = game_dir() else {
            return;
        };
        let hvp = Hvp1::open(dir.join("datapack.hvp")).expect("datapack.hvp");
        assert!(!hvp.files.is_empty());
        let entry = hvp
            .files
            .get("_levels\\a\\a000\\a000_npc.dip")
            .expect("first-level container");
        assert!(entry.compressed);
        let data = hvp.read(entry).expect("zlib inflate");
        assert_eq!(data.len(), entry.usize as usize);

        let container = texture::parse(&data, false).expect(".dip parse");
        assert!(container.textures.iter().any(|t| t.name == "bark01"));
        assert!(container
            .textures
            .iter()
            .all(|t| matches!(t.fmt, 21 | 23 | 25)));
    }

    #[test]
    fn reads_kinepack_video_offsets() {
        let Some(dir) = game_dir() else {
            return;
        };
        let offsets = read_video_offsets(&dir, Game::Obscure1);
        assert!(offsets.len() >= 40);
        assert!(offsets.values().any(|&c| c == crc32(b"cin01.bik")));
    }
}
