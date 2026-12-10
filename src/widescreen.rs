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
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};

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
    fn VirtualAlloc(
        addr: *mut c_void,
        size: usize,
        alloc_type: u32,
        protect: u32,
    ) -> *mut c_void;
    fn VirtualFree(addr: *mut c_void, size: usize, free_type: u32) -> i32;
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

// --- Obscure 2 (Steam, Direct3D 9): original runtime-generated patch set -----
//
// The patch sites and the intended behaviour come from the public community
// fix by Killer-M, but the implementation below is ours: the in-place edits use
// our own instruction sequences, and both code caves are generated at runtime
// into a page obtained with VirtualAlloc. No fixed cave inside the executable
// is used, so the fix no longer depends on a particular padding region being
// writable/executable (the part that is fragile under Proton/Wine).
//
// Every address is an RVA from the module base. The cave code is built after
// the base is known, so it still works if a packer or Wine relocates the image.

const O2_RVA_UNLOCK: usize = 0x001E_E9B1;
const O2_RVA_VFOV: usize = 0x001D_3DA5;
const O2_RVA_HFOV: usize = 0x001D_59B9;
const O2_RVA_HUD: usize = 0x000C_23D2;
const O2_RVA_HFOV_RESUME: usize = 0x001D_59BF;
const O2_RVA_HUD_RESUME: usize = 0x000C_23E2;
const O2_RVA_RENDERER_GLOBAL: usize = 0x002C_3068;
/// The engine's double constant 4/3 (used by the original aspect maths).
const O2_RVA_FOUR_THIRDS: usize = 0x0028_32A0;

const O2_RENDERER_OBJECT: usize = 0x38C;
const O2_FRAME_WIDTH: usize = 0x188;
const O2_FRAME_HEIGHT: usize = 0x18C;

/// `call __ftol` followed by the inset bookkeeping. The call pops the pending
/// inset from the x87 stack and returns the rounded value in EAX. We replace it
/// with `xor eax,eax; fstp st(0)` so the inset is always zero and the internal
/// frame keeps the full back-buffer width.
const O2_UNLOCK_ORIGINAL: &[u8] = &[
    0xE8, 0xDA, 0x4C, 0x02, 0x00, 0x2B, 0x1E, 0x8B, 0x55, 0xE4, 0x2B, 0xD8, 0x8B, 0xCB, 0x89,
    0x4E,
];
const O2_UNLOCK_PATCHED: &[u8] = &[
    0x31, 0xC0, 0xDD, 0xD8, 0x90, 0x2B, 0x1E, 0x8B, 0x55, 0xE4, 0x2B, 0xD8, 0x8B, 0xCB, 0x89,
    0x4E,
];

/// `width / height` followed by the vertical-FOV division. We overwrite the
/// ratio with 0.75 and multiply, which is the same as dividing by 4/3: the
/// vertical FOV is always derived from the 4:3 reference (Hor+).
const O2_VFOV_ORIGINAL: &[u8] = &[
    0xDB, 0x44, 0x24, 0x0C, 0xDA, 0x74, 0x24, 0x10, 0xD9, 0x5C, 0x24, 0x0C, 0xD8, 0x74, 0x24,
    0x0C, 0xD9, 0x5C, 0x24, 0x0C, 0xD9, 0x44, 0x24, 0x0C,
];
const O2_VFOV_PATCHED: &[u8] = &[
    0xC7, 0x44, 0x24, 0x0C, 0x00, 0x00, 0x40, 0x3F, 0xD8, 0x4C, 0x24, 0x0C, 0xD9, 0x5C, 0x24,
    0x0C, 0x90, 0x90, 0x90, 0x90, 0xD9, 0x44, 0x24, 0x0C,
];

/// `fld qword [4:3-independent half-angle]` at the start of the projection
/// builder; the absolute operand is checked separately (it is relocated by the
/// PE loader), while the surrounding bytes are position independent.
const O2_HFOV_HEAD: &[u8] = &[0xDD, 0x05];
const O2_HFOV_TAIL: &[u8] = &[
    0xDC, 0xC9, 0xD9, 0xC9, 0xD9, 0x5C, 0x24, 0x04, 0xD8, 0x4E, 0x10, 0xD9, 0x5C, 0x24, 0x08,
];

/// `fild dword [renderer+0x180]` at the start of the HUD scale calculation.
const O2_HUD_ORIGINAL: &[u8] = &[
    0xDB, 0x80, 0x80, 0x01, 0x00, 0x00, 0x85, 0xC9, 0x79, 0x06,
];

const O2_CAVE_SIZE: usize = 0x1000;
const O2_CAVE_HFOV_OFFSET: usize = 0x000;
const O2_CAVE_HUD_OFFSET: usize = 0x100;
const O2_CAVE_DATA_OFFSET: usize = 0x800;

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;

const O2_STATUS_IDLE: u8 = 0;
const O2_STATUS_APPLIED: u8 = 1;
const O2_STATUS_SIGNATURE: u8 = 2;
const O2_STATUS_ALLOC: u8 = 3;
const O2_STATUS_WRITE: u8 = 4;

static O2_APPLIED: AtomicBool = AtomicBool::new(false);
static O2_LOGGED: AtomicBool = AtomicBool::new(false);
static O2_CAVE: AtomicUsize = AtomicUsize::new(0);
static O2_STATUS: AtomicU8 = AtomicU8::new(O2_STATUS_IDLE);

/// Tiny x86 emitter for the two caves. Labels are resolved against the cave's
/// runtime address, so the generated code never contains a hard-coded VA.
struct CaveCode {
    base: usize,
    bytes: Vec<u8>,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, usize, usize)>,
}

impl CaveCode {
    fn new(base: usize) -> Self {
        CaveCode {
            base,
            bytes: Vec::with_capacity(0x100),
            labels: Vec::new(),
            fixups: Vec::new(),
        }
    }

    fn emit(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    fn emit_u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn label(&mut self) -> usize {
        self.labels.push(None);
        self.labels.len() - 1
    }

    fn bind(&mut self, label: usize) {
        self.labels[label] = Some(self.bytes.len());
    }

    fn jcc_label(&mut self, opcode: u8, label: usize) {
        self.bytes.push(opcode);
        let displacement = self.bytes.len();
        self.bytes.push(0);
        self.fixups.push((displacement, label, 1));
    }

    fn jmp_abs(&mut self, target: usize) {
        self.bytes.push(0xE9);
        let displacement = self.bytes.len();
        self.bytes.extend_from_slice(&[0; 4]);
        let next = self.base as i64 + displacement as i64 + 4;
        let rel = target as i64 - next;
        self.bytes[displacement..displacement + 4]
            .copy_from_slice(&(rel as i32).to_le_bytes());
    }

    fn resolve(&mut self) -> bool {
        for &(displacement, label, size) in &self.fixups {
            let Some(offset) = self.labels.get(label).copied().flatten() else {
                return false;
            };
            let target = self.base as i64 + offset as i64;
            let next = self.base as i64 + displacement as i64 + size as i64;
            let rel = target - next;
            if size == 1 {
                if !(i8::MIN as i64..=i8::MAX as i64).contains(&rel) {
                    return false;
                }
                self.bytes[displacement] = rel as i8 as u8;
            } else {
                if !(i32::MIN as i64..=i32::MAX as i64).contains(&rel) {
                    return false;
                }
                self.bytes[displacement..displacement + 4]
                    .copy_from_slice(&(rel as i32).to_le_bytes());
            }
        }
        true
    }
}

/// Build the horizontal-FOV cave.
///
/// Input is `st(0) = H` (the engine's 4:3 horizontal angle). The cave computes
/// `H' = 2 * atan(tan(H/2) * (width/height) / (4/3))` and returns to the
/// original tail with `st(0) = 0.5`, `st(1) = H'`, exactly the state the
/// original code expects after its `fld 0.5`. The `4/3` factor converts the
/// horizontal half-angle into the vertical one, so the result is a true Hor+
/// projection. A guard falls back to the original (narrow) value when the
/// renderer is not ready or the FOV is still near zero.
fn build_hfov_cave(page: usize, base: usize) -> Option<Vec<u8>> {
    let half = page + O2_CAVE_DATA_OFFSET;
    let four_thirds = page + O2_CAVE_DATA_OFFSET + 8;
    let mut code = CaveCode::new(page + O2_CAVE_HFOV_OFFSET);
    let fallback = code.label();

    // cmp dword [ecx+0xC], 0.25f
    code.emit(&[0x81, 0x79, 0x0C, 0x00, 0x00, 0x80, 0x3E]);
    code.jcc_label(0x72, fallback); // jb

    // mov eax, [renderer-global]; test eax, eax; jz fallback
    code.emit(&[0xA1]);
    code.emit_u32((base + O2_RVA_RENDERER_GLOBAL) as u32);
    code.emit(&[0x85, 0xC0]);
    code.jcc_label(0x74, fallback);

    // mov eax, [eax+0x38C]; test eax, eax; jz fallback
    code.emit(&[0x8B, 0x80]);
    code.emit_u32(O2_RENDERER_OBJECT as u32);
    code.emit(&[0x85, 0xC0]);
    code.jcc_label(0x74, fallback);

    // cmp dword [eax+0x18C], 0; jle fallback
    code.emit(&[0x83, 0xB8]);
    code.emit_u32(O2_FRAME_HEIGHT as u32);
    code.emit(&[0x00]);
    code.jcc_label(0x7E, fallback);

    // H/2, tan(H/2), then remove the 1.0 that fptan pushes.
    code.emit(&[0xDC, 0x0D]);
    code.emit_u32(half as u32);
    code.emit(&[0xD9, 0xF2, 0xDD, 0xD8]);

    // aspect = width / height
    code.emit(&[0xDB, 0x80]);
    code.emit_u32(O2_FRAME_WIDTH as u32);
    code.emit(&[0xDA, 0xB0]);
    code.emit_u32(O2_FRAME_HEIGHT as u32);

    // tan(H/2) * aspect / (4/3) = tan(V/2) * aspect
    code.emit(&[0xDE, 0xC9]);
    code.emit(&[0xD8, 0x35]);
    code.emit_u32(four_thirds as u32);

    // atan(...) * 2 = H'
    code.emit(&[0xD9, 0xE8, 0xD9, 0xF3, 0xD8, 0xC0]);

    // Leave st(0) = 0.5, st(1) = H' for the original tail.
    code.emit(&[0xDD, 0x05]);
    code.emit_u32(half as u32);
    code.jmp_abs(base + O2_RVA_HFOV_RESUME);

    code.bind(fallback);
    code.emit(&[0xDD, 0x05]);
    code.emit_u32(half as u32);
    code.jmp_abs(base + O2_RVA_HFOV_RESUME);

    if !code.resolve() {
        return None;
    }
    Some(code.bytes)
}

/// Build the HUD cave: `height * 4/3`, then jump back to the original
/// `fdiv 640` so the interface keeps its 4:3 reference scale.
fn build_hud_cave(page: usize, base: usize) -> Option<Vec<u8>> {
    let four_thirds = page + O2_CAVE_DATA_OFFSET + 8;
    let mut code = CaveCode::new(page + O2_CAVE_HUD_OFFSET);

    // fild dword [eax+0x18C]
    code.emit(&[0xDB, 0x80]);
    code.emit_u32(O2_FRAME_HEIGHT as u32);
    // fmul dword [4/3]
    code.emit(&[0xD8, 0x0D]);
    code.emit_u32(four_thirds as u32);
    // jmp original `fdiv qword [640.0]`
    code.jmp_abs(base + O2_RVA_HUD_RESUME);

    if !code.resolve() {
        return None;
    }
    Some(code.bytes)
}

/// True when a 32-bit relative jump can reach `target` from `site`.
fn rel32_fits(site: usize, target: usize) -> bool {
    let rel = target as i64 - (site as i64 + 5);
    (i32::MIN as i64..=i32::MAX as i64).contains(&rel)
}

/// Allocate one executable page within +/-2 GiB of the patch sites.
unsafe fn allocate_o2_cave(base: usize) -> Option<usize> {
    // Try a range that is normally free in both Windows and Wine. The exact
    // address does not matter as long as every rel32 jump can reach it.
    for step in 0..32usize {
        let hint = 0x6000_0000usize + step * 0x0100_0000;
        let p = VirtualAlloc(
            hint as *mut c_void,
            O2_CAVE_SIZE,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        );
        if !p.is_null() {
            let cave = p as usize;
            if rel32_fits(base + O2_RVA_HFOV, cave + O2_CAVE_HFOV_OFFSET)
                && rel32_fits(base + O2_RVA_HUD, cave + O2_CAVE_HUD_OFFSET)
            {
                return Some(cave);
            }
            VirtualFree(p, 0, MEM_RELEASE);
        }
    }

    // Last resort: let the system choose, then keep it only when it is reachable.
    let p = VirtualAlloc(
        std::ptr::null_mut(),
        O2_CAVE_SIZE,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_EXECUTE_READWRITE,
    );
    if p.is_null() {
        return None;
    }
    let cave = p as usize;
    if rel32_fits(base + O2_RVA_HFOV, cave + O2_CAVE_HFOV_OFFSET)
        && rel32_fits(base + O2_RVA_HUD, cave + O2_CAVE_HUD_OFFSET)
    {
        Some(cave)
    } else {
        VirtualFree(p, 0, MEM_RELEASE);
        None
    }
}

unsafe fn read_u32(addr: usize) -> u32 {
    *(addr as *const u32)
}

unsafe fn jump_target(addr: usize) -> Option<usize> {
    if *(addr as *const u8) != 0xE9 {
        return None;
    }
    let rel = read_u32(addr + 1) as i32 as i64;
    Some((addr as i64 + 5 + rel) as usize)
}

unsafe fn write_cave(cave: usize, bytes: &[u8]) {
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), cave as *mut u8, bytes.len());
    FlushInstructionCache(GetCurrentProcess(), cave as *const c_void, bytes.len());
}

/// Apply the original Obscure 2 implementation. Returns `true` once the whole
/// patch set is in place. Nothing is written unless all four sites are the
/// expected bytes (or already our patched form), so an unknown build is left
/// untouched and the caller falls back to the Direct3D 9 hook.
unsafe fn apply_obscure2_fix(base: usize) -> bool {
    if base == 0 {
        O2_STATUS.store(O2_STATUS_SIGNATURE, Ordering::Relaxed);
        return false;
    }

    let unlock = base + O2_RVA_UNLOCK;
    let vfov = base + O2_RVA_VFOV;
    let hfov = base + O2_RVA_HFOV;
    let hud = base + O2_RVA_HUD;
    let cave = O2_CAVE.load(Ordering::Relaxed);

    let unlock_ok =
        bytes_equal(unlock, O2_UNLOCK_ORIGINAL) || bytes_equal(unlock, O2_UNLOCK_PATCHED);
    let vfov_ok = bytes_equal(vfov, O2_VFOV_ORIGINAL) || bytes_equal(vfov, O2_VFOV_PATCHED);

    let hfov_original = bytes_equal(hfov, O2_HFOV_HEAD)
        && read_u32(hfov + 2) as usize == base + O2_RVA_FOUR_THIRDS
        && bytes_equal(hfov + 6, O2_HFOV_TAIL);
    let hfov_patched = cave != 0
        && *(hfov as *const u8) == 0xE9
        && *((hfov + 5) as *const u8) == 0x90
        && jump_target(hfov) == Some(cave + O2_CAVE_HFOV_OFFSET);

    let hud_original = bytes_equal(hud, O2_HUD_ORIGINAL);
    let hud_patched = cave != 0
        && *(hud as *const u8) == 0xE9
        && *((hud + 5) as *const u8) == 0x90
        && jump_target(hud) == Some(cave + O2_CAVE_HUD_OFFSET);

    if !unlock_ok || !vfov_ok || !(hfov_original || hfov_patched) || !(hud_original || hud_patched)
    {
        O2_STATUS.store(O2_STATUS_SIGNATURE, Ordering::Relaxed);
        return false;
    }

    let unlock_done = bytes_equal(unlock, O2_UNLOCK_PATCHED);
    let vfov_done = bytes_equal(vfov, O2_VFOV_PATCHED);
    if unlock_done && vfov_done && hfov_patched && hud_patched {
        O2_STATUS.store(O2_STATUS_APPLIED, Ordering::Relaxed);
        O2_APPLIED.store(true, Ordering::Release);
        return true;
    }

    let cave = if cave != 0 {
        cave
    } else {
        let Some(cave) = allocate_o2_cave(base) else {
            O2_STATUS.store(O2_STATUS_ALLOC, Ordering::Relaxed);
            return false;
        };
        O2_CAVE.store(cave, Ordering::Relaxed);
        cave
    };

    let Some(hfov_code) = build_hfov_cave(cave, base) else {
        O2_STATUS.store(O2_STATUS_WRITE, Ordering::Relaxed);
        return false;
    };
    let Some(hud_code) = build_hud_cave(cave, base) else {
        O2_STATUS.store(O2_STATUS_WRITE, Ordering::Relaxed);
        return false;
    };
    if hfov_code.len() > O2_CAVE_HUD_OFFSET
        || hud_code.len() > O2_CAVE_DATA_OFFSET - O2_CAVE_HUD_OFFSET
    {
        O2_STATUS.store(O2_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }

    write_cave(cave + O2_CAVE_HFOV_OFFSET, &hfov_code);
    write_cave(cave + O2_CAVE_HUD_OFFSET, &hud_code);
    let half = 0.5f64.to_bits();
    let four_thirds = 4.0f32 / 3.0f32;
    std::ptr::write_unaligned(
        (cave + O2_CAVE_DATA_OFFSET) as *mut u64,
        half,
    );
    std::ptr::write_unaligned(
        (cave + O2_CAVE_DATA_OFFSET + 8) as *mut f32,
        four_thirds,
    );
    FlushInstructionCache(
        GetCurrentProcess(),
        (cave + O2_CAVE_DATA_OFFSET) as *const c_void,
        12,
    );

    let mut hfov_patch = [0u8; 6];
    hfov_patch[0] = 0xE9;
    hfov_patch[5] = 0x90;
    let rel = cave as i64 + O2_CAVE_HFOV_OFFSET as i64 - (hfov as i64 + 5);
    hfov_patch[1..5].copy_from_slice(&(rel as i32).to_le_bytes());

    let mut hud_patch = [0u8; 6];
    hud_patch[0] = 0xE9;
    hud_patch[5] = 0x90;
    let rel = cave as i64 + O2_CAVE_HUD_OFFSET as i64 - (hud as i64 + 5);
    hud_patch[1..5].copy_from_slice(&(rel as i32).to_le_bytes());

    if !unlock_done && !write_code(unlock, O2_UNLOCK_PATCHED) {
        O2_STATUS.store(O2_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }
    if !vfov_done && !write_code(vfov, O2_VFOV_PATCHED) {
        O2_STATUS.store(O2_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }
    if !hfov_patched && !write_code(hfov, &hfov_patch) {
        O2_STATUS.store(O2_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }
    if !hud_patched && !write_code(hud, &hud_patch) {
        O2_STATUS.store(O2_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }

    O2_STATUS.store(O2_STATUS_APPLIED, Ordering::Relaxed);
    O2_APPLIED.store(true, Ordering::Release);
    true
}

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

    // Obscure 2 has its own original implementation: it is base-relative and
    // builds the caves at runtime, so it does not depend on the fixed image
    // base or on executable padding.
    if game == super::Game::Obscure2 {
        if apply_obscure2_fix(base) {
            ENGINE_APPLIED.store(true, Ordering::Release);
            return true;
        }
        ENGINE_FAILED.store(true, Ordering::Relaxed);
        return false;
    }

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
    if O2_APPLIED.load(Ordering::Acquire) {
        if O2_LOGGED.swap(true, Ordering::SeqCst) {
            return;
        }
        let cave = O2_CAVE.load(Ordering::Relaxed);
        ctx.log_line(format!(
            "widescreen: engine Hor+ patch applied (Steam (Obscure 2); VFOV 4:3, wide HFOV/culling, HUD scale; original implementation, runtime cave 0x{cave:08X})"
        ));
    } else if ENGINE_APPLIED.load(Ordering::Acquire) {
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
        let reason = match O2_STATUS.load(Ordering::Relaxed) {
            O2_STATUS_SIGNATURE => "unrecognised build",
            O2_STATUS_ALLOC => "no executable cave near the module",
            O2_STATUS_WRITE => "could not write the patch",
            _ => "unknown build",
        };
        ctx.log_line(format!(
            "widescreen: engine patch not applied ({reason}); trying the Direct3D9 hook (Direct3D 8 builds need the d3d8to9 wrapper)"
        ));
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
