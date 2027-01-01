use gpui::WindowBounds;

#[cfg(target_os = "windows")]
pub(super) unsafe fn compute_win32_outer_rect(
    hwnd: windows_sys::Win32::Foundation::HWND,
    bounds: gpui::Bounds<gpui::Pixels>,
    scale_factor: f32,
) -> windows_sys::Win32::Foundation::RECT {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};

    let mut win_rc = RECT {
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
    unsafe {
        let _ = GetWindowRect(hwnd, &raw mut win_rc);
        let _ = GetClientRect(hwnd, &raw mut client_rc);
    }
    let border_w = ((win_rc.right - win_rc.left) - (client_rc.right - client_rc.left)).max(0);
    let border_h = ((win_rc.bottom - win_rc.top) - (client_rc.bottom - client_rc.top)).max(0);
    let left_off = border_w / 2;
    let top_off = border_h / 2;

    let s = if scale_factor.is_finite() && scale_factor > 0.01 {
        scale_factor
    } else {
        1.0
    };
    let client_x = vetra_core::num::f32_to_i32((bounds.origin.x.as_f32() * s).round());
    let client_y = vetra_core::num::f32_to_i32((bounds.origin.y.as_f32() * s).round());
    let client_w = vetra_core::num::f32_to_i32((bounds.size.width.as_f32() * s).round().max(1.0));
    let client_h = vetra_core::num::f32_to_i32((bounds.size.height.as_f32() * s).round().max(1.0));
    let outer_x = client_x - left_off;
    let outer_y = client_y - top_off;
    RECT {
        left: outer_x,
        top: outer_y,
        right: outer_x + client_w + border_w,
        bottom: outer_y + client_h + border_h,
    }
}

pub(crate) fn ensure_initial_window_maximized(
    hwnd_raw: usize,
    resolved_bounds: WindowBounds,
    scale_factor: f32,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowPlacement, GetWindowRect, IsWindow, IsZoomed, SW_SHOWMAXIMIZED,
            SetWindowPlacement, ShowWindow, WINDOWPLACEMENT,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let was_zoomed = IsZoomed(hwnd) != 0;
                let mut before = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let _ = GetWindowRect(hwnd, &raw mut before);
                let normal_rc =
                    compute_win32_outer_rect(hwnd, resolved_bounds.get_bounds(), scale_factor);
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
                let mut ok = 0;
                if GetWindowPlacement(hwnd, &raw mut wp) != 0 {
                    if !was_zoomed {
                        wp.rcNormalPosition = normal_rc;
                    }
                    wp.flags = 0;
                    wp.showCmd = SW_SHOWMAXIMIZED as u32;
                    ok = SetWindowPlacement(hwnd, &raw const wp);
                }
                if IsZoomed(hwnd) == 0 {
                    let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
                }
                let mut after = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let _ = GetWindowRect(hwnd, &raw mut after);
                tracing::debug!(
                    hwnd = hwnd_raw,
                    ok,
                    was_zoomed,
                    is_zoomed = IsZoomed(hwnd) != 0,
                    before_w = before.right - before.left,
                    before_h = before.bottom - before.top,
                    after_w = after.right - after.left,
                    after_h = after.bottom - after.top,
                    "Applied initial maximized window state"
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, resolved_bounds, scale_factor);
    }
}

#[cfg(target_os = "windows")]
unsafe fn activate_initial_hwnd(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;

    unsafe {
        let _ = SetForegroundWindow(hwnd);
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
}

#[cfg(target_os = "windows")]
unsafe fn stage_hidden_normal_placement(
    hwnd: windows_sys::Win32::Foundation::HWND,
    normal_rc: windows_sys::Win32::Foundation::RECT,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, SW_HIDE, SetWindowPlacement, WINDOWPLACEMENT,
    };

    unsafe {
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
        if GetWindowPlacement(hwnd, &raw mut wp) != 0 {
            wp.rcNormalPosition = normal_rc;
            wp.flags = 0;
            wp.showCmd = SW_HIDE as u32;
            let _ = SetWindowPlacement(hwnd, &raw const wp);
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn show_maximized_hwnd_at_z_order(
    hwnd: windows_sys::Win32::Foundation::HWND,
    insert_after: windows_sys::Win32::Foundation::HWND,
    normal_rc: windows_sys::Win32::Foundation::RECT,
    activate: bool,
) -> i32 {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos,
        WS_MAXIMIZE,
    };

    unsafe {
        stage_hidden_normal_placement(hwnd, normal_rc);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let _ = SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            style | vetra_core::num::u32_to_isize(WS_MAXIMIZE),
        );

        let mut win_rc = RECT {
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
        let _ = GetWindowRect(hwnd, &raw mut win_rc);
        let _ = GetClientRect(hwnd, &raw mut client_rc);
        let border_w = ((win_rc.right - win_rc.left) - (client_rc.right - client_rc.left)).max(0);
        let border_h = ((win_rc.bottom - win_rc.top) - (client_rc.bottom - client_rc.top)).max(0);

        let monitor = MonitorFromRect(&raw const normal_rc, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
        let mut flags = SWP_FRAMECHANGED | SWP_SHOWWINDOW;
        if !activate {
            flags |= SWP_NOACTIVATE;
        }
        if GetMonitorInfoW(monitor, &raw mut info) != 0 {
            let work = info.rcWork;
            SetWindowPos(
                hwnd,
                insert_after,
                work.left - border_w / 2,
                work.top - border_h / 2,
                (work.right - work.left) + border_w,
                (work.bottom - work.top) + border_h,
                flags,
            )
        } else {
            SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                flags | SWP_NOMOVE | SWP_NOSIZE,
            )
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn show_windowed_hwnd_at_z_order(
    hwnd: windows_sys::Win32::Foundation::HWND,
    insert_after: windows_sys::Win32::Foundation::HWND,
    normal_rc: windows_sys::Win32::Foundation::RECT,
    activate: bool,
) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos,
    };

    unsafe {
        stage_hidden_normal_placement(hwnd, normal_rc);
        let mut flags = SWP_SHOWWINDOW;
        if !activate {
            flags |= SWP_NOACTIVATE;
        }
        SetWindowPos(
            hwnd,
            insert_after,
            normal_rc.left,
            normal_rc.top,
            (normal_rc.right - normal_rc.left).max(1),
            (normal_rc.bottom - normal_rc.top).max(1),
            flags,
        )
    }
}

pub(crate) fn show_initial_window_at_z_order(
    hwnd_raw: usize,
    resolved_bounds: WindowBounds,
    scale_factor: f32,
    maximized: bool,
    insert_after_hwnd: Option<usize>,
    activate: bool,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_TOP, IsWindow};

        if hwnd_raw == 0 {
            return;
        }
        if maximized && activate && insert_after_hwnd.is_none() {
            ensure_initial_window_maximized(hwnd_raw, resolved_bounds, scale_factor);
            let hwnd = hwnd_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 {
                    activate_initial_hwnd(hwnd);
                }
            }
            return;
        }

        let hwnd = hwnd_raw as HWND;
        let insert_after = insert_after_hwnd
            .filter(|&h| h != 0 && h != hwnd_raw)
            .map_or(HWND_TOP, |h| h as HWND);
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            let normal_rc =
                compute_win32_outer_rect(hwnd, resolved_bounds.get_bounds(), scale_factor);
            let ok = if maximized {
                show_maximized_hwnd_at_z_order(hwnd, insert_after, normal_rc, activate)
            } else {
                show_windowed_hwnd_at_z_order(hwnd, insert_after, normal_rc, activate)
            };
            if activate {
                activate_initial_hwnd(hwnd);
            }
            tracing::debug!(
                hwnd = hwnd_raw,
                insert_after = insert_after_hwnd,
                activate,
                maximized,
                ok,
                "Showed initial window directly at target Z-order"
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            hwnd_raw,
            resolved_bounds,
            scale_factor,
            maximized,
            insert_after_hwnd,
            activate,
        );
    }
}

pub(crate) fn sort_hwnds_by_z_order(hwnds: &[usize]) -> Vec<usize> {
    #[cfg(target_os = "windows")]
    {
        use std::collections::HashSet;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetTopWindow, GetWindow};

        let mut remaining: HashSet<usize> = hwnds.iter().copied().filter(|&h| h != 0).collect();
        let mut ordered = Vec::with_capacity(hwnds.len());
        unsafe {
            let mut cur = GetTopWindow(std::ptr::null_mut());
            while !cur.is_null() && !remaining.is_empty() {
                let raw = cur as usize;
                if remaining.remove(&raw) {
                    ordered.push(raw);
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
        }
        for &h in hwnds {
            if h != 0 && remaining.remove(&h) {
                ordered.push(h);
            }
        }
        ordered
    }
    #[cfg(not(target_os = "windows"))]
    {
        hwnds.iter().copied().filter(|&h| h != 0).collect()
    }
}

pub(crate) fn apply_window_z_order(hwnds_top_to_bottom: &[usize], bring_to_front: bool) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId, HWND_TOP, IsIconic, IsWindow, IsZoomed,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
        };

        tracing::debug!(
            ?hwnds_top_to_bottom,
            bring_to_front,
            "Applying window Z-order stack"
        );
        let Some(&top_raw) = hwnds_top_to_bottom.first() else {
            return;
        };
        if top_raw == 0 {
            return;
        }
        if bring_to_front {
            super::bring_restarted_window_to_front(top_raw);
        } else {
            let top = top_raw as HWND;
            unsafe {
                if IsWindow(top) != 0 {
                    let ok = SetWindowPos(top, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                    let _ = windows_sys::Win32::UI::WindowsAndMessaging::BringWindowToTop(top);
                    let _ = SetForegroundWindow(top);
                    let _ = SetActiveWindow(top);
                    let _ = SetFocus(top);
                    let fg = GetForegroundWindow();
                    let mut fg_pid = 0u32;
                    if !fg.is_null() {
                        let _ = GetWindowThreadProcessId(fg, &raw mut fg_pid);
                    }
                    let app_owns_foreground = !fg.is_null() && fg_pid == std::process::id();
                    let fg_is_top = fg == top;
                    let focus_is_top =
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() == top;
                    tracing::debug!(
                        hwnd = top_raw,
                        ok,
                        app_owns_foreground,
                        fg_is_top,
                        focus_is_top,
                        zoomed = IsZoomed(top) != 0,
                        iconic = IsIconic(top) != 0,
                        "Placed and activated top window at HWND_TOP"
                    );
                }
            }
        }
        let mut prev_raw = top_raw;
        for &hwnd_raw in &hwnds_top_to_bottom[1..] {
            if hwnd_raw == 0 || hwnd_raw == prev_raw {
                continue;
            }
            let hwnd = hwnd_raw as HWND;
            let prev = prev_raw as HWND;
            unsafe {
                if IsWindow(hwnd) != 0 && IsWindow(prev) != 0 {
                    let ok = SetWindowPos(
                        hwnd,
                        prev,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    tracing::debug!(
                        hwnd = hwnd_raw,
                        after_hwnd = prev_raw,
                        ok,
                        zoomed = IsZoomed(hwnd) != 0,
                        iconic = IsIconic(hwnd) != 0,
                        "Stacked window beneath previous window"
                    );
                    prev_raw = hwnd_raw;
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnds_top_to_bottom, bring_to_front);
    }
}

pub(crate) fn ensure_initial_window_minimized(
    hwnd_raw: usize,
    resolved_bounds: WindowBounds,
    scale_factor: f32,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowPlacement, IsIconic, IsWindow, SW_SHOWMINNOACTIVE, SetWindowPlacement,
            WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
        };

        if hwnd_raw == 0 {
            return;
        }
        let hwnd = hwnd_raw as HWND;
        let restore_to_maximized = matches!(resolved_bounds, WindowBounds::Maximized(_));
        unsafe {
            if IsWindow(hwnd) != 0 {
                let normal_rc =
                    compute_win32_outer_rect(hwnd, resolved_bounds.get_bounds(), scale_factor);
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
                if GetWindowPlacement(hwnd, &raw mut wp) != 0 {
                    wp.rcNormalPosition = normal_rc;
                    wp.flags = if restore_to_maximized {
                        WPF_RESTORETOMAXIMIZED
                    } else {
                        0
                    };
                    wp.showCmd = SW_SHOWMINNOACTIVE as u32;
                    let ok = SetWindowPlacement(hwnd, &raw const wp);
                    tracing::debug!(
                        hwnd = hwnd_raw,
                        restore_to_maximized,
                        ok,
                        iconic = IsIconic(hwnd) != 0,
                        "Applied initial minimized window placement"
                    );
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, resolved_bounds, scale_factor);
    }
}

pub(crate) fn query_hwnd_minimized_state(hwnd_raw: usize) -> Option<bool> {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowPlacement, IsIconic, IsWindow, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 && IsIconic(hwnd) != 0 {
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
                let restore_to_maximized = GetWindowPlacement(hwnd, &raw mut wp) != 0
                    && (wp.flags & WPF_RESTORETOMAXIMIZED) != 0;
                return Some(restore_to_maximized);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
    None
}

pub(crate) fn is_hwnd_minimized(hwnd_raw: usize) -> bool {
    query_hwnd_minimized_state(hwnd_raw).is_some()
}

pub(crate) fn query_hwnd_client_logical_size(
    hwnd_raw: usize,
    scale_factor: f32,
) -> Option<gpui::Size<gpui::Pixels>> {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 && !is_hwnd_minimized(hwnd_raw) {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindow};

        let hwnd = hwnd_raw as HWND;
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let has_client = unsafe { IsWindow(hwnd) != 0 && GetClientRect(hwnd, &raw mut rc) != 0 };
        let w_px = rc.right - rc.left;
        let h_px = rc.bottom - rc.top;
        if has_client && w_px > 0 && h_px > 0 {
            let s = if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            };
            return Some(gpui::size(
                gpui::px(vetra_core::num::i32_to_f32(w_px) / s),
                gpui::px(vetra_core::num::i32_to_f32(h_px) / s),
            ));
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, scale_factor);
    None
}

pub(crate) fn get_window_outer_rect_px(hwnd_raw: usize) -> Option<(i32, i32, i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow};

        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = hwnd_raw as HWND;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            if IsWindow(hwnd) == 0 || GetWindowRect(hwnd, &raw mut wr) == 0 {
                return None;
            }
        }
        Some((wr.left, wr.top, wr.right - wr.left, wr.bottom - wr.top))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        None
    }
}

/// Returns `(client_origin_x - outer_left, client_origin_y - outer_top)` in physical screen
/// pixels so detached-window positioning stays pixel-exact across frameless and native-frame modes.
pub(crate) fn get_window_client_origin_offset_px(hwnd_raw: usize) -> (i32, i32) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow};

        if hwnd_raw == 0 {
            return (0, 0);
        }
        let hwnd = hwnd_raw as HWND;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            if IsWindow(hwnd) == 0
                || GetWindowRect(hwnd, &raw mut wr) == 0
                || ClientToScreen(hwnd, &raw mut pt) == 0
            {
                return (0, 0);
            }
        }
        (pt.x - wr.left, pt.y - wr.top)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        (0, 0)
    }
}

/// Moves a top-level browser `HWND` without resizing or changing Z-order/activation so DWM
/// composites the drag smoothly at full refresh rate with zero layout or CEF reflow.
/// Must only be called outside GPUI's `App` / `Window` borrow.
pub(crate) fn move_window_pos_no_resize(hwnd_raw: usize, x: i32, y: i32) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_raw, x, y);
}

/// If `hwnd_raw` is currently maximized, restores it to `(x, y, width_px, height_px)` so dragging
/// a single-tab maximized window smoothly un-maximizes it under the cursor.
/// Must only be called outside GPUI's `App` / `Window` borrow.
pub(crate) fn restore_maximized_window_for_drag(
    hwnd_raw: usize,
    x: i32,
    y: i32,
    width_px: i32,
    height_px: i32,
) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, IsZoomed, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
        };

        if hwnd_raw == 0 {
            return false;
        }
        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 || IsZoomed(hwnd) == 0 {
                return false;
            }
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x,
                y,
                width_px.max(320),
                height_px.max(240),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            true
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd_raw, x, y, width_px, height_px);
        false
    }
}

/// Walks top-level visible non-cloaked windows in Z-order (skipping `exclude_hwnd`, i.e. the
/// window currently being dragged) and returns the first window under `(sx, sy)` if and only if
/// it belongs to `candidates`. This prevents docking a tab into a Vetra window hidden behind
/// another application.
pub(crate) fn find_visible_dock_target_hwnd(
    sx: i32,
    sy: i32,
    exclude_hwnd: usize,
    candidates: &[usize],
) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GW_HWNDNEXT, GWL_EXSTYLE, GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
            IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
        };

        unsafe {
            let mut cur = GetTopWindow(std::ptr::null_mut());
            while !cur.is_null() {
                let raw = cur as usize;
                if raw != exclude_hwnd && IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                    let ex = vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(cur, GWL_EXSTYLE));
                    let is_passthrough = (ex & WS_EX_TRANSPARENT) != 0;
                    let is_tool = (ex & WS_EX_TOOLWINDOW) != 0;
                    if !is_passthrough && (!is_tool || candidates.contains(&raw)) {
                        let mut cloaked: u32 = 0;
                        let _ = DwmGetWindowAttribute(
                            cur,
                            DWMWA_CLOAKED as u32,
                            (&raw mut cloaked).cast(),
                            vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                        );
                        if cloaked == 0 {
                            let mut wr = RECT {
                                left: 0,
                                top: 0,
                                right: 0,
                                bottom: 0,
                            };
                            if GetWindowRect(cur, &raw mut wr) != 0
                                && wr.right > wr.left
                                && wr.bottom > wr.top
                                && sx >= wr.left
                                && sx < wr.right
                                && sy >= wr.top
                                && sy < wr.bottom
                            {
                                return candidates.contains(&raw).then_some(raw);
                            }
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (sx, sy, exclude_hwnd);
        None
    }
}

/// Returns `true` when the OS cursor is currently over `target_hwnd_raw` (uncovered by any
/// higher non-transparent window). Uses a message-free Z-order walk (`GetTopWindow` +
/// `GetWindowRect`) instead of `WindowFromPoint` so calling it during GPUI `render()` never
/// sends synchronous `WM_NCHITTEST` back into a borrowed `App`.
pub(crate) fn is_cursor_over_window(target_hwnd_raw: usize) -> bool {
    if target_hwnd_raw == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GW_HWNDNEXT, GWL_EXSTYLE, GetCursorPos, GetTopWindow, GetWindow, GetWindowLongPtrW,
            GetWindowRect, IsIconic, IsWindow, IsWindowVisible, WS_EX_TOOLWINDOW,
            WS_EX_TRANSPARENT,
        };

        let target = target_hwnd_raw as HWND;
        unsafe {
            if IsWindow(target) == 0 || IsWindowVisible(target) == 0 || IsIconic(target) != 0 {
                return false;
            }
            let mut pt = POINT { x: 0, y: 0 };
            if GetCursorPos(&raw mut pt) == 0 {
                return false;
            }
            let mut cur = GetTopWindow(std::ptr::null_mut());
            while !cur.is_null() {
                if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                    let ex = vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(cur, GWL_EXSTYLE));
                    let is_passthrough = (ex & WS_EX_TRANSPARENT) != 0;
                    let is_tool = (ex & WS_EX_TOOLWINDOW) != 0;
                    if !is_passthrough && (!is_tool || cur == target) {
                        let mut cloaked: u32 = 0;
                        let _ = DwmGetWindowAttribute(
                            cur,
                            DWMWA_CLOAKED as u32,
                            (&raw mut cloaked).cast(),
                            vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                        );
                        if cloaked == 0 {
                            let mut wr = RECT {
                                left: 0,
                                top: 0,
                                right: 0,
                                bottom: 0,
                            };
                            if GetWindowRect(cur, &raw mut wr) != 0
                                && wr.right > wr.left
                                && wr.bottom > wr.top
                                && pt.x >= wr.left
                                && pt.x < wr.right
                                && pt.y >= wr.top
                                && pt.y < wr.bottom
                            {
                                return cur == target;
                            }
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
            false
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target_hwnd_raw;
        false
    }
}

/// Returns `true` when `target_hwnd_raw` is already the highest visible non-topmost normal
/// window in OS Z-order (ignoring cloaked, transparent, tool, and always-on-top windows).
pub(crate) fn is_window_top_normal_window(target_hwnd_raw: usize) -> bool {
    if target_hwnd_raw == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GW_HWNDNEXT, GWL_EXSTYLE, GetTopWindow, GetWindow, GetWindowLongPtrW, IsIconic,
            IsWindow, IsWindowVisible, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        };

        let target = target_hwnd_raw as HWND;
        unsafe {
            if IsWindow(target) == 0 || IsWindowVisible(target) == 0 || IsIconic(target) != 0 {
                return false;
            }
            let mut cur = GetTopWindow(std::ptr::null_mut());
            while !cur.is_null() {
                if cur == target {
                    return true;
                }
                if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                    let ex = vetra_core::num::isize_to_u32_low(GetWindowLongPtrW(cur, GWL_EXSTYLE));
                    let ignored =
                        (ex & (WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW)) != 0;
                    if !ignored {
                        let mut cloaked: u32 = 0;
                        let _ = DwmGetWindowAttribute(
                            cur,
                            DWMWA_CLOAKED as u32,
                            (&raw mut cloaked).cast(),
                            vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
                        );
                        if cloaked == 0 {
                            return false;
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
            false
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target_hwnd_raw;
        false
    }
}

/// Raises `target_hwnd_raw` to the top of the non-topmost Z-order without activating it,
/// uncovering a background Vetra window above Explorer or other apps during an OS file drag
/// without interrupting OLE drag capture or flashing the taskbar.
pub(crate) fn raise_window_to_top_noactivate(target_hwnd_raw: usize) -> bool {
    if target_hwnd_raw == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongW, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IsIconic,
            IsWindow, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
            WS_EX_TOPMOST,
        };

        let target = target_hwnd_raw as HWND;
        unsafe {
            if IsWindow(target) == 0 || IsWindowVisible(target) == 0 || IsIconic(target) != 0 {
                return false;
            }
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let already_topmost =
                (GetWindowLongW(target, GWL_EXSTYLE).cast_unsigned() & WS_EX_TOPMOST) != 0;
            if already_topmost {
                return SetWindowPos(target, HWND_TOP, 0, 0, 0, 0, flags) != 0;
            }
            // Windows ignores `HWND_TOP | SWP_NOACTIVATE` from a background process relative
            // to the foreground app (such as Explorer during an OLE file drag). Briefly
            // promoting to `HWND_TOPMOST` and immediately demoting to `HWND_NOTOPMOST` lifts
            // Vetra above Explorer without breaking OLE capture, sending fake input, or
            // flashing the taskbar.
            let promoted = SetWindowPos(target, HWND_TOPMOST, 0, 0, 0, 0, flags) != 0;
            let demoted = SetWindowPos(target, HWND_NOTOPMOST, 0, 0, 0, 0, flags) != 0;
            promoted && demoted
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target_hwnd_raw;
        false
    }
}

/// Raises `target_hwnd_raw` in OS Z-order immediately beneath `below_hwnd_raw` without activating
/// it, uncovering a background Vetra window above other applications while keeping the currently
/// dragged window on top.
pub(crate) fn raise_window_below(target_hwnd_raw: usize, below_hwnd_raw: usize) -> bool {
    if target_hwnd_raw == 0 || below_hwnd_raw == 0 || target_hwnd_raw == below_hwnd_raw {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsIconic, IsWindow, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetWindowPos,
        };

        let target = target_hwnd_raw as HWND;
        let below = below_hwnd_raw as HWND;
        unsafe {
            if IsWindow(target) == 0
                || IsWindow(below) == 0
                || IsWindowVisible(target) == 0
                || IsIconic(target) != 0
            {
                return false;
            }
            SetWindowPos(
                target,
                below,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            ) != 0
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (target_hwnd_raw, below_hwnd_raw);
        false
    }
}

pub(crate) fn activate_browser_window(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
            SW_RESTORE, SetForegroundWindow, ShowWindow,
        };

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                if IsIconic(hwnd) != 0 {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                if SetForegroundWindow(hwnd) == 0 {
                    let fg = GetForegroundWindow();
                    if !fg.is_null() && fg != hwnd {
                        let fg_tid = GetWindowThreadProcessId(fg, std::ptr::null_mut());
                        let cur_tid = GetCurrentThreadId();
                        if fg_tid != 0
                            && fg_tid != cur_tid
                            && AttachThreadInput(cur_tid, fg_tid, 1) != 0
                        {
                            let _ = SetForegroundWindow(hwnd);
                            let _ = BringWindowToTop(hwnd);
                            let _ = AttachThreadInput(cur_tid, fg_tid, 0);
                        }
                    }
                }
                let _ = SetActiveWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

/// Synchronously forces an immediate `WM_PAINT` on `hwnd_raw` so a newly created or maximized
/// window presents its first `DirectComposition` frame before heavy CEF tab loads begin.
/// Must only be called outside GPUI's `App` / `Window` borrow.
pub(crate) fn flush_window_paint_now(hwnd_raw: usize) {
    #[cfg(target_os = "windows")]
    if hwnd_raw != 0 {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::{
            RDW_INTERNALPAINT, RDW_INVALIDATE, RDW_NOCHILDREN, RDW_UPDATENOW, RedrawWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};

        let hwnd = hwnd_raw as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 && IsIconic(hwnd) == 0 {
                let ok = RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_INTERNALPAINT | RDW_UPDATENOW | RDW_NOCHILDREN,
                );
                tracing::debug!(
                    hwnd = hwnd_raw,
                    ok,
                    "Flushed synchronous initial window paint"
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
}

/// Services any pending `WM_PAINT` directly on each open non-minimized GPUI browser and popup
/// `HWND` without touching child `CefBrowserWindow`s or scanning thread-wide Z-order.
///
/// Both Win32's `GetMessageW(NULL)` and `gpui_platform_windows 0.3`'s `PeekMessageW(NULL, PM_QS_PAINT)`
/// synthesize `WM_PAINT` in top-to-bottom Z-order across all HWNDs on the UI thread. Because our
/// GPUI host `HWND` omits `WS_CLIPCHILDREN` and `gpui_platform_windows`'s `VSyncProvider` calls
/// `RedrawWindow(hwnd, None, None, RDW_INVALIDATE)` without `RDW_NOCHILDREN`, external-pump CEF
/// `WS_CHILD` windows inside the foreground browser window can hold an unvalidated dirty region
/// above background browser windows and starve them down to ~5 FPS. Calling `RedrawWindow` with
/// `RDW_UPDATENOW | RDW_NOCHILDREN` per GPUI `HWND` delivers `WM_PAINT` strictly when that GPUI
/// window itself was invalidated (or immediately when `force_flush` is set) while excluding all
/// child CEF HWNDs. Must only be called outside GPUI's `App` / `Window` borrow.
pub(crate) fn update_non_minimized_windows(windows: &[(usize, bool)]) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Gdi::{
            RDW_INTERNALPAINT, RDW_INVALIDATE, RDW_NOCHILDREN, RDW_UPDATENOW, RedrawWindow,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible};

        unsafe {
            for &(hwnd_raw, force_flush) in windows {
                if hwnd_raw == 0 {
                    continue;
                }
                let hwnd = hwnd_raw as HWND;
                if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                    continue;
                }
                let flags = if force_flush {
                    RDW_INVALIDATE | RDW_INTERNALPAINT | RDW_UPDATENOW | RDW_NOCHILDREN
                } else {
                    RDW_UPDATENOW | RDW_NOCHILDREN
                };
                let _ = RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), flags);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = windows;
    }
}
