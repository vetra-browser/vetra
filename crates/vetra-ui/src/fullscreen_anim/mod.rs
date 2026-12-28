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
        let l = vetra_core::num::i32_to_f32(self.left)
            + vetra_core::num::i32_to_f32(to.left - self.left) * t;
        let top = vetra_core::num::i32_to_f32(self.top)
            + vetra_core::num::i32_to_f32(to.top - self.top) * t;
        let w = (vetra_core::num::i32_to_f32(self.width)
            + vetra_core::num::i32_to_f32(to.width - self.width) * t)
            .max(1.0);
        let h = (vetra_core::num::i32_to_f32(self.height)
            + vetra_core::num::i32_to_f32(to.height - self.height) * t)
            .max(1.0);
        Self {
            left: vetra_core::num::f32_to_i32(l.round()),
            top: vetra_core::num::f32_to_i32(top.round()),
            width: vetra_core::num::f32_to_i32(w.round()),
            height: vetra_core::num::f32_to_i32(h.round()),
        }
    }
}

/// Visible window frame geometry (including title bar, excluding invisible Win11 DWM resize borders).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowVisualGeometry {
    /// Visible window rectangle in physical screen coordinates (intersected with its monitor).
    pub visible: PhysicalRect,
    /// Corresponding source sub-rectangle inside `GetWindowRect(hwnd)` for `DWM_TNP_RECTSOURCE`.
    pub source: Option<PhysicalRect>,
    /// Monitor bounds in physical screen coordinates.
    pub monitor: PhysicalRect,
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
                    win32_impl::run_dwm_overlay_thread(&rx, &gen_clone, &wake_clone);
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
    vetra_core::num::f32_to_u8((eased * 255.0).round().clamp(0.0, 255.0))
}

/// Converts `(r, g, b)` to Win32 `COLORREF` (`0x00BBGGRR`).
pub fn rgb_to_colorref(rgb: (u8, u8, u8)) -> u32 {
    (u32::from(rgb.2) << 16) | (u32::from(rgb.1) << 8) | u32::from(rgb.0)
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
    let window = vetra_core::num::usize_to_u32(radius * 2 + 1);
    let half = window / 2;

    for _ in 0..passes {
        // Horizontal pass: `pixels` -> `temp`.
        for y in 0..height {
            let row = y * width * 4;
            let mut sum_b = 0u32;
            let mut sum_g = 0u32;
            let mut sum_r = 0u32;
            for k in -radius.cast_signed()..=radius.cast_signed() {
                let sx = k.clamp(0, (width - 1).cast_signed()).cast_unsigned();
                let idx = row + sx * 4;
                sum_b += u32::from(pixels[idx]);
                sum_g += u32::from(pixels[idx + 1]);
                sum_r += u32::from(pixels[idx + 2]);
            }
            for x in 0..width {
                let dst = row + x * 4;
                temp[dst] = vetra_core::num::u32_to_u8((sum_b + half) / window);
                temp[dst + 1] = vetra_core::num::u32_to_u8((sum_g + half) / window);
                temp[dst + 2] = vetra_core::num::u32_to_u8((sum_r + half) / window);
                temp[dst + 3] = 255;

                let remove_x = (x.cast_signed() - radius.cast_signed())
                    .clamp(0, (width - 1).cast_signed())
                    .cast_unsigned();
                let add_x = (x.cast_signed() + radius.cast_signed() + 1)
                    .clamp(0, (width - 1).cast_signed())
                    .cast_unsigned();
                let rem_idx = row + remove_x * 4;
                let add_idx = row + add_x * 4;
                sum_b = sum_b + u32::from(pixels[add_idx]) - u32::from(pixels[rem_idx]);
                sum_g = sum_g + u32::from(pixels[add_idx + 1]) - u32::from(pixels[rem_idx + 1]);
                sum_r = sum_r + u32::from(pixels[add_idx + 2]) - u32::from(pixels[rem_idx + 2]);
            }
        }

        // Vertical pass: `temp` -> `pixels`.
        for x in 0..width {
            let mut sum_b = 0u32;
            let mut sum_g = 0u32;
            let mut sum_r = 0u32;
            for k in -radius.cast_signed()..=radius.cast_signed() {
                let sy = k.clamp(0, (height - 1).cast_signed()).cast_unsigned();
                let idx = (sy * width + x) * 4;
                sum_b += u32::from(temp[idx]);
                sum_g += u32::from(temp[idx + 1]);
                sum_r += u32::from(temp[idx + 2]);
            }
            for y in 0..height {
                let dst = (y * width + x) * 4;
                pixels[dst] = vetra_core::num::u32_to_u8((sum_b + half) / window);
                pixels[dst + 1] = vetra_core::num::u32_to_u8((sum_g + half) / window);
                pixels[dst + 2] = vetra_core::num::u32_to_u8((sum_r + half) / window);
                pixels[dst + 3] = 255;

                let remove_y = (y.cast_signed() - radius.cast_signed())
                    .clamp(0, (height - 1).cast_signed())
                    .cast_unsigned();
                let add_y = (y.cast_signed() + radius.cast_signed() + 1)
                    .clamp(0, (height - 1).cast_signed())
                    .cast_unsigned();
                let rem_idx = (remove_y * width + x) * 4;
                let add_idx = (add_y * width + x) * 4;
                sum_b = sum_b + u32::from(temp[add_idx]) - u32::from(temp[rem_idx]);
                sum_g = sum_g + u32::from(temp[add_idx + 1]) - u32::from(temp[rem_idx + 1]);
                sum_r = sum_r + u32::from(temp[add_idx + 2]) - u32::from(temp[rem_idx + 2]);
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
/// GPU `GenerateMips` performs 99%+ of the downsampling in VRAM and `PCIe` staging readback stays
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
#[cfg(target_os = "windows")]
mod win32_impl;

#[cfg(test)]
mod tests;
