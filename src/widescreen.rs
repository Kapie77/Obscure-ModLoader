//! Optional Hor+ widescreen fix.
//!
//! The engine builds its own projection matrices (there is no D3DX import), so
//! the aspect ratio is baked into the game code. Changing the resolution in
//! `video_cfg.dat` / `options.xml` alone only stretches the image: the 3D scene
//! keeps the original field of view.
//!
//! The engine is patched in memory when the build is recognised
//! ([`apply_engine_fix`]): Obscure 1 (Steam and the R.G. Mechanics/GOG retail
//! executable) gets a real Hor+ camera, and Obscure 2 gets the same for the
//! Steam build and a square-pixel fix for the anamorphic retail build.
//!
//! Builds without an engine profile fall back to a COM-level projection hook:
//!
//! 1. the main module's IAT entry for `d3d9.dll!Direct3DCreate9` (Direct3D 9
//!    builds, and Direct3D 8 builds running through the `d3d8to9` wrapper);
//! 2. `d3d8.dll!Direct3DCreate8` patched in place on native Direct3D 8 builds.
//!    The import table cannot be used there because a packer such as StarForce
//!    rebuilds it and strips the name table (the PC demo does this);
//! 3. `IDirect3D9::CreateDevice` / `IDirect3D8::CreateDevice` on the returned
//!    object, to get the device;
//! 4. `SetTransform` on the device vtable;
//! 5. `SetViewport` to widen the pillarboxed 3D viewport.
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
//! view. The engine patches also fix the culling frustum, which is why they are
//! preferred. On the Direct3D 8 Obscure 1 builds the inline hook is installed
//! even when an engine patch matched, because the retail aspect refresh needs
//! the device; the projection hook itself then stays inactive.
//!
//! The Obscure 2 retail build is anamorphic: it always renders with a 4:3
//! horizontal/vertical ratio and stretches that frame to the back buffer. Its
//! engine patch only repoints the numerator of the projection's horizontal
//! scale to a runtime float, `(height/width) * 4/3`, so the frame reaches the
//! back buffer with square pixels; the vertical FOV is untouched and the 2D
//! layers and Bink videos keep their original behaviour.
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

// Direct3D 8 uses an older device interface: the same COM rules, but the
// indices are smaller (seven methods were added in Direct3D 9 before
// `SetTransform`). Used for the Direct3D 8 retail builds and for the Obscure 1
// demo, whose code is packed and has no engine patch set.
/// `IDirect3D8` vtable index of `CreateDevice`.
///
/// The Microsoft `d3d8.dll` thunk (10.0.19041) has one extra method between
/// `GetDeviceCaps` (index 13) and `CreateDevice`, so the real call lands on
/// slot 15.  Verified against the shipped library: slot 14 takes a single
/// argument (`ret 8`), slot 15 takes seven dwords (`ret 0x1c`) and validates
/// `D3DPRESENT_PARAMETERS`.  The game itself calls `[vtable+0x3C]` to create
/// the device (`OBSCURE2.exe` at `0x5CD2A4`).
const IDX_CREATE_DEVICE8: usize = 15;
/// `IDirect3DDevice8` vtable index of `SetTransform`.
const IDX_SET_TRANSFORM8: usize = 37;
/// `IDirect3DDevice8` vtable index of `GetTransform`.
const IDX_GET_TRANSFORM8: usize = 38;
/// `IDirect3DDevice8` vtable index of `SetViewport`.
const IDX_SET_VIEWPORT8: usize = 40;
/// `IDirect3DDevice8` vtable index of `GetViewport`.
const IDX_GET_VIEWPORT8: usize = 41;

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HModule;
    fn GetProcAddress(module: HModule, name: *const u8) -> *mut c_void;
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

/// Direct3D 8 counterparts, installed when the module imports `d3d8.dll`.
static REAL_CREATE8: AtomicUsize = AtomicUsize::new(0);
static REAL_CREATE_DEVICE8: AtomicUsize = AtomicUsize::new(0);
static REAL_SET_TRANSFORM8: AtomicUsize = AtomicUsize::new(0);
static REAL_SET_VIEWPORT8: AtomicUsize = AtomicUsize::new(0);
/// `true` when the hook is the Direct3D 8 variant (only for the log).
static D3D8_ACTIVE: AtomicBool = AtomicBool::new(false);
static CREATE8_LOGGED: AtomicBool = AtomicBool::new(false);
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
// The patch sites and the intended behaviour come from the public community fix
// by Killer-M ("Obscure widescreen / multimonitor FOV fix"). The implementation
// below is ours: the in-place edits are our own instruction sequences, the code
// caves are generated at startup into a VirtualAlloc page, and every address is
// an RVA from the module base. Nothing is written into executable padding.
//
// 1. unlock the internal frame rectangle so the 3D frame is the full back
//    buffer instead of a centered 4:3 one (Steam build);
// 2. pin the vertical FOV to the 4:3 reference (Hor+);
// 3. recompute the horizontal FOV from the real aspect - this value also feeds
//    the culling frustum, so props in the side bands are no longer culled;
// 4. keep 4:3 FMVs at 4:3 so prerendered video is not stretched; the Steam
//    startup splash (`mrs.bik`) fills the unlocked 16:9 screen instead of
//    staying in the engine's 4:3-frame 16:9 band.
//
// The Steam build (Direct3D 9) and the retail executable (R.G. Mechanics / GOG,
// Direct3D 8) each have their own verified site list. Every site is checked
// byte-for-byte before anything is written, so an unknown/relocated build
// simply falls back to the Direct3D 9 hook (or stays untouched, for a Direct3D
// 8 build without the wrapper).

// Every address below is an RVA from the module base. The original bytes are
// used only to recognise a known build; the patched bytes are our own forms.

// Steam build (Direct3D 9).
const O1_STEAM_RVA_UNLOCK: usize = 0x001A_B493;
const O1_STEAM_RVA_VFOV: usize = 0x0019_4A55;
const O1_STEAM_RVA_HFOV: usize = 0x0019_0A69;
const O1_STEAM_RVA_HFOV_RESUME: usize = 0x0019_0A6F;
const O1_STEAM_RVA_FMV: usize = 0x0015_08D3;
const O1_STEAM_RVA_FMV_RESUME: usize = 0x0015_08D8;
const O1_STEAM_RVA_RENDERER_GLOBAL: usize = 0x002A_B890;
const O1_STEAM_FRAME_WIDTH: usize = 0x188;
const O1_STEAM_FRAME_HEIGHT: usize = 0x18C;

// Retail build (R.G. Mechanics / GOG, Direct3D 8).
const O1_RETAIL_RVA_VFOV: usize = 0x0016_9038;
const O1_RETAIL_RVA_HFOV: usize = 0x0016_2FB8;
const O1_RETAIL_RVA_HFOV_RESUME: usize = 0x0016_2FBE;
const O1_RETAIL_RVA_FMV: usize = 0x0012_A22F;
const O1_RETAIL_RVA_FMV_RESUME: usize = 0x0012_A235;
const O1_RETAIL_RVA_RENDERER_GLOBAL: usize = 0x0020_95E8;
const O1_RETAIL_FRAME_WIDTH: usize = 0x180;
const O1_RETAIL_FRAME_HEIGHT: usize = 0x184;

/// `cmp [edi+0x298], ebp; je` (Steam). The branch is the full-width frame
/// rectangle, so making the comparison always equal keeps it. `cmp ebp, ebp`
/// is position independent and needs no branch rewrite.
const O1_STEAM_UNLOCK_ORIGINAL: &[u8] = &[0x39, 0xAF, 0x98, 0x02, 0x00, 0x00];
const O1_STEAM_UNLOCK_PATCHED: &[u8] = &[0x39, 0xED, 0x90, 0x90, 0x90, 0x90];

/// `width / height` then divide (Steam). We replace the ratio with `0.75` and
/// multiply, which is the same as dividing by 4/3 (vertical FOV pinned).
const O1_STEAM_VFOV_ORIGINAL: &[u8] = &[
    0xDB, 0x44, 0x24, 0x0C, 0xDA, 0x74, 0x24, 0x10, 0xD9, 0x5C, 0x24, 0x0C, 0xD8, 0x74, 0x24, 0x0C,
    0xD9, 0x5C, 0x24, 0x0C,
];
const O1_STEAM_VFOV_PATCHED: &[u8] = &[
    0xC7, 0x44, 0x24, 0x0C, 0x00, 0x00, 0x40, 0x3F, 0xD8, 0x4C, 0x24, 0x0C, 0xD9, 0x5C, 0x24, 0x0C,
    0x90, 0x90, 0x90, 0x90,
];
const O1_STEAM_HFOV_ORIGINAL: &[u8] = &[0xDD, 0x05, 0x40, 0x26, 0x64, 0x00];
const O1_STEAM_FMV_ORIGINAL: &[u8] = &[0x50, 0x6A, 0x00, 0x8B, 0xCF];

/// `width / height` then divide (retail). `fmul dword [0.75]` plus NOPs keeps
/// the same length and pins the vertical FOV without writing into padding.
const O1_RETAIL_VFOV_ORIGINAL: &[u8] = &[
    0xDB, 0x44, 0x24, 0x08, 0xDA, 0x74, 0x24, 0x0C, 0xDE, 0xF9,
];
const O1_RETAIL_HFOV_ORIGINAL: &[u8] = &[0xD8, 0x0D, 0xD0, 0x13, 0x5D, 0x00];
const O1_RETAIL_FMV_ORIGINAL: &[u8] = &[0xFF, 0x95, 0xB8, 0x00, 0x00, 0x00];

// Cave layout inside the runtime page: HFOV code, FMV code, then constants.
const O1_CAVE_SIZE: usize = 0x1000;
const O1_CAVE_HFOV_OFFSET: usize = 0x000;
const O1_CAVE_FMV_OFFSET: usize = 0x100;
const O1_CAVE_DATA_OFFSET: usize = 0x800;
/// f64 0.5 (Steam HFOV tail).
const O1_DATA_HALF_F64: usize = 0x800;
/// f32 0.75 (vertical-FOV factor, retail VFOV site and both HFOV caves).
const O1_DATA_THREE_QUARTERS: usize = 0x808;
/// f32 4/3 (FMV width from the 4:3 height).
const O1_DATA_FOUR_THIRDS: usize = 0x80C;
/// f32 0.5 (retail HFOV fallback and FMV centering).
const O1_DATA_HALF_F32: usize = 0x810;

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

// ---------------------------------------------------------------------------
// Obscure 2 retail (original 2007 disc, R.G. Mechanics re-release): one
// perspective builder shared by the whole renderer.
// ---------------------------------------------------------------------------
//
// `0x5B1ED0` builds the projection matrix: `m[0] = 1 / tan(hfov/2)` and
// `m[5] = 1 / tan(vfov/2)`, both through `fdivr dword ptr [0x6326F8]` (1.0).
// The camera keeps `tan(vfov/2) = tan(hfov/2) * 0.75` - a hard-coded 4:3 frame -
// so `m[0]/m[5]` is always 0.75 and the 4:3 image is stretched to the back
// buffer. Pointing the numerator of `m[0]` at our own float and keeping it at
// `height/width * 4/3` makes `m[0] = m[5] / aspect`: the vertical FOV is
// untouched, the horizontal FOV covers the real screen and pixels stay square.
const O2_RETAIL_RVA_PROJ: usize = 0x001B_1ED0;
/// `fdivr dword ptr [0x6326F8]` that produces the horizontal scale.
const O2_RETAIL_RVA_M0_NUM: usize = 0x001B_1F7E;

const O2_RETAIL_PROJ_SIGNATURE: &[u8] = &[
    0x83, 0xEC, 0x08, // sub esp, 8
    0xD9, 0x41, 0x0C, // fld dword ptr [ecx + 0xc]      (horizontal FOV)
    0x33, 0xC0, // xor eax, eax
    0xD8, 0x0D, 0x1C, 0x27, 0x63, 0x00, // fmul dword ptr [0x63271c] (0.5)
    0xD9, 0x41, 0x10, // fld dword ptr [ecx + 0x10]     (vertical FOV)
    0xD8, 0x0D, 0x1C, 0x27, 0x63, 0x00, // fmul dword ptr [0x63271c] (0.5)
    0xD9, 0x5C, 0x24, 0x04, // fstp dword ptr [esp + 4]
];
const O2_RETAIL_M0_ORIGINAL: &[u8] = &[0xD8, 0x3D, 0xF8, 0x26, 0x63, 0x00];
/// `fstp dword ptr [ecx + 0x8c]` (the horizontal scale) - present exactly once
/// in the executable, which makes the builder unambiguous.
const O2_RETAIL_M0_STORE: &[u8] = &[0xD9, 0x99, 0x8C, 0x00, 0x00, 0x00];
/// Offset inside the cave page of the single precision aspect factor.
const O2_RETAIL_CAVE_ASPECT: usize = 0x800;

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;

const ENGINE_STATUS_IDLE: u8 = 0;
const ENGINE_STATUS_APPLIED: u8 = 1;
const ENGINE_STATUS_SIGNATURE: u8 = 2;
const ENGINE_STATUS_ALLOC: u8 = 3;
const ENGINE_STATUS_WRITE: u8 = 4;

const ENGINE_KIND_NONE: u8 = 0;
const ENGINE_KIND_O1_STEAM: u8 = 1;
const ENGINE_KIND_O1_RETAIL: u8 = 2;
const ENGINE_KIND_O2_STEAM: u8 = 3;
const ENGINE_KIND_O2_RETAIL: u8 = 4;

/// Set once an engine patch set is in place (the D3D hook is then skipped).
static ENGINE_APPLIED: AtomicBool = AtomicBool::new(false);
/// Set when the engine patch could not be applied (unknown build, allocation
/// failure or a failed write).
static ENGINE_FAILED: AtomicBool = AtomicBool::new(false);
static ENGINE_LOGGED: AtomicBool = AtomicBool::new(false);
static ENGINE_FAIL_LOGGED: AtomicBool = AtomicBool::new(false);
/// Which build was patched, for the loader log.
static ENGINE_KIND: AtomicU8 = AtomicU8::new(ENGINE_KIND_NONE);
/// Runtime cave page used by the active build.
static ENGINE_CAVE: AtomicUsize = AtomicUsize::new(0);
static ENGINE_STATUS: AtomicU8 = AtomicU8::new(ENGINE_STATUS_IDLE);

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

/// Build the Obscure 1 horizontal-FOV cave for the selected build.
///
/// Steam: input `st(0) = H`, returns `st(0) = 0.5, st(1) = H'`, the state the
/// original `fld 0.5` left for its tail.
/// Retail: input `st(0) = H`, returns `st(0) = H'/2`, the value the original
/// `fmul 0.5` left for the rest of the projection builder.
///
/// `H' = 2 * atan(tan(H/2) * 0.75 * width/height)` is a true Hor+ angle. When
/// the camera is not ready yet the cave reproduces the original narrow value.
fn build_o1_hfov_cave(page: usize, base: usize, steam: bool) -> Option<Vec<u8>> {
    let half_f64 = page + O1_DATA_HALF_F64;
    let three_quarters = page + O1_DATA_THREE_QUARTERS;
    let half_f32 = page + O1_DATA_HALF_F32;
    let (renderer, width, height, resume) = if steam {
        (
            O1_STEAM_RVA_RENDERER_GLOBAL,
            O1_STEAM_FRAME_WIDTH,
            O1_STEAM_FRAME_HEIGHT,
            O1_STEAM_RVA_HFOV_RESUME,
        )
    } else {
        (
            O1_RETAIL_RVA_RENDERER_GLOBAL,
            O1_RETAIL_FRAME_WIDTH,
            O1_RETAIL_FRAME_HEIGHT,
            O1_RETAIL_RVA_HFOV_RESUME,
        )
    };
    let mut code = CaveCode::new(page + O1_CAVE_HFOV_OFFSET);
    let fallback = code.label();

    // if [ecx+0xC] < 0.3f the engine has not built the camera yet
    code.emit(&[0x81, 0x79, 0x0C, 0x9A, 0x99, 0x99, 0x3E]);
    code.jcc_label(0x7C, fallback); // jl

    // mov eax, [renderer]; test eax, eax; jz fallback
    code.emit(&[0xA1]);
    code.emit_u32((base + renderer) as u32);
    code.emit(&[0x85, 0xC0]);
    code.jcc_label(0x74, fallback);

    // cmp dword [eax+height], 0; jle fallback
    code.emit(&[0x83, 0xB8]);
    code.emit_u32(height as u32);
    code.emit(&[0x00]);
    code.jcc_label(0x7E, fallback);

    // tan(H/2): multiply by 0.5, then drop the 1.0 pushed by fptan
    if steam {
        code.emit(&[0xDC, 0x0D]);
        code.emit_u32(half_f64 as u32);
    } else {
        code.emit(&[0xD8, 0x0D]);
        code.emit_u32(half_f32 as u32);
    }
    code.emit(&[0xD9, 0xF2, 0xDD, 0xD8]);

    // * 0.75 = tan(V/2)
    code.emit(&[0xD8, 0x0D]);
    code.emit_u32(three_quarters as u32);

    // aspect = width / height; tan(V/2) * aspect = tan(H'/2)
    code.emit(&[0xDB, 0x80]);
    code.emit_u32(width as u32);
    code.emit(&[0xDA, 0xB0]);
    code.emit_u32(height as u32);
    code.emit(&[0xDE, 0xC9]);

    // H'/2 = atan(...)
    code.emit(&[0xD9, 0xE8, 0xD9, 0xF3]);
    if steam {
        // H' = 2 * H'/2, then leave 0.5 on top for the original tail
        code.emit(&[0xD8, 0xC0]);
        code.emit(&[0xDD, 0x05]);
        code.emit_u32(half_f64 as u32);
    }
    code.jmp_abs(base + resume);

    code.bind(fallback);
    if steam {
        code.emit(&[0xDD, 0x05]);
        code.emit_u32(half_f64 as u32);
    } else {
        code.emit(&[0xD8, 0x0D]);
        code.emit_u32(half_f32 as u32);
    }
    code.jmp_abs(base + resume);

    if !code.resolve() {
        return None;
    }
    Some(code.bytes)
}

/// Build the Obscure 1 FMV cave. The engine passes a full-screen
/// left/top/right/bottom rectangle to the video blit; the cave shrinks 4:3
/// videos to a centred 4:3 one: `W' = height * 4/3`,
/// `left = (right - W') / 2`, `right = left + W'` (the original left is 0, so
/// the right edge is also the frame width).
///
/// On the Steam build the engine gives movies marked `[esi+4] == 0x3c`
/// (the startup logo splash) a centred 16:9 band inside the original 4:3
/// frame. Once the frame is unlocked to the full 16:9 back buffer that band is
/// the whole screen, so the cave widens that case to `(0, 0, right, bottom)`
/// instead of pillarboxing it; the source proportions stay the same.
fn build_o1_fmv_cave(page: usize, base: usize, steam: bool) -> Option<Vec<u8>> {
    let four_thirds = page + O1_DATA_FOUR_THIRDS;
    let half = page + O1_DATA_HALF_F32;
    let mut code = CaveCode::new(page + O1_CAVE_FMV_OFFSET);

    if steam {
        // Repeat the three instructions replaced at the call site.
        code.emit(&[0x50, 0x6A, 0x00, 0x8B, 0xCF]);

        // cmp dword [esi+4], 0x3c; jne shrink
        let shrink = code.label();
        code.emit(&[0x83, 0x7E, 0x04, 0x3C]);
        code.jcc_label(0x75, shrink);

        // Full-frame 16:9 class: top was h/8 and bottom was 7h/8, so
        // top + bottom = h. Clear top and add it to bottom.
        code.emit(&[0x8B, 0x44, 0x24, 0x04]); // mov eax, [esp+4] (top)
        code.emit(&[0xC7, 0x44, 0x24, 0x04, 0x00, 0x00, 0x00, 0x00]); // top = 0
        code.emit(&[0x01, 0x44, 0x24, 0x0C]); // add [esp+0xC], eax
        code.jmp_abs(base + O1_STEAM_RVA_FMV_RESUME);

        code.bind(shrink);
    }

    // W' = (bottom - top) * 4/3
    code.emit(&[0xDB, 0x44, 0x24, 0x0C]); // fild dword [esp+0xC]
    code.emit(&[0xDA, 0x64, 0x24, 0x04]); // fisub dword [esp+4]
    code.emit(&[0xD8, 0x0D]);
    code.emit_u32(four_thirds as u32);

    // keep a copy of W'
    code.emit(&[0xD9, 0xC0]); // fld st(0)

    // left = (right - W') / 2, right = left + W'. The rectangle uses
    // left/top/right/bottom, so the first and third slots are the x edges.
    code.emit(&[0xDA, 0x6C, 0x24, 0x08]); // fisubr dword [esp+8]
    code.emit(&[0xD8, 0x0D]);
    code.emit_u32(half as u32);
    code.emit(&[0xDB, 0x14, 0x24]); // fist dword [esp] -> left
    code.emit(&[0xDE, 0xC1]); // faddp st(1), st(0) -> right
    code.emit(&[0xDB, 0x5C, 0x24, 0x08]); // fistp dword [esp+8] -> right

    if steam {
        code.jmp_abs(base + O1_STEAM_RVA_FMV_RESUME);
    } else {
        // The 6-byte site was the call itself, so the cave performs it.
        code.emit(&[0xFF, 0x95, 0xB8, 0x00, 0x00, 0x00]); // call [ebp+0xB8]
        code.jmp_abs(base + O1_RETAIL_RVA_FMV_RESUME);
    }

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

/// Allocate one executable page within +/-2 GiB of every anchor. Each anchor is
/// `(site, offset)` and must be reachable from the corresponding cave entry.
unsafe fn allocate_cave(size: usize, anchors: &[(usize, usize)]) -> Option<usize> {
    // Try a range that is normally free in both Windows and Wine. The exact
    // address does not matter as long as every rel32 jump can reach it.
    for step in 0..32usize {
        let hint = 0x6000_0000usize + step * 0x0100_0000;
        let p = VirtualAlloc(
            hint as *mut c_void,
            size,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        );
        if !p.is_null() {
            let cave = p as usize;
            if anchors.iter().all(|&(site, off)| rel32_fits(site, cave + off)) {
                return Some(cave);
            }
            VirtualFree(p, 0, MEM_RELEASE);
        }
    }

    // Last resort: let the system choose, then keep it only when it is reachable.
    let p = VirtualAlloc(
        std::ptr::null_mut(),
        size,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_EXECUTE_READWRITE,
    );
    if p.is_null() {
        return None;
    }
    let cave = p as usize;
    if anchors.iter().all(|&(site, off)| rel32_fits(site, cave + off)) {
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
/// Obscure 2 Steam build. Returns `false` both when the running executable is
/// not this build (`ENGINE_STATUS_SIGNATURE`) and when a matched build could
/// not be patched (`ENGINE_STATUS_ALLOC` / `ENGINE_STATUS_WRITE`); the status
/// is how the caller tells the two cases apart.
unsafe fn apply_obscure2_steam(base: usize) -> bool {
    if base == 0 {
        ENGINE_STATUS.store(ENGINE_STATUS_SIGNATURE, Ordering::Relaxed);
        return false;
    }

    let unlock = base + O2_RVA_UNLOCK;
    let vfov = base + O2_RVA_VFOV;
    let hfov = base + O2_RVA_HFOV;
    let hud = base + O2_RVA_HUD;
    let cave = ENGINE_CAVE.load(Ordering::Relaxed);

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
        ENGINE_STATUS.store(ENGINE_STATUS_SIGNATURE, Ordering::Relaxed);
        return false;
    }

    let unlock_done = bytes_equal(unlock, O2_UNLOCK_PATCHED);
    let vfov_done = bytes_equal(vfov, O2_VFOV_PATCHED);
    if unlock_done && vfov_done && hfov_patched && hud_patched {
        ENGINE_STATUS.store(ENGINE_STATUS_APPLIED, Ordering::Relaxed);
        ENGINE_KIND.store(ENGINE_KIND_O2_STEAM, Ordering::Relaxed);
        ENGINE_CAVE.store(cave, Ordering::Relaxed);
        return true;
    }

    let cave = if cave != 0 {
        cave
    } else {
        let Some(cave) = allocate_cave(
            O2_CAVE_SIZE,
            &[
                (base + O2_RVA_HFOV, O2_CAVE_HFOV_OFFSET),
                (base + O2_RVA_HUD, O2_CAVE_HUD_OFFSET),
            ],
        ) else {
            ENGINE_STATUS.store(ENGINE_STATUS_ALLOC, Ordering::Relaxed);
            return false;
        };
        ENGINE_CAVE.store(cave, Ordering::Relaxed);
        cave
    };

    let Some(hfov_code) = build_hfov_cave(cave, base) else {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return false;
    };
    let Some(hud_code) = build_hud_cave(cave, base) else {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return false;
    };
    if hfov_code.len() > O2_CAVE_HUD_OFFSET
        || hud_code.len() > O2_CAVE_DATA_OFFSET - O2_CAVE_HUD_OFFSET
    {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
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
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }
    if !vfov_done && !write_code(vfov, O2_VFOV_PATCHED) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }
    if !hfov_patched && !write_code(hfov, &hfov_patch) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }
    if !hud_patched && !write_code(hud, &hud_patch) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }

    ENGINE_STATUS.store(ENGINE_STATUS_APPLIED, Ordering::Relaxed);
    ENGINE_KIND.store(ENGINE_KIND_O2_STEAM, Ordering::Relaxed);
    ENGINE_CAVE.store(cave, Ordering::Relaxed);
    true
}

/// Keep the cached aspect factor of the Obscure 2 retail patch in sync with the
/// real back buffer. The builder reads it every time it rebuilds the matrix, so
/// writing it here also covers a resolution change that recreates the device.
unsafe fn refresh_o2_retail_aspect() {
    if ENGINE_KIND.load(Ordering::Relaxed) != ENGINE_KIND_O2_RETAIL {
        return;
    }
    let cave = ENGINE_CAVE.load(Ordering::Relaxed);
    if cave == 0 {
        return;
    }
    let packed = BACK_BUFFER.load(Ordering::Relaxed);
    let width = packed >> 16;
    let height = packed & 0xFFFF;
    // tan(v/2) = tan(h/2) * 3/4 is baked into the camera, so the horizontal
    // scale has to be multiplied by (height/width) * 4/3 to end up with
    // m[0] = m[5] / aspect. Without a known back buffer the factor stays 1.
    let factor = if width > 0 && height > 0 {
        (height as f32 / width as f32) * (4.0 / 3.0)
    } else {
        1.0
    };
    std::ptr::write_unaligned((cave + O2_RETAIL_CAVE_ASPECT) as *mut f32, factor);
}

/// Obscure 2 retail (original disc / R.G. Mechanics): repoint the numerator of
/// the horizontal projection scale at our own constant. Only the camera
/// projection changes; the 2D/HUD path and the 16:9 Bink videos are untouched.
unsafe fn apply_obscure2_retail(base: usize) -> bool {
    if base == 0 {
        ENGINE_STATUS.store(ENGINE_STATUS_SIGNATURE, Ordering::Relaxed);
        return false;
    }

    let proj = base + O2_RETAIL_RVA_PROJ;
    let m0 = base + O2_RETAIL_RVA_M0_NUM;
    let cave = ENGINE_CAVE.load(Ordering::Relaxed);

    // The builder must be the expected one and the horizontal store must exist
    // right where the disassembly puts it; together they identify the build.
    let signature_ok = bytes_equal(proj, O2_RETAIL_PROJ_SIGNATURE)
        && bytes_equal(m0 + 6, O2_RETAIL_M0_STORE);

    let m0_original = bytes_equal(m0, O2_RETAIL_M0_ORIGINAL);
    let m0_patched = cave != 0
        && bytes_equal(m0, &[0xD8, 0x3D])
        && read_u32(m0 + 2) as usize == cave + O2_RETAIL_CAVE_ASPECT;

    if !signature_ok || !(m0_original || m0_patched) {
        ENGINE_STATUS.store(ENGINE_STATUS_SIGNATURE, Ordering::Relaxed);
        return false;
    }

    if m0_patched {
        ENGINE_STATUS.store(ENGINE_STATUS_APPLIED, Ordering::Relaxed);
        ENGINE_KIND.store(ENGINE_KIND_O2_RETAIL, Ordering::Relaxed);
        ENGINE_CAVE.store(cave, Ordering::Relaxed);
        install();
        refresh_o2_retail_aspect();
        return true;
    }

    let cave = if cave != 0 {
        cave
    } else {
        // The instruction carries an absolute operand, so the page only has to
        // be a valid 32-bit address - no rel32 reachability constraint.
        let Some(cave) = allocate_cave(O2_CAVE_SIZE, &[]) else {
            ENGINE_STATUS.store(ENGINE_STATUS_ALLOC, Ordering::Relaxed);
            return false;
        };
        ENGINE_CAVE.store(cave, Ordering::Relaxed);
        cave
    };

    std::ptr::write_unaligned((cave + O2_RETAIL_CAVE_ASPECT) as *mut f32, 1.0f32);

    let mut patch = [0u8; 6];
    patch[0] = 0xD8;
    patch[1] = 0x3D;
    patch[2..6].copy_from_slice(&((cave + O2_RETAIL_CAVE_ASPECT) as u32).to_le_bytes());
    if !write_code(m0, &patch) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return false;
    }

    ENGINE_STATUS.store(ENGINE_STATUS_APPLIED, Ordering::Relaxed);
    ENGINE_KIND.store(ENGINE_KIND_O2_RETAIL, Ordering::Relaxed);
    ENGINE_CAVE.store(cave, Ordering::Relaxed);
    // The aspect factor is derived from the device's back buffer, which is only
    // readable from `CreateDevice`, so the creation hook has to be installed
    // even though the engine patch itself already fixes the projection.
    install();
    refresh_o2_retail_aspect();
    true
}

/// Apply the engine-native Hor+ fix for an Obscure 2 executable: the Steam
/// build first (four sites), then the retail build (one projection operand).
unsafe fn apply_obscure2_fix(base: usize) -> bool {
    if apply_obscure2_steam(base) {
        return true;
    }
    // Only fall through to the retail profile when no Steam signature matched;
    // a matched build that failed to patch keeps its error status.
    if ENGINE_STATUS.load(Ordering::Relaxed) != ENGINE_STATUS_SIGNATURE {
        return false;
    }
    apply_obscure2_retail(base)
}

/// Outcome of one build-specific engine-fix attempt.
enum FixOutcome {
    Applied,
    NoMatch,
    Failed,
}

/// Apply the Obscure 1 engine fix. Steam (Direct3D 9) is tried first, then the
/// retail executable (R.G. Mechanics / GOG, Direct3D 8). A build that matches
/// but fails to allocate or write is not followed by another build's patch set.
unsafe fn apply_obscure1_fix(base: usize) -> bool {
    if base == 0 {
        ENGINE_STATUS.store(ENGINE_STATUS_SIGNATURE, Ordering::Relaxed);
        return false;
    }
    match apply_obscure1_steam(base) {
        FixOutcome::Applied => true,
        FixOutcome::Failed => false,
        FixOutcome::NoMatch => match apply_obscure1_retail(base) {
            FixOutcome::Applied => true,
            FixOutcome::Failed => false,
            FixOutcome::NoMatch => {
                ENGINE_STATUS.store(ENGINE_STATUS_SIGNATURE, Ordering::Relaxed);
                false
            }
        },
    }
}

/// Write the constants shared by the Obscure 1 caves.
unsafe fn write_o1_constants(cave: usize) {
    std::ptr::write_unaligned((cave + O1_DATA_HALF_F64) as *mut u64, 0.5f64.to_bits());
    std::ptr::write_unaligned((cave + O1_DATA_THREE_QUARTERS) as *mut f32, 0.75f32);
    std::ptr::write_unaligned(
        (cave + O1_DATA_FOUR_THIRDS) as *mut f32,
        4.0f32 / 3.0f32,
    );
    std::ptr::write_unaligned((cave + O1_DATA_HALF_F32) as *mut f32, 0.5f32);
    FlushInstructionCache(
        GetCurrentProcess(),
        (cave + O1_CAVE_DATA_OFFSET) as *const c_void,
        O1_DATA_HALF_F32 + 4 - O1_CAVE_DATA_OFFSET,
    );
}

/// Steam build: unlock the frame, pin the VFOV, recompute the HFOV and keep
/// movies at 4:3.
unsafe fn apply_obscure1_steam(base: usize) -> FixOutcome {
    let unlock = base + O1_STEAM_RVA_UNLOCK;
    let vfov = base + O1_STEAM_RVA_VFOV;
    let hfov = base + O1_STEAM_RVA_HFOV;
    let fmv = base + O1_STEAM_RVA_FMV;
    let cave = ENGINE_CAVE.load(Ordering::Relaxed);

    let unlock_done = bytes_equal(unlock, O1_STEAM_UNLOCK_PATCHED);
    let vfov_done = bytes_equal(vfov, O1_STEAM_VFOV_PATCHED);
    let hfov_original = bytes_equal(hfov, O1_STEAM_HFOV_ORIGINAL);
    let hfov_done = cave != 0
        && *(hfov as *const u8) == 0xE9
        && *((hfov + 5) as *const u8) == 0x90
        && jump_target(hfov) == Some(cave + O1_CAVE_HFOV_OFFSET);
    let fmv_original = bytes_equal(fmv, O1_STEAM_FMV_ORIGINAL);
    let fmv_done = cave != 0
        && *(fmv as *const u8) == 0xE9
        && jump_target(fmv) == Some(cave + O1_CAVE_FMV_OFFSET);

    if !(unlock_done || bytes_equal(unlock, O1_STEAM_UNLOCK_ORIGINAL))
        || !(vfov_done || bytes_equal(vfov, O1_STEAM_VFOV_ORIGINAL))
        || !(hfov_original || hfov_done)
        || !(fmv_original || fmv_done)
    {
        return FixOutcome::NoMatch;
    }

    if unlock_done && vfov_done && hfov_done && fmv_done {
        ENGINE_STATUS.store(ENGINE_STATUS_APPLIED, Ordering::Relaxed);
        ENGINE_KIND.store(ENGINE_KIND_O1_STEAM, Ordering::Relaxed);
        ENGINE_CAVE.store(cave, Ordering::Relaxed);
        return FixOutcome::Applied;
    }

    let cave = if cave != 0 {
        cave
    } else {
        let Some(cave) = allocate_cave(
            O1_CAVE_SIZE,
            &[
                (base + O1_STEAM_RVA_HFOV, O1_CAVE_HFOV_OFFSET),
                (base + O1_STEAM_RVA_FMV, O1_CAVE_FMV_OFFSET),
            ],
        ) else {
            ENGINE_STATUS.store(ENGINE_STATUS_ALLOC, Ordering::Relaxed);
            return FixOutcome::Failed;
        };
        ENGINE_CAVE.store(cave, Ordering::Relaxed);
        cave
    };

    let Some(hfov_code) = build_o1_hfov_cave(cave, base, true) else {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    };
    let Some(fmv_code) = build_o1_fmv_cave(cave, base, true) else {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    };
    if hfov_code.len() > O1_CAVE_FMV_OFFSET
        || fmv_code.len() > O1_CAVE_DATA_OFFSET - O1_CAVE_FMV_OFFSET
    {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }

    write_cave(cave + O1_CAVE_HFOV_OFFSET, &hfov_code);
    write_cave(cave + O1_CAVE_FMV_OFFSET, &fmv_code);
    write_o1_constants(cave);

    let mut hfov_patch = [0u8; 6];
    hfov_patch[0] = 0xE9;
    hfov_patch[5] = 0x90;
    let rel = cave as i64 + O1_CAVE_HFOV_OFFSET as i64 - (hfov as i64 + 5);
    hfov_patch[1..5].copy_from_slice(&(rel as i32).to_le_bytes());

    let mut fmv_patch = [0u8; 5];
    fmv_patch[0] = 0xE9;
    let rel = cave as i64 + O1_CAVE_FMV_OFFSET as i64 - (fmv as i64 + 5);
    fmv_patch[1..5].copy_from_slice(&(rel as i32).to_le_bytes());

    if !unlock_done && !write_code(unlock, O1_STEAM_UNLOCK_PATCHED) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }
    if !vfov_done && !write_code(vfov, O1_STEAM_VFOV_PATCHED) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }
    if !hfov_done && !write_code(hfov, &hfov_patch) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }
    if !fmv_done && !write_code(fmv, &fmv_patch) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }

    ENGINE_STATUS.store(ENGINE_STATUS_APPLIED, Ordering::Relaxed);
    ENGINE_KIND.store(ENGINE_KIND_O1_STEAM, Ordering::Relaxed);
    ENGINE_CAVE.store(cave, Ordering::Relaxed);
    FixOutcome::Applied
}

/// Retail / GOG build: same behaviour, three sites (no frame unlock, since it
/// already draws at full width).
unsafe fn apply_obscure1_retail(base: usize) -> FixOutcome {
    let vfov = base + O1_RETAIL_RVA_VFOV;
    let hfov = base + O1_RETAIL_RVA_HFOV;
    let fmv = base + O1_RETAIL_RVA_FMV;
    let cave = ENGINE_CAVE.load(Ordering::Relaxed);

    let vfov_original = bytes_equal(vfov, O1_RETAIL_VFOV_ORIGINAL);
    let vfov_done = cave != 0
        && bytes_equal(vfov, &[0xD8, 0x0D])
        && read_u32(vfov + 2) as usize == cave + O1_DATA_THREE_QUARTERS;
    let hfov_original = bytes_equal(hfov, O1_RETAIL_HFOV_ORIGINAL);
    let hfov_done = cave != 0
        && *(hfov as *const u8) == 0xE9
        && *((hfov + 5) as *const u8) == 0x90
        && jump_target(hfov) == Some(cave + O1_CAVE_HFOV_OFFSET);
    let fmv_original = bytes_equal(fmv, O1_RETAIL_FMV_ORIGINAL);
    let fmv_done = cave != 0
        && *(fmv as *const u8) == 0xE9
        && *((fmv + 5) as *const u8) == 0x90
        && jump_target(fmv) == Some(cave + O1_CAVE_FMV_OFFSET);

    if !(vfov_original || vfov_done)
        || !(hfov_original || hfov_done)
        || !(fmv_original || fmv_done)
    {
        return FixOutcome::NoMatch;
    }

    if vfov_done && hfov_done && fmv_done {
        ENGINE_STATUS.store(ENGINE_STATUS_APPLIED, Ordering::Relaxed);
        ENGINE_KIND.store(ENGINE_KIND_O1_RETAIL, Ordering::Relaxed);
        ENGINE_CAVE.store(cave, Ordering::Relaxed);
        return FixOutcome::Applied;
    }

    let cave = if cave != 0 {
        cave
    } else {
        let Some(cave) = allocate_cave(
            O1_CAVE_SIZE,
            &[
                (base + O1_RETAIL_RVA_HFOV, O1_CAVE_HFOV_OFFSET),
                (base + O1_RETAIL_RVA_FMV, O1_CAVE_FMV_OFFSET),
            ],
        ) else {
            ENGINE_STATUS.store(ENGINE_STATUS_ALLOC, Ordering::Relaxed);
            return FixOutcome::Failed;
        };
        ENGINE_CAVE.store(cave, Ordering::Relaxed);
        cave
    };

    let Some(hfov_code) = build_o1_hfov_cave(cave, base, false) else {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    };
    let Some(fmv_code) = build_o1_fmv_cave(cave, base, false) else {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    };
    if hfov_code.len() > O1_CAVE_FMV_OFFSET
        || fmv_code.len() > O1_CAVE_DATA_OFFSET - O1_CAVE_FMV_OFFSET
    {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }

    write_cave(cave + O1_CAVE_HFOV_OFFSET, &hfov_code);
    write_cave(cave + O1_CAVE_FMV_OFFSET, &fmv_code);
    write_o1_constants(cave);

    let mut vfov_patch = [0u8; 10];
    vfov_patch[0] = 0xD8;
    vfov_patch[1] = 0x0D;
    vfov_patch[2..6]
        .copy_from_slice(&((cave + O1_DATA_THREE_QUARTERS) as u32).to_le_bytes());
    vfov_patch[6..10].fill(0x90);

    let mut hfov_patch = [0u8; 6];
    hfov_patch[0] = 0xE9;
    hfov_patch[5] = 0x90;
    let rel = cave as i64 + O1_CAVE_HFOV_OFFSET as i64 - (hfov as i64 + 5);
    hfov_patch[1..5].copy_from_slice(&(rel as i32).to_le_bytes());

    let mut fmv_patch = [0u8; 6];
    fmv_patch[0] = 0xE9;
    fmv_patch[5] = 0x90;
    let rel = cave as i64 + O1_CAVE_FMV_OFFSET as i64 - (fmv as i64 + 5);
    fmv_patch[1..5].copy_from_slice(&(rel as i32).to_le_bytes());

    if !vfov_done && !write_code(vfov, &vfov_patch) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }
    if !hfov_done && !write_code(hfov, &hfov_patch) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }
    if !fmv_done && !write_code(fmv, &fmv_patch) {
        ENGINE_STATUS.store(ENGINE_STATUS_WRITE, Ordering::Relaxed);
        return FixOutcome::Failed;
    }

    ENGINE_STATUS.store(ENGINE_STATUS_APPLIED, Ordering::Relaxed);
    ENGINE_KIND.store(ENGINE_KIND_O1_RETAIL, Ordering::Relaxed);
    ENGINE_CAVE.store(cave, Ordering::Relaxed);
    FixOutcome::Applied
}

/// Apply the engine-native Hor+ fix for a recognised build of `game`.
///
/// Returns `true` when the whole patch set is (already) in place. Anything
/// unexpected - bytes that match no known build, no reachable cave page, a
/// failed write - makes it return `false` without leaving a half-patched image,
/// so the caller can fall back to the D3D9 hook (or, on a Direct3D 8 build
/// without the wrapper, simply leave the game untouched). Safe to call
/// repeatedly; an attempt made before a packer has unpacked the executable is
/// retried on the next `DirectInput8Create`.
pub unsafe fn apply_engine_fix(game: super::Game) -> bool {
    if ENGINE_APPLIED.load(Ordering::Acquire) {
        // The retail Obscure 2 profile is complete without the Direct3D hook,
        // but the hook is what reports the back-buffer size; keep retrying
        // until it is installed.
        if ENGINE_KIND.load(Ordering::Relaxed) == ENGINE_KIND_O2_RETAIL {
            install();
        }
        return true;
    }
    let base = GetModuleHandleW(std::ptr::null()) as usize;
    let applied = match game {
        super::Game::Obscure1 => apply_obscure1_fix(base),
        super::Game::Obscure2 => apply_obscure2_fix(base),
        super::Game::FinalExam => false,
    };
    if applied {
        ENGINE_APPLIED.store(true, Ordering::Release);
        true
    } else {
        ENGINE_FAILED.store(true, Ordering::Relaxed);
        false
    }
}

unsafe fn bytes_equal(addr: usize, expected: &[u8]) -> bool {
    std::slice::from_raw_parts(addr as *const u8, expected.len()) == expected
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
        let cave = ENGINE_CAVE.load(Ordering::Relaxed);
        let text = match ENGINE_KIND.load(Ordering::Relaxed) {
            ENGINE_KIND_O2_STEAM => {
                "Steam (Obscure 2); VFOV 4:3, wide HFOV/culling, HUD scale; original implementation"
            }
            ENGINE_KIND_O2_RETAIL => {
                "retail (Obscure 2); Hor+ projection, square pixels; original implementation"
            }
            ENGINE_KIND_O1_STEAM => {
                "Steam (Obscure 1); VFOV 4:3, wide HFOV/culling, FMV 4:3, full-screen splash; original implementation"
            }
            ENGINE_KIND_O1_RETAIL => {
                "retail R.G. Mechanics / GOG (Obscure 1); VFOV 4:3, wide HFOV/culling, FMV 4:3; original implementation"
            }
            _ => "unknown build; original implementation",
        };
        ctx.log_line(format!(
            "widescreen: engine Hor+ patch applied ({text}, runtime cave 0x{cave:08X})"
        ));
    } else if ENGINE_FAILED.load(Ordering::Relaxed)
        && !ENGINE_FAIL_LOGGED.swap(true, Ordering::SeqCst)
    {
        let reason = match ENGINE_STATUS.load(Ordering::Relaxed) {
            ENGINE_STATUS_SIGNATURE => "unrecognised build",
            ENGINE_STATUS_ALLOC => "no executable cave near the module",
            ENGINE_STATUS_WRITE => "could not write the patch",
            _ => "unknown build",
        };
        ctx.log_line(format!(
            "widescreen: engine patch not applied ({reason}); trying the Direct3D projection hook"
        ));
    }
}

/// Locate the `Direct3DCreate9` IAT slot: the main executable of a native
/// Direct3D 9 build, or the d3d8to9 wrapper (`d3d8.dll`) on a Direct3D 8
/// build. The wrapper imports d3d9.dll by name, so patching its slot makes
/// the generic projection hook work on a Direct3D 8 build with the wrapper.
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

/// Install the projection hook: the `Direct3DCreate9` IAT slot when the game
/// is a Direct3D 9 build, otherwise the `d3d8.dll!Direct3DCreate8` entry point
/// patched in place. Safe to call repeatedly: returns `false` while the
/// runtime is not ready, and never panics.
pub unsafe fn install() -> bool {
    if INSTALLED.load(Ordering::Acquire) {
        return true;
    }
    if let Some((slot, real, hook, storage)) = find_hook_slot() {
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
        storage.store(real, Ordering::SeqCst);
        *slot = hook;
        VirtualProtect(page as *mut c_void, 0x1000, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), slot as *const c_void, 4);

        INSTALLED.store(true, Ordering::Release);
        return true;
    }
    if install_d3d8_inline() {
        INSTALLED.store(true, Ordering::Release);
        return true;
    }
    FAILED.store(true, Ordering::Relaxed);
    false
}

/// Patch `d3d8.dll!Direct3DCreate8` in place. A packer such as StarForce can
/// rebuild the import table at runtime, so an IAT patch may never be called;
/// the function prologue is shared by every caller. The first five bytes are
/// `mov edi,edi; push ebp; mov ebp,esp` on every DirectX 8 runtime, which is
/// exactly one whole instruction sequence that can be copied into a
/// trampoline.
unsafe fn install_d3d8_inline() -> bool {
    let d3d8 = GetModuleHandleW(super::wide("d3d8.dll").as_ptr()) as HModule;
    if d3d8.is_null() {
        return false;
    }
    let real = GetProcAddress(d3d8, b"Direct3DCreate8\0".as_ptr()) as usize;
    if real == 0 {
        return false;
    }

    let original: [u8; 5] = [0x8B, 0xFF, 0x55, 0x8B, 0xEC];
    let patched = *(real as *const u8) == 0xE9
        && jump_target(real) == Some(create8 as *const () as usize);
    if !patched && !bytes_equal(real, &original) {
        return false;
    }

    D3D8_ACTIVE.store(true, Ordering::Relaxed);
    if patched {
        return true;
    }

    let Some(trampoline) = allocate_cave(0x100, &[(real, 0)]) else {
        return false;
    };
    std::ptr::copy_nonoverlapping(original.as_ptr(), trampoline as *mut u8, 5);
    let mut back = [0u8; 5];
    back[0] = 0xE9;
    let rel = real as i64 + 5 - (trampoline as i64 + 5 + 5);
    if rel < i32::MIN as i64 || rel > i32::MAX as i64 {
        VirtualFree(trampoline as *mut c_void, 0, MEM_RELEASE);
        return false;
    }
    back[1..5].copy_from_slice(&(rel as i32).to_le_bytes());
    if !write_code(trampoline + 5, &back) {
        VirtualFree(trampoline as *mut c_void, 0, MEM_RELEASE);
        return false;
    }
    FlushInstructionCache(GetCurrentProcess(), trampoline as *const c_void, 10);

    let mut patch = [0u8; 5];
    patch[0] = 0xE9;
    let rel = create8 as *const () as i64 - (real as i64 + 5);
    if rel < i32::MIN as i64 || rel > i32::MAX as i64 {
        VirtualFree(trampoline as *mut c_void, 0, MEM_RELEASE);
        return false;
    }
    patch[1..5].copy_from_slice(&(rel as i32).to_le_bytes());
    if !write_code(real, &patch) {
        VirtualFree(trampoline as *mut c_void, 0, MEM_RELEASE);
        return false;
    }
    REAL_CREATE8.store(trampoline, Ordering::SeqCst);
    true
}

/// Locate the `Direct3DCreate9` IAT slot. Direct3D 8 builds are handled by
/// [`install_d3d8_inline`] instead, so the packed executables whose import
/// name table is stripped still get the hook.
unsafe fn find_hook_slot() -> Option<(*mut usize, usize, usize, &'static AtomicUsize)> {
    if let Some(slot) = find_create9_slot() {
        return Some((
            slot,
            *slot,
            create9 as *const () as usize,
            &REAL_CREATE9,
        ));
    }
    None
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
        let api = if D3D8_ACTIVE.load(Ordering::Relaxed) {
            "Direct3DCreate8"
        } else {
            "Direct3DCreate9"
        };
        let n = ADJUSTED.load(Ordering::Relaxed);
        if n > 0 {
            let aspect = LAST_ASPECT.load(Ordering::Relaxed) as f32 / 1000.0;
            ctx.log_line(format!(
                "widescreen: installed ({api}) - {n} projection(s), aspect {aspect:.3}"
            ));
        } else {
            ctx.log_line(format!(
                "widescreen: installed ({api}), waiting for the device"
            ));
        }
    } else if FAILED.load(Ordering::Relaxed) && !FAIL_LOGGED.swap(true, Ordering::SeqCst) {
        ctx.log_line(
            "widescreen: NOT installed (no Direct3DCreate8/9 in the import table)"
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

unsafe extern "system" fn create8(sdk_version: u32) -> *mut c_void {
    let real = REAL_CREATE8.load(Ordering::Relaxed);
    if real == 0 {
        return std::ptr::null_mut();
    }
    if !CREATE8_LOGGED.swap(true, Ordering::SeqCst) {
        log_line("widescreen: Direct3DCreate8 intercepted".to_string());
    }
    let f: FnDirect3DCreate9 = std::mem::transmute(real);
    let d3d = f(sdk_version);
    if !d3d.is_null() {
        let vtable = *(d3d as *const usize);
        replace_slot(
            vtable,
            IDX_CREATE_DEVICE8,
            create_device8 as *const () as usize,
            &REAL_CREATE_DEVICE8,
        );
    }
    d3d
}

/// Replace one COM vtable slot, keeping the original pointer in `real`.
/// Returns `false` when the slot already holds `replacement`.
unsafe fn replace_slot(
    vtable: usize,
    index: usize,
    replacement: usize,
    real: &AtomicUsize,
) -> bool {
    if vtable == 0 {
        return false;
    }
    let slot = (vtable + index * std::mem::size_of::<usize>()) as *mut usize;
    if *slot == replacement {
        return false;
    }
    let page = (slot as usize) & !0xFFF;
    let mut old = 0u32;
    if VirtualProtect(page as *mut c_void, 0x1000, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
        return false;
    }
    real.store(*slot, Ordering::SeqCst);
    *slot = replacement;
    VirtualProtect(page as *mut c_void, 0x1000, old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), slot as *const c_void, 4);
    true
}

/// Replace `IDirect3D9::CreateDevice` in the (shared) object vtable.
unsafe fn hook_create_device(d3d: *mut c_void) {
    replace_slot(
        *(d3d as *const usize),
        IDX_CREATE_DEVICE,
        create_device as *const () as usize,
        &REAL_CREATE_DEVICE,
    );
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
            refresh_o2_retail_aspect();
            hook_set_transform(device);
            hook_viewport(device);
            if crate::OBSCURE1.load(Ordering::Relaxed)
                && super::WIDESCREEN_ENABLED.load(Ordering::Relaxed)
            {
                hook_hud9(device);
            }
        }
    }
    hr
}

unsafe extern "system" fn create_device8(
    d3d: *mut c_void,
    adapter: u32,
    device_type: u32,
    focus_window: *mut c_void,
    behavior: u32,
    present: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    let real = REAL_CREATE_DEVICE8.load(Ordering::Relaxed);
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
            refresh_o2_retail_aspect();
            let vtable = *(device as *const usize);
            replace_slot(
                vtable,
                IDX_SET_TRANSFORM8,
                set_transform8 as *const () as usize,
                &REAL_SET_TRANSFORM8,
            );
            replace_slot(
                vtable,
                IDX_SET_VIEWPORT8,
                set_viewport8 as *const () as usize,
                &REAL_SET_VIEWPORT8,
            );
            // Obscure 1: the HUD item panels are laid out below the bottom edge
            // of the frame (about 4.4% of the height), so the lower part of the
            // two corner slots is clipped at 16:9. See `hud_shift_draw`.
            if crate::OBSCURE1.load(Ordering::Relaxed)
                && super::WIDESCREEN_ENABLED.load(Ordering::Relaxed)
            {
                hook_hud8(device);
            }
        }
    }
    hr
}

/// `IDirect3DDevice8::SetStreamSource` vtable index.
const IDX_SET_STREAM_SOURCE8: usize = 83;
/// `IDirect3DDevice8::DrawPrimitive` vtable index.
const IDX_DRAW_PRIMITIVE8: usize = 70;
/// `IDirect3DDevice8::DrawPrimitiveUP` vtable index.
const IDX_DRAW_PRIMITIVE_UP8: usize = 72;
/// `IDirect3DDevice9::SetStreamSource` vtable index.
const IDX_SET_STREAM_SOURCE: usize = 100;
/// `IDirect3DDevice9::DrawPrimitive` vtable index.
const IDX_DRAW_PRIMITIVE: usize = 81;
/// `IDirect3DDevice9::DrawPrimitiveUP` vtable index.
const IDX_DRAW_PRIMITIVE_UP: usize = 83;
/// `IDirect3DVertexBuffer8/9::Lock` / `Unlock` vtable indices.
const IDX_VB_LOCK: usize = 11;
const IDX_VB_UNLOCK: usize = 12;

/// `D3DLOCK_READONLY`.
const D3DLOCK_READONLY: u32 = 0x10;

/// Stride of the HUD vertices: `x, y, z, rhw` plus `diffuse, u, v`
/// (`D3DFVF_XYZRHW | D3DFVF_DIFFUSE | D3DFVF_TEX1`).
const HUD_VERTEX_STRIDE: usize = 28;
/// Largest HUD draw we move: 21 triangles = 63 vertices.
const HUD_MAX_PRIMITIVES: u32 = 21;

type FnDrawPrimitive8 = unsafe extern "system" fn(*mut c_void, u32, u32, u32) -> i32;
type FnSetStream8 = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> i32;
type FnSetStream9 = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32, u32) -> i32;
type FnDrawPrimitiveUP8 =
    unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void, u32) -> i32;
type FnVbLock = unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut u8, u32) -> i32;
type FnVbUnlock = unsafe extern "system" fn(*mut c_void) -> i32;

static REAL_DRAW_UP8: AtomicUsize = AtomicUsize::new(0);
static REAL_SET_STREAM8: AtomicUsize = AtomicUsize::new(0);
static REAL_DRAW8: AtomicUsize = AtomicUsize::new(0);
static REAL_DRAW_UP9: AtomicUsize = AtomicUsize::new(0);
static REAL_SET_STREAM9: AtomicUsize = AtomicUsize::new(0);
static REAL_DRAW9: AtomicUsize = AtomicUsize::new(0);

/// Vertex buffer bound to stream 0 by the last `SetStreamSource`.
static STREAM0_VB: AtomicUsize = AtomicUsize::new(0);
static STREAM0_STRIDE: AtomicU32 = AtomicU32::new(0);
static STREAM0_OFFSET: AtomicU32 = AtomicU32::new(0);
/// True once the Obscure 1 HUD fix is armed.
static HUD_FIX: AtomicBool = AtomicBool::new(false);
static HUD_SHIFTED: AtomicU32 = AtomicU32::new(0);

/// Which device API the HUD fix is hooked into.
#[derive(Clone, Copy)]
struct HudApi {
    set_stream: &'static AtomicUsize,
    draw_up: &'static AtomicUsize,
    d3d9: bool,
}

const HUD_API8: HudApi = HudApi {
    set_stream: &REAL_SET_STREAM8,
    draw_up: &REAL_DRAW_UP8,
    d3d9: false,
};
const HUD_API9: HudApi = HudApi {
    set_stream: &REAL_SET_STREAM9,
    draw_up: &REAL_DRAW_UP9,
    d3d9: true,
};

unsafe extern "system" fn set_stream_source8(
    device: *mut c_void,
    stream: u32,
    data: *mut c_void,
    stride: u32,
) -> i32 {
    let real = REAL_SET_STREAM8.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516;
    }
    if stream == 0 {
        STREAM0_VB.store(data as usize, Ordering::Relaxed);
        STREAM0_STRIDE.store(stride, Ordering::Relaxed);
        STREAM0_OFFSET.store(0, Ordering::Relaxed);
    }
    let f: FnSetStream8 = std::mem::transmute(real);
    f(device, stream, data, stride)
}

unsafe extern "system" fn set_stream_source9(
    device: *mut c_void,
    stream: u32,
    data: *mut c_void,
    offset: u32,
    stride: u32,
) -> i32 {
    let real = REAL_SET_STREAM9.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516;
    }
    if stream == 0 {
        STREAM0_VB.store(data as usize, Ordering::Relaxed);
        STREAM0_STRIDE.store(stride, Ordering::Relaxed);
        STREAM0_OFFSET.store(offset, Ordering::Relaxed);
    }
    let f: FnSetStream9 = std::mem::transmute(real);
    f(device, stream, data, offset, stride)
}

/// Move a 2D HUD draw that hangs below the bottom edge back into the frame.
///
/// Obscure 1 places the two item slots (drawn as screen-space `XYZRHW`
/// triangles) at `y ≈ height * 1.044`, so their lower third is clipped at any
/// resolution. The vertices are copied into a temporary buffer with an offset
/// and submitted through `DrawPrimitiveUP`, which leaves the game's own vertex
/// buffer untouched. Only draws that actually overflow are affected, and only
/// by the overflow amount, so every other element keeps its pixel position.
unsafe fn hud_shift_draw(device: *mut c_void, start: u32, count: u32, api: HudApi) -> bool {
    if !HUD_FIX.load(Ordering::Relaxed) {
        return false;
    }
    let vb = STREAM0_VB.load(Ordering::Relaxed) as *mut c_void;
    let stride = STREAM0_STRIDE.load(Ordering::Relaxed) as usize;
    if vb.is_null() || stride != HUD_VERTEX_STRIDE {
        return false;
    }
    let packed = BACK_BUFFER.load(Ordering::Relaxed);
    let width = (packed >> 16) as f32;
    let height = (packed & 0xFFFF) as f32;
    if width < 16.0 || height < 16.0 {
        return false;
    }

    let vtable = *(vb as *const usize);
    if vtable == 0 {
        return false;
    }
    let lock_ptr = *((vtable + IDX_VB_LOCK * std::mem::size_of::<usize>()) as *const usize);
    let unlock_ptr = *((vtable + IDX_VB_UNLOCK * std::mem::size_of::<usize>()) as *const usize);
    if lock_ptr == 0 || unlock_ptr == 0 {
        return false;
    }
    let lock: FnVbLock = std::mem::transmute(lock_ptr);
    let unlock: FnVbUnlock = std::mem::transmute(unlock_ptr);

    let vertices = count * 3;
    let stream_offset = STREAM0_OFFSET.load(Ordering::Relaxed) as usize;
    let offset = stream_offset + start as usize * stride;
    let bytes = vertices as usize * stride;
    let mut data: *mut u8 = std::ptr::null_mut();
    if lock(vb, offset as u32, bytes as u32, &mut data, D3DLOCK_READONLY) < 0 || data.is_null() {
        return false;
    }

    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut sane = true;
    for i in 0..vertices as usize {
        let p = data.add(i * stride) as *const f32;
        let x = *p;
        let y = *p.add(1);
        if !x.is_finite() || !y.is_finite() || x.abs() > 1.0e6 || y.abs() > 1.0e6 {
            sane = false;
            break;
        }
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }

    // A frame that already fits: nothing to do. The bounds also reject 3D
    // geometry that happens to share the HUD stride.
    let overflow = max_y - height;
    let margin = (height / 90.0).max(4.0);
    if !sane
        || overflow <= 0.5
        || overflow > height * 0.35
        || min_y < -height * 0.2
        || min_x < -width * 0.2
        || max_x > width * 1.2
    {
        unlock(vb);
        return false;
    }

    let mut copy = [0u8; HUD_VERTEX_STRIDE * 64];
    let buffer = copy.as_mut_ptr();
    std::ptr::copy_nonoverlapping(data, buffer, bytes);
    unlock(vb);

    let shift = overflow + margin;
    for i in 0..vertices as usize {
        let y = (buffer.add(i * stride) as *mut f32).add(1);
        *y -= shift;
    }

    let real = api.draw_up.load(Ordering::Relaxed);
    if real == 0 {
        return false;
    }
    let f: FnDrawPrimitiveUP8 = std::mem::transmute(real);
    let hr = f(device, 4, count, buffer as *const c_void, stride as u32);

    // `DrawPrimitiveUP` can leave the temporary buffer bound to stream 0, so
    // put the game's vertex buffer back before it issues the next draw.
    let set_stream = api.set_stream.load(Ordering::Relaxed);
    if set_stream != 0 {
        if api.d3d9 {
            let restore: FnSetStream9 = std::mem::transmute(set_stream);
            restore(device, 0, vb, stream_offset as u32, stride as u32);
        } else {
            let restore: FnSetStream8 = std::mem::transmute(set_stream);
            restore(device, 0, vb, stride as u32);
        }
    }

    if hr >= 0 && HUD_SHIFTED.fetch_add(1, Ordering::Relaxed) < 2 {
        log_line(format!(
            "hud: 2D draw moved up {shift:.0} px (bottom {max_y:.0} -> {:.0}, frame height {height:.0})",
            max_y - shift
        ));
    }
    hr >= 0
}

unsafe extern "system" fn draw_primitive8(
    device: *mut c_void,
    prim: u32,
    start: u32,
    count: u32,
) -> i32 {
    if prim == 4
        && count > 0
        && count <= HUD_MAX_PRIMITIVES
        && hud_shift_draw(device, start, count, HUD_API8)
    {
        return 0;
    }
    let real = REAL_DRAW8.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516;
    }
    let f: FnDrawPrimitive8 = std::mem::transmute(real);
    f(device, prim, start, count)
}

unsafe extern "system" fn draw_primitive(
    device: *mut c_void,
    prim: u32,
    start: u32,
    count: u32,
) -> i32 {
    if prim == 4
        && count > 0
        && count <= HUD_MAX_PRIMITIVES
        && hud_shift_draw(device, start, count, HUD_API9)
    {
        return 0;
    }
    let real = REAL_DRAW9.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516;
    }
    let f: FnDrawPrimitive8 = std::mem::transmute(real);
    f(device, prim, start, count)
}

/// Hook the Direct3D 8 draws used by the Obscure 1 HUD.
unsafe fn hook_hud8(device: *mut c_void) {
    let vtable = *(device as *const usize);
    replace_slot(
        vtable,
        IDX_SET_STREAM_SOURCE8,
        set_stream_source8 as *const () as usize,
        &REAL_SET_STREAM8,
    );
    replace_slot(
        vtable,
        IDX_DRAW_PRIMITIVE8,
        draw_primitive8 as *const () as usize,
        &REAL_DRAW8,
    );
    REAL_DRAW_UP8.store(
        *((vtable + IDX_DRAW_PRIMITIVE_UP8 * std::mem::size_of::<usize>()) as *const usize),
        Ordering::Relaxed,
    );
    STREAM0_VB.store(0, Ordering::Relaxed);
    HUD_FIX.store(true, Ordering::Relaxed);
}

/// Hook the Direct3D 9 draws (native Direct3D 9 builds and the optional
/// `d3d8.dll` wrapper used by Obscure 1).
unsafe fn hook_hud9(device: *mut c_void) {
    let vtable = *(device as *const usize);
    replace_slot(
        vtable,
        IDX_SET_STREAM_SOURCE,
        set_stream_source9 as *const () as usize,
        &REAL_SET_STREAM9,
    );
    replace_slot(
        vtable,
        IDX_DRAW_PRIMITIVE,
        draw_primitive as *const () as usize,
        &REAL_DRAW9,
    );
    REAL_DRAW_UP9.store(
        *((vtable + IDX_DRAW_PRIMITIVE_UP * std::mem::size_of::<usize>()) as *const usize),
        Ordering::Relaxed,
    );
    STREAM0_VB.store(0, Ordering::Relaxed);
    HUD_FIX.store(true, Ordering::Relaxed);
}

unsafe fn hook_viewport(device: *mut c_void) {
    replace_slot(
        *(device as *const usize),
        IDX_SET_VIEWPORT,
        set_viewport as *const () as usize,
        &REAL_SET_VIEWPORT,
    );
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
            if centered && vp_aspect < bb_aspect - 0.01 && read_projection(device, IDX_GET_TRANSFORM, true).is_some() {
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
        reapply_projection(device, IDX_GET_TRANSFORM, IDX_GET_VIEWPORT, &REAL_SET_TRANSFORM);
    }
    hr
}

unsafe extern "system" fn set_viewport8(device: *mut c_void, vp: *const D3DViewport) -> i32 {
    let real = REAL_SET_VIEWPORT8.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516;
    }
    let f: FnSetViewport = std::mem::transmute(real);
    if vp.is_null() {
        return f(device, vp);
    }

    let mut viewport = *vp;
    let mut expanded = false;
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
            if centered
                && vp_aspect < bb_aspect - 0.01
                && read_projection(device, IDX_GET_TRANSFORM8, true).is_some()
            {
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
        reapply_projection(
            device,
            IDX_GET_TRANSFORM8,
            IDX_GET_VIEWPORT8,
            &REAL_SET_TRANSFORM8,
        );
    }
    hr
}

/// Read `D3DTS_PROJECTION`. With `perspective_only`, returns `None` for
/// orthographic projections (HUD/2D).
unsafe fn read_projection(
    device: *mut c_void,
    get_transform_index: usize,
    perspective_only: bool,
) -> Option<D3DMatrix> {
    let vtable = *(device as *const usize);
    if vtable == 0 {
        return None;
    }
    let raw = *((vtable + get_transform_index * std::mem::size_of::<usize>()) as *const usize);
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
unsafe fn reapply_projection(
    device: *mut c_void,
    get_transform_index: usize,
    get_viewport_index: usize,
    real_set: &AtomicUsize,
) {
    let Some(mut matrix) = read_projection(device, get_transform_index, false) else {
        return;
    };
    if !adjust_projection(&mut matrix, device, get_viewport_index) {
        return;
    }
    let real = real_set.load(Ordering::Relaxed);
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

/// Remember the back-buffer size reported by the device, used to derive the
/// real aspect ratio.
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
    replace_slot(
        *(device as *const usize),
        IDX_SET_TRANSFORM,
        set_transform as *const () as usize,
        &REAL_SET_TRANSFORM,
    );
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
        if adjust_projection(&mut copy, device, IDX_GET_VIEWPORT) {
            return f(device, state, &copy);
        }
    }
    f(device, state, matrix)
}

unsafe extern "system" fn set_transform8(
    device: *mut c_void,
    state: u32,
    matrix: *const D3DMatrix,
) -> i32 {
    let real = REAL_SET_TRANSFORM8.load(Ordering::Relaxed);
    if real == 0 {
        return -2005530516; // D3DERR_INVALIDCALL
    }
    let f: FnSetTransform = std::mem::transmute(real);
    if state == D3DTS_PROJECTION && !matrix.is_null() {
        let mut copy = *matrix;
        if adjust_projection(&mut copy, device, IDX_GET_VIEWPORT8) {
            return f(device, state, &copy);
        }
    }
    f(device, state, matrix)
}

/// Rewrite the horizontal scale of a perspective projection (Hor+).
/// Returns `true` when `matrix` should be used instead of the original.
unsafe fn adjust_projection(
    matrix: &mut D3DMatrix,
    device: *mut c_void,
    get_viewport_index: usize,
) -> bool {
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

    let aspect = current_aspect(device, get_viewport_index);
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
unsafe fn current_aspect(device: *mut c_void, get_viewport_index: usize) -> f32 {
    let mut width = 0u32;
    let mut height = 0u32;

    let vtable = *(device as *const usize);
    if vtable != 0 {
        let p = *((vtable + get_viewport_index * std::mem::size_of::<usize>()) as *const usize);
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
