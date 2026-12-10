//! Optional Hor+ widescreen fix.
//!
//! The engine builds its own projection matrices (there is no D3DX import), so
//! the aspect ratio is baked into the game code. Changing the resolution in
//! `video_cfg.dat` / `options.xml` alone only stretches the image: the 3D scene
//! keeps the original field of view.
//!
//! This module hooks the Direct3D 9 entry points at the COM level:
//!
//! 1. the main module's IAT entry for `d3d9.dll!Direct3DCreate9`;
//! 2. `IDirect3D9::CreateDevice` on the returned object, to get the device;
//! 3. `IDirect3DDevice9::SetTransform` on the device vtable;
//! 4. `IDirect3DDevice9::SetViewport` to widen the pillarboxed 3D viewport.
//!
//! Only `D3DTS_PROJECTION` is touched. The vertical scale (`m[5]`) is kept and
//! the horizontal scale becomes `m[5] / aspect` (Hor+), where the aspect comes
//! from the current viewport. Orthographic/2D projections (`m[15] != 0`) and
//! matrices that are not finite are passed through untouched.
//!
//! Some builds render the 3D scene into a full-height, centered, 4:3 viewport
//! and leave the rest of the back buffer black. That viewport is widened to the
//! whole back buffer, and the current projection is re-applied afterwards,
//! because the engine installs it through a state block instead of a direct
//! `SetTransform` call. 2D/HUD passes (orthographic projection) are skipped.
//!
//! The D3D hook only widens what the GPU draws. The engine keeps culling the
//! world against its own 4:3 field of view, so props that only become visible
//! in the extra side bands are dropped until the player walks them into the old
//! view. That is why Obscure 1 gets a different treatment in
//! [`apply_engine_fix`]: the engine itself is patched to render a real Hor+
//! camera (pin the vertical FOV to the 4:3 reference and recompute the
//! horizontal FOV from the real wide aspect; the Steam build also unlocks its
//! internal frame to the back buffer). The horizontal FOV also feeds the
//! culling frustum, so the side bands are no longer culled. When a known patch
//! set matches, the generic D3D hook is skipped; otherwise the hook is the
//! fallback (Direct3D 9 only, so a Direct3D 8 build needs the engine patch or
//! the d3d8to9 wrapper; GOG ships the same executable as the R.G. Mechanics
//! retail build, so it uses that engine patch).
//!
//! The caller's matrix is never modified: an adjusted copy is handed to the
//! real `SetTransform`. That also avoids compounding the change when the engine
//! reuses its own camera matrices every frame.
//!
//! If anything is missing (no IAT slot, unexpected vtable, ...) the module
//! stays inert and the game behaves exactly as before.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

type HModule = *mut c_void;

const PAGE_EXECUTE_READWRITE: u32 = 0x40;

/// `D3DTRANSFORMSTATETYPE::D3DTS_PROJECTION`.
const D3DTS_PROJECTION: u32 = 3;
/// `IDirect3D9` vtable index of `CreateDevice`.
const IDX_CREATE_DEVICE: usize = 16;
/// `IDirect3DDevice9` vtable index of `SetTransform`.
const IDX_SET_TRANSFORM: usize = 44;
/// `IDirect3DDevice9` vtable index of `GetViewport`.
const IDX_GET_VIEWPORT: usize = 48;
/// `IDirect3DDevice9` vtable index of `SetViewport`.
const IDX_SET_VIEWPORT: usize = 47;
/// `IDirect3DDevice9` vtable index of `GetTransform`.
const IDX_GET_TRANSFORM: usize = 45;

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HModule;
    fn GetCurrentProcess() -> HModule;
    fn VirtualProtect(addr: *mut c_void, size: usize, new_protect: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: HModule, addr: *const c_void, size: usize) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// `D3DMATRIX` (row-major, rows are contiguous).
#[repr(C)]
#[derive(Clone, Copy)]
struct D3DMatrix {
    m: [f32; 16],
}

/// `D3DVIEWPORT9` (only the fields needed here matter).
#[repr(C)]
#[derive(Clone, Copy)]
struct D3DViewport {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    min_z: f32,
    max_z: f32,
}

type FnDirect3DCreate9 = unsafe extern "system" fn(u32) -> *mut c_void;
type FnCreateDevice = unsafe extern "system" fn(
    *mut c_void,
    u32,
    u32,
    *mut c_void,
    u32,
    *mut c_void,
    *mut *mut c_void,
) -> i32;
type FnSetTransform =
    unsafe extern "system" fn(*mut c_void, u32, *const D3DMatrix) -> i32;
type FnGetViewport = unsafe extern "system" fn(*mut c_void, *mut D3DViewport) -> i32;
type FnSetViewport = unsafe extern "system" fn(*mut c_void, *const D3DViewport) -> i32;
type FnGetTransform = unsafe extern "system" fn(*mut c_void, u32, *mut D3DMatrix) -> i32;

/// The IAT slot is patched; `Direct3DCreate9` is ours from now on.
static INSTALLED: AtomicBool = AtomicBool::new(false);
/// Set when an install attempt failed, only for logging.
static FAILED: AtomicBool = AtomicBool::new(false);

static REAL_CREATE9: AtomicUsize = AtomicUsize::new(0);
static REAL_CREATE_DEVICE: AtomicUsize = AtomicUsize::new(0);
static REAL_SET_TRANSFORM: AtomicUsize = AtomicUsize::new(0);
static REAL_SET_VIEWPORT: AtomicUsize = AtomicUsize::new(0);
/// Log the first pillarbox expansion once, so a test run can confirm it.
static EXPAND_LOGGED: AtomicBool = AtomicBool::new(false);

/// Window passed to `CreateDevice`, fallback for the aspect ratio.
static FOCUS_WINDOW: AtomicUsize = AtomicUsize::new(0);
/// Back-buffer size, packed as `width << 16 | height`.
static BACK_BUFFER: AtomicU32 = AtomicU32::new(0);

/// Number of projection matrices that were actually widened.
static ADJUSTED: AtomicUsize = AtomicUsize::new(0);
/// Last logged aspect ratio, in thousandths, so a resolution change is logged.
static LAST_ASPECT: AtomicU32 = AtomicU32::new(0);
static INSTALL_LOGGED: AtomicBool = AtomicBool::new(false);
static FAIL_LOGGED: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------------------
// Obscure 1 (Steam Direct3D 9 / retail and GOG Direct3D 8): engine-native Hor+ fix
// ---------------------------------------------------------------------------
//
// Reproduces the community fix by Killer-M (same patch set shipped on
// PCGamingWiki as the "Obscure widescreen / multimonitor FOV fix"). Instead of
// rewriting the projection at the D3D level, the engine is patched so its own
// camera uses the real wide aspect:
//
// 1. unlock the internal frame rectangle so the 3D frame is the full back
//    buffer instead of a centered 4:3 one (Steam build);
// 2. pin the vertical FOV to the 4:3 reference (Hor+);
// 3. recompute the horizontal FOV from the real aspect - this value also feeds
//    the culling frustum, so props in the side bands are no longer culled;
// 4. keep FMVs at 4:3 so prerendered video is not stretched.
//
// Two build profiles are recognised (Steam and the retail executable, which
// GOG ships unchanged). Each profile is checked byte-for-byte before anything
// is written, so an unknown/relocated build simply falls back to the Direct3D 9
// hook (or stays untouched, for a Direct3D 8 build without the wrapper).

/// Preferred image base shared by both supported builds.
const IMAGE_BASE: usize = 0x0040_0000;

/// A short in-place code patch: `original` must still be present (or
/// `patched` already applied) for the whole fix to be considered safe.
struct CodePatch {
    va: usize,
    original: &'static [u8],
    patched: &'static [u8],
}

/// One recognised build and the exact patch set that belongs to it.
struct EngineProfile {
    /// Game this build belongs to.
    game: super::Game,
    /// Short build name used in the loader log.
    name: &'static str,
    /// Short description of what the patch set does, appended to the log.
    note: &'static str,
    patches: &'static [CodePatch],
    /// Code caves: `(va, bytes)`, written after the patches are verified.
    caves: &'static [(usize, &'static [u8])],
    /// Byte values accepted as untouched padding for a cave. Steam pads the
    /// end of `.text` with `00`, the retail build with `CC`.
    padding: &'static [u8],
    /// Half-open `(first, end)` address range reserved for the caves.
    cave_range: (usize, usize),
}

/// Steam build: `[Unlock aspect ratio]`, `[Lock VFOV to 4/3 aspect]`,
/// `[Calc HFOV]` and `[Lock FMV to 4/3 aspect]`.
const STEAM_PATCHES: &[CodePatch] = &[
    CodePatch {
        va: 0x005A_B499,
        original: &[0x74, 0x30],
        patched: &[0xEB, 0x30],
    },
    CodePatch {
        va: 0x0059_4A55,
        original: &[
            0xDB, 0x44, 0x24, 0x0C, 0xDA, 0x74, 0x24, 0x10, 0xD9, 0x5C, 0x24, 0x0C,
        ],
        patched: &[
            0xC7, 0x44, 0xE4, 0x0C, 0xAB, 0xAA, 0xAA, 0x3F, 0x90, 0x90, 0x90, 0x90,
        ],
    },
    CodePatch {
        va: 0x0059_0A69,
        original: &[0xDD, 0x05, 0x40, 0x26, 0x64, 0x00],
        patched: &[0xE9, 0x58, 0x09, 0x0B, 0x00, 0x90],
    },
    CodePatch {
        va: 0x0055_08D3,
        original: &[0x50, 0x6A, 0x00, 0x8B, 0xCF],
        patched: &[0xE9, 0x02, 0x0B, 0x0F, 0x00],
    },
];

/// `[Calc HFOV]` cave: recompute the horizontal FOV from the real aspect and
/// feed it back, including the early-out for an aspect at/below 0.3.
const CAVE_HFOV_VA: usize = 0x0064_138E;
const CAVE_HFOV: &[u8] = &[
    0xDC, 0x0D, 0x40, 0x26, 0x64, 0x00, 0xD9, 0xF2, 0xDD, 0xD8, 0xD8, 0x0D, 0xBC, 0x36, 0x64, 0x00,
    0xA1, 0x90, 0xB8, 0x6A, 0x00, 0xDB, 0x80, 0x88, 0x01, 0x00, 0x00, 0xDA, 0xB0, 0x8C, 0x01, 0x00,
    0x00, 0xDE, 0xC9, 0xD9, 0xE8, 0xD9, 0xF3, 0xDC, 0x35, 0x40, 0x26, 0x64, 0x00, 0xDD, 0x05, 0x40,
    0x26, 0x64, 0x00, 0xE9, 0xA9, 0xF6, 0xF4, 0xFF, 0x81, 0x79, 0x0C, 0x9A, 0x99, 0x99, 0x3E, 0x7D,
    0xBF, 0xDD, 0x05, 0x40, 0x26, 0x64, 0x00, 0xE9, 0x95, 0xF6, 0xF4, 0xFF,
];

/// `[Lock FMV to 4/3 aspect]` cave: force movie playback to the 4:3 ratio.
const CAVE_FMV_VA: usize = 0x0064_13DA;
const CAVE_FMV: &[u8] = &[
    0x50, 0x6A, 0x00, 0x8B, 0xCF, 0xDB, 0x44, 0xE4, 0x0C, 0xD8, 0x35, 0xBC, 0x36, 0x64, 0x00, 0xD9,
    0xC0, 0xDA, 0x6C, 0xE4, 0x08, 0xDC, 0x0D, 0x40, 0x26, 0x64, 0x00, 0xDB, 0x14, 0xE4, 0xD8, 0xC1,
    0xDB, 0x5C, 0xE4, 0x08, 0xDD, 0xD8, 0xE9, 0xD3, 0xF4, 0xF0, 0xFF,
];

// --- retail build (R.G. Mechanics / Direct3D 8) ---------------------------
//
// Same Killer-M fix, different layout. The 4/3 constant is written into
// padding and loaded instead of being recomputed, and the HFOV/FMV jumps point
// into two adjacent caves at the end of `.sforce`. This is the byte-identical
// `main.patch` used by the retail release; its padding is `CC`, not `00`.

/// `[Lock VFOV to 4/3 aspect]`, `[Calc HFOV]`, `[Lock FMV to 4/3 aspect]`.
const RETAIL_PATCHES: &[CodePatch] = &[
    CodePatch {
        va: 0x0056_9016,
        original: &[0xCC, 0xCC, 0xCC, 0xCC],
        patched: &[0xAB, 0xAA, 0xAA, 0x3F],
    },
    CodePatch {
        va: 0x0056_9038,
        original: &[0xDB, 0x44, 0x24, 0x08, 0xDA, 0x74, 0x24, 0x0C],
        patched: &[0xD9, 0x05, 0x16, 0x90, 0x56, 0x00, 0x90, 0x90],
    },
    CodePatch {
        va: 0x0056_2FB8,
        original: &[0xD8, 0x0D, 0xD0, 0x13, 0x5D, 0x00],
        patched: &[0xE9, 0xDA, 0xD6, 0x06, 0x00, 0x90],
    },
    CodePatch {
        va: 0x0052_A22F,
        original: &[0xFF, 0x95, 0xB8, 0x00, 0x00, 0x00],
        patched: &[0xE9, 0x77, 0x64, 0x0A, 0x00, 0x90],
    },
];

/// `[Calc HFOV]` cave (retail). Also contains the aspect guard that falls back
/// to the original scaling when the value at `[ecx+0x0C]` is below 0.3.
const CAVE_RETAIL_HFOV_VA: usize = 0x005D_066A;
const CAVE_RETAIL_HFOV: &[u8] = &[
    0xD8, 0x0D, 0xD0, 0x13, 0x5D, 0x00, 0xD9, 0xF2, 0xDD, 0xD8, 0xD8, 0x0D, 0x23, 0xA1, 0x41, 0x00,
    0x8B, 0x15, 0xE8, 0x95, 0x60, 0x00, 0xDB, 0x82, 0x80, 0x01, 0x00, 0x00, 0xDA, 0xB2, 0x84, 0x01,
    0x00, 0x00, 0xDE, 0xC9, 0xD9, 0xE8, 0xD9, 0xF3, 0xE9, 0x27, 0x29, 0xF9, 0xFF, 0x81, 0x79, 0x0C,
    0x9A, 0x99, 0x99, 0x3E, 0x7D, 0xCA, 0xD8, 0x0D, 0xD0, 0x13, 0x5D, 0x00, 0xE9, 0x13, 0x29, 0xF9,
    0xFF,
];

/// `[Lock FMV to 4/3 aspect]` cave (retail): force movie playback to 4:3.
const CAVE_RETAIL_FMV_VA: usize = 0x005D_06AB;
const CAVE_RETAIL_FMV: &[u8] = &[
    0xDB, 0x44, 0xE4, 0x0C, 0xD8, 0x35, 0x23, 0xA1, 0x41, 0x00, 0xD9, 0xC0, 0xDA, 0x6C, 0xE4, 0x08,
    0xD8, 0x0D, 0xD0, 0x13, 0x5D, 0x00, 0xDB, 0x14, 0xE4, 0xD8, 0xC1, 0xDB, 0x5C, 0xE4, 0x08, 0xDD,
    0xD8, 0xFF, 0x95, 0xB8, 0x00, 0x00, 0x00, 0xE9, 0x5E, 0x9B, 0xF5, 0xFF,
];

// --- Obscure 2 (Steam, Direct3D 9) ----------------------------------------
//
// The same Killer-M fix, ported to the Steam build. The function layout and
// constants are identical to the build the community patch was made for, so
// the patch set and both code caves are byte-for-byte the same; only the build
// is identified separately. The HUD cave keeps the interface anchored to the
// 4:3 reference height so it does not grow with the wider back buffer.

/// `[Unlock aspect ratio]`: never clamp the internal frame to the old aspect.
/// The original `jp` skips the "store 1.0" path for narrow aspects.
const O2_PATCH_UNLOCK: CodePatch = CodePatch {
    va: 0x005E_E995,
    original: &[0x7A, 0x05],
    patched: &[0x90, 0x90],
};

/// `[Lock VFOV to 4/3 aspect]`: replace width/height with the constant 4/3 in
/// the stack slot used by the vertical-FOV calculation, then let the original
/// `fdiv`/`fstp` tail run.
const O2_PATCH_VFOV: CodePatch = CodePatch {
    va: 0x005D_3DA5,
    original: &[
        0xDB, 0x44, 0x24, 0x0C, 0xDA, 0x74, 0x24, 0x10, 0xD9, 0x5C, 0x24, 0x0C, 0xD8, 0x74,
        0x24, 0x0C, 0xD9, 0x5C, 0x24, 0x0C,
    ],
    patched: &[
        0xC7, 0x44, 0xE4, 0x0C, 0xAB, 0xAA, 0xAA, 0x3F, 0x90, 0x90, 0x90, 0x90, 0xD8, 0x74,
        0x24, 0x0C, 0xD9, 0x5C, 0x24, 0x0C,
    ],
};

/// `[Calc HFOV]`: jump to the aspect guard at the end of the cave.
const O2_PATCH_HFOV: CodePatch = CodePatch {
    va: 0x005D_59B9,
    original: &[0xDD, 0x05, 0xA0, 0x32, 0x68, 0x00],
    patched: &[0xE9, 0xEE, 0xB9, 0x07, 0x00, 0x90],
};

/// `[Stretched HUD]`: jump to the HUD cave.
const O2_PATCH_HUD: CodePatch = CodePatch {
    va: 0x004C_23D2,
    original: &[0xDB, 0x80, 0x80, 0x01, 0x00, 0x00],
    patched: &[0xE9, 0xE9, 0xEF, 0x18, 0x00, 0x90],
};

const O2_PATCHES: &[CodePatch] = &[
    O2_PATCH_UNLOCK,
    O2_PATCH_VFOV,
    O2_PATCH_HFOV,
    O2_PATCH_HUD,
];

/// `[Calc HFOV]` cave (Steam Obscure 2): recompute the horizontal FOV from the
/// back-buffer aspect (`renderer+0x188`/`+0x18C`), with the original scaling as
/// the fallback for an aspect below 0.3.
const CAVE_O2_HFOV_VA: usize = 0x0065_136E;
const CAVE_O2_HFOV: &[u8] = &[
    0xDC, 0x0D, 0xA0, 0x32, 0x68, 0x00, 0xD9, 0xF2, 0xDD, 0xD8, 0xD8, 0x0D, 0xAC, 0x28, 0x65, 0x00,
    0xA1, 0x68, 0x30, 0x6C, 0x00, 0x8B, 0x80, 0x8C, 0x03, 0x00, 0x00, 0xDB, 0x80, 0x88, 0x01, 0x00,
    0x00, 0xDA, 0xB0, 0x8C, 0x01, 0x00, 0x00, 0xDE, 0xC9, 0xD9, 0xE8, 0xD9, 0xF3, 0xDC, 0x35, 0xA0,
    0x32, 0x68, 0x00, 0xDD, 0x05, 0xA0, 0x32, 0x68, 0x00, 0xE9, 0x13, 0x46, 0xF8, 0xFF, 0x81, 0x79,
    0x0C, 0x9A, 0x99, 0x99, 0x3E, 0x7D, 0xB9, 0xDD, 0x05, 0xA0, 0x32, 0x68, 0x00, 0xE9, 0xFF, 0x45,
    0xF8, 0xFF,
];

/// `[Stretched HUD]` cave (Steam Obscure 2): scale the HUD from the 4:3 reference
/// height (`viewport height / 0.75`) instead of the widened frame width.
///
/// The original code reads `renderer+0x180`, which is the padded render-target
/// width on this build (2048), not the displayed frame. The viewport height is
/// `renderer+0x18C` (the same field the HFOV cave uses), so `height / 0.75`
/// reconstructs the 4:3 width (1440 at 1080p) and keeps the interface at its
/// original size no matter how wide the back buffer gets.
const CAVE_O2_HUD_VA: usize = 0x0065_13C0;
const CAVE_O2_HUD: &[u8] = &[
    0xDB, 0x80, 0x8C, 0x01, 0x00, 0x00, 0xD8, 0x35, 0xAC, 0x28, 0x65, 0x00, 0xE9, 0x07, 0x10, 0xE7,
    0xFF,
];

/// Known builds, tried in order. The first profile whose bytes all match is
/// applied; nothing is written for any other build.
const PROFILES: &[EngineProfile] = &[
    EngineProfile {
        game: super::Game::Obscure1,
        name: "Steam",
        note: "VFOV 4:3, wide HFOV/culling, FMV 4:3",
        patches: STEAM_PATCHES,
        caves: &[(CAVE_HFOV_VA, CAVE_HFOV), (CAVE_FMV_VA, CAVE_FMV)],
        padding: &[0x00],
        cave_range: (CAVE_HFOV_VA, CAVE_FMV_VA + CAVE_FMV.len()),
    },
    EngineProfile {
        game: super::Game::Obscure1,
        name: "retail R.G. Mechanics / GOG",
        note: "VFOV 4:3, wide HFOV/culling, FMV 4:3",
        patches: RETAIL_PATCHES,
        caves: &[
            (CAVE_RETAIL_HFOV_VA, CAVE_RETAIL_HFOV),
            (CAVE_RETAIL_FMV_VA, CAVE_RETAIL_FMV),
        ],
        padding: &[0x00, 0xCC],
        cave_range: (
            CAVE_RETAIL_HFOV_VA,
            CAVE_RETAIL_FMV_VA + CAVE_RETAIL_FMV.len(),
        ),
    },
    EngineProfile {
        game: super::Game::Obscure2,
        name: "Steam (Obscure 2)",
        note: "VFOV 4:3, wide HFOV/culling, HUD scale",
        patches: O2_PATCHES,
        caves: &[(CAVE_O2_HFOV_VA, CAVE_O2_HFOV), (CAVE_O2_HUD_VA, CAVE_O2_HUD)],
        padding: &[0x00],
        cave_range: (CAVE_O2_HFOV_VA, CAVE_O2_HUD_VA + CAVE_O2_HUD.len()),
    },
];

/// Set once the engine patch set is in place (the D3D hook is then skipped).
static ENGINE_APPLIED: AtomicBool = AtomicBool::new(false);
/// Set when the engine patch could not be applied (unknown build, wrong base).
static ENGINE_FAILED: AtomicBool = AtomicBool::new(false);
static ENGINE_LOGGED: AtomicBool = AtomicBool::new(false);
static ENGINE_FAIL_LOGGED: AtomicBool = AtomicBool::new(false);

/// Index into [`PROFILES`] of the patch set that landed, if any.
static APPLIED_PROFILE: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Apply the engine-native Hor+ fix for a recognised build of `game`.
///
/// Returns `true` when the whole patch set is (already) in place. Anything
/// unexpected - a different image base, bytes that match no known profile, a
/// cave already used by another mod - makes it return `false` without writing,
/// so the caller can fall back to the D3D9 hook (or, on the D3D8 retail build,
/// simply leave the game untouched). Safe to call repeatedly; the write phases
/// are idempotent, so an attempt made before a packer has unpacked the
/// executable is retried on the next `DirectInput8Create`.
pub unsafe fn apply_engine_fix(game: super::Game) -> bool {
    if ENGINE_APPLIED.load(Ordering::Acquire) {
        return true;
    }
    let base = GetModuleHandleW(std::ptr::null()) as usize;
    if base != IMAGE_BASE {
        ENGINE_FAILED.store(true, Ordering::Relaxed);
        return false;
    }

    for (index, profile) in PROFILES.iter().enumerate() {
        if profile.game != game || !profile_matches(profile) {
            continue;
        }
        if apply_profile(profile) {
            APPLIED_PROFILE.store(index, Ordering::Relaxed);
            ENGINE_APPLIED.store(true, Ordering::Release);
            return true;
        }
        // The build matched but a write failed: do not stack another build's
        // patch set on top of a partial one.
        break;
    }

    ENGINE_FAILED.store(true, Ordering::Relaxed);
    false
}

/// Verify a profile without writing: every patch is original or already
/// patched, and every cave is untouched padding or already written.
unsafe fn profile_matches(profile: &EngineProfile) -> bool {
    for patch in profile.patches {
        if !bytes_equal(patch.va, patch.original) && !bytes_equal(patch.va, patch.patched) {
            return false;
        }
    }
    for &(va, cave) in profile.caves {
        let untouched = profile
            .padding
            .iter()
            .any(|&pad| bytes_fill(va, cave.len(), pad));
        if !untouched && !bytes_equal(va, cave) {
            return false;
        }
    }
    true
}

/// Write one verified profile: code patches first, then the caves.
unsafe fn apply_profile(profile: &EngineProfile) -> bool {
    for patch in profile.patches {
        if bytes_equal(patch.va, patch.patched) {
            continue;
        }
        if !write_code(patch.va, patch.patched) {
            return false;
        }
    }
    for &(va, cave) in profile.caves {
        if bytes_equal(va, cave) {
            continue;
        }
        if !write_code(va, cave) {
            return false;
        }
    }
    let (first, end) = profile.cave_range;
    debug_assert!(profile
        .caves
        .iter()
        .all(|&(va, cave)| va >= first && va + cave.len() <= end));
    true
}

unsafe fn bytes_equal(addr: usize, expected: &[u8]) -> bool {
    std::slice::from_raw_parts(addr as *const u8, expected.len()) == expected
}

unsafe fn bytes_fill(addr: usize, len: usize, byte: u8) -> bool {
    std::slice::from_raw_parts(addr as *const u8, len)
        .iter()
        .all(|&b| b == byte)
}

/// Copy `bytes` to `addr`, temporarily making each touched page writable and
/// flushing the instruction cache afterwards. Returns `false` on failure.
unsafe fn write_code(addr: usize, bytes: &[u8]) -> bool {
    let mut written = 0usize;
    while written < bytes.len() {
        let cur = addr + written;
        let page = cur & !0xFFF;
        let remaining = bytes.len() - written;
        let in_page = remaining.min(page + 0x1000 - cur);
        let mut old = 0u32;
        if VirtualProtect(page as *mut c_void, 0x1000, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr().add(written), cur as *mut u8, in_page);
        let mut tmp = 0u32;
        VirtualProtect(page as *mut c_void, 0x1000, old, &mut tmp);
        FlushInstructionCache(GetCurrentProcess(), cur as *const c_void, in_page);
        written += in_page;
    }
    true
}

/// Write the engine-patch status to the loader log once.
pub fn report_engine() {
    if !super::WIDESCREEN_ENABLED.load(Ordering::Relaxed)
        || super::FINAL_EXAM.load(Ordering::Relaxed)
    {
        return;
    }
    let Some(m) = super::CTX.get() else {
        return;
    };
    let Ok(mut ctx) = m.lock() else {
        return;
    };
    if ENGINE_APPLIED.load(Ordering::Acquire) {
        if ENGINE_LOGGED.swap(true, Ordering::SeqCst) {
            return;
        }
        let name = PROFILES
            .get(APPLIED_PROFILE.load(Ordering::Relaxed))
            .map(|p| p.name)
            .unwrap_or("unknown build");
        let note = PROFILES
            .get(APPLIED_PROFILE.load(Ordering::Relaxed))
            .map(|p| p.note)
            .unwrap_or("unknown");
        ctx.log_line(format!(
            "widescreen: engine Hor+ patch applied ({name}; {note})"
        ));
    } else if ENGINE_FAILED.load(Ordering::Relaxed)
        && !ENGINE_FAIL_LOGGED.swap(true, Ordering::SeqCst)
    {
        ctx.log_line(
            "widescreen: engine patch not applied (unknown build); trying the Direct3D9 hook (Direct3D 8 builds need the d3d8to9 wrapper)"
                .to_string(),
        );
    }
}

/// Locate the `Direct3DCreate9` IAT slot: the main executable of a native
/// Direct3D 9 build, or the d3d8to9 wrapper (`d3d8.dll`) on a Direct3D 8
/// build. The wrapper imports d3d9.dll by name, so patching its slot makes
/// the generic projection hook work on the retail Russian release and the
/// demo without an engine-native patch set.
unsafe fn find_create9_slot() -> Option<*mut usize> {
    let main = GetModuleHandleW(std::ptr::null()) as usize;
    if let Some(slot) = super::find_iat_slot(main, "d3d9.dll", &["Direct3DCreate9"]) {
        return Some(slot);
    }
    let d3d8 = GetModuleHandleW(super::wide("d3d8.dll").as_ptr()) as usize;
    if d3d8 != 0 {
        if let Some(slot) = super::find_iat_slot(d3d8, "d3d9.dll", &["Direct3DCreate9"]) {
            return Some(slot);
        }
    }
    None
}

/// Install the `Direct3DCreate9` IAT hook. Safe to call repeatedly: returns
/// `false` while d3d9 (or the IAT) is not ready, and never panics.
pub unsafe fn install() -> bool {
    if INSTALLED.load(Ordering::Acquire) {
        return true;
    }
    let Some(slot) = find_create9_slot() else {
        FAILED.store(true, Ordering::Relaxed);
        return false;
    };
    let real = *slot;
    if real == 0 {
        FAILED.store(true, Ordering::Relaxed);
        return false;
    }

    let page = (slot as usize) & !0xFFF;
    let mut old = 0u32;
    if VirtualProtect(page as *mut c_void, 0x1000, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
        FAILED.store(true, Ordering::Relaxed);
        return false;
    }
    REAL_CREATE9.store(real, Ordering::SeqCst);
    *slot = create9 as *const () as usize;
    VirtualProtect(page as *mut c_void, 0x1000, old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), slot as *const c_void, 4);

    INSTALLED.store(true, Ordering::Release);
    true
}

/// Write the module status to the loader log once (called from `ensure_init`).
pub fn report() {
    if !super::WIDESCREEN_ENABLED.load(Ordering::Relaxed)
        || super::FINAL_EXAM.load(Ordering::Relaxed)
    {
        return;
    }
    let Some(m) = super::CTX.get() else {
        return;
    };
    let Ok(mut ctx) = m.lock() else {
        return;
    };
    if INSTALLED.load(Ordering::Acquire) {
        if INSTALL_LOGGED.swap(true, Ordering::SeqCst) {
            return;
        }
        let n = ADJUSTED.load(Ordering::Relaxed);
        if n > 0 {
            let aspect = LAST_ASPECT.load(Ordering::Relaxed) as f32 / 1000.0;
            ctx.log_line(format!(
                "widescreen: installed (Direct3DCreate9) - {n} projection(s), aspect {aspect:.3}"
            ));
        } else {
            ctx.log_line(
                "widescreen: installed (Direct3DCreate9), waiting for the device".to_string(),
            );
        }
    } else if FAILED.load(Ordering::Relaxed) && !FAIL_LOGGED.swap(true, Ordering::SeqCst) {
        ctx.log_line(
            "widescreen: NOT installed (Direct3DCreate9 not found in the IAT; Direct3D 8 builds need the d3d8to9 wrapper)"
                .to_string(),
        );
    }
}

unsafe extern "system" fn create9(sdk_version: u32) -> *mut c_void {
    let real = REAL_CREATE9.load(Ordering::Relaxed);
    if real == 0 {
        return std::ptr::null_mut();
    }
    let f: FnDirect3DCreate9 = std::mem::transmute(real);
    let d3d = f(sdk_version);
    if !d3d.is_null() {
        hook_create_device(d3d);
    }
    d3d
}

/// Replace `IDirect3D9::CreateDevice` in the (shared) object vtable.
unsafe fn hook_create_device(d3d: *mut c_void) {
    let vtable = *(d3d as *const usize);
    if vtable == 0 {
        return;
    }
    let slot = (vtable + IDX_CREATE_DEVICE * std::mem::size_of::<usize>()) as *mut usize;
    if *slot == create_device as *const () as usize {
        return;
    }
    let page = (slot as usize) & !0xFFF;
    let mut old = 0u32;
    if VirtualProtect(page as *mut c_void, 0x1000, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
        return;
    }
    REAL_CREATE_DEVICE.store(*slot, Ordering::SeqCst);
    *slot = create_device as *const () as usize;
    VirtualProtect(page as *mut c_void, 0x1000, old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), slot as *const c_void, 4);
}

unsafe extern "system" fn create_device(
    d3d: *mut c_void,
    adapter: u32,
    device_type: u32,
    focus_window: *mut c_void,
    behavior: u32,
    present: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    let real = REAL_CREATE_DEVICE.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516; // D3DERR_INVALIDCALL
    }
    let f: FnCreateDevice = std::mem::transmute(real);
    let hr = f(
        d3d,
        adapter,
        device_type,
        focus_window,
        behavior,
        present,
        out,
    );
    if hr >= 0 && !out.is_null() {
        let device = *out;
        if !device.is_null() {
            if !focus_window.is_null() {
                FOCUS_WINDOW.store(focus_window as usize, Ordering::Relaxed);
            }
            remember_back_buffer(present);
            hook_set_transform(device);
            hook_viewport(device);
        }
    }
    hr
}

unsafe fn hook_viewport(device: *mut c_void) {
    let vtable = *(device as *const usize);
    if vtable == 0 {
        return;
    }
    let slot = (vtable + IDX_SET_VIEWPORT * std::mem::size_of::<usize>()) as *mut usize;
    let page = (slot as usize) & !0xFFF;
    let mut old = 0u32;
    if VirtualProtect(page as *mut c_void, 0x1000, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
        return;
    }
    REAL_SET_VIEWPORT.store(*slot, Ordering::SeqCst);
    *slot = set_viewport as *const () as usize;
    VirtualProtect(page as *mut c_void, 0x1000, old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), slot as *const c_void, 4);
}

unsafe extern "system" fn set_viewport(device: *mut c_void, vp: *const D3DViewport) -> i32 {
    let real = REAL_SET_VIEWPORT.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516;
    }
    let f: FnSetViewport = std::mem::transmute(real);
    if vp.is_null() {
        return f(device, vp);
    }

    let mut viewport = *vp;
    let mut expanded = false;

    // The engine keeps a 4:3 field of view by pillarboxing the 3D scene: it
    // sets a full-height, centered viewport narrower than the back buffer and
    // lets the rest of the buffer stay black. Widen that viewport to the whole
    // back buffer so the extra horizontal space is actually used (Hor+).
    if super::WIDESCREEN_ENABLED.load(Ordering::Relaxed)
        && !ENGINE_APPLIED.load(Ordering::Relaxed)
    {
        let packed = BACK_BUFFER.load(Ordering::Relaxed);
        let bw = packed >> 16;
        let bh = packed & 0xFFFF;
        if bw > 0
            && bh > 0
            && viewport.height == bh
            && viewport.width < bw
            && viewport.y == 0
            && viewport.width > 0
        {
            let centered = (viewport.x as i64 * 2 + viewport.width as i64 - bw as i64).abs() <= 2;
            let vp_aspect = viewport.width as f32 / viewport.height as f32;
            let bb_aspect = bw as f32 / bh as f32;
            // Only the 3D scene: an orthographic projection means 2D/HUD.
            if centered && vp_aspect < bb_aspect - 0.01 && read_projection(device, true).is_some() {
                viewport.x = 0;
                viewport.width = bw;
                expanded = true;
            }
        }
    }

    let hr = f(device, &viewport);
    if expanded && hr >= 0 {
        if !EXPAND_LOGGED.swap(true, Ordering::SeqCst) {
            let packed = BACK_BUFFER.load(Ordering::Relaxed);
            log_line(format!(
                "widescreen: viewport {}x{} -> {}x{} (back buffer {}x{})",
                vp.as_ref().map(|v| v.width).unwrap_or(0),
                vp.as_ref().map(|v| v.height).unwrap_or(0),
                viewport.width,
                viewport.height,
                packed >> 16,
                packed & 0xFFFF
            ));
        }
        reapply_projection(device);
    }
    hr
}

/// Read `D3DTS_PROJECTION`. With `perspective_only`, returns `None` for
/// orthographic projections (HUD/2D).
unsafe fn read_projection(device: *mut c_void, perspective_only: bool) -> Option<D3DMatrix> {
    let vtable = *(device as *const usize);
    if vtable == 0 {
        return None;
    }
    let raw = *((vtable + IDX_GET_TRANSFORM * std::mem::size_of::<usize>()) as *const usize);
    if raw == 0 {
        return None;
    }
    let get_transform: FnGetTransform = std::mem::transmute(raw);
    let mut matrix = D3DMatrix { m: [0.0; 16] };
    if get_transform(device, D3DTS_PROJECTION, &mut matrix) < 0 {
        return None;
    }
    if perspective_only && matrix.m[15].abs() > 0.5 {
        return None;
    }
    Some(matrix)
}

/// Re-read the current projection and apply the Hor+ width for the viewport
/// that was just set. Used when the engine installs its state through a state
/// block (`Apply`) instead of calling `SetTransform` directly.
unsafe fn reapply_projection(device: *mut c_void) {
    let Some(mut matrix) = read_projection(device, false) else {
        return;
    };
    if !adjust_projection(&mut matrix, device) {
        return;
    }
    let real = REAL_SET_TRANSFORM.load(Ordering::Relaxed);
    if real != 0 {
        let set: FnSetTransform = std::mem::transmute(real);
        set(device, D3DTS_PROJECTION, &matrix);
    }
}

/// Write a diagnostic line through the shared loader context.
fn log_line(text: String) {
    let Some(m) = super::CTX.get() else {
        return;
    };
    if let Ok(mut ctx) = m.try_lock() {
        ctx.log_line(text);
    }
}

unsafe fn remember_back_buffer(present: *mut c_void) {
    if present.is_null() {
        return;
    }
    // D3DPRESENT_PARAMETERS: BackBufferWidth, BackBufferHeight.
    let width = *(present as *const u32);
    let height = *((present as *const u32).add(1));
    if width > 0 && height > 0 && width <= 0xFFFF && height <= 0xFFFF {
        BACK_BUFFER.store((width << 16) | height, Ordering::Relaxed);
    }
}

/// Replace `IDirect3DDevice9::SetTransform` in the device vtable.
unsafe fn hook_set_transform(device: *mut c_void) {
    let vtable = *(device as *const usize);
    if vtable == 0 {
        return;
    }
    let slot = (vtable + IDX_SET_TRANSFORM * std::mem::size_of::<usize>()) as *mut usize;
    if *slot == set_transform as *const () as usize {
        return;
    }
    let page = (slot as usize) & !0xFFF;
    let mut old = 0u32;
    if VirtualProtect(page as *mut c_void, 0x1000, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
        return;
    }
    REAL_SET_TRANSFORM.store(*slot, Ordering::SeqCst);
    *slot = set_transform as *const () as usize;
    VirtualProtect(page as *mut c_void, 0x1000, old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), slot as *const c_void, 4);
}

unsafe extern "system" fn set_transform(
    device: *mut c_void,
    state: u32,
    matrix: *const D3DMatrix,
) -> i32 {
    let real = REAL_SET_TRANSFORM.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516; // D3DERR_INVALIDCALL
    }
    let f: FnSetTransform = std::mem::transmute(real);
    if state == D3DTS_PROJECTION && !matrix.is_null() {
        let mut copy = *matrix;
        if adjust_projection(&mut copy, device) {
            return f(device, state, &copy);
        }
    }
    f(device, state, matrix)
}

/// Rewrite the horizontal scale of a perspective projection (Hor+).
/// Returns `true` when `matrix` should be used instead of the original.
unsafe fn adjust_projection(matrix: &mut D3DMatrix, device: *mut c_void) -> bool {
    // The engine-native patch already builds a real Hor+ projection.
    if ENGINE_APPLIED.load(Ordering::Relaxed) {
        return false;
    }
    let m = matrix.m;

    // NaN/inf in a projection would poison the whole scene.
    if m.iter().any(|v| !v.is_finite()) {
        return false;
    }
    // Orthographic projections (HUD, shadows, post-processing) have w = 1.
    if m[15].abs() > 0.5 {
        return false;
    }
    let y_scale = m[5];
    if y_scale.abs() < 1.0e-6 {
        return false;
    }

    let aspect = current_aspect(device);
    if !aspect.is_finite() || !(0.2..=5.0).contains(&aspect) {
        return false;
    }
    let x_scale = y_scale / aspect;
    if !x_scale.is_finite() || x_scale == 0.0 {
        return false;
    }

    // Nothing to do when the game already uses this aspect.
    if (m[0] - x_scale).abs() <= 1.0e-5 * x_scale.abs().max(1.0) {
        return true;
    }
    matrix.m[0] = x_scale;

    let n = ADJUSTED.fetch_add(1, Ordering::Relaxed) + 1;
    LAST_ASPECT.store((aspect * 1000.0) as u32, Ordering::Relaxed);
    if n <= 3 {
        log_adjust(n, aspect, m[0], x_scale);
    }
    true
}

/// Current viewport aspect: viewport first, then back-buffer, then window.
unsafe fn current_aspect(device: *mut c_void) -> f32 {
    let mut width = 0u32;
    let mut height = 0u32;

    let vtable = *(device as *const usize);
    if vtable != 0 {
        let p = *((vtable + IDX_GET_VIEWPORT * std::mem::size_of::<usize>()) as *const usize);
        if p != 0 {
            let get_viewport: FnGetViewport = std::mem::transmute(p);
            let mut viewport = D3DViewport {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                min_z: 0.0,
                max_z: 1.0,
            };
            if get_viewport(device, &mut viewport) >= 0 {
                width = viewport.width;
                height = viewport.height;
            }
        }
    }

    if width == 0 || height == 0 {
        let packed = BACK_BUFFER.load(Ordering::Relaxed);
        width = packed >> 16;
        height = packed & 0xFFFF;
    }
    if width == 0 || height == 0 {
        let hwnd = FOCUS_WINDOW.load(Ordering::Relaxed) as *mut c_void;
        if !hwnd.is_null() {
            let mut rect = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClientRect(hwnd, &mut rect) != 0 {
                width = (rect.right - rect.left).max(0) as u32;
                height = (rect.bottom - rect.top).max(0) as u32;
            }
        }
    }

    if width == 0 || height == 0 {
        return 16.0 / 9.0;
    }
    width as f32 / height as f32
}

/// Log the first few applied matrices so a test run can confirm the hook fired
/// (and whether the game keeps re-applying the camera projection).
fn log_adjust(n: usize, aspect: f32, old_x: f32, new_x: f32) {
    let Some(m) = super::CTX.get() else {
        return;
    };
    if let Ok(mut ctx) = m.try_lock() {
        ctx.log_line(format!(
            "widescreen: projection #{n} x {old_x:.4} -> {new_x:.4} (aspect {aspect:.3})"
        ));
    }
}
