use std::time::Instant;

use super::is_background_test_mode;
use crate::NAV_HISTORY_TOGGLE_DEBOUNCE;

#[expect(
    clippy::too_many_arguments,
    reason = "Win32 popup positioning takes explicit anchor, cursor, size, and monitor bounds"
)]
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

#[expect(
    clippy::too_many_arguments,
    reason = "Win32 popup positioning takes explicit anchor, cursor, size, and monitor bounds"
)]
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
struct PopupPlacement {
    target_x_px: i32,
    target_y_px: i32,
    w_px: i32,
    h_px: i32,
    scale_factor: f32,
    background_test: bool,
    show_window: bool,
}

#[cfg(target_os = "windows")]
fn compute_popup_ex_style(ex_style: isize, kind: PopupHwndKind) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    let clear_app = !vetra_core::num::u32_to_isize(WS_EX_APPWINDOW);
    let clear_topmost = !vetra_core::num::u32_to_isize(WS_EX_TOPMOST);
    let tool = vetra_core::num::u32_to_isize(WS_EX_TOOLWINDOW);
    let noactivate = vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE);

    match kind {
        PopupHwndKind::FramelessMenu => (ex_style & clear_app) | tool | noactivate,
        PopupHwndKind::OwnedFloatingPanel { .. } => {
            (ex_style & clear_app & clear_topmost) | tool | noactivate
        }
        PopupHwndKind::OwnedModalDialog { .. } => {
            (ex_style & clear_app & clear_topmost & !noactivate) | tool
        }
        PopupHwndKind::DragGhost { .. } => {
            (ex_style
                & clear_app
                & clear_topmost
                & !vetra_core::num::u32_to_isize(WS_EX_TRANSPARENT))
                | tool
                | noactivate
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn apply_popup_window_styles(
    hwnd: windows_sys::Win32::Foundation::HWND,
    kind: PopupHwndKind,
) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, HWND_NOTOPMOST, IsWindow,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos,
        WS_BORDER, WS_CAPTION, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
        WS_THICKFRAME,
    };

    unsafe {
        let frame_bits = vetra_core::num::u32_to_isize(
            WS_CAPTION | WS_THICKFRAME | WS_BORDER | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
        );
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let new_style = (style & !frame_bits) | vetra_core::num::u32_to_isize(WS_POPUP);
        if new_style != style {
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_ex_style = compute_popup_ex_style(ex_style, kind);
        if new_ex_style != ex_style {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style);
        }

        // Demote from `HWND_TOPMOST` BEFORE attaching `GWLP_HWNDPARENT` (and always pass
        // `SWP_NOOWNERZORDER`): GPUI creates every `WindowKind::PopUp` with `WS_EX_TOPMOST`, and
        // calling `SetWindowPos(owned, HWND_NOTOPMOST)` without `SWP_NOOWNERZORDER` after setting
        // the owner lifts a background owner window to the top of the Z-order above the active one.
        if !matches!(kind, PopupHwndKind::FramelessMenu)
            && (ex_style & vetra_core::num::u32_to_isize(WS_EX_TOPMOST)) != 0
        {
            let _ = SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            );
        }

        let owner_hwnd_raw = match kind {
            PopupHwndKind::FramelessMenu => 0,
            PopupHwndKind::OwnedFloatingPanel { owner_hwnd_raw }
            | PopupHwndKind::OwnedModalDialog { owner_hwnd_raw }
            | PopupHwndKind::DragGhost { owner_hwnd_raw } => owner_hwnd_raw,
        };
        if owner_hwnd_raw != 0 {
            let owner = owner_hwnd_raw as HWND;
            if IsWindow(owner) != 0 && GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT) != owner as isize {
                let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner as isize);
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

        // Strip Windows 11's opaque `#454545` 1px outer DWM frame across all GPUI `WindowKind::PopUp`
        // menus, panels, modals, and drag ghosts: every popup paints its own 1px GPUI border that
        // fades smoothly with `.opacity(phase)`, whereas the default DWM border flashes at 100%
        // opacity on Frame 0 and lingers until `DestroyWindow`.
        let border_none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&raw const border_none).cast(),
            vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
        );
    }
}

#[cfg(target_os = "windows")]
unsafe fn position_popup_hwnd(
    hwnd: windows_sys::Win32::Foundation::HWND,
    hwnd_raw: usize,
    kind: PopupHwndKind,
    placement: &PopupPlacement,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BOTTOM, HWND_TOP, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        SetWindowPos,
    };

    unsafe {
        if placement.background_test {
            let (bg_x, bg_y) = if matches!(
                kind,
                PopupHwndKind::OwnedFloatingPanel { .. } | PopupHwndKind::OwnedModalDialog { .. }
            ) && placement.target_x_px <= -10_000
                && placement.target_y_px <= -10_000
            {
                (placement.target_x_px, placement.target_y_px)
            } else {
                (-30_500, -30_500)
            };
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                bg_x,
                bg_y,
                placement.w_px,
                placement.h_px,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
            return;
        }

        let show_flag = if placement.show_window {
            SWP_SHOWWINDOW
        } else {
            0
        };
        match kind {
            PopupHwndKind::FramelessMenu => {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    placement.target_x_px,
                    placement.target_y_px,
                    placement.w_px,
                    placement.h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | show_flag,
                );
            }
            PopupHwndKind::OwnedFloatingPanel { owner_hwnd_raw } => {
                use windows_sys::Win32::Foundation::HWND;
                use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOOWNERZORDER;

                let insert_after = resolve_insert_after_above_owner(hwnd, owner_hwnd_raw as HWND);
                let _ = SetWindowPos(
                    hwnd,
                    insert_after,
                    placement.target_x_px,
                    placement.target_y_px,
                    placement.w_px,
                    placement.h_px,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED | show_flag,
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
                    placement.target_x_px,
                    placement.target_y_px,
                    placement.w_px,
                    placement.h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            PopupHwndKind::DragGhost { owner_hwnd_raw } => {
                let pos_x = placement.target_x_px - placement.w_px / 2;
                let pos_y = placement.target_y_px - placement.h_px / 2;
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    pos_x,
                    pos_y,
                    placement.w_px,
                    placement.h_px,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
                tracing::debug!(
                    hwnd = hwnd_raw,
                    owner = owner_hwnd_raw,
                    pos_x,
                    pos_y,
                    w_px = placement.w_px,
                    h_px = placement.h_px,
                    scale_factor = placement.scale_factor,
                    "Configured drag ghost window"
                );
            }
        }
    }
}

#[cfg(target_os = "windows")]
#[expect(
    clippy::too_many_arguments,
    reason = "Win32 popup positioning takes explicit anchor, cursor, size, and monitor bounds"
)]
fn configure_popup_hwnd_common(
    hwnd_raw: usize,
    kind: PopupHwndKind,
    target_left_px: i32,
    target_top_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
    show_window: bool,
) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        apply_popup_window_styles(hwnd, kind);
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let placement = PopupPlacement {
            target_x_px: target_left_px,
            target_y_px: target_top_px,
            w_px: vetra_core::num::f32_to_i32((width_logical * s).round().max(1.0)),
            h_px: vetra_core::num::f32_to_i32((height_logical * s).round().max(1.0)),
            scale_factor: s,
            background_test,
            show_window,
        };
        position_popup_hwnd(hwnd, hwnd_raw, kind, &placement);
    }
}

/// Strips `WS_OVERLAPPED` frame bits and sizes/places a frameless `WS_POPUP` menu while keeping it
/// hidden so GPUI's `WM_SIZE` DXGI swapchain resize completes off-screen before Frame 0 is staged
/// and revealed via `show_noactivate_popup_hwnd`.
pub(crate) fn configure_frameless_popup_menu_hwnd_hidden(
    hwnd_raw: usize,
    target_left_px: i32,
    target_top_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::FramelessMenu,
        target_left_px,
        target_top_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
        false,
    );
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        target_left_px,
        target_top_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

/// Configures a frameless `WS_POPUP` floating tool window owned by `owner_hwnd_raw`
/// so it stays above the browser window and its CEF child `HWND`s without using
/// `HWND_TOPMOST` (so switching to another application cleanly covers it).
#[expect(
    clippy::too_many_arguments,
    reason = "Win32 popup positioning takes explicit anchor, cursor, size, and monitor bounds"
)]
pub(crate) fn configure_owned_floating_panel_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    target_left_px: i32,
    target_top_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::OwnedFloatingPanel { owner_hwnd_raw },
        target_left_px,
        target_top_px,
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
        target_left_px,
        target_top_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

/// Strips `WS_OVERLAPPED` frame bits and sizes/places an owned floating tool panel while keeping
/// it hidden so GPUI's `WM_SIZE` DXGI swapchain resize finishes off-screen before `begin_enter`
/// stages Frame 0 and `show_noactivate_popup_hwnd` reveals it.
#[expect(
    clippy::too_many_arguments,
    reason = "Win32 popup positioning takes explicit anchor, cursor, size, and monitor bounds"
)]
pub(crate) fn configure_owned_floating_panel_hwnd_hidden(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    target_left_px: i32,
    target_top_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::OwnedFloatingPanel { owner_hwnd_raw },
        target_left_px,
        target_top_px,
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
        target_left_px,
        target_top_px,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

#[cfg(target_os = "windows")]
unsafe fn resolve_insert_after_above_owner(
    hwnd: windows_sys::Win32::Foundation::HWND,
    owner: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_HWNDPREV, GW_OWNER, GetWindow, HWND_TOP, IsWindow,
    };

    if owner.is_null() || unsafe { IsWindow(owner) } == 0 {
        return HWND_TOP;
    }
    let mut cur = unsafe { GetWindow(owner, GW_HWNDPREV) };
    while !cur.is_null() {
        if cur != hwnd && unsafe { GetWindow(cur, GW_OWNER) } != owner {
            return cur;
        }
        cur = unsafe { GetWindow(cur, GW_HWNDPREV) };
    }
    HWND_TOP
}

/// Reveals an already-configured `NOACTIVATE` popup menu or owned floating panel in place and
/// flushes Frame 0 via `UpdateWindow` without stealing focus or triggering another resize.
pub(crate) fn show_noactivate_popup_hwnd(hwnd_raw: usize, topmost: bool, background_test: bool) {
    #[cfg(target_os = "windows")]
    if !background_test && hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GW_OWNER, GetWindow, HWND_TOP, HWND_TOPMOST, IsWindow, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 && !is_hwnd_quiesced_for_removal(hwnd) {
                let (z_order, extra_flags) = if topmost {
                    (HWND_TOPMOST, 0)
                } else {
                    let owner = GetWindow(hwnd, GW_OWNER);
                    if owner.is_null() {
                        (HWND_TOP, 0)
                    } else {
                        (
                            resolve_insert_after_above_owner(hwnd, owner),
                            SWP_NOOWNERZORDER,
                        )
                    }
                };
                let _ = SetWindowPos(
                    hwnd,
                    z_order,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | extra_flags,
                );
                let _ = UpdateWindow(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, topmost, background_test);
}

#[expect(
    clippy::too_many_arguments,
    reason = "Win32 popup positioning takes explicit anchor, cursor, size, and monitor bounds"
)]
pub(crate) fn configure_owned_modal_dialog_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    target_left_px: i32,
    target_top_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::OwnedModalDialog { owner_hwnd_raw },
        target_left_px,
        target_top_px,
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
        target_left_px,
        target_top_px,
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
#[expect(
    clippy::too_many_arguments,
    reason = "Win32 popup positioning takes explicit anchor, cursor, size, and monitor bounds"
)]
pub(crate) fn configure_drag_ghost_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    center_x: i32,
    center_y: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    configure_popup_hwnd_common(
        hwnd_raw,
        PopupHwndKind::DragGhost { owner_hwnd_raw },
        center_x,
        center_y,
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
        center_x,
        center_y,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

pub(crate) fn move_drag_ghost_hwnd(
    hwnd_raw: usize,
    center_x: i32,
    center_y: i32,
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
            let w_px = vetra_core::num::f32_to_i32((width_logical * s).round().max(1.0));
            let h_px = vetra_core::num::f32_to_i32((height_logical * s).round().max(1.0));
            let (pos_x, pos_y) = if background_test {
                (-30_500, -30_500)
            } else {
                (center_x - w_px / 2, center_y - h_px / 2)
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
        center_x,
        center_y,
        width_logical,
        height_logical,
        scale_factor,
        background_test,
    );
}

pub(crate) fn hide_drag_ghost_hwnd(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    hide_popup_hwnd_noactivate(hwnd_raw);
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

/// Configures a click-through `WS_POPUP` empty-edge drag-hints overlay covering `rect` (in
/// physical screen pixels), owned by `owner_hwnd_raw` and inserted strictly beneath
/// `below_hwnd_raw` (e.g. `CustomizeToolbarBarView`) so it sits above CEF and the dimming scrim
/// while staying below the central palette and drag ghost.
pub(crate) fn configure_edge_hints_overlay_hwnd(
    hwnd_raw: usize,
    owner_hwnd_raw: usize,
    below_hwnd_raw: usize,
    rect: crate::fullscreen_anim::PhysicalRect,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::{
            DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, HWND_TOP, IsWindow,
            SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos,
            WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || is_hwnd_quiesced_for_removal(hwnd) {
                return;
            }
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let strip = vetra_core::num::u32_to_isize(
                WS_CAPTION
                    | WS_THICKFRAME
                    | WS_MINIMIZEBOX
                    | WS_MAXIMIZEBOX
                    | WS_SYSMENU
                    | WS_BORDER
                    | WS_DLGFRAME,
            );
            let new_style = (style & !strip) | vetra_core::num::u32_to_isize(WS_POPUP);
            if new_style != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex = (ex_style & !vetra_core::num::u32_to_isize(WS_EX_APPWINDOW))
                | vetra_core::num::u32_to_isize(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
            if new_ex != ex_style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
            }
            if owner_hwnd_raw != 0 && IsWindow(owner_hwnd_raw as HWND) != 0 {
                let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner_hwnd_raw.cast_signed());
            }
            let corner_pref = DWMWCP_DONOTROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner_pref).cast(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
            );
            let nc_policy = DWMNCRP_DISABLED as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                (&raw const nc_policy).cast(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
            );
            let border_none = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&raw const border_none).cast(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
            );
            ensure_clickthrough_popup_hwnd(hwnd);

            let (x, y, w, h) = if background_test {
                (-30_500, -30_500, 1, 1)
            } else {
                (rect.left, rect.top, rect.width.max(1), rect.height.max(1))
            };
            let insert_after = if below_hwnd_raw != 0
                && below_hwnd_raw != hwnd_raw
                && IsWindow(below_hwnd_raw as HWND) != 0
            {
                below_hwnd_raw as HWND
            } else {
                HWND_TOP
            };
            let _ = SetWindowPos(
                hwnd,
                insert_after,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (
        hwnd_raw,
        owner_hwnd_raw,
        below_hwnd_raw,
        rect,
        background_test,
    );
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
            let w = vetra_core::num::f32_to_i32((width_logical * s).round().max(1.0));
            let h = vetra_core::num::f32_to_i32((height_logical * s).round().max(1.0));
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

/// Moves and/or resizes an already-configured owned floating panel `HWND` without passing
/// `SWP_FRAMECHANGED` (which triggers DWM frame recalculation flashes on Windows 11), skipping
/// `WM_SIZE` swapchain resizes whenever `(width_px, height_px)` already matches `GetClientRect`.
pub(crate) fn sync_owned_floating_panel_rect_px(
    hwnd_raw: usize,
    x_px: i32,
    y_px: i32,
    width_px: i32,
    height_px: i32,
    background_test: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetClientRect, HWND_TOP, IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
            SWP_SHOWWINDOW, SetWindowPos,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        let w = width_px.max(1);
        let h = height_px.max(1);
        unsafe {
            if IsWindow(hwnd) == 0 || is_hwnd_quiesced_for_removal(hwnd) {
                return;
            }
            if background_test {
                let (bg_x, bg_y) = if x_px <= -10_000 && y_px <= -10_000 {
                    (x_px, y_px)
                } else {
                    (-30_500, -30_500)
                };
                let _ = SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    bg_x,
                    bg_y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                return;
            }
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let same_size = GetClientRect(hwnd, &raw mut rc) != 0
                && (rc.right - rc.left) == w
                && (rc.bottom - rc.top) == h;
            let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            if same_size {
                flags |= SWP_NOSIZE;
            }
            let _ = SetWindowPos(hwnd, HWND_TOP, x_px, y_px, w, h, flags);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, x_px, y_px, width_px, height_px, background_test);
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
unsafe fn resolve_activatable_root_owner(
    popup_hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetWindow, GetWindowLongPtrW, IsWindow, WS_DISABLED,
        WS_EX_NOACTIVATE,
    };

    unsafe {
        let mut cur = GetWindow(popup_hwnd, GW_OWNER);
        let mut steps = 0usize;
        while !cur.is_null() && steps < 16 {
            let next = GetWindow(cur, GW_OWNER);
            if next.is_null() {
                break;
            }
            cur = next;
            steps += 1;
        }
        if cur.is_null() || cur == popup_hwnd || IsWindow(cur) == 0 {
            return std::ptr::null_mut();
        }
        let ex_style = GetWindowLongPtrW(cur, GWL_EXSTYLE);
        if (ex_style & vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE)) != 0 {
            return std::ptr::null_mut();
        }
        let style = GetWindowLongPtrW(cur, GWL_STYLE);
        if (style & vetra_core::num::u32_to_isize(WS_DISABLED)) != 0 {
            return std::ptr::null_mut();
        }
        cur
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn noactivate_popup_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetForegroundWindow, GetPropW, MA_NOACTIVATE, RemovePropW,
        SetForegroundWindow, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_NCDESTROY,
        WM_RBUTTONDOWN, WM_XBUTTONDOWN,
    };

    if msg == WM_MOUSEACTIVATE {
        return vetra_core::num::u32_to_isize(MA_NOACTIVATE);
    }
    let orig = unsafe { GetPropW(hwnd, NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr()) };
    if msg == WM_NCDESTROY && !orig.is_null() {
        unsafe {
            let _ = RemovePropW(hwnd, NOACTIVATE_ORIG_WNDPROC_PROP.as_ptr());
        }
    }
    let result = if orig.is_null() {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    } else {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
    };
    if !is_background_test_mode()
        && matches!(
            msg,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        )
    {
        unsafe {
            let root_owner = resolve_activatable_root_owner(hwnd);
            if !root_owner.is_null()
                && GetForegroundWindow() != root_owner
                && GetActiveWindow() != root_owner
            {
                let _ = SetForegroundWindow(root_owner);
                let _ = SetActiveWindow(root_owner);
            }
        }
    }
    result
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
        return vetra_core::num::u32_to_isize(MA_NOACTIVATE);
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
    if orig.is_null() {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    } else {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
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
        let hook_addr = (hook_fn as usize).cast_signed();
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
            if GetWindowLongPtrW(hwnd, GWLP_WNDPROC) == (hook_fn as usize).cast_signed() {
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
        WM_MOUSEACTIVATE => return vetra_core::num::u32_to_isize(MA_NOACTIVATE),
        WM_NCHITTEST => return vetra_core::num::u32_to_isize(HTNOWHERE),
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
            let hook_addr = (hook_fn as usize).cast_signed();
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

#[cfg(target_os = "windows")]
fn hide_popup_hwnd_noactivate(hwnd_raw: usize) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetWindowPos,
    };
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) != 0 {
            let _ = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            );
        }
    }
}

#[cfg(target_os = "windows")]
fn detach_noactivate_popup_owner(hwnd_raw: usize) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, IsWindow, SetWindowLongPtrW,
        WS_EX_NOACTIVATE,
    };
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (ex_style & vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE)) != 0
            && GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT) != 0
        {
            let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
        }
    }
}

/// Quiesces and hides a GPUI popup `WindowHandle` immediately, then defers `Window::remove_window`
/// by one foreground-executor turn so both:
/// - any Windows AccessKit `WM_GETOBJECT` activation queued before `quiesce_removed_gpui_hwnd`
///   drains against a still-registered `WindowId` instead of logging `window not found`, and
/// - closing an auxiliary popup/overlay from inside another window's `render()` never mutates
///   GPUI's dirty-window list mid-flush.
pub(crate) fn remove_gpui_window_handle_cleanly<V: 'static>(
    handle: gpui::WindowHandle<V>,
    cx: &mut gpui::App,
) {
    let _ = handle.update(cx, |_, win, _| {
        let hwnd_raw = super::raw_window_hwnd_usize(win);
        if hwnd_raw != 0 {
            quiesce_removed_gpui_hwnd(hwnd_raw);
            #[cfg(target_os = "windows")]
            {
                detach_noactivate_popup_owner(hwnd_raw);
                hide_popup_hwnd_noactivate(hwnd_raw);
            }
        }
    });
    cx.spawn(async move |cx| {
        let _ = handle.update(cx, |_, win, _| {
            win.remove_window();
        });
    })
    .detach();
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
        let noactivate_bit = vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE);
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
        let hook_addr = (hook_fn as usize).cast_signed();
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

#[cfg(target_os = "windows")]
struct FullscreenToastMetrics {
    monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR,
    monitor_rc: windows_sys::Win32::Foundation::RECT,
    cur_win_w: i32,
    cur_win_h: i32,
    border_w: i32,
    border_h: i32,
}

#[cfg(target_os = "windows")]
struct FullscreenToastLayout {
    width_logical_px: f32,
    height_logical_px: f32,
    phase: f32,
    top_offset_logical_px: f32,
    scale_factor: f32,
}

#[cfg(target_os = "windows")]
struct FullscreenToastPlacement {
    phys_x: i32,
    phys_y: i32,
    win_w: i32,
    win_h: i32,
    size_unchanged: bool,
}

#[cfg(target_os = "windows")]
unsafe fn query_fullscreen_toast_metrics(
    toast_hwnd: windows_sys::Win32::Foundation::HWND,
    parent_hwnd_raw: usize,
) -> Option<FullscreenToastMetrics> {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect, IsWindow};

    unsafe {
        let ref_hwnd = if parent_hwnd_raw != 0 && IsWindow(parent_hwnd_raw as HWND) != 0 {
            parent_hwnd_raw as HWND
        } else {
            toast_hwnd
        };
        let monitor = MonitorFromWindow(ref_hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
        if GetMonitorInfoW(monitor, &raw mut info) == 0 {
            return None;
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
        if GetWindowRect(toast_hwnd, &raw mut toast_rc) == 0
            || GetClientRect(toast_hwnd, &raw mut client_rc) == 0
        {
            return None;
        }
        let cur_win_w = (toast_rc.right - toast_rc.left).max(0);
        let cur_win_h = (toast_rc.bottom - toast_rc.top).max(0);
        let cur_client_w = (client_rc.right - client_rc.left).max(0);
        let cur_client_h = (client_rc.bottom - client_rc.top).max(0);
        Some(FullscreenToastMetrics {
            monitor,
            monitor_rc: info.rcMonitor,
            cur_win_w,
            cur_win_h,
            border_w: (cur_win_w - cur_client_w).max(0),
            border_h: (cur_win_h - cur_client_h).max(0),
        })
    }
}

#[cfg(target_os = "windows")]
unsafe fn compute_fullscreen_toast_placement(
    metrics: &FullscreenToastMetrics,
    layout: &FullscreenToastLayout,
) -> FullscreenToastPlacement {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};

    let s = if layout.scale_factor.is_finite() && layout.scale_factor > 0.01 {
        layout.scale_factor
    } else {
        1.0
    };
    let target_client_w =
        vetra_core::num::f32_to_i32((layout.width_logical_px * s).round().max(1.0));
    let target_client_h =
        vetra_core::num::f32_to_i32((layout.height_logical_px * s).round().max(1.0));
    let win_w = target_client_w + metrics.border_w;
    let win_h = target_client_h + metrics.border_h;

    let rc = metrics.monitor_rc;
    let monitor_w = (rc.right - rc.left).max(1);
    let client_x = rc.left + (monitor_w - target_client_w) / 2;

    let above_pt = POINT {
        x: rc.left + monitor_w / 2,
        y: rc.top - 4,
    };
    let monitor_above = unsafe { MonitorFromPoint(above_pt, MONITOR_DEFAULTTONULL) };
    let has_monitor_above = (monitor_above as usize) != 0 && monitor_above != metrics.monitor;

    let visible_client_y =
        rc.top + vetra_core::num::f32_to_i32((layout.top_offset_logical_px * s).round());
    let shadow_pad = vetra_core::num::f32_to_i32((10.0 * s).round());
    let hidden_client_y = if has_monitor_above {
        rc.top
    } else {
        rc.top - target_client_h - shadow_pad
    };
    let clamped = layout.phase.clamp(0.0, 1.0);
    let client_y = vetra_core::num::f32_to_i32(
        (vetra_core::num::i32_to_f32(hidden_client_y)
            + vetra_core::num::i32_to_f32(visible_client_y - hidden_client_y) * clamped)
            .round(),
    );

    FullscreenToastPlacement {
        phys_x: client_x - metrics.border_w / 2,
        phys_y: client_y - metrics.border_h / 2,
        win_w,
        win_h,
        size_unchanged: metrics.cur_win_w == win_w && metrics.cur_win_h == win_h,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Win32 popup positioning takes explicit anchor, cursor, size, and monitor bounds"
)]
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
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_TOPMOST, IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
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
            let Some(metrics) = query_fullscreen_toast_metrics(toast_hwnd, parent_hwnd_raw) else {
                return;
            };
            let layout = FullscreenToastLayout {
                width_logical_px,
                height_logical_px,
                phase,
                top_offset_logical_px,
                scale_factor,
            };
            let placement = compute_fullscreen_toast_placement(&metrics, &layout);
            let mut flags = SWP_NOACTIVATE;
            if placement.size_unchanged {
                flags |= SWP_NOSIZE;
            }
            if show && !is_background_test_mode() {
                flags |= SWP_SHOWWINDOW;
            }
            let _ = SetWindowPos(
                toast_hwnd,
                HWND_TOPMOST,
                placement.phys_x,
                placement.phys_y,
                placement.win_w,
                placement.win_h,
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

pub(crate) fn is_hwnd_active_or_foreground(hwnd_raw: usize) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

        if hwnd_raw == 0 {
            return false;
        }
        let target = hwnd_raw as HWND;
        unsafe { GetForegroundWindow() == target || GetActiveWindow() == target }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        false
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
