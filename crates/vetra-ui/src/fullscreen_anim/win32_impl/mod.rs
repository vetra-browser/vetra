mod blur;
mod dxgi_capture;
mod transitions;
mod windows;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW, GetWindowRect, IsWindow, MSG,
    PostMessageW, TranslateMessage, WM_CLOSE,
};

use super::{DwmTransitionRequest, PhysicalRect, WindowVisualGeometry};
use transitions::execute_transition;
use windows::{
    CachedFreezeBuffer, WM_APP_QUIT, WM_APP_WAKE, create_freeze_hwnd, create_scrim_hwnd,
};

#[cfg(test)]
pub(super) use blur::CachedScrimBlur;
#[cfg(not(test))]
use blur::CachedScrimBlur;

#[cfg(not(test))]
use dxgi_capture::DxgiMonitorDuplicator;
#[cfg(test)]
pub(super) use dxgi_capture::{DxgiMonitorDuplicator, GpuTextureDownsampler};

#[cfg(test)]
pub(super) use windows::{
    SCRIM_BLUR_HEIGHT, SCRIM_BLUR_WIDTH, create_blur_src_hwnd, create_overlay_hwnd,
};
#[cfg(not(test))]
use windows::{create_blur_src_hwnd, create_overlay_hwnd};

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
        info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
        if GetMonitorInfoW(monitor, &raw mut info) == 0 {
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
        let has_win = GetWindowRect(hwnd, &raw mut win_rc) != 0;
        let has_ext = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut ext_rc).cast(),
            vetra_core::num::usize_to_u32(std::mem::size_of::<RECT>()),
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
            let src_right = ((visible.left + visible.width) - win_rect.left).min(win_rect.width);
            let src_bottom = ((visible.top + visible.height) - win_rect.top).min(win_rect.height);
            let source_rect = PhysicalRect::from_ltrb(src_left, src_top, src_right, src_bottom);
            return Some(WindowVisualGeometry {
                visible,
                source: source_rect,
                monitor: mon_rect,
            });
        }

        // Fallback to client rect if extended frame bounds are unavailable.
        let mut client_rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(hwnd, &raw mut client_rc) == 0 {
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
        if ClientToScreen(hwnd, &raw mut tl) == 0 || ClientToScreen(hwnd, &raw mut br) == 0 {
            return None;
        }
        let client_screen = PhysicalRect::from_ltrb(tl.x, tl.y, br.x, br.y)?;
        let visible = client_screen.intersect(mon_rect)?;
        Some(WindowVisualGeometry {
            visible,
            source: None,
            monitor: mon_rect,
        })
    }
}

pub fn run_dwm_overlay_thread(
    rx: &Receiver<DwmTransitionRequest>,
    generation: &Arc<AtomicU64>,
    wake_hwnd: &Arc<AtomicUsize>,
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
        while GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_APP_QUIT || (msg.message == WM_CLOSE && msg.hwnd == overlay_hwnd) {
                break;
            }
            let _ = TranslateMessage(&raw const msg);
            let _ = DispatchMessageW(&raw const msg);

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
                    generation,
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
