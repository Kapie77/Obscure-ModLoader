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
//! Obscure 1 goes one step further: the engine derives the viewport *and* the
//! screen coordinates of the HUD, the darkness overlay and the fade after a room
//! change from the same 4:3 frame rectangle. Widening only the viewport leaves
//! those 2D layers in the middle of the screen - the dark square that appears
//! after going through a door. `patch_frame_rect` therefore edits the engine's
//! own rectangle computation (`w = min(screenW, height*4/3)` -> `w = screenW`),
//! so the whole frame, 2D included, is laid out for the real screen width.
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

/// Obscure 1 builds its frame rectangle (`left, top, right, bottom`) as
/// `w = min(screenW, height*4/3)`, `x = (screenW - w)/2`, and uses that
/// rectangle both for the D3D viewport and for the screen-space layout of the
/// HUD, the darkness overlay and the room-change fade. This is the Steam build's
/// code (`0x5AB493` onward in the preferred image layout):
///
/// ```text
/// 8D 14 9D 00 00 00 00   lea   edx, [ebx*4]      ; height * 4
/// B8 AB AA AA AA         mov   eax, 0xAAAAAAAB
/// F7 E2                  mul   edx               ; / 3
/// D1 EA                  shr   edx, 1            ; height * 4 / 3
/// 3B D1                  cmp   edx, ecx          ; min(..., screenW)
/// 76 02                  jbe   +2
/// 8B D1                  mov   edx, ecx
/// 2B CA                  sub   ecx, edx          ; (screenW - w) / 2
/// D1 E9                  shr   ecx, 1
/// ```
///
/// The `cmp`/`jbe`/`mov` trio is replaced by `mov edx, ecx` + four `nop`s, so
/// the rectangle is always the full screen width and the 2D layer lines up with
/// the widened 3D viewport.
const FRAME_RECT_SIG: &str = concat!(
    "8D 14 9D 00 00 00 00 ",
    "B8 AB AA AA AA ",
    "F7 E2 ",
    "D1 EA ",
    "3B D1 76 02 8B D1"
);

/// Offset of the `cmp edx, ecx` instruction inside the signature above.
const FRAME_RECT_CLAMP_OFFSET: usize = 16;
/// `cmp`/`jbe`/`mov` (6 bytes) -> `mov edx, ecx` + `nop` * 4.
const FRAME_RECT_PATCH: [u8; 6] = [0x8B, 0xD1, 0x90, 0x90, 0x90, 0x90];
const FRAME_RECT_ORIGINAL: [u8; 6] = [0x3B, 0xD1, 0x76, 0x02, 0x8B, 0xD1];

static RECT_PATCH: AtomicUsize = AtomicUsize::new(0);
static RECT_PATCH_FAILED: AtomicBool = AtomicBool::new(false);

/// Widen the engine's own 4:3 frame rectangle to the whole screen (Obscure 1).
/// Returns `true` when the patch is in place. The build is identified by the
/// byte pattern, so an unrecognised executable is left untouched and only the
/// 3D viewport hook from `install` applies.
pub unsafe fn patch_frame_rect() -> bool {
    if RECT_PATCH.load(Ordering::Acquire) != 0 {
        return true;
    }
    let base = GetModuleHandleW(std::ptr::null()) as usize;
    if base == 0 {
        return rect_patch_failed();
    }
    let Some(found) = super::scan_signature(base, FRAME_RECT_SIG) else {
        return rect_patch_failed();
    };
    let target = found + FRAME_RECT_CLAMP_OFFSET;
    let src = target as *const u8;
    if std::slice::from_raw_parts(src, FRAME_RECT_ORIGINAL.len()) != FRAME_RECT_ORIGINAL {
        return rect_patch_failed();
    }
    let mut old = 0u32;
    if VirtualProtect(
        src as *mut c_void,
        FRAME_RECT_PATCH.len(),
        PAGE_EXECUTE_READWRITE,
        &mut old,
    ) == 0
    {
        return rect_patch_failed();
    }
    std::ptr::copy_nonoverlapping(FRAME_RECT_PATCH.as_ptr(), target as *mut u8, FRAME_RECT_PATCH.len());
    VirtualProtect(src as *mut c_void, FRAME_RECT_PATCH.len(), old, &mut old);
    FlushInstructionCache(GetCurrentProcess(), src as *const c_void, FRAME_RECT_PATCH.len());
    RECT_PATCH.store(target, Ordering::Release);
    log_line(format!(
        "widescreen: frame rectangle widened to the screen (engine patch at 0x{target:08X})"
    ));
    true
}

/// Log why the frame rectangle could not be widened, once.
fn rect_patch_failed() -> bool {
    if !RECT_PATCH_FAILED.swap(true, Ordering::SeqCst) {
        log_line(
            "widescreen: 2D layer stays 4:3 (frame-rect patch not applied: unknown build)"
                .to_string(),
        );
    }
    false
}

/// Install the `Direct3DCreate9` IAT hook. Safe to call repeatedly: returns
/// `false` while d3d9 (or the IAT) is not ready, and never panics.
pub unsafe fn install() -> bool {
    if INSTALLED.load(Ordering::Acquire) {
        return true;
    }
    let base = GetModuleHandleW(std::ptr::null()) as usize;
    if base == 0 {
        FAILED.store(true, Ordering::Relaxed);
        return false;
    }
    let Some(slot) = super::find_iat_slot(base, "d3d9.dll", &["Direct3DCreate9"]) else {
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
            "widescreen: NOT installed (d3d9.dll!Direct3DCreate9 not found in the IAT)"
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
    if super::WIDESCREEN_ENABLED.load(Ordering::Relaxed) {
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
