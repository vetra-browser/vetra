//! Native Windows DWM thumbnail animator for fullscreen enter/exit transitions.
//!
//! Uses a single pre-created hidden `WS_POPUP` overlay `HWND` with `DwmExtendFrameIntoClientArea`
//! and `DwmRegisterThumbnail` driven by `DwmFlush()` on a dedicated lightweight thread:
//! - ~0 ms startup latency (no per-transition DXGI swapchain creation)
//! - zero CPU pixel copies (no `BitBlt` or texture upload into GPUI atlas)
//! - native monitor refresh rate (60–240 Hz) synchronized directly to DWM composition
//! - live content/video remains responsive during the transition without stalling the UI thread.

use crate::motion::cubic_bezier;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Duration of the DWM thumbnail rectangle morph (`from_rect -> to_rect`).
pub const DWM_MORPH_DURATION: Duration = Duration::from_millis(190);
/// Hold on the frozen full-monitor frame while the underlying window + CEF finish resizing into fullscreen.
pub const DWM_ENTER_SETTLE_HOLD: Duration = Duration::from_millis(65);
/// Hold on the frozen full-monitor frame while the underlying window + CEF finish restoring from fullscreen.
pub const DWM_EXIT_SETTLE_HOLD: Duration = Duration::from_millis(70);
/// Short trailing blend after a morph settles 1:1 onto the already-ready target window.
pub const DWM_SETTLE_FADE_OUT_DURATION: Duration = Duration::from_millis(30);
/// Morph duration of the blurred frosted-glass scrim between windowed and fullscreen bounds.
pub const SCRIM_MORPH_DURATION: Duration = Duration::from_millis(150);
/// Hold behind the full-monitor blurred scrim while `main_hwnd` + CEF finish entering fullscreen.
pub const SCRIM_ENTER_SETTLE_HOLD: Duration = Duration::from_millis(45);
/// Brief hold before shrinking so the restored `main_hwnd` shrinks off the monitor edges first;
/// CEF continues settling underneath the shrinking scrim for the full `SCRIM_MORPH_DURATION`.
pub const SCRIM_EXIT_SETTLE_HOLD: Duration = Duration::from_millis(25);
/// Fade-out duration of the blurred scrim over the settled target rectangle.
pub const SCRIM_FADE_OUT_DURATION: Duration = Duration::from_millis(75);

/// Visual transition strategy for native Windows fullscreen animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DwmTransitionStyle {
    /// Window-to-fullscreen DWM thumbnail morph over a frozen desktop snapshot (`F11`).
    Morph,
    /// Instant dark scrim crossfade + subtle `0.96 -> 1.0` zoom reveal with zero `BitBlt` (HTML5).
    ScrimZoom,
}

/// Physical screen-space rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl PhysicalRect {
    pub fn from_ltrb(left: i32, top: i32, right: i32, bottom: i32) -> Option<Self> {
        let width = right - left;
        let height = bottom - top;
        (width > 0 && height > 0).then_some(Self {
            left,
            top,
            width,
            height,
        })
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        let right = (self.left + self.width).min(other.left + other.width);
        let bottom = (self.top + self.height).min(other.top + other.height);
        Self::from_ltrb(left, top, right, bottom)
    }

    pub fn relative_to(self, origin: Self) -> Self {
        Self {
            left: self.left - origin.left,
            top: self.top - origin.top,
            width: self.width,
            height: self.height,
        }
    }

    pub fn lerp(self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let l = self.left as f32 + (to.left - self.left) as f32 * t;
        let top = self.top as f32 + (to.top - self.top) as f32 * t;
        let w = (self.width as f32 + (to.width - self.width) as f32 * t).max(1.0);
        let h = (self.height as f32 + (to.height - self.height) as f32 * t).max(1.0);
        Self {
            left: l.round() as i32,
            top: top.round() as i32,
            width: w.round() as i32,
            height: h.round() as i32,
        }
    }
}

/// Visible window frame geometry (including title bar, excluding invisible Win11 DWM resize borders).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowVisualGeometry {
    /// Visible window rectangle in physical screen coordinates (intersected with its monitor).
    pub visible_rect: PhysicalRect,
    /// Corresponding source sub-rectangle inside `GetWindowRect(hwnd)` for `DWM_TNP_RECTSOURCE`.
    pub source_rect: Option<PhysicalRect>,
    /// Monitor bounds in physical screen coordinates.
    pub monitor_rect: PhysicalRect,
}

/// Request sent from the GPUI UI thread to the dedicated DWM animation thread.
pub struct DwmTransitionRequest {
    pub generation: u64,
    pub main_hwnd_raw: usize,
    pub monitor_rect: PhysicalRect,
    /// Destination rectangle at `t = 0` in monitor-relative physical pixels.
    pub from_rect: PhysicalRect,
    /// Destination rectangle at `t = 1` in monitor-relative physical pixels.
    pub to_rect: PhysicalRect,
    /// Optional source crop inside `main_hwnd`'s window rect (excludes invisible 7px DWM borders
    /// while preserving the visible title bar).
    pub source_rect: Option<PhysicalRect>,
    /// `true` for windowed/maximized -> fullscreen, `false` for fullscreen -> windowed/maximized.
    pub entering: bool,
    /// Transition style (`Morph` for `F11`, `ScrimZoom` for HTML5 fullscreen).
    pub style: DwmTransitionStyle,
    /// Fallback background color `(r, g, b)` from the active browser theme when blurred capture
    /// is unavailable.
    pub scrim_color_rgb: (u8, u8, u8),
    /// Optional hook fired right after the opaque scrim covers `from_rect` (before morphing),
    /// allowing the host to pre-resize the child web viewport while the parent stays windowed.
    pub on_scrim_opaque: Option<Box<dyn FnOnce() + Send + 'static>>,
    pub on_apply_fullscreen: Box<dyn FnOnce() + Send + 'static>,
    pub on_complete: Box<dyn FnOnce() + Send + 'static>,
}

/// Handle to the persistent background DWM overlay thread.
pub struct DwmFullscreenAnimator {
    generation: Arc<AtomicU64>,
    #[cfg(target_os = "windows")]
    tx: Option<std::sync::mpsc::Sender<DwmTransitionRequest>>,
    #[cfg(target_os = "windows")]
    wake_hwnd: Arc<std::sync::atomic::AtomicUsize>,
}

impl DwmFullscreenAnimator {
    pub fn new(enabled: bool) -> Self {
        let generation = Arc::new(AtomicU64::new(0));
        #[cfg(target_os = "windows")]
        {
            let wake_hwnd = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            if !enabled {
                return Self {
                    generation,
                    tx: None,
                    wake_hwnd,
                };
            }
            let (tx, rx) = std::sync::mpsc::channel::<DwmTransitionRequest>();
            let gen_clone = generation.clone();
            let wake_clone = wake_hwnd.clone();
            let _ = std::thread::Builder::new()
                .name("vetra-fs-dwm".to_string())
                .spawn(move || {
                    win32_impl::run_dwm_overlay_thread(rx, gen_clone, wake_clone);
                });
            Self {
                generation,
                tx: Some(tx),
                wake_hwnd,
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = enabled;
            Self { generation }
        }
    }

    pub fn next_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Cancels any currently running DWM transition (the animation thread hides its overlay on
    /// the next vsync tick).
    pub fn cancel(&self) {
        let _ = self.next_generation();
        #[cfg(target_os = "windows")]
        win32_impl::post_wake(self.wake_hwnd.load(Ordering::Relaxed));
    }

    /// Starts a DWM thumbnail transition. Returns `false` if the animator is unavailable (caller
    /// should fall back to an immediate toggle).
    pub fn start(&self, req: DwmTransitionRequest) -> bool {
        #[cfg(target_os = "windows")]
        {
            let Some(tx) = &self.tx else {
                return false;
            };
            if self.wake_hwnd.load(Ordering::Relaxed) == 0 {
                return false;
            }
            if tx.send(req).is_ok() {
                win32_impl::post_wake(self.wake_hwnd.load(Ordering::Relaxed));
                true
            } else {
                false
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = req;
            false
        }
    }
}

impl Drop for DwmFullscreenAnimator {
    fn drop(&mut self) {
        self.cancel();
        #[cfg(target_os = "windows")]
        {
            self.tx = None;
            win32_impl::post_quit(self.wake_hwnd.load(Ordering::Relaxed));
        }
    }
}

/// Computes the interpolated destination rectangle for the DWM fullscreen morph using a smooth
/// zoom curve (`cubic-bezier(0.32, 0.72, 0.0, 1.0)`) that avoids harsh first-frame jumps.
pub fn sample_dwm_morph_rect(
    from: PhysicalRect,
    to: PhysicalRect,
    elapsed: Duration,
) -> PhysicalRect {
    let raw = (elapsed.as_secs_f32() / DWM_MORPH_DURATION.as_secs_f32()).clamp(0.0, 1.0);
    from.lerp(to, cubic_bezier(0.32, 0.72, 0.0, 1.0, raw))
}

/// Computes the interpolated rectangle for the symmetric HTML5 scrim expand/shrink morph
/// using a smooth ease-in-out curve so neither the start nor the end jumps abruptly.
pub fn sample_scrim_morph_rect(
    from: PhysicalRect,
    to: PhysicalRect,
    elapsed: Duration,
) -> PhysicalRect {
    let raw = (elapsed.as_secs_f32() / SCRIM_MORPH_DURATION.as_secs_f32()).clamp(0.0, 1.0);
    from.lerp(to, cubic_bezier(0.42, 0.0, 0.18, 1.0, raw))
}

/// Computes alpha (`0..=255`) for a scrim fade-in (`0 -> 255`) or fade-out (`255 -> 0`).
pub fn sample_scrim_alpha(elapsed: Duration, duration: Duration, fade_in: bool) -> u8 {
    if duration.is_zero() {
        return if fade_in { 255 } else { 0 };
    }
    let raw = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
    let eased = if fade_in {
        cubic_bezier(0.4, 0.0, 0.2, 1.0, raw)
    } else {
        1.0 - cubic_bezier(0.4, 0.0, 0.2, 1.0, raw)
    };
    (eased * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Converts `(r, g, b)` to Win32 `COLORREF` (`0x00BBGGRR`).
pub fn rgb_to_colorref(rgb: (u8, u8, u8)) -> u32 {
    ((rgb.2 as u32) << 16) | ((rgb.1 as u32) << 8) | (rgb.0 as u32)
}

/// Fast separable multi-pass box blur on a tightly packed 32-bit BGRA buffer.
///
/// Uses clamp-to-edge sampling so bright or dark edges never bleed into black borders,
/// and forces the alpha channel to `255` so the resulting DIB is cleanly opaque.
pub fn box_blur_bgra_in_place(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    passes: usize,
) {
    if width == 0 || height == 0 || radius == 0 || passes == 0 {
        return;
    }
    let expected_len = width.saturating_mul(height).saturating_mul(4);
    if pixels.len() < expected_len {
        return;
    }
    let pixels = &mut pixels[..expected_len];
    let mut temp = vec![0u8; expected_len];
    let window = (radius * 2 + 1) as u32;
    let half = window / 2;

    for _ in 0..passes {
        // Horizontal pass: `pixels` -> `temp`.
        for y in 0..height {
            let row = y * width * 4;
            let mut sum_b = 0u32;
            let mut sum_g = 0u32;
            let mut sum_r = 0u32;
            for k in -(radius as isize)..=(radius as isize) {
                let sx = k.clamp(0, (width - 1) as isize) as usize;
                let idx = row + sx * 4;
                sum_b += pixels[idx] as u32;
                sum_g += pixels[idx + 1] as u32;
                sum_r += pixels[idx + 2] as u32;
            }
            for x in 0..width {
                let dst = row + x * 4;
                temp[dst] = ((sum_b + half) / window) as u8;
                temp[dst + 1] = ((sum_g + half) / window) as u8;
                temp[dst + 2] = ((sum_r + half) / window) as u8;
                temp[dst + 3] = 255;

                let remove_x =
                    (x as isize - radius as isize).clamp(0, (width - 1) as isize) as usize;
                let add_x =
                    (x as isize + radius as isize + 1).clamp(0, (width - 1) as isize) as usize;
                let rem_idx = row + remove_x * 4;
                let add_idx = row + add_x * 4;
                sum_b = sum_b + pixels[add_idx] as u32 - pixels[rem_idx] as u32;
                sum_g = sum_g + pixels[add_idx + 1] as u32 - pixels[rem_idx + 1] as u32;
                sum_r = sum_r + pixels[add_idx + 2] as u32 - pixels[rem_idx + 2] as u32;
            }
        }

        // Vertical pass: `temp` -> `pixels`.
        for x in 0..width {
            let mut sum_b = 0u32;
            let mut sum_g = 0u32;
            let mut sum_r = 0u32;
            for k in -(radius as isize)..=(radius as isize) {
                let sy = k.clamp(0, (height - 1) as isize) as usize;
                let idx = (sy * width + x) * 4;
                sum_b += temp[idx] as u32;
                sum_g += temp[idx + 1] as u32;
                sum_r += temp[idx + 2] as u32;
            }
            for y in 0..height {
                let dst = (y * width + x) * 4;
                pixels[dst] = ((sum_b + half) / window) as u8;
                pixels[dst + 1] = ((sum_g + half) / window) as u8;
                pixels[dst + 2] = ((sum_r + half) / window) as u8;
                pixels[dst + 3] = 255;

                let remove_y =
                    (y as isize - radius as isize).clamp(0, (height - 1) as isize) as usize;
                let add_y =
                    (y as isize + radius as isize + 1).clamp(0, (height - 1) as isize) as usize;
                let rem_idx = (remove_y * width + x) * 4;
                let add_idx = (add_y * width + x) * 4;
                sum_b = sum_b + temp[add_idx] as u32 - temp[rem_idx] as u32;
                sum_g = sum_g + temp[add_idx + 1] as u32 - temp[rem_idx + 1] as u32;
                sum_r = sum_r + temp[add_idx + 2] as u32 - temp[rem_idx + 2] as u32;
            }
        }
    }
}

/// Queries the visible window frame rectangle (including title bar, excluding invisible Win11 DWM
/// resize borders), the matching `DWM_TNP_RECTSOURCE` crop, and the monitor rectangle.
pub fn query_window_visual_geometry(hwnd_raw: usize) -> Option<WindowVisualGeometry> {
    #[cfg(target_os = "windows")]
    {
        win32_impl::query_window_visual_geometry(hwnd_raw)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        None
    }
}

/// Picks the deepest D3D11 mip level whose cropped dimensions remain at least `(dst_w, dst_h)` so
/// GPU `GenerateMips` performs 99%+ of the downsampling in VRAM and PCIe staging readback stays
/// within ~60–150 KB instead of 15–33 MB full-monitor frames.
fn select_gpu_mip_level(
    crop_w: usize,
    crop_h: usize,
    dst_w: usize,
    dst_h: usize,
    mip_count: u32,
) -> u32 {
    if mip_count <= 1 || dst_w == 0 || dst_h == 0 {
        return 0;
    }
    let mut mip = 0u32;
    while mip + 1 < mip_count {
        let next = mip + 1;
        if next >= usize::BITS {
            break;
        }
        if (crop_w >> next) >= dst_w && (crop_h >> next) >= dst_h {
            mip = next;
        } else {
            break;
        }
    }
    mip
}

#[cfg(target_os = "windows")]
mod win32_impl {
    use super::{
        DWM_ENTER_SETTLE_HOLD, DWM_EXIT_SETTLE_HOLD, DWM_MORPH_DURATION,
        DWM_SETTLE_FADE_OUT_DURATION, DwmTransitionRequest, DwmTransitionStyle, PhysicalRect,
        SCRIM_ENTER_SETTLE_HOLD, SCRIM_EXIT_SETTLE_HOLD, SCRIM_FADE_OUT_DURATION,
        SCRIM_MORPH_DURATION, WindowVisualGeometry, box_blur_bgra_in_place, rgb_to_colorref,
        sample_dwm_morph_rect, sample_scrim_alpha, sample_scrim_morph_rect, select_gpu_mip_level,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CPU_ACCESS_READ,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
        D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device,
        ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter,
        IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
    };
    use windows::core::Interface;
    use windows_sys::Win32::Foundation::{
        GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
    };
    use windows_sys::Win32::Graphics::Dwm::{
        DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
        DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DWMNCRP_DISABLED,
        DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_DONOTROUND, DwmExtendFrameIntoClientArea, DwmFlush, DwmGetWindowAttribute,
        DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
        DwmUpdateThumbnailProperties,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint, BitBlt,
        COLORONCOLOR, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection,
        CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, FillRect, GetDC,
        GetMonitorInfoW, HBITMAP, HBRUSH, HDC, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST,
        MONITORINFO, MonitorFromWindow, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject,
        SetStretchBltMode, StretchBlt, UpdateWindow,
    };
    use windows_sys::Win32::UI::Controls::MARGINS;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GW_HWNDPREV, GetClientRect, GetMessageW, GetWindow, GetWindowRect, HWND_TOPMOST, IsWindow,
        LWA_ALPHA, MA_NOACTIVATE, MSG, PM_REMOVE, PeekMessageW, PostMessageW, RegisterClassExW,
        SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage,
        ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_CLOSE, WM_ERASEBKGND, WM_MOUSEACTIVATE,
        WM_PAINT, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    const WM_APP_WAKE: u32 = WM_APP + 1;
    const WM_APP_QUIT: u32 = WM_APP + 2;

    /// Reusable offscreen GDI surface for `freeze_hwnd`, updated atomically via
    /// `UpdateLayeredWindow` so showing the freeze frame never allocates per transition, never
    /// triggers a second `WM_PAINT` `BitBlt`, and never flashes black/stale pixels.
    struct CachedFreezeBuffer {
        mem_dc: HDC,
        bmp: HBITMAP,
        old_obj: HGDIOBJ,
        width: i32,
        height: i32,
    }

    impl CachedFreezeBuffer {
        fn new() -> Self {
            Self {
                mem_dc: std::ptr::null_mut(),
                bmp: std::ptr::null_mut(),
                old_obj: std::ptr::null_mut(),
                width: 0,
                height: 0,
            }
        }

        fn release(&mut self) {
            unsafe {
                if !self.mem_dc.is_null() {
                    if !self.old_obj.is_null() {
                        let _ = SelectObject(self.mem_dc, self.old_obj);
                        self.old_obj = std::ptr::null_mut();
                    }
                    let _ = DeleteDC(self.mem_dc);
                    self.mem_dc = std::ptr::null_mut();
                }
                if !self.bmp.is_null() {
                    let _ = DeleteObject(self.bmp.cast());
                    self.bmp = std::ptr::null_mut();
                }
            }
            self.width = 0;
            self.height = 0;
        }

        fn capture_and_show(&mut self, freeze_hwnd: HWND, mon_rect: PhysicalRect) -> bool {
            let t0 = Instant::now();
            if freeze_hwnd.is_null() || mon_rect.width <= 0 || mon_rect.height <= 0 {
                tracing::debug!("fs_anim freeze capture_and_show skipped (invalid hwnd/rect)");
                return false;
            }
            unsafe {
                let screen_dc = GetDC(std::ptr::null_mut());
                if screen_dc.is_null() {
                    tracing::debug!(err = GetLastError(), "fs_anim freeze GetDC failed");
                    return false;
                }

                let mut reallocated = false;
                if self.mem_dc.is_null()
                    || self.bmp.is_null()
                    || self.width != mon_rect.width
                    || self.height != mon_rect.height
                {
                    reallocated = true;
                    self.release();
                    let mem_dc = CreateCompatibleDC(screen_dc);
                    if mem_dc.is_null() {
                        let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                        tracing::debug!(
                            err = GetLastError(),
                            "fs_anim freeze CreateCompatibleDC failed"
                        );
                        return false;
                    }
                    let bmp = CreateCompatibleBitmap(screen_dc, mon_rect.width, mon_rect.height);
                    if bmp.is_null() {
                        let _ = DeleteDC(mem_dc);
                        let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                        tracing::debug!(
                            err = GetLastError(),
                            "fs_anim freeze CreateCompatibleBitmap failed"
                        );
                        return false;
                    }
                    let old_obj = SelectObject(mem_dc, bmp.cast());
                    self.mem_dc = mem_dc;
                    self.bmp = bmp;
                    self.old_obj = old_obj;
                    self.width = mon_rect.width;
                    self.height = mon_rect.height;
                }

                let t_blt = Instant::now();
                let ok_blt = BitBlt(
                    self.mem_dc,
                    0,
                    0,
                    mon_rect.width,
                    mon_rect.height,
                    screen_dc,
                    mon_rect.left,
                    mon_rect.top,
                    SRCCOPY,
                );
                let blt_ms = t_blt.elapsed().as_secs_f32() * 1000.0;
                if ok_blt == 0 {
                    let err = GetLastError();
                    let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                    tracing::debug!(err, blt_ms, "fs_anim freeze BitBlt failed");
                    return false;
                }

                let pt_dst = POINT {
                    x: mon_rect.left,
                    y: mon_rect.top,
                };
                let size = SIZE {
                    cx: mon_rect.width,
                    cy: mon_rect.height,
                };
                let pt_src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: 0,
                };
                let t_ulw = Instant::now();
                let ok_ulw = UpdateLayeredWindow(
                    freeze_hwnd,
                    screen_dc,
                    &pt_dst,
                    &size,
                    self.mem_dc,
                    &pt_src,
                    0,
                    &blend,
                    ULW_ALPHA,
                );
                let ulw_ms = t_ulw.elapsed().as_secs_f32() * 1000.0;
                let err_ulw = if ok_ulw == 0 { GetLastError() } else { 0 };
                let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                if ok_ulw == 0 {
                    tracing::debug!(
                        err = err_ulw,
                        blt_ms,
                        ulw_ms,
                        "fs_anim freeze UpdateLayeredWindow failed"
                    );
                    return false;
                }

                let _ = SetWindowPos(
                    freeze_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = DwmFlush();
                tracing::debug!(
                    reallocated,
                    blt_ms = format_args!("{blt_ms:.1}"),
                    ulw_ms = format_args!("{ulw_ms:.1}"),
                    total_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    "fs_anim freeze shown"
                );
                true
            }
        }
    }

    impl Drop for CachedFreezeBuffer {
        fn drop(&mut self) {
            self.release();
        }
    }

    pub fn post_wake(hwnd_raw: usize) {
        if hwnd_raw != 0 {
            unsafe {
                let _ = PostMessageW(hwnd_raw as HWND, WM_APP_WAKE, 0, 0);
            }
        }
    }

    pub fn post_quit(hwnd_raw: usize) {
        if hwnd_raw != 0 {
            unsafe {
                let _ = PostMessageW(hwnd_raw as HWND, WM_APP_QUIT, 0, 0);
            }
        }
    }

    pub fn query_window_visual_geometry(hwnd_raw: usize) -> Option<WindowVisualGeometry> {
        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return None;
            }
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
            let mon_rect = PhysicalRect::from_ltrb(
                info.rcMonitor.left,
                info.rcMonitor.top,
                info.rcMonitor.right,
                info.rcMonitor.bottom,
            )?;

            let mut win_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let mut ext_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let has_win = GetWindowRect(hwnd, &mut win_rc) != 0;
            let has_ext = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&raw mut ext_rc).cast(),
                std::mem::size_of::<RECT>() as u32,
            ) == 0;

            if has_win
                && has_ext
                && let Some(win_rect) =
                    PhysicalRect::from_ltrb(win_rc.left, win_rc.top, win_rc.right, win_rc.bottom)
                && let Some(ext_rect) =
                    PhysicalRect::from_ltrb(ext_rc.left, ext_rc.top, ext_rc.right, ext_rc.bottom)
                && let Some(visible) = ext_rect.intersect(mon_rect)
            {
                let src_left = (visible.left - win_rect.left).max(0);
                let src_top = (visible.top - win_rect.top).max(0);
                let src_right =
                    ((visible.left + visible.width) - win_rect.left).min(win_rect.width);
                let src_bottom =
                    ((visible.top + visible.height) - win_rect.top).min(win_rect.height);
                let source_rect = PhysicalRect::from_ltrb(src_left, src_top, src_right, src_bottom);
                return Some(WindowVisualGeometry {
                    visible_rect: visible,
                    source_rect,
                    monitor_rect: mon_rect,
                });
            }

            // Fallback to client rect if extended frame bounds are unavailable.
            let mut client_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClientRect(hwnd, &mut client_rc) == 0 {
                return None;
            }
            let mut tl = POINT {
                x: client_rc.left,
                y: client_rc.top,
            };
            let mut br = POINT {
                x: client_rc.right,
                y: client_rc.bottom,
            };
            if ClientToScreen(hwnd, &mut tl) == 0 || ClientToScreen(hwnd, &mut br) == 0 {
                return None;
            }
            let client_screen = PhysicalRect::from_ltrb(tl.x, tl.y, br.x, br.y)?;
            let visible = client_screen.intersect(mon_rect)?;
            Some(WindowVisualGeometry {
                visible_rect: visible,
                source_rect: None,
                monitor_rect: mon_rect,
            })
        }
    }

    unsafe extern "system" fn overlay_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_ERASEBKGND => 1,
            WM_PAINT => unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                0
            },
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    pub(super) fn create_overlay_hwnd() -> HWND {
        let class_name: Vec<u16> = "VetraFsDwmOverlay\0".encode_utf16().collect();
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(overlay_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: std::ptr::null_mut(),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            let _ = RegisterClassExW(&wc);

            let ex_style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return std::ptr::null_mut();
            }

            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

            let corner_pref = DWMWCP_DONOTROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner_pref).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let nc_policy = DWMNCRP_DISABLED as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                (&raw const nc_policy).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            hwnd
        }
    }

    fn create_freeze_hwnd() -> HWND {
        let class_name: Vec<u16> = "VetraFsFreezeOverlay\0".encode_utf16().collect();
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(overlay_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: std::ptr::null_mut(),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            let _ = RegisterClassExW(&wc);

            let ex_style = WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST
                | WS_EX_NOACTIVATE
                | WS_EX_TRANSPARENT
                | WS_EX_LAYERED;
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return std::ptr::null_mut();
            }

            let corner_pref = DWMWCP_DONOTROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner_pref).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let nc_policy = DWMNCRP_DISABLED as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                (&raw const nc_policy).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            hwnd
        }
    }

    const DEFAULT_SCRIM_BG_COLORREF: u32 = 0x001C_1614; // #14161C in Win32 COLORREF (0x00BBGGRR)
    pub(super) const SCRIM_BLUR_WIDTH: i32 = 128;
    pub(super) const SCRIM_BLUR_HEIGHT: i32 = 72;
    const SCRIM_BLUR_RADIUS: usize = 7;
    const SCRIM_BLUR_PASSES: usize = 2;
    /// Off-screen coordinates for `blur_src_hwnd` so DWM keeps a live GPU texture for
    /// `DwmRegisterThumbnail` without ever showing the tiny `128×72` source surface on any monitor.
    const BLUR_SRC_OFFSCREEN_POS: i32 = -30_000;

    /// Active fallback color (from the browser theme) used if blurred DWM thumbnail capture is
    /// unavailable.
    static SCRIM_BG_COLORREF: AtomicU32 = AtomicU32::new(DEFAULT_SCRIM_BG_COLORREF);

    /// Fast GPU-side desktop duplicator kept alive only while in HTML5 fullscreen so exiting
    /// fullscreen captures the live frame in ~1–3 ms (instead of 30–43 ms GDI `GetDC(NULL)`
    /// readback), beating Chromium's ~16 ms non-fullscreen repaint and eliminating exit flicker.
    struct GpuMipChain {
        width: u32,
        height: u32,
        mip_levels: u32,
        tex: ID3D11Texture2D,
        srv: ID3D11ShaderResourceView,
    }

    /// Downsamples full-monitor VRAM textures on the GPU via `GenerateMips` and copies only the
    /// compact target mip sub-rectangle (~60–130 KB instead of 15–33 MB) across PCIe into system
    /// RAM for final bilinear resampling.
    pub(super) struct GpuTextureDownsampler {
        mip_chain: Option<GpuMipChain>,
        staging: Option<(u32, u32, ID3D11Texture2D)>,
    }

    impl GpuTextureDownsampler {
        pub(super) fn new() -> Self {
            Self {
                mip_chain: None,
                staging: None,
            }
        }

        pub(super) fn preallocate(
            &mut self,
            device: &ID3D11Device,
            src_w: u32,
            src_h: u32,
            dst_w: usize,
            dst_h: usize,
        ) {
            if src_w == 0 || src_h == 0 {
                return;
            }
            let mip_count = self
                .ensure_mip_chain(device, src_w, src_h)
                .map_or(1, |(levels, _, _)| levels);
            let mip_level =
                select_gpu_mip_level(src_w as usize, src_h as usize, dst_w, dst_h, mip_count);
            let stage_w = (src_w >> mip_level).max(1);
            let stage_h = (src_h >> mip_level).max(1);
            let _ = self.ensure_staging(device, stage_w, stage_h);
        }

        #[cfg(test)]
        pub(super) fn staging_dimensions(&self) -> Option<(u32, u32)> {
            self.staging.as_ref().map(|(w, h, _)| (*w, *h))
        }

        fn ensure_mip_chain(
            &mut self,
            device: &ID3D11Device,
            width: u32,
            height: u32,
        ) -> Option<(u32, ID3D11Texture2D, ID3D11ShaderResourceView)> {
            if let Some(ref chain) = self.mip_chain
                && chain.width == width
                && chain.height == height
            {
                return Some((chain.mip_levels, chain.tex.clone(), chain.srv.clone()));
            }
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 0,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
            };
            let mut tex: Option<ID3D11Texture2D> = None;
            unsafe {
                device.CreateTexture2D(&desc, None, Some(&mut tex)).ok()?;
            }
            let tex = tex?;
            let mut actual_desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { tex.GetDesc(&mut actual_desc) };
            let mip_levels = actual_desc.MipLevels.max(1);

            let mut srv: Option<ID3D11ShaderResourceView> = None;
            unsafe {
                device
                    .CreateShaderResourceView(&tex, None, Some(&mut srv))
                    .ok()?;
            }
            let srv = srv?;
            self.mip_chain = Some(GpuMipChain {
                width,
                height,
                mip_levels,
                tex: tex.clone(),
                srv: srv.clone(),
            });
            Some((mip_levels, tex, srv))
        }

        fn ensure_staging(
            &mut self,
            device: &ID3D11Device,
            width: u32,
            height: u32,
        ) -> Option<ID3D11Texture2D> {
            if let Some((w, h, ref tex)) = self.staging
                && w == width
                && h == height
            {
                return Some(tex.clone());
            }
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut tex: Option<ID3D11Texture2D> = None;
            unsafe {
                device.CreateTexture2D(&desc, None, Some(&mut tex)).ok()?;
            }
            let tex = tex?;
            self.staging = Some((width, height, tex.clone()));
            Some(tex)
        }

        #[allow(clippy::too_many_arguments)]
        pub(super) fn downsample_to_bgra(
            &mut self,
            device: &ID3D11Device,
            context: &ID3D11DeviceContext,
            src_tex: &ID3D11Texture2D,
            dst: &mut [u8],
            dst_w: usize,
            dst_h: usize,
            rel_rect: PhysicalRect,
            on_src_copied: impl FnOnce(),
        ) -> Result<(), ()> {
            let expected = dst_w.saturating_mul(dst_h).saturating_mul(4);
            if dst.len() < expected || dst_w == 0 || dst_h == 0 {
                return Err(());
            }
            let mut tex_desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { src_tex.GetDesc(&mut tex_desc) };
            if tex_desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                || tex_desc.Width == 0
                || tex_desc.Height == 0
            {
                return Err(());
            }

            let tex_w = tex_desc.Width as usize;
            let tex_h = tex_desc.Height as usize;
            let rel_x = (rel_rect.left.max(0) as usize).min(tex_w - 1);
            let rel_y = (rel_rect.top.max(0) as usize).min(tex_h - 1);
            let rel_w = (rel_rect.width.max(1) as usize).min(tex_w - rel_x);
            let rel_h = (rel_rect.height.max(1) as usize).min(tex_h - rel_y);

            let want_gpu_mips = select_gpu_mip_level(rel_w, rel_h, dst_w, dst_h, u32::MAX) > 0;
            let gpu_mip = if want_gpu_mips {
                self.ensure_mip_chain(device, tex_desc.Width, tex_desc.Height)
            } else {
                None
            };

            let (active_mip, src_box, staging) = if let Some((mip_count, mip_tex, mip_srv)) =
                gpu_mip
            {
                let mip_level = select_gpu_mip_level(rel_w, rel_h, dst_w, dst_h, mip_count);
                unsafe {
                    context.CopySubresourceRegion(&mip_tex, 0, 0, 0, 0, src_tex, 0, None);
                }
                // Release the DXGI desktop duplication frame immediately once copied in VRAM.
                on_src_copied();
                if mip_level > 0 {
                    unsafe {
                        context.GenerateMips(&mip_srv);
                    }
                }
                let src_box = compute_mip_crop_box(
                    tex_desc.Width,
                    tex_desc.Height,
                    mip_level,
                    rel_x,
                    rel_y,
                    rel_w,
                    rel_h,
                );
                let stage_w = src_box.right - src_box.left;
                let stage_h = src_box.bottom - src_box.top;
                let staging = self.ensure_staging(device, stage_w, stage_h).ok_or(())?;
                unsafe {
                    context.CopySubresourceRegion(
                        &staging,
                        0,
                        0,
                        0,
                        0,
                        &mip_tex,
                        mip_level,
                        Some(&src_box),
                    );
                }
                (mip_level, src_box, staging)
            } else {
                let src_box = compute_mip_crop_box(
                    tex_desc.Width,
                    tex_desc.Height,
                    0,
                    rel_x,
                    rel_y,
                    rel_w,
                    rel_h,
                );
                let stage_w = src_box.right - src_box.left;
                let stage_h = src_box.bottom - src_box.top;
                let staging = self.ensure_staging(device, stage_w, stage_h).ok_or(())?;
                unsafe {
                    context.CopySubresourceRegion(&staging, 0, 0, 0, 0, src_tex, 0, Some(&src_box));
                }
                on_src_copied();
                (0, src_box, staging)
            };

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            let map_ok = unsafe {
                context
                    .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .is_ok()
            };
            if !map_ok || mapped.pData.is_null() {
                return Err(());
            }

            let stage_w = (src_box.right - src_box.left) as usize;
            let stage_h = (src_box.bottom - src_box.top) as usize;
            let mip_tex_w = (tex_desc.Width >> active_mip).max(1) as f32;
            let mip_tex_h = (tex_desc.Height >> active_mip).max(1) as f32;
            let row_pitch = mapped.RowPitch as usize;
            let base = mapped.pData as *const u8;

            // Precompute horizontal bilinear taps once across columns.
            let mut x_taps = Vec::with_capacity(dst_w);
            let scale_x = mip_tex_w / tex_w as f32;
            let max_u = (stage_w.saturating_sub(1)) as f32;
            for dx in 0..dst_w {
                let src_cx = rel_x as f32 + (dx as f32 + 0.5) * (rel_w as f32 / dst_w as f32);
                let u = (src_cx * scale_x - src_box.left as f32 - 0.5).clamp(0.0, max_u);
                let x0 = u as usize;
                let x1 = (x0 + 1).min(stage_w - 1);
                let wx1 = ((u - x0 as f32) * 256.0 + 0.5) as u32;
                let wx0 = 256u32.saturating_sub(wx1);
                x_taps.push((x0 * 4, x1 * 4, wx0, wx1));
            }

            let scale_y = mip_tex_h / tex_h as f32;
            let max_v = (stage_h.saturating_sub(1)) as f32;
            for dy in 0..dst_h {
                let src_cy = rel_y as f32 + (dy as f32 + 0.5) * (rel_h as f32 / dst_h as f32);
                let v = (src_cy * scale_y - src_box.top as f32 - 0.5).clamp(0.0, max_v);
                let y0 = v as usize;
                let y1 = (y0 + 1).min(stage_h - 1);
                let wy1 = ((v - y0 as f32) * 256.0 + 0.5) as u32;
                let wy0 = 256u32.saturating_sub(wy1);

                let row0 = unsafe { base.add(y0 * row_pitch) };
                let row1 = unsafe { base.add(y1 * row_pitch) };
                let dst_row = dy * dst_w * 4;

                for (dx, &(x0_off, x1_off, wx0, wx1)) in x_taps.iter().enumerate() {
                    let p00 = unsafe { std::slice::from_raw_parts(row0.add(x0_off), 3) };
                    let p10 = unsafe { std::slice::from_raw_parts(row0.add(x1_off), 3) };
                    let p01 = unsafe { std::slice::from_raw_parts(row1.add(x0_off), 3) };
                    let p11 = unsafe { std::slice::from_raw_parts(row1.add(x1_off), 3) };
                    let out = &mut dst[dst_row + dx * 4..dst_row + dx * 4 + 4];
                    for c in 0..3 {
                        let top_mix = p00[c] as u32 * wx0 + p10[c] as u32 * wx1;
                        let bot_mix = p01[c] as u32 * wx0 + p11[c] as u32 * wx1;
                        out[c] = ((top_mix * wy0 + bot_mix * wy1 + 32_768) >> 16) as u8;
                    }
                    out[3] = 255;
                }
            }

            unsafe {
                context.Unmap(&staging, 0);
            }
            Ok(())
        }
    }

    fn compute_mip_crop_box(
        tex_w: u32,
        tex_h: u32,
        mip_level: u32,
        rel_x: usize,
        rel_y: usize,
        rel_w: usize,
        rel_h: usize,
    ) -> D3D11_BOX {
        let mip_tex_w = (tex_w >> mip_level).max(1);
        let mip_tex_h = (tex_h >> mip_level).max(1);
        let left = (((rel_x as u64 * mip_tex_w as u64) / tex_w as u64) as u32).min(mip_tex_w - 1);
        let top = (((rel_y as u64 * mip_tex_h as u64) / tex_h as u64) as u32).min(mip_tex_h - 1);
        let right = (((rel_x + rel_w) as u64 * mip_tex_w as u64).div_ceil(tex_w as u64) as u32)
            .clamp(left + 1, mip_tex_w);
        let bottom = (((rel_y + rel_h) as u64 * mip_tex_h as u64).div_ceil(tex_h as u64) as u32)
            .clamp(top + 1, mip_tex_h);
        D3D11_BOX {
            left,
            top,
            front: 0,
            right,
            bottom,
            back: 1,
        }
    }

    pub(super) struct DxgiMonitorDuplicator {
        monitor_rect: PhysicalRect,
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        duplication: IDXGIOutputDuplication,
        downsampler: GpuTextureDownsampler,
        cached_bgra: Vec<u8>,
        cached_dims: (usize, usize),
    }

    impl DxgiMonitorDuplicator {
        pub(super) fn open(monitor_rect: PhysicalRect) -> Option<Self> {
            let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1().ok()? };
            let mut adapter_idx = 0u32;
            loop {
                let adapter = match unsafe { factory.EnumAdapters1(adapter_idx) } {
                    Ok(a) => a,
                    Err(_) => break,
                };
                adapter_idx += 1;

                let mut output_idx = 0u32;
                loop {
                    let output = match unsafe { adapter.EnumOutputs(output_idx) } {
                        Ok(o) => o,
                        Err(_) => break,
                    };
                    output_idx += 1;

                    let Ok(desc) = (unsafe { output.GetDesc() }) else {
                        continue;
                    };
                    let rc = desc.DesktopCoordinates;
                    let matches = rc.left == monitor_rect.left
                        && rc.top == monitor_rect.top
                        && rc.right == monitor_rect.left + monitor_rect.width
                        && rc.bottom == monitor_rect.top + monitor_rect.height;
                    if !matches {
                        continue;
                    }

                    let adapter_base: IDXGIAdapter = adapter.cast().ok()?;
                    let mut device: Option<ID3D11Device> = None;
                    let mut context: Option<ID3D11DeviceContext> = None;
                    unsafe {
                        D3D11CreateDevice(
                            &adapter_base,
                            D3D_DRIVER_TYPE_UNKNOWN,
                            Default::default(),
                            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                            None,
                            D3D11_SDK_VERSION,
                            Some(&mut device),
                            None,
                            Some(&mut context),
                        )
                        .ok()?;
                    }
                    let device = device?;
                    let context = context?;
                    let output1: IDXGIOutput1 = output.cast().ok()?;
                    let duplication = unsafe { output1.DuplicateOutput(&device).ok()? };
                    let mut this = Self {
                        monitor_rect,
                        device,
                        context,
                        duplication,
                        downsampler: GpuTextureDownsampler::new(),
                        cached_bgra: Vec::new(),
                        cached_dims: (0, 0),
                    };
                    this.downsampler.preallocate(
                        &this.device,
                        monitor_rect.width as u32,
                        monitor_rect.height as u32,
                        SCRIM_BLUR_WIDTH as usize,
                        SCRIM_BLUR_HEIGHT as usize,
                    );
                    return Some(this);
                }
            }
            None
        }

        #[cfg(test)]
        pub(super) fn staging_dimensions(&self) -> Option<(u32, u32)> {
            self.downsampler.staging_dimensions()
        }

        /// Primes the cached full-monitor BGRA frame right after entering fullscreen so a static
        /// fullscreen page (`DXGI_ERROR_WAIT_TIMEOUT`) still has an instant 0 ms capture on exit.
        pub(super) fn prime(&mut self, dst_w: usize, dst_h: usize) -> bool {
            let mut buf = vec![0u8; dst_w * dst_h * 4];
            let full = PhysicalRect {
                left: 0,
                top: 0,
                width: self.monitor_rect.width,
                height: self.monitor_rect.height,
            };
            for _ in 0..2 {
                if let Ok(true) = self.capture_downsampled_bgra(&mut buf, dst_w, dst_h, full, 50) {
                    return true;
                }
            }
            false
        }

        /// Captures the current monitor frame (cropped to monitor-relative `rel_rect`) into a
        /// tightly packed `dst_w × dst_h` BGRA buffer.
        ///
        /// Returns `Ok(true)` on a fresh GPU frame, `Ok(false)` when no new DWM frame arrived
        /// (`DXGI_ERROR_WAIT_TIMEOUT`) and the cached frame was reused, or `Err(())` on failure.
        pub(super) fn capture_downsampled_bgra(
            &mut self,
            dst: &mut [u8],
            dst_w: usize,
            dst_h: usize,
            rel_rect: PhysicalRect,
            timeout_ms: u32,
        ) -> Result<bool, ()> {
            let expected = dst_w.saturating_mul(dst_h).saturating_mul(4);
            if dst.len() < expected || dst_w == 0 || dst_h == 0 {
                return Err(());
            }

            let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            let acquire_res = unsafe {
                self.duplication
                    .AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource)
            };
            match acquire_res {
                Ok(()) => {
                    let mut frame_released = false;
                    let is_valid_frame =
                        frame_info.LastPresentTime != 0 || frame_info.AccumulatedFrames != 0;
                    let result = if is_valid_frame {
                        if let Some(res) = resource
                            && let Ok(desktop_tex) = res.cast::<ID3D11Texture2D>()
                        {
                            let duplication = &self.duplication;
                            let copy_res = self.downsampler.downsample_to_bgra(
                                &self.device,
                                &self.context,
                                &desktop_tex,
                                dst,
                                dst_w,
                                dst_h,
                                rel_rect,
                                || {
                                    if !frame_released {
                                        frame_released = true;
                                        let _ = unsafe { duplication.ReleaseFrame() };
                                    }
                                },
                            );
                            if copy_res.is_ok() {
                                if rel_rect.left == 0
                                    && rel_rect.top == 0
                                    && rel_rect.width == self.monitor_rect.width
                                    && rel_rect.height == self.monitor_rect.height
                                {
                                    self.cached_bgra.clear();
                                    self.cached_bgra.extend_from_slice(&dst[..expected]);
                                    self.cached_dims = (dst_w, dst_h);
                                }
                                Ok(true)
                            } else {
                                Err(())
                            }
                        } else {
                            Err(())
                        }
                    } else {
                        // First call after `DuplicateOutput` can return an empty frame; reuse cache
                        // if available or let the caller retry/fall back.
                        if self.cached_dims == (dst_w, dst_h) && self.cached_bgra.len() == expected
                        {
                            dst[..expected].copy_from_slice(&self.cached_bgra);
                            Ok(false)
                        } else {
                            Err(())
                        }
                    };
                    if !frame_released {
                        let _ = unsafe { self.duplication.ReleaseFrame() };
                    }
                    result
                }
                Err(err) if err.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    if self.cached_dims == (dst_w, dst_h) && self.cached_bgra.len() == expected {
                        dst[..expected].copy_from_slice(&self.cached_bgra);
                        Ok(false)
                    } else {
                        Err(())
                    }
                }
                Err(_) => Err(()),
            }
        }
    }

    /// Reusable low-resolution 32-bit DIB used to capture and blur the source frame, then upload
    /// it atomically to `blur_src_hwnd` (`UpdateLayeredWindow`, ~0.1 ms) so DWM scales and fades
    /// it on the GPU at native monitor refresh rate (60–240 Hz) with zero CPU `StretchBlt`.
    pub(super) struct CachedScrimBlur {
        mem_dc: HDC,
        bmp: HBITMAP,
        bits: *mut u8,
        old_obj: HGDIOBJ,
        width: i32,
        height: i32,
    }

    impl CachedScrimBlur {
        pub(super) fn new() -> Self {
            Self {
                mem_dc: std::ptr::null_mut(),
                bmp: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
                old_obj: std::ptr::null_mut(),
                width: 0,
                height: 0,
            }
        }

        fn ensure_allocated(&mut self, screen_dc: HDC) -> bool {
            if !self.mem_dc.is_null() && !self.bmp.is_null() && !self.bits.is_null() {
                return true;
            }
            self.release();
            unsafe {
                let mem_dc = CreateCompatibleDC(screen_dc);
                if mem_dc.is_null() {
                    return false;
                }
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: SCRIM_BLUR_WIDTH,
                    biHeight: -SCRIM_BLUR_HEIGHT, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                };
                let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                let bmp = CreateDIBSection(
                    mem_dc,
                    &bmi,
                    DIB_RGB_COLORS,
                    &mut bits,
                    std::ptr::null_mut(),
                    0,
                );
                if bmp.is_null() || bits.is_null() {
                    if !bmp.is_null() {
                        let _ = DeleteObject(bmp.cast());
                    }
                    let _ = DeleteDC(mem_dc);
                    return false;
                }
                let old_obj = SelectObject(mem_dc, bmp.cast());
                self.mem_dc = mem_dc;
                self.bmp = bmp;
                self.bits = bits.cast::<u8>();
                self.old_obj = old_obj;
                self.width = SCRIM_BLUR_WIDTH;
                self.height = SCRIM_BLUR_HEIGHT;
                true
            }
        }

        pub(super) fn capture_blur_and_upload(
            &mut self,
            blur_src_hwnd: HWND,
            monitor_rect: PhysicalRect,
            from_rect: PhysicalRect,
            dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
        ) -> bool {
            if blur_src_hwnd.is_null() || from_rect.width <= 0 || from_rect.height <= 0 {
                return false;
            }
            let src_screen_rect = PhysicalRect {
                left: monitor_rect.left + from_rect.left,
                top: monitor_rect.top + from_rect.top,
                width: from_rect.width,
                height: from_rect.height,
            };
            let t0 = Instant::now();
            unsafe {
                let screen_dc = GetDC(std::ptr::null_mut());
                if screen_dc.is_null() {
                    return false;
                }
                if !self.ensure_allocated(screen_dc) {
                    let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                    return false;
                }

                let len = (self.width as usize) * (self.height as usize) * 4;
                let slice = std::slice::from_raw_parts_mut(self.bits, len);

                let t_cap = Instant::now();
                let mut source_kind = "gdi";
                let mut captured = false;
                if let Some(dupl) = dxgi_dupl.as_mut()
                    && dupl.monitor_rect == monitor_rect
                {
                    match dupl.capture_downsampled_bgra(
                        slice,
                        self.width as usize,
                        self.height as usize,
                        from_rect,
                        0,
                    ) {
                        Ok(fresh) => {
                            captured = true;
                            source_kind = if fresh { "dxgi_live" } else { "dxgi_cached" };
                        }
                        Err(()) => {
                            // Drop stale/lost duplication session and fall back to GDI.
                            *dxgi_dupl = None;
                        }
                    }
                }
                if !captured {
                    let _ = SetStretchBltMode(self.mem_dc, COLORONCOLOR);
                    let ok = StretchBlt(
                        self.mem_dc,
                        0,
                        0,
                        self.width,
                        self.height,
                        screen_dc,
                        src_screen_rect.left,
                        src_screen_rect.top,
                        src_screen_rect.width,
                        src_screen_rect.height,
                        SRCCOPY,
                    );
                    if ok == 0 {
                        let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                        return false;
                    }
                }
                let cap_ms = t_cap.elapsed().as_secs_f32() * 1000.0;

                let t_blur = Instant::now();
                box_blur_bgra_in_place(
                    slice,
                    self.width as usize,
                    self.height as usize,
                    SCRIM_BLUR_RADIUS,
                    SCRIM_BLUR_PASSES,
                );
                let blur_ms = t_blur.elapsed().as_secs_f32() * 1000.0;

                let pt_dst = POINT {
                    x: BLUR_SRC_OFFSCREEN_POS,
                    y: BLUR_SRC_OFFSCREEN_POS,
                };
                let size = SIZE {
                    cx: self.width,
                    cy: self.height,
                };
                let pt_src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: 0,
                };
                let t_ulw = Instant::now();
                let ok_ulw = UpdateLayeredWindow(
                    blur_src_hwnd,
                    screen_dc,
                    &pt_dst,
                    &size,
                    self.mem_dc,
                    &pt_src,
                    0,
                    &blend,
                    ULW_ALPHA,
                );
                let ulw_ms = t_ulw.elapsed().as_secs_f32() * 1000.0;
                let _ = ReleaseDC(std::ptr::null_mut(), screen_dc);
                if ok_ulw == 0 {
                    return false;
                }
                let _ = ShowWindow(blur_src_hwnd, SW_SHOWNOACTIVATE);
                tracing::debug!(
                    source = source_kind,
                    cap_ms = format_args!("{cap_ms:.2}"),
                    blur_ms = format_args!("{blur_ms:.2}"),
                    ulw_ms = format_args!("{ulw_ms:.2}"),
                    total_ms = format_args!("{:.2}", t0.elapsed().as_secs_f32() * 1000.0),
                    "fs_anim scrim blur ready"
                );
                true
            }
        }

        fn release(&mut self) {
            unsafe {
                if !self.mem_dc.is_null() {
                    if !self.old_obj.is_null() {
                        let _ = SelectObject(self.mem_dc, self.old_obj);
                        self.old_obj = std::ptr::null_mut();
                    }
                    let _ = DeleteDC(self.mem_dc);
                    self.mem_dc = std::ptr::null_mut();
                }
                if !self.bmp.is_null() {
                    let _ = DeleteObject(self.bmp.cast());
                    self.bmp = std::ptr::null_mut();
                }
            }
            self.bits = std::ptr::null_mut();
            self.width = 0;
            self.height = 0;
        }
    }

    impl Drop for CachedScrimBlur {
        fn drop(&mut self) {
            self.release();
        }
    }

    pub(super) fn create_blur_src_hwnd() -> HWND {
        let class_name: Vec<u16> = "VetraFsBlurSource\0".encode_utf16().collect();
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(overlay_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: std::ptr::null_mut(),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            let _ = RegisterClassExW(&wc);

            let ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                BLUR_SRC_OFFSCREEN_POS,
                BLUR_SRC_OFFSCREEN_POS,
                SCRIM_BLUR_WIDTH,
                SCRIM_BLUR_HEIGHT,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return std::ptr::null_mut();
            }
            let corner_pref = DWMWCP_DONOTROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner_pref).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let nc_policy = DWMNCRP_DISABLED as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                (&raw const nc_policy).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            hwnd
        }
    }

    unsafe extern "system" fn scrim_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_ERASEBKGND => 1,
            WM_PAINT => unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !hdc.is_null() {
                    let mut client_rc: RECT = std::mem::zeroed();
                    let paint_rc = if GetClientRect(hwnd, &mut client_rc) != 0 {
                        client_rc
                    } else {
                        ps.rcPaint
                    };
                    let brush = CreateSolidBrush(SCRIM_BG_COLORREF.load(Ordering::Relaxed));
                    if !brush.is_null() {
                        let _ = FillRect(hdc, &paint_rc, brush);
                        let _ = DeleteObject(brush.cast());
                    }
                }
                let _ = EndPaint(hwnd, &ps);
                0
            },
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn create_scrim_hwnd() -> (HWND, HBRUSH) {
        let class_name: Vec<u16> = "VetraFsScrimOverlay\0".encode_utf16().collect();
        unsafe {
            let brush = CreateSolidBrush(DEFAULT_SCRIM_BG_COLORREF);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(scrim_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: std::ptr::null_mut(),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: brush,
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            let _ = RegisterClassExW(&wc);

            let ex_style = WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST
                | WS_EX_NOACTIVATE
                | WS_EX_TRANSPARENT
                | WS_EX_LAYERED;
            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return (std::ptr::null_mut(), brush);
            }

            let corner_pref = DWMWCP_DONOTROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner_pref).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let nc_policy = DWMNCRP_DISABLED as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                (&raw const nc_policy).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let _ = SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
            (hwnd, brush)
        }
    }

    fn hide_freeze_overlay(freeze_hwnd: HWND) {
        unsafe {
            let _ = ShowWindow(freeze_hwnd, SW_HIDE);
        }
    }

    fn drain_overlay_messages(overlay_hwnd: HWND) -> bool {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            // Pump messages for ALL windows on this thread (`overlay_hwnd`, `freeze_hwnd`,
            // `scrim_hwnd`), not just `overlay_hwnd`. Filtering `PeekMessageW`/`GetMessageW` to
            // one HWND leaves queued messages for `scrim_hwnd` unread, triggering Windows' 5-second
            // ghost-window ("Not Responding") replacement after repeated fullscreen toggles.
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_APP_QUIT
                    || (msg.message == WM_CLOSE && msg.hwnd == overlay_hwnd)
                {
                    return false;
                }
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }
        true
    }

    /// Returns `true` if `target` sits above `reference` in the Win32 Z-order.
    fn is_hwnd_above(target: HWND, reference: HWND) -> bool {
        if target.is_null() || reference.is_null() {
            return false;
        }
        unsafe {
            let mut cur = GetWindow(reference, GW_HWNDPREV);
            let mut steps = 0;
            while !cur.is_null() && steps < 256 {
                if cur == target {
                    return true;
                }
                cur = GetWindow(cur, GW_HWNDPREV);
                steps += 1;
            }
        }
        false
    }

    fn wait_vsync_hold(
        overlay_hwnd: HWND,
        duration: Duration,
        keep_topmost: Option<HWND>,
        is_current: &impl Fn() -> bool,
    ) {
        let hold_start = Instant::now();
        while is_current()
            && hold_start.elapsed() < duration
            && drain_overlay_messages(overlay_hwnd)
        {
            if let Some(top_hwnd) = keep_topmost {
                unsafe {
                    let _ = SetWindowPos(
                        top_hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            unsafe {
                let _ = DwmFlush();
            }
        }
    }

    fn update_thumbnail(
        thumb: isize,
        rect: PhysicalRect,
        source_rect: Option<PhysicalRect>,
        opacity: u8,
    ) {
        let (dw_flags, rc_source, client_only) = if let Some(src) = source_rect {
            (
                DWM_TNP_RECTDESTINATION
                    | DWM_TNP_RECTSOURCE
                    | DWM_TNP_OPACITY
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                RECT {
                    left: src.left,
                    top: src.top,
                    right: src.left + src.width,
                    bottom: src.top + src.height,
                },
                0,
            )
        } else {
            (
                DWM_TNP_RECTDESTINATION
                    | DWM_TNP_OPACITY
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                1,
            )
        };
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: dw_flags,
            rcDestination: RECT {
                left: rect.left,
                top: rect.top,
                right: rect.left + rect.width,
                bottom: rect.top + rect.height,
            },
            rcSource: rc_source,
            opacity,
            fVisible: 1,
            fSourceClientAreaOnly: client_only,
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(thumb, &props);
        }
    }

    fn place_scrim_rect(
        scrim_hwnd: HWND,
        monitor_rect: PhysicalRect,
        rel_rect: PhysicalRect,
        show: bool,
    ) {
        let flags = if show {
            SWP_NOACTIVATE | SWP_SHOWWINDOW
        } else {
            SWP_NOACTIVATE
        };
        unsafe {
            let _ = SetWindowPos(
                scrim_hwnd,
                HWND_TOPMOST,
                monitor_rect.left + rel_rect.left,
                monitor_rect.top + rel_rect.top,
                rel_rect.width,
                rel_rect.height,
                flags,
            );
            let _ = UpdateWindow(scrim_hwnd);
        }
    }

    fn animate_scrim_alpha(
        overlay_hwnd: HWND,
        scrim_hwnd: HWND,
        duration: Duration,
        fade_in: bool,
        is_current: &impl Fn() -> bool,
    ) -> u32 {
        let start = Instant::now();
        let mut frames = 0u32;
        while is_current() && drain_overlay_messages(overlay_hwnd) {
            let elapsed = start.elapsed();
            let alpha = sample_scrim_alpha(elapsed, duration, fade_in);
            unsafe {
                let _ = SetLayeredWindowAttributes(scrim_hwnd, 0, alpha, LWA_ALPHA);
            }
            frames += 1;
            if elapsed >= duration {
                break;
            }
            unsafe {
                let _ = DwmFlush();
            }
        }
        if is_current() {
            let final_alpha = if fade_in { 255 } else { 0 };
            unsafe {
                let _ = SetLayeredWindowAttributes(scrim_hwnd, 0, final_alpha, LWA_ALPHA);
                let _ = DwmFlush();
            }
        }
        frames
    }

    fn animate_scrim_morph(
        overlay_hwnd: HWND,
        scrim_hwnd: HWND,
        monitor_rect: PhysicalRect,
        from_rect: PhysicalRect,
        to_rect: PhysicalRect,
        is_current: &impl Fn() -> bool,
    ) -> u32 {
        let start = Instant::now();
        let mut frames = 0u32;
        while is_current() && drain_overlay_messages(overlay_hwnd) {
            let elapsed = start.elapsed();
            let cur = sample_scrim_morph_rect(from_rect, to_rect, elapsed);
            place_scrim_rect(scrim_hwnd, monitor_rect, cur, false);
            frames += 1;
            if elapsed >= SCRIM_MORPH_DURATION {
                break;
            }
            unsafe {
                let _ = DwmFlush();
            }
        }
        if is_current() {
            place_scrim_rect(scrim_hwnd, monitor_rect, to_rect, false);
            unsafe {
                let _ = DwmFlush();
            }
        }
        frames
    }

    fn animate_blur_thumb_morph(
        overlay_hwnd: HWND,
        thumb: isize,
        src_rect: Option<PhysicalRect>,
        from_rect: PhysicalRect,
        to_rect: PhysicalRect,
        is_current: &impl Fn() -> bool,
    ) -> u32 {
        let start = Instant::now();
        let mut frames = 0u32;
        while is_current() && drain_overlay_messages(overlay_hwnd) {
            let elapsed = start.elapsed();
            let cur = sample_scrim_morph_rect(from_rect, to_rect, elapsed);
            update_thumbnail(thumb, cur, src_rect, 255);
            frames += 1;
            if elapsed >= SCRIM_MORPH_DURATION {
                break;
            }
            unsafe {
                let _ = DwmFlush();
            }
        }
        if is_current() {
            update_thumbnail(thumb, to_rect, src_rect, 255);
            unsafe {
                let _ = DwmFlush();
            }
        }
        frames
    }

    fn animate_blur_thumb_fade_out(
        overlay_hwnd: HWND,
        thumb: isize,
        src_rect: Option<PhysicalRect>,
        target_rect: PhysicalRect,
        is_current: &impl Fn() -> bool,
    ) -> u32 {
        let start = Instant::now();
        let mut frames = 0u32;
        while is_current() && drain_overlay_messages(overlay_hwnd) {
            let elapsed = start.elapsed();
            let alpha = sample_scrim_alpha(elapsed, SCRIM_FADE_OUT_DURATION, false);
            update_thumbnail(thumb, target_rect, src_rect, alpha);
            frames += 1;
            if elapsed >= SCRIM_FADE_OUT_DURATION {
                break;
            }
            unsafe {
                let _ = DwmFlush();
            }
        }
        if is_current() {
            update_thumbnail(thumb, target_rect, src_rect, 0);
            unsafe {
                let _ = DwmFlush();
            }
        }
        frames
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_scrim_zoom_transition(
        overlay_hwnd: HWND,
        scrim_hwnd: HWND,
        blur_src_hwnd: HWND,
        main_hwnd: HWND,
        scrim_blur: &mut CachedScrimBlur,
        dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
        scrim_color_rgb: (u8, u8, u8),
        monitor_rect: PhysicalRect,
        from_rect: PhysicalRect,
        to_rect: PhysicalRect,
        entering: bool,
        on_scrim_opaque: &mut Option<Box<dyn FnOnce() + Send + 'static>>,
        on_apply: &mut Option<Box<dyn FnOnce() + Send + 'static>>,
        t0: Instant,
        is_current: &impl Fn() -> bool,
    ) {
        // Capture and intentionally blur the current source frame into a compact 128×72 layered
        // off-screen window, then scale and fade it on the GPU via `DwmRegisterThumbnail` on
        // `overlay_hwnd` (0.05 ms/frame, native refresh rate, smooth hardware filtering).
        SCRIM_BG_COLORREF.store(rgb_to_colorref(scrim_color_rgb), Ordering::Relaxed);
        let blur_ready =
            scrim_blur.capture_blur_and_upload(blur_src_hwnd, monitor_rect, from_rect, dxgi_dupl);
        let mut blur_thumb: isize = 0;
        if blur_ready && is_current() {
            let hr = unsafe { DwmRegisterThumbnail(overlay_hwnd, blur_src_hwnd, &mut blur_thumb) };
            if hr < 0 {
                blur_thumb = 0;
            }
        }

        if blur_thumb != 0 {
            let blur_src_rect = Some(PhysicalRect {
                left: 0,
                top: 0,
                width: SCRIM_BLUR_WIDTH,
                height: SCRIM_BLUR_HEIGHT,
            });
            // 1. Show the blurred thumbnail over `from_rect` immediately opaque so Chromium's
            //    async HTML5 fullscreen layout change cannot flash through.
            update_thumbnail(blur_thumb, from_rect, blur_src_rect, 255);
            unsafe {
                let _ = SetWindowPos(
                    overlay_hwnd,
                    HWND_TOPMOST,
                    monitor_rect.left,
                    monitor_rect.top,
                    monitor_rect.width,
                    monitor_rect.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                );
                let _ = DwmFlush();
            }
            tracing::debug!(
                t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                entering,
                mode = "dwm_blur",
                "fs_anim scrim opaque"
            );
            if is_current()
                && let Some(f) = on_scrim_opaque.take()
            {
                f();
            }

            let final_rect = if entering {
                // 2a. ENTER: smoothly expand the blurred glass from windowed bounds to full
                //     monitor on the GPU at native refresh rate.
                let morph_frames = animate_blur_thumb_morph(
                    overlay_hwnd,
                    blur_thumb,
                    blur_src_rect,
                    from_rect,
                    to_rect,
                    is_current,
                );
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    entering,
                    morph_frames,
                    "fs_anim scrim morph_done"
                );

                // 3a. Resize the real browser + CEF behind the full-monitor blurred glass.
                if is_current() {
                    if let Some(f) = on_apply.take() {
                        f();
                    }
                    wait_vsync_hold(
                        overlay_hwnd,
                        SCRIM_ENTER_SETTLE_HOLD,
                        Some(overlay_hwnd),
                        is_current,
                    );
                    tracing::debug!(
                        t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                        entering,
                        main_above_scrim = is_hwnd_above(main_hwnd, overlay_hwnd),
                        "fs_anim scrim hold_done"
                    );
                }
                to_rect
            } else {
                // 2b. EXIT: restore the real browser + CEF behind the full-monitor blurred glass.
                if is_current() {
                    if let Some(f) = on_apply.take() {
                        f();
                    }
                    wait_vsync_hold(
                        overlay_hwnd,
                        SCRIM_EXIT_SETTLE_HOLD,
                        Some(overlay_hwnd),
                        is_current,
                    );
                    tracing::debug!(
                        t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                        entering,
                        main_above_scrim = is_hwnd_above(main_hwnd, overlay_hwnd),
                        "fs_anim scrim hold_done"
                    );
                }

                // 3b. Query actual restored window bounds and smoothly shrink the blurred glass
                //     to land 1:1 on the restored frame.
                let target_rect = match query_window_visual_geometry(main_hwnd as usize) {
                    Some(geom) if geom.monitor_rect == monitor_rect => {
                        geom.visible_rect.relative_to(monitor_rect)
                    }
                    _ => to_rect,
                };
                let morph_frames = animate_blur_thumb_morph(
                    overlay_hwnd,
                    blur_thumb,
                    blur_src_rect,
                    from_rect,
                    target_rect,
                    is_current,
                );
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    entering,
                    morph_frames,
                    ?target_rect,
                    "fs_anim scrim morph_done"
                );
                target_rect
            };

            // 4. Symmetrically fade out the blurred glass on the GPU over the settled target.
            let fade_out_frames = animate_blur_thumb_fade_out(
                overlay_hwnd,
                blur_thumb,
                blur_src_rect,
                final_rect,
                is_current,
            );
            unsafe {
                let _ = DwmUnregisterThumbnail(blur_thumb);
                let _ = ShowWindow(overlay_hwnd, SW_HIDE);
                let _ = ShowWindow(blur_src_hwnd, SW_HIDE);
            }
            tracing::debug!(
                t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                entering,
                fade_out_frames,
                "fs_anim scrim reveal_done"
            );
            return;
        }

        // Fallback: solid theme-colored `scrim_hwnd` if screen capture or DWM thumbnail failed.
        if !blur_src_hwnd.is_null() {
            unsafe {
                let _ = ShowWindow(blur_src_hwnd, SW_HIDE);
            }
        }
        if scrim_hwnd.is_null() {
            if let Some(f) = on_apply.take() {
                f();
            }
            return;
        }

        unsafe {
            let _ = SetLayeredWindowAttributes(scrim_hwnd, 0, 255, LWA_ALPHA);
            let _ = InvalidateRect(scrim_hwnd, std::ptr::null(), 0);
        }
        place_scrim_rect(scrim_hwnd, monitor_rect, from_rect, true);
        tracing::debug!(
            t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
            entering,
            mode = "solid_fallback",
            "fs_anim scrim opaque"
        );
        if is_current()
            && let Some(f) = on_scrim_opaque.take()
        {
            f();
        }

        if entering {
            let morph_frames = animate_scrim_morph(
                overlay_hwnd,
                scrim_hwnd,
                monitor_rect,
                from_rect,
                to_rect,
                is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                entering,
                morph_frames,
                "fs_anim scrim morph_done"
            );

            if is_current() {
                if let Some(f) = on_apply.take() {
                    f();
                }
                wait_vsync_hold(
                    overlay_hwnd,
                    SCRIM_ENTER_SETTLE_HOLD,
                    Some(scrim_hwnd),
                    is_current,
                );
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    entering,
                    main_above_scrim = is_hwnd_above(main_hwnd, scrim_hwnd),
                    "fs_anim scrim hold_done"
                );
            }
        } else {
            if is_current() {
                if let Some(f) = on_apply.take() {
                    f();
                }
                wait_vsync_hold(
                    overlay_hwnd,
                    SCRIM_EXIT_SETTLE_HOLD,
                    Some(scrim_hwnd),
                    is_current,
                );
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    entering,
                    main_above_scrim = is_hwnd_above(main_hwnd, scrim_hwnd),
                    "fs_anim scrim hold_done"
                );
            }

            let target_rect = match query_window_visual_geometry(main_hwnd as usize) {
                Some(geom) if geom.monitor_rect == monitor_rect => {
                    geom.visible_rect.relative_to(monitor_rect)
                }
                _ => to_rect,
            };
            let morph_frames = animate_scrim_morph(
                overlay_hwnd,
                scrim_hwnd,
                monitor_rect,
                from_rect,
                target_rect,
                is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                entering,
                morph_frames,
                ?target_rect,
                "fs_anim scrim morph_done"
            );
        }

        let fade_out_frames = animate_scrim_alpha(
            overlay_hwnd,
            scrim_hwnd,
            SCRIM_FADE_OUT_DURATION,
            false,
            is_current,
        );
        unsafe {
            let _ = ShowWindow(scrim_hwnd, SW_HIDE);
        }
        tracing::debug!(
            t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
            entering,
            fade_out_frames,
            "fs_anim scrim reveal_done"
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_transition(
        overlay_hwnd: HWND,
        freeze_hwnd: HWND,
        scrim_hwnd: HWND,
        blur_src_hwnd: HWND,
        freeze_buf: &mut CachedFreezeBuffer,
        scrim_blur: &mut CachedScrimBlur,
        dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
        req: DwmTransitionRequest,
        generation: &AtomicU64,
    ) {
        let mut on_scrim_opaque = req.on_scrim_opaque;
        let mut on_apply = Some(req.on_apply_fullscreen);
        let mut on_complete = Some(req.on_complete);

        let main_hwnd = req.main_hwnd_raw as HWND;
        if main_hwnd.is_null() || unsafe { IsWindow(main_hwnd) } == 0 {
            if let Some(f) = on_apply.take() {
                f();
            }
            if let Some(f) = on_complete.take() {
                f();
            }
            return;
        }

        let is_current = || generation.load(Ordering::SeqCst) == req.generation;
        if !is_current() {
            return;
        }

        let t0 = Instant::now();
        tracing::debug!(
            gen = req.generation,
            entering = req.entering,
            style = ?req.style,
            from = ?req.from_rect,
            to = ?req.to_rect,
            mon = ?req.monitor_rect,
            "fs_anim start"
        );

        if req.style == DwmTransitionStyle::ScrimZoom {
            execute_scrim_zoom_transition(
                overlay_hwnd,
                scrim_hwnd,
                blur_src_hwnd,
                main_hwnd,
                scrim_blur,
                dxgi_dupl,
                req.scrim_color_rgb,
                req.monitor_rect,
                req.from_rect,
                req.to_rect,
                req.entering,
                &mut on_scrim_opaque,
                &mut on_apply,
                t0,
                &is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                gen = req.generation,
                entering = req.entering,
                style = ?req.style,
                still_current = is_current(),
                "fs_anim complete"
            );
            if is_current() {
                if let Some(f) = on_apply.take() {
                    f();
                }
                if let Some(f) = on_complete.take() {
                    f();
                }
                if req.entering {
                    // Prepare DXGI desktop duplication only while in HTML5 fullscreen so exiting
                    // fullscreen captures the live frame in ~1–3 ms instead of 30–43 ms GDI readback.
                    unsafe {
                        let _ = DwmFlush();
                    }
                    if is_current() {
                        let needs_open = dxgi_dupl
                            .as_ref()
                            .is_none_or(|d| d.monitor_rect != req.monitor_rect);
                        if needs_open {
                            *dxgi_dupl = DxgiMonitorDuplicator::open(req.monitor_rect);
                        }
                        if let Some(dupl) = dxgi_dupl.as_mut() {
                            let primed =
                                dupl.prime(SCRIM_BLUR_WIDTH as usize, SCRIM_BLUR_HEIGHT as usize);
                            tracing::debug!(primed, "fs_anim dxgi duplicator ready for exit");
                        }
                    }
                } else {
                    // Release DXGI duplication once back in windowed mode so normal browsing
                    // holds zero background capture sessions.
                    *dxgi_dupl = None;
                }
            }
            return;
        }

        if req.entering {
            // ENTER (`small -> full`):
            // 1. Freeze the current full-monitor frame (desktop + taskbar + windowed Vetra) onto
            //    `freeze_hwnd` atomically via `UpdateLayeredWindow` BEFORE resizing `main_hwnd`.
            let freeze_active = freeze_buf.capture_and_show(freeze_hwnd, req.monitor_rect);

            // 2. Apply the real Win32 fullscreen toggle + CEF viewport resize behind `freeze_hwnd`
            //    and wait briefly so Blink renders at full monitor resolution before the morph
            //    starts. Keep re-asserting `HWND_TOPMOST` on `freeze_hwnd` during the hold so
            //    entering fullscreen cannot promote `main_hwnd` above the frozen backdrop.
            if is_current() {
                if let Some(f) = on_apply.take() {
                    f();
                }
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    freeze_active,
                    "fs_anim enter apply_sent"
                );
                wait_vsync_hold(
                    overlay_hwnd,
                    DWM_ENTER_SETTLE_HOLD,
                    freeze_active.then_some(freeze_hwnd),
                    &is_current,
                );
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    main_above_freeze = freeze_active && is_hwnd_above(main_hwnd, freeze_hwnd),
                    "fs_anim enter hold_done"
                );
            }

            // 3. Place `overlay_hwnd` ABOVE `freeze_hwnd` and morph the live, already-sharp
            //    fullscreen DWM thumbnail of `main_hwnd` from `from_rect` to `to_rect`, cross-fading
            //    it in over the first `DWM_ENTER_CROSSFADE_DURATION` so the windowed chrome blends
            //    smoothly into the expanding fullscreen surface while `freeze_hwnd` keeps the
            //    surrounding desktop visible.
            let mut thumb: isize = 0;
            let hr = if is_current() {
                unsafe { DwmRegisterThumbnail(overlay_hwnd, main_hwnd, &mut thumb) }
            } else {
                -1
            };
            tracing::debug!(
                t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                hr,
                thumb,
                "fs_anim enter thumb_register"
            );

            if hr >= 0 && thumb != 0 {
                // Start fully opaque right over `from_rect` so the expanding surface never
                // double-exposes over the frozen windowed frame underneath.
                update_thumbnail(thumb, req.from_rect, None, 255);
                unsafe {
                    let _ = SetWindowPos(
                        overlay_hwnd,
                        HWND_TOPMOST,
                        req.monitor_rect.left,
                        req.monitor_rect.top,
                        req.monitor_rect.width,
                        req.monitor_rect.height,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                    );
                    if freeze_active {
                        // Anchor `freeze_hwnd` immediately underneath `overlay_hwnd` so both sit
                        // strictly above `main_hwnd` for the entire morph.
                        let _ = SetWindowPos(
                            freeze_hwnd,
                            overlay_hwnd,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                        );
                    }
                    let _ = DwmFlush();
                }

                let morph_start = Instant::now();
                let mut morph_frames = 0u32;
                while is_current() && drain_overlay_messages(overlay_hwnd) {
                    let elapsed = morph_start.elapsed();
                    let cur = sample_dwm_morph_rect(req.from_rect, req.to_rect, elapsed);
                    update_thumbnail(thumb, cur, None, 255);
                    morph_frames += 1;
                    if elapsed >= DWM_MORPH_DURATION {
                        break;
                    }
                    unsafe {
                        let _ = DwmFlush();
                    }
                }
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    morph_frames,
                    main_above_freeze = freeze_active && is_hwnd_above(main_hwnd, freeze_hwnd),
                    "fs_anim enter morph_done"
                );

                // 4. Ensure DWM composites the final full-monitor opaque frame before hiding
                //    `freeze_hwnd` underneath, then briefly blend `overlay_hwnd` onto `main_hwnd`.
                if is_current() {
                    update_thumbnail(thumb, req.to_rect, None, 255);
                    unsafe {
                        let _ = DwmFlush();
                    }
                }
                if freeze_active {
                    hide_freeze_overlay(freeze_hwnd);
                }

                let fade_start = Instant::now();
                while is_current() && drain_overlay_messages(overlay_hwnd) {
                    let elapsed = fade_start.elapsed();
                    let t = (elapsed.as_secs_f32() / DWM_SETTLE_FADE_OUT_DURATION.as_secs_f32())
                        .clamp(0.0, 1.0);
                    let opacity = ((1.0 - t) * 255.0).round().clamp(0.0, 255.0) as u8;
                    update_thumbnail(thumb, req.to_rect, None, opacity);
                    if elapsed >= DWM_SETTLE_FADE_OUT_DURATION {
                        break;
                    }
                    unsafe {
                        let _ = DwmFlush();
                    }
                }

                unsafe {
                    let _ = DwmUnregisterThumbnail(thumb);
                    let _ = ShowWindow(overlay_hwnd, SW_HIDE);
                }
            } else if freeze_active {
                hide_freeze_overlay(freeze_hwnd);
            }
        } else {
            // EXIT (`full -> small`):
            // 1. Freeze the current full-monitor frame atomically via `UpdateLayeredWindow`.
            let freeze_active = freeze_buf.capture_and_show(freeze_hwnd, req.monitor_rect);

            // 2. Restore `main_hwnd` (with full chrome already rendered) + CEF behind `freeze_hwnd`
            //    and wait until the restored window settles so the shrink morph has zero black
            //    bars or cropped intermediate frames.
            if is_current() {
                if let Some(f) = on_apply.take() {
                    f();
                }
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    freeze_active,
                    "fs_anim exit apply_sent"
                );
                wait_vsync_hold(
                    overlay_hwnd,
                    DWM_EXIT_SETTLE_HOLD,
                    freeze_active.then_some(freeze_hwnd),
                    &is_current,
                );
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    main_above_freeze = freeze_active && is_hwnd_above(main_hwnd, freeze_hwnd),
                    "fs_anim exit hold_done"
                );
            }

            // 3. Query the actual restored window geometry (including title bar, excluding invisible
            //    7px DWM borders) so the shrink morph lands 1:1 on the real restored frame.
            let (target_rect, exit_source_rect) =
                match query_window_visual_geometry(req.main_hwnd_raw) {
                    Some(geom) if geom.monitor_rect == req.monitor_rect => (
                        geom.visible_rect.relative_to(req.monitor_rect),
                        geom.source_rect,
                    ),
                    _ => (req.to_rect, req.source_rect),
                };

            // 4. Show `overlay_hwnd`'s live DWM thumbnail of the already-restored `main_hwnd`
            //    underneath `freeze_hwnd`, then smoothly shrink `full -> target_rect` while
            //    cross-fading `freeze_hwnd` out over the first `DWM_EXIT_CROSSFADE_DURATION`.
            let mut thumb: isize = 0;
            let hr = if is_current() {
                unsafe { DwmRegisterThumbnail(overlay_hwnd, main_hwnd, &mut thumb) }
            } else {
                -1
            };
            tracing::debug!(
                t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                hr,
                thumb,
                ?target_rect,
                "fs_anim exit thumb_register"
            );

            if hr >= 0 && thumb != 0 {
                update_thumbnail(thumb, req.from_rect, exit_source_rect, 255);
                unsafe {
                    let _ = SetWindowPos(
                        overlay_hwnd,
                        HWND_TOPMOST,
                        req.monitor_rect.left,
                        req.monitor_rect.top,
                        req.monitor_rect.width,
                        req.monitor_rect.height,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                    );
                    let _ = DwmFlush();
                }
                // Drop `freeze_hwnd` cleanly once the opaque `overlay_hwnd` frame is composited so
                // the shrink morph never double-exposes over the frozen fullscreen frame.
                if freeze_active {
                    hide_freeze_overlay(freeze_hwnd);
                }

                let morph_start = Instant::now();
                let mut morph_frames = 0u32;
                while is_current() && drain_overlay_messages(overlay_hwnd) {
                    let elapsed = morph_start.elapsed();
                    let cur = sample_dwm_morph_rect(req.from_rect, target_rect, elapsed);
                    update_thumbnail(thumb, cur, exit_source_rect, 255);
                    morph_frames += 1;
                    if elapsed >= DWM_MORPH_DURATION {
                        break;
                    }
                    unsafe {
                        let _ = DwmFlush();
                    }
                }
                tracing::debug!(
                    t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
                    morph_frames,
                    "fs_anim exit morph_done"
                );

                let fade_start = Instant::now();
                while is_current() && drain_overlay_messages(overlay_hwnd) {
                    let elapsed = fade_start.elapsed();
                    let t = (elapsed.as_secs_f32() / DWM_SETTLE_FADE_OUT_DURATION.as_secs_f32())
                        .clamp(0.0, 1.0);
                    let opacity = ((1.0 - t) * 255.0).round().clamp(0.0, 255.0) as u8;
                    update_thumbnail(thumb, target_rect, exit_source_rect, opacity);
                    if elapsed >= DWM_SETTLE_FADE_OUT_DURATION {
                        break;
                    }
                    unsafe {
                        let _ = DwmFlush();
                    }
                }

                unsafe {
                    let _ = DwmUnregisterThumbnail(thumb);
                    let _ = ShowWindow(overlay_hwnd, SW_HIDE);
                }
            } else if freeze_active {
                hide_freeze_overlay(freeze_hwnd);
            }
        }

        tracing::debug!(
            t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
            gen = req.generation,
            entering = req.entering,
            still_current = is_current(),
            "fs_anim complete"
        );

        if is_current() {
            if let Some(f) = on_apply.take() {
                f();
            }
            if let Some(f) = on_complete.take() {
                f();
            }
        }
    }

    pub fn run_dwm_overlay_thread(
        rx: Receiver<DwmTransitionRequest>,
        generation: Arc<AtomicU64>,
        wake_hwnd: Arc<AtomicUsize>,
    ) {
        let overlay_hwnd = create_overlay_hwnd();
        if overlay_hwnd.is_null() {
            return;
        }
        let freeze_hwnd = create_freeze_hwnd();
        let (scrim_hwnd, scrim_brush) = create_scrim_hwnd();
        let blur_src_hwnd = create_blur_src_hwnd();
        let mut freeze_buf = CachedFreezeBuffer::new();
        let mut scrim_blur = CachedScrimBlur::new();
        let mut dxgi_dupl: Option<DxgiMonitorDuplicator> = None;
        wake_hwnd.store(overlay_hwnd as usize, Ordering::SeqCst);

        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_APP_QUIT
                    || (msg.message == WM_CLOSE && msg.hwnd == overlay_hwnd)
                {
                    break;
                }
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);

                // Drain queued requests, keeping only the latest generation.
                let mut latest: Option<DwmTransitionRequest> = None;
                while let Ok(req) = rx.try_recv() {
                    latest = Some(req);
                }
                if let Some(req) = latest {
                    execute_transition(
                        overlay_hwnd,
                        freeze_hwnd,
                        scrim_hwnd,
                        blur_src_hwnd,
                        &mut freeze_buf,
                        &mut scrim_blur,
                        &mut dxgi_dupl,
                        req,
                        &generation,
                    );
                }
            }
            wake_hwnd.store(0, Ordering::SeqCst);
            drop(dxgi_dupl);
            scrim_blur.release();
            if !blur_src_hwnd.is_null() {
                let _ = DestroyWindow(blur_src_hwnd);
            }
            if !scrim_hwnd.is_null() {
                let _ = DestroyWindow(scrim_hwnd);
            }
            if !scrim_brush.is_null() {
                let _ = DeleteObject(scrim_brush.cast());
            }
            if !freeze_hwnd.is_null() {
                let _ = DestroyWindow(freeze_hwnd);
            }
            let _ = DestroyWindow(overlay_hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_rect_relative_and_intersection_handle_secondary_monitors() {
        let secondary = PhysicalRect {
            left: -1920,
            top: 0,
            width: 1920,
            height: 1080,
        };
        let win = PhysicalRect {
            left: -1620,
            top: 150,
            width: 1200,
            height: 750,
        };
        assert_eq!(
            win.relative_to(secondary),
            PhysicalRect {
                left: 300,
                top: 150,
                width: 1200,
                height: 750,
            }
        );

        let overlapping = PhysicalRect {
            left: -2000,
            top: 20,
            width: 1000,
            height: 1100,
        };
        assert_eq!(
            overlapping.intersect(secondary),
            Some(PhysicalRect {
                left: -1920,
                top: 20,
                width: 920,
                height: 1060,
            })
        );
    }

    #[test]
    fn sample_dwm_morph_rect_starts_at_from_and_settles_at_to() {
        let from = PhysicalRect {
            left: 200,
            top: 120,
            width: 1280,
            height: 720,
        };
        let to = PhysicalRect {
            left: 0,
            top: 0,
            width: 2560,
            height: 1440,
        };
        assert_eq!(sample_dwm_morph_rect(from, to, Duration::ZERO), from);
        let mid = sample_dwm_morph_rect(from, to, Duration::from_millis(80));
        assert!(mid.left < from.left && mid.left > to.left);
        assert!(mid.width > from.width && mid.width < to.width);
        assert_eq!(sample_dwm_morph_rect(from, to, DWM_MORPH_DURATION), to);
    }

    #[test]
    fn scrim_morph_and_alpha_samples_settle_symmetrically() {
        let windowed = PhysicalRect {
            left: 120,
            top: 60,
            width: 1280,
            height: 850,
        };
        let full = PhysicalRect {
            left: 0,
            top: 0,
            width: 2560,
            height: 1440,
        };

        assert_eq!(
            sample_scrim_morph_rect(windowed, full, Duration::ZERO),
            windowed
        );
        let mid_enter = sample_scrim_morph_rect(windowed, full, Duration::from_millis(75));
        assert!(mid_enter.width > windowed.width && mid_enter.width < full.width);
        assert!(mid_enter.left < windowed.left && mid_enter.left > full.left);
        assert_eq!(
            sample_scrim_morph_rect(windowed, full, SCRIM_MORPH_DURATION),
            full
        );

        assert_eq!(
            sample_scrim_morph_rect(full, windowed, Duration::ZERO),
            full
        );
        let mid_exit = sample_scrim_morph_rect(full, windowed, Duration::from_millis(75));
        assert!(mid_exit.width < full.width && mid_exit.width > windowed.width);
        assert_eq!(
            sample_scrim_morph_rect(full, windowed, SCRIM_MORPH_DURATION),
            windowed
        );

        assert_eq!(
            sample_scrim_alpha(Duration::ZERO, SCRIM_FADE_OUT_DURATION, true),
            0
        );
        assert_eq!(
            sample_scrim_alpha(SCRIM_FADE_OUT_DURATION, SCRIM_FADE_OUT_DURATION, true),
            255
        );
        assert_eq!(
            sample_scrim_alpha(Duration::ZERO, SCRIM_FADE_OUT_DURATION, false),
            255
        );
        assert_eq!(
            sample_scrim_alpha(SCRIM_FADE_OUT_DURATION, SCRIM_FADE_OUT_DURATION, false),
            0
        );
    }

    #[test]
    fn box_blur_preserves_solid_frame_and_softens_sharp_edge() {
        assert_eq!(rgb_to_colorref((0x14, 0x16, 0x1C)), 0x001C_1614);

        let w = 16;
        let h = 12;
        let mut solid = vec![0u8; w * h * 4];
        for px in solid.as_chunks_mut::<4>().0 {
            *px = [0x33, 0x66, 0x99, 0x00];
        }
        box_blur_bgra_in_place(&mut solid, w, h, 3, 3);
        for px in solid.as_chunks::<4>().0 {
            assert_eq!(px, &[0x33, 0x66, 0x99, 0xFF]);
        }

        let mut split = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) * 4;
                let v = if x < w / 2 { 0u8 } else { 255u8 };
                split[idx..idx + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        box_blur_bgra_in_place(&mut split, w, h, 3, 3);
        let left_edge = split[(h / 2 * w) * 4];
        let mid_left = split[(h / 2 * w + w / 2 - 1) * 4];
        let mid_right = split[(h / 2 * w + w / 2) * 4];
        let right_edge = split[(h / 2 * w + w - 1) * 4];
        assert!(left_edge < mid_left);
        assert!(mid_left < mid_right);
        assert!(mid_right < right_edge);
        assert!(mid_left > 20 && mid_right < 235);
    }

    #[test]
    fn gpu_mip_level_selection_keeps_staging_compact_across_resolutions() {
        // 4K (3840x2160) -> 128x72 picks mip 4 (240x135 = 129.6 KB vs 33.2 MB).
        assert_eq!(select_gpu_mip_level(3840, 2160, 128, 72, 12), 4);
        // QHD (2560x1440) -> 128x72 picks mip 4 (160x90 = 57.6 KB vs 14.7 MB).
        assert_eq!(select_gpu_mip_level(2560, 1440, 128, 72, 12), 4);
        // FHD (1920x1080) -> 128x72 picks mip 3 (240x135 = 129.6 KB vs 8.3 MB).
        assert_eq!(select_gpu_mip_level(1920, 1080, 128, 72, 11), 3);
        // 5K (5120x2880) -> 128x72 picks mip 5 (160x90 = 57.6 KB vs 59.0 MB).
        assert_eq!(select_gpu_mip_level(5120, 2880, 128, 72, 13), 5);
        // Small sources or single-mip textures stay at mip 0.
        assert_eq!(select_gpu_mip_level(200, 100, 128, 72, 8), 0);
        assert_eq!(select_gpu_mip_level(3840, 2160, 128, 72, 1), 0);
    }

    #[cfg(target_os = "windows")]
    static DWM_DESKTOP_CAPTURE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(target_os = "windows")]
    #[test]
    fn offscreen_blur_source_registers_valid_dwm_thumbnail() {
        let _guard = DWM_DESKTOP_CAPTURE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        use windows_sys::Win32::Foundation::SIZE;
        use windows_sys::Win32::Graphics::Dwm::{
            DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

        let overlay = win32_impl::create_overlay_hwnd();
        let blur_src = win32_impl::create_blur_src_hwnd();
        assert!(!overlay.is_null(), "overlay hwnd should be created");
        assert!(!blur_src.is_null(), "blur source hwnd should be created");
        let mut blur = win32_impl::CachedScrimBlur::new();
        let mut dxgi_dupl = None;
        let test_rect = PhysicalRect {
            left: 0,
            top: 0,
            width: 320,
            height: 180,
        };
        let uploaded = blur.capture_blur_and_upload(blur_src, test_rect, test_rect, &mut dxgi_dupl);
        assert!(uploaded, "capture_blur_and_upload should succeed");
        unsafe {
            let mut thumb: isize = 0;
            let hr = DwmRegisterThumbnail(overlay, blur_src, &mut thumb);
            assert!(
                hr >= 0 && thumb != 0,
                "DwmRegisterThumbnail failed: hr={hr}"
            );
            let mut sz: SIZE = std::mem::zeroed();
            let hr_sz = DwmQueryThumbnailSourceSize(thumb, &mut sz);
            assert!(hr_sz >= 0, "DwmQueryThumbnailSourceSize failed: hr={hr_sz}");
            assert_eq!(sz.cx, win32_impl::SCRIM_BLUR_WIDTH);
            assert_eq!(sz.cy, win32_impl::SCRIM_BLUR_HEIGHT);
            let _ = DwmUnregisterThumbnail(thumb);
            let _ = DestroyWindow(blur_src);
            let _ = DestroyWindow(overlay);
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn d3d11_downsampler_filters_on_gpu_with_compact_staging_and_subrect_crop() {
        use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
            D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice,
            ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
        };
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
        };

        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let ok = unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    Default::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
                .is_ok()
            };
            if ok && device.is_some() && context.is_some() {
                break;
            }
        }
        let device = device.expect("D3D11 device (hardware or WARP) should be available");
        let context = context.expect("D3D11 immediate context should be available");

        let src_w = 1920usize;
        let src_h = 1080usize;
        let mut src_pixels = vec![0u8; src_w * src_h * 4];
        for y in 0..src_h {
            for x in 0..src_w {
                let px = match (x >= src_w / 2, y >= src_h / 2) {
                    // Top-left: solid blue with zero source alpha (output must force alpha=255).
                    (false, false) => [240, 20, 10, 0],
                    // Top-right: 1px black/white checkerboard (GPU 2x2 mip filtering averages to ~127).
                    (true, false) => {
                        if (x + y) % 2 == 0 {
                            [255, 255, 255, 128]
                        } else {
                            [0, 0, 0, 128]
                        }
                    }
                    // Bottom-left: solid green.
                    (false, true) => [15, 230, 25, 255],
                    // Bottom-right: solid red.
                    (true, true) => [20, 30, 235, 255],
                };
                let off = (y * src_w + x) * 4;
                src_pixels[off..off + 4].copy_from_slice(&px);
            }
        }

        let desc = D3D11_TEXTURE2D_DESC {
            Width: src_w as u32,
            Height: src_h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: src_pixels.as_ptr().cast(),
            SysMemPitch: (src_w * 4) as u32,
            SysMemSlicePitch: 0,
        };
        let mut src_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            device
                .CreateTexture2D(&desc, Some(&init), Some(&mut src_tex))
                .expect("source texture creation should succeed");
        }
        let src_tex = src_tex.unwrap();

        let dst_w = win32_impl::SCRIM_BLUR_WIDTH as usize;
        let dst_h = win32_impl::SCRIM_BLUR_HEIGHT as usize;
        let mut downsampler = win32_impl::GpuTextureDownsampler::new();
        downsampler.preallocate(&device, src_w as u32, src_h as u32, dst_w, dst_h);
        assert_eq!(
            downsampler.staging_dimensions(),
            Some((240, 135)),
            "1920x1080 -> 128x72 should preallocate compact mip-3 staging (240x135), not full frame"
        );

        let mut dst = vec![0u8; dst_w * dst_h * 4];
        let mut released_count = 0usize;
        downsampler
            .downsample_to_bgra(
                &device,
                &context,
                &src_tex,
                &mut dst,
                dst_w,
                dst_h,
                PhysicalRect {
                    left: 0,
                    top: 0,
                    width: src_w as i32,
                    height: src_h as i32,
                },
                || released_count += 1,
            )
            .expect("GPU mip downsampling should succeed");
        assert_eq!(
            released_count, 1,
            "source release callback should fire once"
        );
        assert_eq!(downsampler.staging_dimensions(), Some((240, 135)));
        assert!(
            dst.as_chunks::<4>().0.iter().all(|px| px[3] == 255),
            "all output BGRA pixels must be opaque"
        );

        let px_at = |buf: &[u8], x: usize, y: usize| -> [u8; 4] {
            let off = (y * dst_w + x) * 4;
            [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
        };
        let tl = px_at(&dst, dst_w / 4, dst_h / 4);
        assert!(
            tl[0] > 220 && tl[1] < 40 && tl[2] < 30,
            "top-left blue: {tl:?}"
        );

        let tr = px_at(&dst, dst_w * 3 / 4, dst_h / 4);
        assert!(
            (110..=145).contains(&tr[0])
                && (110..=145).contains(&tr[1])
                && (110..=145).contains(&tr[2]),
            "top-right 1px checkerboard should be GPU box-filtered to mid-gray (~127), got {tr:?}"
        );

        let bl = px_at(&dst, dst_w / 4, dst_h * 3 / 4);
        assert!(
            bl[1] > 210 && bl[0] < 35 && bl[2] < 45,
            "bottom-left green: {bl:?}"
        );

        let br = px_at(&dst, dst_w * 3 / 4, dst_h * 3 / 4);
        assert!(
            br[2] > 215 && br[0] < 40 && br[1] < 50,
            "bottom-right red: {br:?}"
        );

        // Sub-rectangle crop of only the bottom-right red quadrant must keep staging compact and
        // fill the entire 128x72 output with red.
        let mut crop_dst = vec![0u8; dst_w * dst_h * 4];
        downsampler
            .downsample_to_bgra(
                &device,
                &context,
                &src_tex,
                &mut crop_dst,
                dst_w,
                dst_h,
                PhysicalRect {
                    left: (src_w / 2) as i32,
                    top: (src_h / 2) as i32,
                    width: (src_w / 2) as i32,
                    height: (src_h / 2) as i32,
                },
                || {},
            )
            .expect("cropped GPU mip downsampling should succeed");
        let (crop_sw, crop_sh) = downsampler.staging_dimensions().unwrap();
        assert!(
            crop_sw <= (dst_w * 2) as u32 && crop_sh <= (dst_h * 2) as u32,
            "cropped capture staging must stay compact, got {crop_sw}x{crop_sh}"
        );
        for &(cx, cy) in &[(4, 4), (dst_w / 2, dst_h / 2), (dst_w - 5, dst_h - 5)] {
            let p = px_at(&crop_dst, cx, cy);
            assert!(
                p[2] > 215 && p[0] < 40 && p[1] < 50 && p[3] == 255,
                "cropped bottom-right pixel at ({cx}, {cy}) should be solid red, got {p:?}"
            );
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn dxgi_duplicator_captures_primary_monitor_when_desktop_is_available() {
        let _guard = DWM_DESKTOP_CAPTURE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::Graphics::Dwm::DwmFlush;
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, LWA_ALPHA, SW_SHOWNOACTIVATE,
            SetLayeredWindowAttributes, ShowWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        };

        let mon_rect = unsafe {
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            assert_ne!(GetMonitorInfoW(monitor, &mut info), 0);
            PhysicalRect::from_ltrb(
                info.rcMonitor.left,
                info.rcMonitor.top,
                info.rcMonitor.right,
                info.rcMonitor.bottom,
            )
            .expect("primary monitor rect should be valid")
        };

        let Some(mut dupl) = win32_impl::DxgiMonitorDuplicator::open(mon_rect) else {
            // Headless/non-interactive CI sessions deny DXGI Desktop Duplication; GDI fallback
            // covers those environments.
            return;
        };
        let w = win32_impl::SCRIM_BLUR_WIDTH as usize;
        let h = win32_impl::SCRIM_BLUR_HEIGHT as usize;
        let (init_sw, init_sh) = dupl
            .staging_dimensions()
            .expect("DxgiMonitorDuplicator::open should preallocate compact staging");
        assert!(
            init_sw <= (w * 2) as u32 && init_sh <= (h * 2) as u32,
            "DXGI staging buffer should be GPU-downsampled (<= {}x{}), got {}x{} for monitor {}x{}",
            w * 2,
            h * 2,
            init_sw,
            init_sh,
            mon_rect.width,
            mon_rect.height
        );

        if !dupl.prime(w, h) {
            // `IDXGIOutputDuplication` emits no frame while the desktop is completely motionless.
            // Nudge DWM composition with a 1x1 alpha=1 click-through tool window so `prime()`
            // deterministically receives a real frame even on an idle monitor.
            let static_cls: [u16; 7] = [
                b'S' as u16,
                b'T' as u16,
                b'A' as u16,
                b'T' as u16,
                b'I' as u16,
                b'C' as u16,
                0,
            ];
            let empty_title: [u16; 1] = [0];
            let nudge_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOPMOST,
                    static_cls.as_ptr(),
                    empty_title.as_ptr(),
                    WS_POPUP,
                    mon_rect.left,
                    mon_rect.top,
                    1,
                    1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            if !nudge_hwnd.is_null() {
                unsafe {
                    let _ = SetLayeredWindowAttributes(nudge_hwnd, 0, 1, LWA_ALPHA);
                    let _ = ShowWindow(nudge_hwnd, SW_SHOWNOACTIVATE);
                    let _ = DwmFlush();
                }
            }
            let primed = dupl.prime(w, h);
            if !nudge_hwnd.is_null() {
                unsafe {
                    let _ = DestroyWindow(nudge_hwnd);
                    let _ = DwmFlush();
                }
            }
            assert!(
                primed,
                "expected DXGI duplicator prime() to receive a frame after DWM composition nudge"
            );
        }
        let mut buf = vec![0u8; w * h * 4];
        let full = PhysicalRect {
            left: 0,
            top: 0,
            width: mon_rect.width,
            height: mon_rect.height,
        };
        let res = dupl.capture_downsampled_bgra(&mut buf, w, h, full, 0);
        assert!(
            res.is_ok(),
            "DXGI capture_downsampled_bgra(timeout=0) should succeed after prime"
        );
        assert!(
            buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255),
            "all captured BGRA pixels should be opaque"
        );
        let (post_sw, post_sh) = dupl
            .staging_dimensions()
            .expect("staging texture should remain allocated");
        assert!(
            post_sw <= (w * 2) as u32 && post_sh <= (h * 2) as u32,
            "DXGI staging buffer must stay compact after capture, got {post_sw}x{post_sh}"
        );

        // Consecutive 0 ms poll without forcing DWM composition verifies deterministic reuse of
        // the primed cache when no new desktop frame was presented (or seamless live update).
        let mut second_buf = vec![0u8; w * h * 4];
        let second_res = dupl.capture_downsampled_bgra(&mut second_buf, w, h, full, 0);
        assert!(
            second_res.is_ok(),
            "back-to-back 0 ms capture must succeed via cached or fresh frame"
        );
        assert!(
            second_buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255),
            "cached/back-to-back BGRA pixels should be opaque"
        );
    }
}
