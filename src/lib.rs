//! Obscure 2 loose-file mod loader.
//!
//! Installed as a `dinput8.dll` proxy. It patches `CZFile::Open` inside
//! `Obscure2.exe` so that any asset the engine requests is first looked up in
//! `<game>\~mods\<mod>\<same relative path>`. When a mod file exists, its
//! absolute path is handed to the engine instead. The archive lookup then
//! fails (the `~mods` component is not in any `.hvp` directory tree) and the
//! engine falls back to `_fopen` on the path we supplied.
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

mod texture;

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
// Game-specific constants (Obscure2.exe, Steam build, sha256 003f195b...)
// ---------------------------------------------------------------------------

/// Preferred image base of Obscure2.exe.
const IMAGE_BASE: usize = 0x0040_0000;
/// `CZFile::Open(char* path, int mode, int preload, int arg4, int arg5,
///                uint* size, int arg7, int arg8, int arg9)` (__thiscall).
const CZFILE_OPEN_VA: usize = 0x0059_35E0;
/// Bytes replaced by the detour: `push ebp; mov ebp, esp; push -1`.
const PROLOGUE: [u8; 5] = [0x55, 0x8B, 0xEC, 0x6A, 0xFF];
const STOLEN_LEN: usize = 5;

/// Archive names that may show up as an extra folder inside a mod. They are
/// cosmetic: `~mods\MyMod\datapack\menus\x.xmc` == `~mods\MyMod\menus\x.xmc`.
const ARCHIVE_DIRS: [&str; 5] = ["datapack", "cachpack", "loadpack", "strmpack", "kinepack"];

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

static HOOKED: AtomicBool = AtomicBool::new(false);
static HOOK_TRIED: AtomicBool = AtomicBool::new(false);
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
/// Last failure reason while installing the Bink hook (for `trace` logs).
static BINK_STATUS: AtomicUsize = AtomicUsize::new(0);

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

struct Ctx {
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
    /// Container key -> rebuilt file handed to the engine.
    rebuilt: HashMap<String, CString>,
    /// Lazily loaded `.hvp` directories (base containers come from here when a
    /// mod ships only loose images).
    archives: Option<Vec<Archive>>,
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
    fn init() -> Ctx {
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
                    _ => {}
                }
            }
        }

        let game_prefix = normalize_separators(&game_dir.to_string_lossy());
        let game_prefix = format!("{}\\", game_prefix.trim_end_matches('\\'));
        let game_prefix_nodrive = strip_drive(&game_prefix);

        let log = if want_log { open_log(&mods_dir) } else { None };
        let (mods, index, conflicts) = scan_mods(&mods_dir);
        let video_offsets = read_video_offsets(&game_dir);
        let video_mods = collect_video_mods(&index);
        let loose = collect_loose(&index);
        VIDEOS_ENABLED.store(videos, Ordering::Relaxed);
        TEXTURES_ENABLED.store(textures, Ordering::Relaxed);

        let mut ctx = Ctx {
            mods_dir,
            game_dir,
            mods,
            index,
            video_offsets,
            video_mods,
            loose,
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
            "=== Obscure 2 Mod Loader v{} ===",
            env!("CARGO_PKG_VERSION")
        ));
        lines.push(format!("exe       : {exe_text}"));
        lines.push(format!("mods_dir  : {}", ctx.mods_dir.display()));
        lines.push(format!("enabled   : {}", ctx.enabled));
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
        lines.push(format!(
            "videos    : {} entrada(s) no kinepack.hvp, {} .bik de mod(s)",
            ctx.video_offsets.len(),
            ctx.video_mods.len()
        ));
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
                if is_hvp {
                    if let Some(a) = Archive::open(path) {
                        list.push(a);
                    }
                }
            }
        }
        self.archives = Some(list);
    }

    /// Find a container inside the game archives. The engine prefixes paths
    /// with `data\`; archives store them without it.
    fn find_in_archives(&mut self, key: &str) -> Option<(PathBuf, ArchiveEntry)> {
        self.ensure_archives();
        let rel = key.strip_prefix("data\\").unwrap_or(key);
        let components: Vec<&str> = rel.split('\\').filter(|s| !s.is_empty()).collect();
        if components.is_empty() {
            return None;
        }
        let archives = self.archives.as_ref()?;
        for archive in archives {
            if let Some(entry) = archive.lookup(&components) {
                return Some((archive.path.clone(), entry));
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
            let (path, entry) = self.find_in_archives(ckey)?;
            read_archive_entry(&path, &entry)?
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
            if name.starts_with('.') {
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
                .join("Obscure2ModLoader")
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
fn read_video_offsets(game_dir: &Path) -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    let Some(path) = find_child(game_dir, "kinepack.hvp") else {
        return out;
    };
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

/// Index every modded `.bik` under `kines\` by the CRC32 of its basename.
fn collect_video_mods(index: &HashMap<String, ModFile>) -> HashMap<u32, (String, CString)> {
    let mut out = HashMap::new();
    for (key, entry) in index {
        if !key.ends_with(".bik") {
            continue;
        }
        let rel = key.strip_prefix("kinepack\\").unwrap_or(key);
        if !rel.starts_with("kines\\") {
            continue;
        }
        let Some(base) = rel.rsplit('\\').next() else {
            continue;
        };
        if let Ok(narrow) = CString::new(entry.path.to_string_lossy().into_owned()) {
            out.insert(crc32(base.as_bytes()), (rel.to_string(), narrow));
        }
    }
    out
}

/// Group loose images by the container folder that owns them. The folder name
/// is the container path without its extension: `texpc_pc\font.png` belongs to
/// `texpc_pc.dic`, `levels\a\a000\lvl_pc\x.png` to `levels\a\a000\lvl_pc.dic`.
fn collect_loose(index: &HashMap<String, ModFile>) -> HashMap<String, LooseGroup> {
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
        // Only `*_pc` / `texpc` folders are texture packages.
        let leaf = folder.rsplit('\\').next().unwrap_or(folder);
        if !(leaf.ends_with("_pc") || leaf == "texpc") {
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

unsafe fn install_hook() -> bool {
    let base = GetModuleHandleW(std::ptr::null()) as usize;
    if base == 0 {
        return false;
    }
    let target = base + (CZFILE_OPEN_VA - IMAGE_BASE);
    let src = target as *const u8;

    // Refuse to patch anything that is not the expected function.
    if std::slice::from_raw_parts(src, STOLEN_LEN) != PROLOGUE {
        return false;
    }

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
    std::ptr::copy_nonoverlapping(src, trampoline, STOLEN_LEN);
    emit_jmp(trampoline, STOLEN_LEN, target + STOLEN_LEN);

    // Thunk (x86), entered with [esp]=ret, [esp+4]=path, [esp+8]=mode, ecx=this:
    //   pushfd / push ecx / push edx
    //   mov eax,[esp+0x10]   ; path
    //   mov ecx,[esp+0x14]   ; mode
    //   push ecx / push eax
    //   call redirect
    //   add esp,8
    //   mov [esp+0x10],eax   ; replace path argument
    //   pop edx / pop ecx / popfd
    //   jmp trampoline
    let mut code: Vec<u8> = vec![
        0x9C, 0x51, 0x52, // pushfd, push ecx, push edx
        0x8B, 0x44, 0x24, 0x10, // mov eax,[esp+0x10]
        0x8B, 0x4C, 0x24, 0x14, // mov ecx,[esp+0x14]
        0x51, 0x50, // push ecx, push eax
        0xB8, // mov eax, imm32
    ];
    code.extend_from_slice(&(redirect as *const () as usize as u32).to_le_bytes());
    code.extend_from_slice(&[
        0xFF, 0xD0, // call eax
        0x83, 0xC4, 0x08, // add esp,8
        0x89, 0x44, 0x24, 0x10, // mov [esp+0x10],eax
        0x5A, 0x59, 0x9D, // pop edx, pop ecx, popfd
    ]);
    std::ptr::copy_nonoverlapping(code.as_ptr(), thunk, code.len());
    emit_jmp(thunk, code.len(), trampoline as usize);

    let mut old = 0u32;
    if VirtualProtect(
        target as *mut c_void,
        STOLEN_LEN,
        PAGE_EXECUTE_READWRITE,
        &mut old,
    ) == 0
    {
        return false;
    }
    emit_jmp(target as *mut u8, 0, thunk as usize);
    VirtualProtect(target as *mut c_void, STOLEN_LEN, old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), target as *const c_void, STOLEN_LEN);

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

/// Patch `binkw32.dll!BinkOpen` in the main module's IAT. Safe to call
/// repeatedly: returns `false` while binkw32/the IAT is not ready yet.
unsafe fn ensure_bink_hook() -> bool {
    if BINK_DONE.load(Ordering::Acquire) {
        return true;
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
    let Some(slot) = find_iat_slot(base, "binkw32.dll", &["BinkOpen", "_BinkOpen@8", "BinkOpen@8"])
    else {
        BINK_STATUS.store(4, Ordering::Relaxed);
        return false;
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
        return false;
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
    // 0x4000: `name` points at an in-memory Bink buffer.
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
    // Strip the handle/memory bits: Bink must open this one by name.
    f(path.as_ptr() as *const u8, flags & !0x0080_4000)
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
    let ctx_mutex = CTX.get_or_init(|| Mutex::new(Ctx::init()));

    if HOOKED.load(Ordering::Relaxed) || HOOK_TRIED.swap(true, Ordering::SeqCst) {
        return;
    }

    let base = unsafe { GetModuleHandleW(std::ptr::null()) as usize };
    let ok = unsafe { install_hook() };
    let bink = unsafe { ensure_bink_hook() };

    if let Ok(mut ctx) = ctx_mutex.lock() {
        ctx.log_line(format!(
            "image_base: 0x{base:08X}  hook_target: 0x{:08X}",
            base + (CZFILE_OPEN_VA - IMAGE_BASE)
        ));
        ctx.log_line(format!(
            "hook      : {}",
            if ok {
                "installed"
            } else {
                "FAILED (prologue mismatch or alloc failure)"
            }
        ));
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
    if bink {
        BINK_LOGGED.store(true, Ordering::SeqCst);
    }
}

#[used]
#[link_section = ".CRT$XCU"]
static INIT: extern "C" fn() = on_load;
