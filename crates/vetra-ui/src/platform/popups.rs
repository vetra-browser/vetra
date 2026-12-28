use std::time::Instant;

use super::is_background_test_mode;
use crate::NAV_HISTORY_TOGGLE_DEBOUNCE;

#[allow(clippy::too_many_arguments)]
pub(crate) fn align_popup_hwnd_origin_for_cursor(
    cursor_x: i32,
    cursor_y: i32,
    win_w: i32,
    win_h: i32,
    area_left: i32,
    area_top: i32,
    area_right: i32,
    area_bottom: i32,
    offset_px: i32,
) -> (i32, i32) {
    let margin = offset_px.max(4);
    let x = if cursor_x + offset_px + win_w > area_right - margin {
        (cursor_x - offset_px - win_w).max(area_left + margin)
    } else {
        (cursor_x + offset_px).max(area_left + margin)
    };
    let y = if cursor_y + offset_px + win_h <= area_bottom - margin {
        (cursor_y + offset_px).max(area_top + margin)
    } else if cursor_y - offset_px - win_h >= area_top + margin {
        cursor_y - offset_px - win_h
    } else {
        (area_bottom - margin - win_h).max(area_top + margin)
    };
    (x, y)
}

pub(crate) fn was_menu_recently_closed(closed_at: Option<Instant>, now: Instant) -> bool {
    closed_at.is_some_and(|at| now.saturating_duration_since(at) <= NAV_HISTORY_TOGGLE_DEBOUNCE)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn align_popup_hwnd_origin_for_anchor(
    anchor_x: i32,
    anchor_y: i32,
    win_w: i32,
    win_h: i32,
    area_left: i32,
    area_top: i32,
    area_right: i32,
    area_bottom: i32,
) -> (i32, i32) {
    let margin = 4;
    let max_right = area_right - margin;
    let max_bottom = area_bottom - margin;
    let x = if anchor_x + win_w > max_right {
        (max_right - win_w).max(area_left + margin)
    } else {
        anchor_x.max(area_left + margin)
    };
    let y = if anchor_y + win_h > max_bottom {
        (anchor_y - win_h).max(area_top + margin)
    } else {
        anchor_y.max(area_top + margin)
    };
    (x, y)
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
enum PopupHwndKind {
    FramelessMenu,
    OwnedFloatingPanel { owner_hwnd_raw: usize },
    OwnedModalDialog { owner_hwnd_raw: usize },
    DragGhost { owner_hwnd_raw: usize },
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
fn configure_popup_hwnd_common(
    hwnd_raw: usize,
    kind: PopupHwndKind,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
    show_window: bool,
) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, HWND_BOTTOM, HWND_NOTOPMOST,
        HWND_TOP, HWND_TOPMOST, IsWindow, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_BORDER, WS_CAPTION, WS_EX_APPWINDOW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };

    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        let frame_bits =
            (WS_CAPTION | WS_THICKFRAME | WS_BORDER | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
                as isize;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let new_style = (style & !frame_bits) | (WS_POPUP as isize);
        if new_style != style {
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex_style = match kind {
            PopupHwndKind::FramelessMenu => {
                (ex_style & !(WS_EX_APPWINDOW as isize))
                    | (WS_EX_TOOLWINDOW as isize)
                    | (WS_EX_NOACTIVATE as isize)
            }
            PopupHwndKind::OwnedFloatingPanel { .. } => {
                (ex_style & !(WS_EX_APPWINDOW as isize) & !(WS_EX_TOPMOST as isize))
                    | (WS_EX_TOOLWINDOW as isize)
                    | (WS_EX_NOACTIVATE as isize)
            }
            PopupHwndKind::OwnedModalDialog { .. } => {
                (ex_style
                    & !(WS_EX_APPWINDOW as isize)
                    & !(WS_EX_TOPMOST as isize)
                    & !(WS_EX_NOACTIVATE as isize))
                    | (WS_EX_TOOLWINDOW as isize)
            }
            PopupHwndKind::DragGhost { .. } => {
                (ex_style
                    & !(WS_EX_APPWINDOW as isize)
                    & !(WS_EX_TOPMOST as isize)
                    & !(WS_EX_TRANSPARENT as isize))
                    | (WS_EX_TOOLWINDOW as isize)
                    | (WS_EX_NOACTIVATE as isize)
            }
        };
        if new_ex_style != ex_style {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
        }

        let owner_hwnd_raw = match kind {
            PopupHwndKind::FramelessMenu => 0,
            PopupHwndKind::OwnedFloatingPanel { owner_hwnd_raw }
            | PopupHwndKind::OwnedModalDialog { owner_hwnd_raw }
            | PopupHwndKind::DragGhost { owner_hwnd_raw } => owner_hwnd_raw,
        };
        if owner_hwnd_raw != 0 {
            let owner = owner_hwnd_raw as HWND;
            if IsWindow(owner) != 0 {
                let current_owner = GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT);
                if current_owner != owner as isize {
                    let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner as isize);
                }
            }
        }

        match kind {
            PopupHwndKind::FramelessMenu | PopupHwndKind::OwnedFloatingPanel { .. } => {
                ensure_noactivate_popup_hwnd(hwnd);
            }
            PopupHwndKind::DragGhost { .. } => {
                ensure_clickthrough_popup_hwnd(hwnd);
            }
            PopupHwndKind::OwnedModalDialog { .. } => {}
        }

        if !matches!(kind, PopupHwndKind::FramelessMenu)
            && (ex_style & (WS_EX_TOPMOST as isize)) != 0
        {
            let _ = SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }

        // Strip Windows 11's opaque `#454545` 1px outer DWM frame across all GPUI `WindowKind::PopUp`
        // menus, panels, modals, and drag ghosts: every popup paints its own 1px GPUI border that
        // fades smoothly with `.opacity(phase)`, whereas the default DWM border flashes at 100%
        // opacity on Frame 0 and lingers until `DestroyWindow`.
        let border_none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&raw const border_none).cast(),
            std::mem::size_of::<u32>() as u32,
        );

        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let w_px = (width_logical * s).round().max(1.0) as i32;
        let h_px = (height_logical * s).round().max(1.0) as i32;

        if background_test {
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                -30_500,
                -30_500,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
            return;
        }

        let show_flag = if show_window { SWP_SHOWWINDOW } else { 0 };
        match kind {
            PopupHwndKind::FramelessMenu => {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    target_x_px,
                    target_y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | show_flag,
                );
            }
            PopupHwndKind::OwnedFloatingPanel { .. } => {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    target_x_px,
                    target_y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | show_flag,
                );
            }
            PopupHwndKind::OwnedModalDialog { .. } => {
                // Keep the owned modal hidden while stripping `WS_OVERLAPPED` frame bits and
                // resizing from `CW_USEDEFAULT` to exact dialog pixel dimensions so GPUI's
                // `WM_SIZE` swapchain resize completes invisibly before `show_and_focus_owned_modal_dialog_hwnd`
                // reveals Frame 0.
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    target_x_px,
                    target_y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            PopupHwndKind::DragGhost { owner_hwnd_raw } => {
                let pos_x = target_x_px - w_px / 2;
                let pos_y = target_y_px - h_px / 2;
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    pos_x,
                    pos_y,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
                tracing::debug!(
                    hwnd = hwnd_raw,
                    owner = owner_hwnd_raw,
                    pos_x,
                    pos_y,
                    w_px,
                    h_px,
                    scale_factor = s,
                    "Configured drag ghost window"
                );
            }
        }
    }
}

/// Strips `WS_OVERLAPPED` frame bits and sizes/places a frameless `WS_POPUP` menu while keeping it
/// hidden so GPUI's `WM_SIZE` DXGI swapchain resize completes off-screen before Frame 0 is staged
/// and revealed via `show_noactivate_popup_hwnd`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn configure_frameless_popup_menu_hwnd_hidden(
    hwnd_raw: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::FramelessMenu,
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
        false,
    );
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

/// Configures a frameless `WS_POPUP` floating tool window owned by `owner_hwnd_raw`
/// so it stays above the browser window and its CEF child `HWND`s without using
/// `HWND_TOPMOST` (so switching to another application cleanly covers it).
#[allow(clippy::too_many_arguments)]
pub(crate) fn configure_owned_floating_panel_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::OwnedFloatingPanel { owner_hwnd_raw },
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
        true,
    );
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        owner_hwnd_raw,
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

/// Strips `WS_OVERLAPPED` frame bits and sizes/places an owned floating tool panel while keeping
/// it hidden so GPUI's `WM_SIZE` DXGI swapchain resize finishes off-screen before `begin_enter`
/// stages Frame 0 and `show_noactivate_popup_hwnd` reveals it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn configure_owned_floating_panel_hwnd_hidden(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::OwnedFloatingPanel { owner_hwnd_raw },
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
        false,
    );
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        owner_hwnd_raw,
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

/// Reveals an already-configured `NOACTIVATE` popup menu or owned floating panel in place and
/// flushes Frame 0 via `UpdateWindow` without stealing focus or triggering another resize.
pub(crate) fn show_noactivate_popup_hwnd(hwnd_raw: usize, topmost: bool, background_test: bool) {
    #[cfg(target_os = "windows")]
    if !background_test && hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_TOP, HWND_TOPMOST, IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_SHOWWINDOW, SetWindowPos,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 && !is_hwnd_quiesced_for_removal(hwnd) {
                let z_order = if topmost { HWND_TOPMOST } else { HWND_TOP };
                let _ = SetWindowPos(
                    hwnd,
                    z_order,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = UpdateWindow(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, topmost, background_test);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn configure_owned_modal_dialog_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::OwnedModalDialog { owner_hwnd_raw },
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
        false,
    );
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        owner_hwnd_raw,
        target_x_px,
        target_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

/// Reveals an already-configured owned modal `WS_POPUP` in place and transfers Win32 keyboard
/// focus directly without invoking GPUI's `Window::activate_window()` (which triggers a deferred
/// `SetWindowPlacement` to `WS_OVERLAPPED` work-area bounds and causes a 1-frame position jump).
pub(crate) fn show_and_focus_owned_modal_dialog_hwnd(hwnd_raw: usize, background_test: bool) {
    #[cfg(target_os = "windows")]
    if !background_test && hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_TOP, IsWindow, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow,
            SetWindowPos,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = UpdateWindow(hwnd);
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, background_test);
}

pub(crate) fn focus_owned_modal_dialog_hwnd(hwnd_raw: usize, background_test: bool) {
    #[cfg(target_os = "windows")]
    if !background_test && hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_TOP, IsWindow, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, background_test);
}

/// Configures a click-through `WS_POPUP` drag ghost owned by `owner_hwnd_raw` and centered
/// under `(center_x_px, center_y_px)` without `HWND_TOPMOST`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn configure_drag_ghost_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    center_x_px: i32,
    center_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::DragGhost { owner_hwnd_raw },
        center_x_px,
        center_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
        true,
    );
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        owner_hwnd_raw,
        center_x_px,
        center_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

pub(crate) fn move_drag_ghost_hwnd(
    hwnd_raw: usize,
    center_x_px: i32,
    center_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || is_hwnd_quiesced_for_removal(hwnd) {
                return;
            }
            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let w_px = (width_logical * s).round().max(1.0) as i32;
            let h_px = (height_logical * s).round().max(1.0) as i32;
            let (pos_x, pos_y) = if background_test {
                (-30_500, -30_500)
            } else {
                (center_x_px - w_px / 2, center_y_px - h_px / 2)
            };
            let started = Instant::now();
            let _ = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                pos_x,
                pos_y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
            let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
            if elapsed_ms >= 4.0 {
                tracing::debug!(pos_x, pos_y, elapsed_ms, "Slow drag ghost SetWindowPos");
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        center_x_px,
        center_y_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

pub(crate) fn hide_drag_ghost_hwnd(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SW_HIDE, ShowWindow};
        if hwnd_raw == 0 {
            return;
        }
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

pub(crate) fn resize_popup_hwnd(
    hwnd_raw: usize,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || is_hwnd_quiesced_for_removal(hwnd) {
                return;
            }
            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let w = (width_logical * s).round().max(1.0) as i32;
            let h = (height_logical * s).round().max(1.0) as i32;
            let _ = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, width_logical, height_logical, scale_factor);
}

/// Synchronizes a popup `HWND`'s screen position and/or device-pixel dimensions in a single
/// `SetWindowPos` call without activating or changing Z-order. Must only be called outside
/// GPUI's `App` / `Window` borrow.
pub(crate) fn sync_popup_hwnd_rect(
    hwnd_raw: usize,
    x_px: i32,
    y_px: i32,
    width_px: i32,
    height_px: i32,
    move_pos: bool,
    resize: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };

        if hwnd_raw == 0 || (!move_pos && !resize) {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || is_hwnd_quiesced_for_removal(hwnd) {
                return;
            }
            let mut flags = SWP_NOACTIVATE | SWP_NOZORDER;
            if !move_pos {
                flags |= SWP_NOMOVE;
            }
            if !resize {
                flags |= SWP_NOSIZE;
            }
            let _ = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x_px,
                y_px,
                width_px.max(1),
                height_px.max(1),
                flags,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, x_px, y_px, width_px, height_px, move_pos, resize);
}

#[cfg(target_os = "windows")]
const NOACTIVATE_ORIG_WNDPROC_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'N' as u16,
    b'o' as u16,
    b'A' as u16,
    b'c' as u16,
    b't' as u16,
    b'P' as u16,
    b'r' as u16,
    b'o' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
unsafe extern "system" fn noactivate_popup_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetPropW, MA_NOACTIVATE, RemovePropW, WM_MOUSEACTIVATE,
        WM_NCDESTROY,
    };

    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as _;
    }
    let orig = unsafe { GetPropW(hwnd, NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr()) };
    if msg == WM_NCDESTROY && !orig.is_null() {
        unsafe {
            let _ = RemovePropW(hwnd, NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr());
        }
    }
    if !orig.is_null() {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(target_os = "windows")]
const CLICKTHROUGH_ORIG_WNDPROC_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'C' as u16,
    b'l' as u16,
    b'k' as u16,
    b'T' as u16,
    b'h' as u16,
    b'r' as u16,
    b'u' as u16,
    b'P' as u16,
    b'r' as u16,
    b'o' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
unsafe extern "system" fn clickthrough_popup_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetPropW, HTTRANSPARENT, MA_NOACTIVATE, RemovePropW,
        WM_MOUSEACTIVATE, WM_NCDESTROY, WM_NCHITTEST,
    };

    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as _;
    }
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as _;
    }
    let orig = unsafe { GetPropW(hwnd, CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr()) };
    if msg == WM_NCDESTROY && !orig.is_null() {
        unsafe {
            let _ = RemovePropW(hwnd, CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr());
        }
    }
    if !orig.is_null() {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn is_hwnd_quiesced_for_removal(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    !hwnd.is_null()
        && !unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetPropW(
                hwnd,
                REMOVED_ORIG_WNDPROC_PROP.as_ptr(),
            )
        }
        .is_null()
}

#[cfg(target_os = "windows")]
pub(crate) fn ensure_clickthrough_popup_hwnd(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_WNDPROC, GetPropW, GetWindowLongPtrW, IsWindow, SetPropW, SetWindowLongPtrW,
    };

    if hwnd.is_null() {
        return;
    }
    unsafe {
        if IsWindow(hwnd) == 0
            || is_hwnd_quiesced_for_removal(hwnd)
            || !GetPropW(hwnd, CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr()).is_null()
        {
            return;
        }
        let hook_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = clickthrough_popup_wndproc;
        let hook_addr = hook_fn as usize as isize;
        let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if cur_proc != 0
            && cur_proc != hook_addr
            && SetPropW(
                hwnd,
                CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr(),
                cur_proc as HANDLE,
            ) != 0
        {
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_addr);
        }
    }
}

pub(crate) fn make_popup_hwnd_clickthrough(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        ensure_clickthrough_popup_hwnd(hwnd_raw as windows_sys::Win32::Foundation::HWND);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

pub(crate) fn restore_interactive_popup_hwnd_raw(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWLP_WNDPROC, GetPropW, GetWindowLongPtrW, IsWindow, RemovePropW, SetWindowLongPtrW,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || is_hwnd_quiesced_for_removal(hwnd) {
                return;
            }
            let orig = GetPropW(hwnd, CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr());
            if orig.is_null() {
                return;
            }
            let hook_fn: unsafe extern "system" fn(
                windows_sys::Win32::Foundation::HWND,
                u32,
                windows_sys::Win32::Foundation::WPARAM,
                windows_sys::Win32::Foundation::LPARAM,
            )
                -> windows_sys::Win32::Foundation::LRESULT = clickthrough_popup_wndproc;
            if GetWindowLongPtrW(hwnd, GWLP_WNDPROC) == hook_fn as usize as isize {
                let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig as isize);
            }
            let _ = RemovePropW(hwnd, CLICKTHROUGH_ORIG_WNDPROC_PROP.as_ptr());
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

#[cfg(target_os = "windows")]
const REMOVED_ORIG_WNDPROC_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'R' as u16,
    b'm' as u16,
    b'W' as u16,
    b'n' as u16,
    b'd' as u16,
    b'P' as u16,
    b'r' as u16,
    b'o' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
unsafe extern "system" fn removed_gpui_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Graphics::Gdi::ValidateRect;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetPropW, HTNOWHERE, MA_NOACTIVATE, RemovePropW,
        WM_DESTROY, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST,
        WM_PAINT,
    };

    match msg {
        WM_PAINT => {
            unsafe {
                let _ = ValidateRect(hwnd, std::ptr::null());
            }
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as _,
        WM_NCHITTEST => return HTNOWHERE as _,
        WM_NCCALCSIZE if wparam != 0 => return 0,
        WM_DESTROY | WM_NCDESTROY => {
            let orig = unsafe { GetPropW(hwnd, REMOVED_ORIG_WNDPROC_PROP.as_ptr()) };
            if msg == WM_NCDESTROY && !orig.is_null() {
                unsafe {
                    let _ = RemovePropW(hwnd, REMOVED_ORIG_WNDPROC_PROP.as_ptr());
                }
            }
            if !orig.is_null() {
                let orig_fn: unsafe extern "system" fn(
                    windows_sys::Win32::Foundation::HWND,
                    u32,
                    windows_sys::Win32::Foundation::WPARAM,
                    windows_sys::Win32::Foundation::LPARAM,
                )
                    -> windows_sys::Win32::Foundation::LRESULT =
                    unsafe { std::mem::transmute(orig) };
                return unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) };
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Quiesces a GPUI `HWND` immediately upon removal (`Window::remove_window` / `on_window_closed`)
/// so late Win32 messages (`WM_PAINT`, `WM_SIZE`, `WM_MOVE`, `WM_MOUSEMOVE`, `WM_NCHITTEST`, input)
/// arriving before `gpui_platform_windows`'s async `DestroyWindow` task executes never invoke
/// callbacks for an already-removed `WindowId` (`ERROR : ... window not found`), while forwarding
/// `WM_DESTROY` and `WM_NCDESTROY` cleanly down the original `wndproc` chain.
pub(crate) fn quiesce_removed_gpui_hwnd(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HANDLE, HWND};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWLP_WNDPROC, GetWindowLongPtrW, IsWindow, SetPropW, SetWindowLongPtrW,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || is_hwnd_quiesced_for_removal(hwnd) {
                return;
            }
            let hook_fn: unsafe extern "system" fn(
                HWND,
                u32,
                windows_sys::Win32::Foundation::WPARAM,
                windows_sys::Win32::Foundation::LPARAM,
            )
                -> windows_sys::Win32::Foundation::LRESULT = removed_gpui_wndproc;
            let hook_addr = hook_fn as usize as isize;
            let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            if cur_proc != 0
                && cur_proc != hook_addr
                && SetPropW(hwnd, REMOVED_ORIG_WNDPROC_PROP.as_ptr(), cur_proc as HANDLE) != 0
            {
                let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_addr);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

pub(crate) fn remove_gpui_window_cleanly(window: &mut gpui::Window) {
    let hwnd_raw = super::raw_window_hwnd_usize(window);
    quiesce_removed_gpui_hwnd(hwnd_raw);
    window.remove_window();
}

/// Marks a `WindowKind::PopUp` `HWND` as `WS_EX_NOACTIVATE` and overrides `gpui_platform_windows`'s
/// `WM_MOUSEACTIVATE => MA_ACTIVATE` with `MA_NOACTIVATE` so clicking the popup neither darkens its
/// Windows 11 DWM shadow to active-window shadow nor steals Win32 keyboard focus from CEF / host.
#[cfg(target_os = "windows")]
pub(crate) fn ensure_noactivate_popup_hwnd(toast_hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWLP_WNDPROC, GetPropW, GetWindowLongPtrW, IsWindow, SetPropW,
        SetWindowLongPtrW, WS_EX_NOACTIVATE,
    };

    if toast_hwnd.is_null() {
        return;
    }
    unsafe {
        if IsWindow(toast_hwnd) == 0 || is_hwnd_quiesced_for_removal(toast_hwnd) {
            return;
        }
        let ex_style = GetWindowLongPtrW(toast_hwnd, GWL_EXSTYLE);
        let noactivate_bit = WS_EX_NOACTIVATE as isize;
        if (ex_style & noactivate_bit) == 0 {
            let _ = SetWindowLongPtrW(toast_hwnd, GWL_EXSTYLE, ex_style | noactivate_bit);
        }
        if !GetPropW(toast_hwnd, NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr()).is_null() {
            return;
        }

        let hook_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = noactivate_popup_wndproc;
        let hook_addr = hook_fn as usize as isize;
        let cur_proc = GetWindowLongPtrW(toast_hwnd, GWLP_WNDPROC);
        if cur_proc != 0
            && cur_proc != hook_addr
            && SetPropW(
                toast_hwnd,
                NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr(),
                cur_proc as HANDLE,
            ) != 0
        {
            let _ = SetWindowLongPtrW(toast_hwnd, GWLP_WNDPROC, hook_addr);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_fullscreen_toast_hwnd(
    toast_hwnd_raw: usize,
    parent_hwnd_raw: usize,
    width_logical_px: f32,
    height_logical_px: f32,
    phase: f32,
    top_offset_logical_px: f32,
    scale_factor: f32,
    show: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
            MonitorFromPoint, MonitorFromWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetClientRect, GetWindowRect, HWND_TOPMOST, IsWindow, SWP_NOACTIVATE, SWP_NOSIZE,
            SWP_SHOWWINDOW, SetWindowPos,
        };

        if toast_hwnd_raw == 0 {
            return;
        }
        let toast_hwnd = toast_hwnd_raw as HWND;
        unsafe {
            if IsWindow(toast_hwnd) == 0 || is_hwnd_quiesced_for_removal(toast_hwnd) {
                return;
            }
            ensure_noactivate_popup_hwnd(toast_hwnd);
            let ref_hwnd = if parent_hwnd_raw != 0 && IsWindow(parent_hwnd_raw as HWND) != 0 {
                parent_hwnd_raw as HWND
            } else {
                toast_hwnd
            };
            let monitor = MonitorFromWindow(ref_hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return;
            }
            let mut toast_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let mut client_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(toast_hwnd, &mut toast_rc) == 0
                || GetClientRect(toast_hwnd, &mut client_rc) == 0
            {
                return;
            }

            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            let cur_win_w = (toast_rc.right - toast_rc.left).max(0);
            let cur_win_h = (toast_rc.bottom - toast_rc.top).max(0);
            let cur_client_w = (client_rc.right - client_rc.left).max(0);
            let cur_client_h = (client_rc.bottom - client_rc.top).max(0);
            let border_w = (cur_win_w - cur_client_w).max(0);
            let border_h = (cur_win_h - cur_client_h).max(0);
            let left_offset = border_w / 2;
            let top_offset = border_h / 2;

            let target_client_w = (width_logical_px * s).round().max(1.0) as i32;
            let target_client_h = (height_logical_px * s).round().max(1.0) as i32;
            let target_win_w = target_client_w + border_w;
            let target_win_h = target_client_h + border_h;

            let rc = info.rcMonitor;
            let monitor_w = (rc.right - rc.left).max(1);
            let client_x = rc.left + (monitor_w - target_client_w) / 2;

            let above_pt = POINT {
                x: rc.left + monitor_w / 2,
                y: rc.top - 4,
            };
            let monitor_above = MonitorFromPoint(above_pt, MONITOR_DEFAULTTONULL);
            let has_monitor_above = (monitor_above as usize) != 0 && monitor_above != monitor;

            let visible_client_y = rc.top + (top_offset_logical_px * s).round() as i32;
            let shadow_pad = (10.0 * s).round() as i32;
            let hidden_client_y = if has_monitor_above {
                rc.top
            } else {
                rc.top - target_client_h - shadow_pad
            };
            let clamped = phase.clamp(0.0, 1.0);
            let client_y = ((hidden_client_y as f32)
                + ((visible_client_y - hidden_client_y) as f32) * clamped)
                .round() as i32;

            let phys_x = client_x - left_offset;
            let phys_y = client_y - top_offset;

            let mut flags = SWP_NOACTIVATE;
            if cur_win_w == target_win_w && cur_win_h == target_win_h {
                flags |= SWP_NOSIZE;
            }
            if show && !is_background_test_mode() {
                flags |= SWP_SHOWWINDOW;
            }
            let _ = SetWindowPos(
                toast_hwnd,
                HWND_TOPMOST,
                phys_x,
                phys_y,
                target_win_w,
                target_win_h,
                flags,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            toast_hwnd_raw,
            parent_hwnd_raw,
            width_logical_px,
            height_logical_px,
            phase,
            top_offset_logical_px,
            scale_factor,
            show,
        );
    }
}

pub(crate) fn is_app_foreground_on_current_thread() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
        unsafe { !GetActiveWindow().is_null() }
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

pub(crate) fn show_owned_tab_modal_dialog_hwnd(
    hwnd_raw: usize,
    focus: bool,
    background_test: bool,
) {
    if focus {
        show_and_focus_owned_modal_dialog_hwnd(hwnd_raw, background_test);
        return;
    }
    #[cfg(target_os = "windows")]
    if !background_test && hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_TOP, IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
            SetWindowPos,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = UpdateWindow(hwnd);
            }
        }
    }
}
