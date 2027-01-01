mod controls_hook;
mod fullscreen;
mod placement;
mod privacy;
#[cfg(all(test, target_os = "windows"))]
mod tests;

#[cfg(all(test, target_os = "windows"))]
pub(crate) use controls_hook::hit_test_window_controls_from_client_rect;
#[cfg(test)]
pub(crate) use controls_hook::window_controls_rect_contains_point;
pub(crate) use controls_hook::{
    ensure_window_controls_diag_hook, request_system_window_move, set_side_panel_resizing,
    toggle_window_maximized, update_window_controls_hit_rect,
};
pub(crate) use fullscreen::{
    SavedWin32Placement, apply_background_test_window_fullscreen, apply_hidden_test_window_bounds,
    finalize_win32_fullscreen_transition, notify_windows_taskbar_fullscreen,
    show_window_in_background_test_mode,
};
pub(crate) use placement::{
    activate_browser_window, apply_window_z_order, ensure_initial_window_maximized,
    ensure_initial_window_minimized, find_visible_dock_target_hwnd, flush_window_paint_now,
    get_window_client_origin_offset_px, get_window_outer_rect_px, is_cursor_over_window,
    is_hwnd_minimized, is_window_top_normal_window, move_window_pos_no_resize,
    query_hwnd_client_logical_size, query_hwnd_minimized_state, raise_window_below,
    raise_window_to_top_noactivate, restore_maximized_window_for_drag,
    show_initial_window_at_z_order, sort_hwnds_by_z_order, update_non_minimized_windows,
};
pub(crate) use privacy::apply_anonymous_window_privacy;

use gpui::Window;
#[cfg(target_os = "windows")]
use raw_window_handle::HasWindowHandle;
use tracing::warn;

pub(crate) fn set_window_enabled(hwnd_raw: usize, enabled: bool) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = EnableWindow(hwnd, i32::from(enabled));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, enabled);
}

/// Cloaks or uncloaks a top-level window via `DWMWA_CLOAK` so non-top restored windows can become
/// `WS_VISIBLE` in saved `[window]` order (preserving Windows taskbar button ordering) without DWM
/// drawing any frame of a lower window in front of the top window.
pub(crate) fn set_window_cloaked(hwnd_raw: usize, cloaked: bool) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
        let hwnd = hwnd_raw as HWND;
        let value: u32 = u32::from(cloaked);
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAK as u32,
                    (&raw const value).cast::<core::ffi::c_void>(),
                    vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, cloaked);
}

/// RAII 1ms system timer-resolution guard on Windows, held strictly while UI animations are
/// active so async frame/pump timers do not coalesce onto 15.625ms (~32 FPS) OS ticks.
pub(crate) struct HighResTimerGuard {
    #[cfg(target_os = "windows")]
    active: bool,
}

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(uPeriod: u32) -> u32;
    fn timeEndPeriod(uPeriod: u32) -> u32;
}

impl HighResTimerGuard {
    pub(crate) fn acquire() -> Self {
        #[cfg(target_os = "windows")]
        {
            let active = if crate::platform::is_background_test_mode() {
                false
            } else {
                unsafe { timeBeginPeriod(1) == 0 }
            };
            Self { active }
        }
        #[cfg(not(target_os = "windows"))]
        {
            Self {}
        }
    }
}

impl Drop for HighResTimerGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if self.active {
            unsafe {
                let _ = timeEndPeriod(1);
            }
        }
    }
}

pub(crate) fn raw_window_hwnd_usize(window: &Window) -> usize {
    #[cfg(target_os = "windows")]
    {
        if let Ok(wh) = HasWindowHandle::window_handle(window)
            && let raw_window_handle::RawWindowHandle::Win32(win32) = wh.as_raw()
        {
            return win32.hwnd.get().cast_unsigned();
        }
    }
    let _ = window;
    0
}

pub(crate) fn hide_window_immediately_for_exit(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SW_HIDE, ShowWindow};
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

pub(crate) fn bring_restarted_window_to_front(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
            SetForegroundWindow, SetWindowPos,
        };
        let hwnd = hwnd_raw as HWND;
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
            let _ = SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetActiveWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

pub(crate) fn spawn_detached_restart() {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            warn!(%err, "Failed to resolve current executable path for restart");
            return;
        }
    };
    let mut cmd = std::process::Command::new(&exe);
    cmd.env("VETRA_RESTART_FOCUS", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.spawn() {
        Ok(child) => {
            #[cfg(target_os = "windows")]
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
                let _ = AllowSetForegroundWindow(child.id());
            }
            let _ = child;
        }
        Err(err) => {
            warn!(%err, exe = %exe.display(), "Failed to spawn restarted Vetra instance");
        }
    }
}
