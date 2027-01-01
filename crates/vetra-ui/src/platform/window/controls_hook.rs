use gpui::Window;
#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use vetra_core::WindowControlsSide;

#[cfg(test)]
use crate::WINDOW_CONTROLS_TOTAL_WIDTH_PX;

#[cfg(target_os = "windows")]
static WINDOW_CONTROLS_ORIG_WNDPROC_PROP: [u16; 27] = [
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'W' as u16,
    b'i' as u16,
    b'n' as u16,
    b'C' as u16,
    b't' as u16,
    b'r' as u16,
    b'l' as u16,
    b'D' as u16,
    b'i' as u16,
    b'a' as u16,
    b'g' as u16,
    b'O' as u16,
    b'r' as u16,
    b'i' as u16,
    b'g' as u16,
    b'W' as u16,
    b'n' as u16,
    b'd' as u16,
    b'P' as u16,
    b'r' as u16,
    b'c' as u16,
    0,
];

#[cfg(target_os = "windows")]
static LAST_NCHITTEST_RET: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowControlsHitGeometry {
    Exact {
        left_px: i32,
        right_px: i32,
        max_left_px: i32,
        max_right_px: i32,
    },
    Fallback {
        btn_w: i32,
        on_left: bool,
    },
}
#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowControlsHitEntry {
    height_px: i32,
    geom: WindowControlsHitGeometry,
}
#[cfg(target_os = "windows")]
static WIN_CTRL_HIT_RECTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<usize, WindowControlsHitEntry>>,
> = std::sync::OnceLock::new();
#[cfg(target_os = "windows")]
fn win_ctrl_hit_rects()
-> &'static std::sync::Mutex<std::collections::HashMap<usize, WindowControlsHitEntry>> {
    WIN_CTRL_HIT_RECTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}
#[cfg(target_os = "windows")]
pub(super) const fn pack_lparam_i16(x: i16, y: i16) -> isize {
    let packed = (x.cast_unsigned() as u32) | ((y.cast_unsigned() as u32) << 16);
    vetra_core::num::u32_to_isize(packed)
}

#[cfg(target_os = "windows")]
const WM_APP_START_WINDOW_MOVE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 0x41;
#[cfg(target_os = "windows")]
const WM_GPUI_CURSOR_STYLE_CHANGED: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_USER + 1;
#[cfg(target_os = "windows")]
const OFF_SCREEN_MOUSEMOVE_LPARAM: isize = pack_lparam_i16(-32_000, -32_000);
#[cfg(target_os = "windows")]
static WINDOW_CAPTION_DRAGGING: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "windows")]
static SIDE_PANEL_RESIZING: AtomicBool = AtomicBool::new(false);
/// Per-window property set while the pointer is outside `hwnd` after `WM_MOUSELEAVE`,
/// so the first `WM_MOUSEMOVE` back into that exact window reseeds GPUI's cached position.
#[cfg(target_os = "windows")]
const WINDOW_MOUSE_LEFT_PROP: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'M' as u16,
    b'o' as u16,
    b'u' as u16,
    b's' as u16,
    b'e' as u16,
    b'L' as u16,
    b'e' as u16,
    b'f' as u16,
    b't' as u16,
    0,
];

pub(crate) fn set_side_panel_resizing(active: bool) {
    #[cfg(target_os = "windows")]
    {
        let was_active = SIDE_PANEL_RESIZING.swap(active, Ordering::Relaxed);
        if was_active && !active {
            use windows_sys::Win32::UI::WindowsAndMessaging::{IDC_ARROW, LoadCursorW, SetCursor};
            unsafe {
                let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                if !arrow.is_null() {
                    SetCursor(arrow);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = active;
}

#[cfg(target_os = "windows")]
pub(super) const fn should_reset_cursor_on_mouse_leave(
    side_panel_resizing: bool,
    caption_dragging: bool,
) -> bool {
    !side_panel_resizing && !caption_dragging
}

#[cfg(target_os = "windows")]
pub(super) const fn should_apply_gpui_cursor_change_now(
    lparam: isize,
    side_panel_resizing: bool,
    caption_dragging: bool,
    cursor_over_hwnd_client: bool,
) -> bool {
    lparam != 0 && !side_panel_resizing && !caption_dragging && cursor_over_hwnd_client
}

#[cfg(target_os = "windows")]
unsafe fn is_cursor_over_hwnd_client(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetCursorPos, WindowFromPoint,
    };

    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&raw mut pt) } == 0 {
        return false;
    }
    if unsafe { WindowFromPoint(pt) } != hwnd {
        return false;
    }
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { ScreenToClient(hwnd, &raw mut pt) == 0 || GetClientRect(hwnd, &raw mut rc) == 0 } {
        return false;
    }
    pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChildSetCursorOverride {
    SizeWE,
    Arrow,
}

#[cfg(target_os = "windows")]
pub(super) const fn resolve_child_set_cursor_override(
    hwnd_raw: usize,
    wparam: usize,
    hit_test: isize,
    side_panel_resizing: bool,
) -> Option<ChildSetCursorOverride> {
    if hit_test != 1 {
        return None;
    }
    if side_panel_resizing {
        return Some(ChildSetCursorOverride::SizeWE);
    }
    if wparam != hwnd_raw {
        return Some(ChildSetCursorOverride::Arrow);
    }
    None
}

#[cfg(test)]
pub(crate) fn window_controls_rect_contains_point(
    x: f32,
    y: f32,
    viewport_w: f32,
    controls_h: f32,
    side: WindowControlsSide,
) -> bool {
    if controls_h <= 0.0 || viewport_w <= 0.0 || y < 0.0 || y >= controls_h {
        return false;
    }
    let left = match side {
        WindowControlsSide::Left => 0.0,
        WindowControlsSide::Right => (viewport_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX).max(0.0),
    };
    let right = left + WINDOW_CONTROLS_TOTAL_WIDTH_PX;
    x >= left && x < right
}

#[cfg(target_os = "windows")]
fn toggle_window_maximized_hwnd(hwnd_raw: usize) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsZoomed, SW_MAXIMIZE, SW_NORMAL, ShowWindowAsync,
    };
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 {
            return false;
        }
        let cmd = if IsZoomed(hwnd) != 0 {
            SW_NORMAL
        } else {
            SW_MAXIMIZE
        };
        let _ = ShowWindowAsync(hwnd, cmd);
        true
    }
}

/// Toggles a window between maximized and normal states.
///
/// `gpui_platform_windows 0.3.0`'s `WindowsWindow::zoom()` unconditionally calls
/// `ShowWindowAsync(hwnd, SW_MAXIMIZE)` and never restores an already-maximized window.
/// On Windows with a live `HWND`, check `IsZoomed` and post `ShowWindowAsync` with
/// `SW_NORMAL` / `SW_MAXIMIZE` directly (async so it never re-enters `wndproc` while
/// GPUI's `AppCell` is borrowed). Falls back to `window.zoom_window()` on other platforms
/// and in headless GPUI tests (`hwnd_raw == 0`).
pub(crate) fn toggle_window_maximized(hwnd_raw: usize, window: &Window) {
    #[cfg(target_os = "windows")]
    if toggle_window_maximized_hwnd(hwnd_raw) {
        return;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd_raw;
    window.zoom_window();
}

pub(crate) fn request_system_window_move(hwnd_raw: usize, window: &Window) {
    #[cfg(target_os = "windows")]
    {
        let _ = window;
        if hwnd_raw != 0 {
            let hwnd = hwnd_raw as windows_sys::Win32::Foundation::HWND;
            unsafe {
                let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_APP_START_WINDOW_MOVE,
                    0,
                    0,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_raw;
        window.start_window_move();
    }
}

pub(crate) fn update_window_controls_hit_rect(
    hwnd_raw: usize,
    active: bool,
    height_px: f32,
    btn_width_px: f32,
    on_left: bool,
    measured_bounds_px: Option<(i32, i32, i32, i32)>,
) {
    #[cfg(target_os = "windows")]
    {
        if hwnd_raw == 0 {
            return;
        }
        let Ok(mut map) = win_ctrl_hit_rects().lock() else {
            return;
        };
        if !active {
            map.remove(&hwnd_raw);
            return;
        }
        let h_px = vetra_core::num::f32_to_i32(height_px.round().max(0.0));
        let geom = if let Some((left_px, right_px, max_left_px, max_right_px)) = measured_bounds_px
            && right_px > left_px
            && max_right_px > max_left_px
        {
            WindowControlsHitGeometry::Exact {
                left_px,
                right_px,
                max_left_px,
                max_right_px,
            }
        } else {
            WindowControlsHitGeometry::Fallback {
                btn_w: vetra_core::num::f32_to_i32(btn_width_px.round().max(0.0)),
                on_left,
            }
        };
        map.insert(
            hwnd_raw,
            WindowControlsHitEntry {
                height_px: h_px,
                geom,
            },
        );
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            hwnd_raw,
            active,
            height_px,
            btn_width_px,
            on_left,
            measured_bounds_px,
        );
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn hit_test_window_controls_from_client_rect(
    hwnd_raw: usize,
    client_x: i32,
    client_y: i32,
    client_w: i32,
) -> Option<isize> {
    if hwnd_raw == 0 || client_w <= 0 {
        return None;
    }
    let entry = win_ctrl_hit_rects()
        .lock()
        .ok()
        .and_then(|map| map.get(&hwnd_raw).copied())?;
    if entry.height_px <= 0 || client_y < 0 || client_y >= entry.height_px {
        return None;
    }
    // Minimize and Close return `HTCLIENT` (1) instead of `HTMINBUTTON` (8) / `HTCLOSE` (20) so
    // Windows never renders its legacy yellow Win95 non-client tooltip or hijacks mouse-up in a
    // modal tracking loop (clicks and Fluent tooltips are handled directly by GPUI), while still
    // overriding `gpui_platform_windows`'s top resize border (`HTTOP`/`HTTOPRIGHT`) over them.
    // Maximize/Restore keeps `HTMAXBUTTON` (9) so Windows 11 Snap Layouts continues to work.
    match entry.geom {
        WindowControlsHitGeometry::Exact {
            left_px,
            right_px,
            max_left_px,
            max_right_px,
        } => {
            let eff_right = right_px.min(client_w);
            if client_x < left_px || client_x >= eff_right {
                return None;
            }
            if client_x >= max_left_px && client_x < max_right_px {
                Some(9) // HTMAXBUTTON
            } else {
                Some(1) // HTCLIENT
            }
        }
        WindowControlsHitGeometry::Fallback { btn_w, on_left } => {
            if btn_w <= 0 {
                return None;
            }
            let total_w = btn_w * 3;
            let left = if on_left { 0 } else { client_w - total_w };
            let right = left + total_w;
            if client_x < left || client_x >= right {
                return None;
            }
            let rel_x = client_x - left;
            if on_left {
                if rel_x < btn_w * 2 {
                    Some(1) // HTCLIENT (Close / Minimize)
                } else {
                    Some(9) // HTMAXBUTTON
                }
            } else if rel_x < btn_w {
                Some(1) // HTCLIENT (Minimize)
            } else if rel_x < btn_w * 2 {
                Some(9) // HTMAXBUTTON
            } else {
                Some(1) // HTCLIENT (Close)
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn ht_name(code: isize) -> &'static str {
    match code {
        0 => "HTNOWHERE",
        1 => "HTCLIENT",
        2 => "HTCAPTION",
        3 => "HTSYSMENU",
        8 => "HTMINBUTTON",
        9 => "HTMAXBUTTON",
        10 => "HTLEFT",
        11 => "HTRIGHT",
        12 => "HTTOP",
        13 => "HTTOPLEFT",
        14 => "HTTOPRIGHT",
        15 => "HTBOTTOM",
        16 => "HTBOTTOMLEFT",
        17 => "HTBOTTOMRIGHT",
        20 => "HTCLOSE",
        _ => "HT_OTHER",
    }
}

#[cfg(target_os = "windows")]
unsafe fn handle_start_window_move_msg(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, ReleaseCapture, VK_LBUTTON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetCursorPos, IDC_SIZEALL, LoadCursorW, SetCursor, WM_NCLBUTTONDOWN,
    };

    unsafe {
        let lbutton_down = (GetAsyncKeyState(i32::from(VK_LBUTTON)).cast_unsigned() & 0x8000) != 0;
        if !lbutton_down {
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        let _ = ReleaseCapture();
        if GetCursorPos(&raw mut pt) != 0 {
            let lo_u16 = |v: i32| u16::try_from(v.cast_unsigned() & 0xFFFF).unwrap_or(0);
            let move_lparam = (u32::from(lo_u16(pt.y)) << 16) | u32::from(lo_u16(pt.x));
            WINDOW_CAPTION_DRAGGING.store(true, Ordering::Relaxed);
            let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
            if !move_cursor.is_null() {
                SetCursor(move_cursor);
            }
            // Call DefWindowProcW directly (bypassing gpui's handle_nc_mouse_down_msg)
            // so gpui does not re-dispatch this synthetic press as click_count == 2.
            DefWindowProcW(
                hwnd,
                WM_NCLBUTTONDOWN,
                2,
                vetra_core::num::u32_to_isize(move_lparam),
            );
            WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn handle_caption_drag_cursor_msg(
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> Option<windows_sys::Win32::Foundation::LRESULT> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDC_SIZEALL, LoadCursorW, SetCursor, WM_EXITSIZEMOVE, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
        WM_SETCURSOR,
    };

    if msg == WM_EXITSIZEMOVE || msg == WM_NCLBUTTONUP {
        WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
    }
    if msg == WM_NCLBUTTONDOWN && wparam == 2 {
        WINDOW_CAPTION_DRAGGING.store(true, Ordering::Relaxed);
        unsafe {
            let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
            if !move_cursor.is_null() {
                SetCursor(move_cursor);
            }
        }
    }
    if msg == WM_SETCURSOR
        && (lparam & 0xffff) == 2
        && WINDOW_CAPTION_DRAGGING.load(Ordering::Relaxed)
    {
        let lbutton_down =
            unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON)).cast_unsigned() & 0x8000) != 0 };
        if lbutton_down {
            unsafe {
                let move_cursor = LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL);
                if !move_cursor.is_null() {
                    SetCursor(move_cursor);
                    return Some(1);
                }
            }
        } else {
            WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
        }
    }
    None
}

#[cfg(target_os = "windows")]
unsafe fn handle_child_set_cursor_msg(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> Option<windows_sys::Win32::Foundation::LRESULT> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDC_ARROW, IDC_SIZEWE, LoadCursorW, SetCursor, WM_SETCURSOR,
    };

    if msg != WM_SETCURSOR {
        return None;
    }
    let hit_test = lparam & 0xffff;
    let override_kind = resolve_child_set_cursor_override(
        hwnd as usize,
        wparam,
        hit_test,
        SIDE_PANEL_RESIZING.load(Ordering::Relaxed),
    )?;
    // Win32 bubbles WM_SETCURSOR from child HWNDs (CEF web viewport) to the parent HWND
    // with wparam == child_hwnd whenever the child delegates default cursor selection to
    // DefWindowProc. gpui_platform_windows ignores wparam and re-applies its stale
    // `current_cursor` (e.g. IDC_SIZEWE left over from crossing the side-panel resize edge).
    let cursor_id = match override_kind {
        ChildSetCursorOverride::SizeWE => IDC_SIZEWE,
        ChildSetCursorOverride::Arrow => IDC_ARROW,
    };
    unsafe {
        let cursor = LoadCursorW(std::ptr::null_mut(), cursor_id);
        if !cursor.is_null() {
            SetCursor(cursor);
            return Some(1);
        }
    }
    None
}

#[cfg(target_os = "windows")]
unsafe fn override_window_controls_nchittest(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    mut ret: windows_sys::Win32::Foundation::LRESULT,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    // `gpui` checks window-control hitboxes by monotonically increasing `HitboxId`
    // against a potentially stale `mouse_hit_test`, so animations on hover/press can
    // momentarily flip `WM_NCHITTEST` back to `HTCLIENT` mid-click. Also in windowed mode
    // `gpui_platform_windows` returns `HTTOP`/`HTTOPRIGHT` across the top `frame_y` pixels
    // right over the buttons. Resolve caption buttons directly from their anchored box.
    let sx = vetra_core::num::lparam_lo_i16(lparam);
    let sy = vetra_core::num::lparam_hi_i16(lparam);
    let mut pt = POINT { x: sx, y: sy };
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { ScreenToClient(hwnd, &raw mut pt) != 0 && GetClientRect(hwnd, &raw mut rc) != 0 }
        && let Some(ht) =
            hit_test_window_controls_from_client_rect(hwnd as usize, pt.x, pt.y, rc.right - rc.left)
    {
        ret = ht;
    }
    LAST_NCHITTEST_RET.store(ret, Ordering::Relaxed);
    ret
}

#[cfg(target_os = "windows")]
unsafe fn log_window_controls_nc_msg(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    ret: windows_sys::Win32::Foundation::LRESULT,
) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsZoomed, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    };

    let name = match msg {
        WM_NCLBUTTONDOWN => "WM_NCLBUTTONDOWN",
        WM_NCLBUTTONDBLCLK => "WM_NCLBUTTONDBLCLK",
        WM_NCLBUTTONUP => "WM_NCLBUTTONUP",
        _ => "WM_NCMOUSELEAVE",
    };
    let sx = vetra_core::num::lparam_lo_i16(lparam);
    let sy = vetra_core::num::lparam_hi_i16(lparam);
    let mut pt = POINT { x: sx, y: sy };
    unsafe {
        let _ = ScreenToClient(hwnd, &raw mut pt);
    }
    let last_ht = LAST_NCHITTEST_RET.load(Ordering::Relaxed);
    let zoomed = unsafe { IsZoomed(hwnd) != 0 };
    let iconic = unsafe { IsIconic(hwnd) != 0 };
    tracing::debug!(
        target: "vetra::window_controls",
        msg = name,
        ht = wparam,
        ht_name = ht_name(wparam.cast_signed()),
        last_ht = last_ht,
        last_ht_name = ht_name(last_ht),
        screen_x = sx,
        screen_y = sy,
        client_x = pt.x,
        client_y = pt.y,
        zoomed,
        iconic,
        ret,
        "window control NC message"
    );
}

#[cfg(target_os = "windows")]
unsafe fn log_window_controls_client_click_msg(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    ret: windows_sys::Win32::Foundation::LRESULT,
) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, IsIconic, IsZoomed, WM_LBUTTONDOWN,
    };

    let cx = vetra_core::num::lparam_lo_i16(lparam);
    let cy = vetra_core::num::lparam_hi_i16(lparam);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let has_rc = unsafe { GetClientRect(hwnd, &raw mut rc) != 0 };
    if !has_rc || cy > 64 || cx < (rc.right - rc.left) - 180 {
        return;
    }
    let name = if msg == WM_LBUTTONDOWN {
        "WM_LBUTTONDOWN"
    } else {
        "WM_LBUTTONUP"
    };
    let last_ht = LAST_NCHITTEST_RET.load(Ordering::Relaxed);
    let zoomed = unsafe { IsZoomed(hwnd) != 0 };
    let iconic = unsafe { IsIconic(hwnd) != 0 };
    tracing::debug!(
        target: "vetra::window_controls",
        msg = name,
        client_x = cx,
        client_y = cy,
        client_w = rc.right - rc.left,
        last_ht = last_ht,
        last_ht_name = ht_name(last_ht),
        zoomed,
        iconic,
        ret,
        "client click near window controls"
    );
}

#[cfg(target_os = "windows")]
unsafe fn log_window_controls_diag_msg(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    ret: windows_sys::Win32::Foundation::LRESULT,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_CLOSE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
        WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_SYSCOMMAND,
    };

    match msg {
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP | WM_NCMOUSELEAVE => {
            unsafe { log_window_controls_nc_msg(hwnd, msg, wparam, lparam, ret) };
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            unsafe { log_window_controls_client_click_msg(hwnd, msg, lparam, ret) };
        }
        WM_SYSCOMMAND => {
            let cmd = wparam & 0xfff0;
            if matches!(cmd, 0xf020 | 0xf030 | 0xf060 | 0xf120) {
                let cmd_name = match cmd {
                    0xf020 => "SC_MINIMIZE",
                    0xf030 => "SC_MAXIMIZE",
                    0xf060 => "SC_CLOSE",
                    0xf120 => "SC_RESTORE",
                    _ => "SC_OTHER",
                };
                tracing::debug!(
                    target: "vetra::window_controls",
                    msg = "WM_SYSCOMMAND",
                    cmd = cmd_name,
                    ret,
                    "window syscommand"
                );
            }
        }
        WM_CLOSE => {
            tracing::debug!(
                target: "vetra::window_controls",
                msg = "WM_CLOSE",
                ret,
                "window close requested"
            );
        }
        _ => {}
    }
}

#[cfg(target_os = "windows")]
std::thread_local! {
    static WINDOWPOS_CHANGE_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(target_os = "windows")]
struct WindowPosChangeGuard {
    entered_windowpos: bool,
    can_flush_on_exit: bool,
}

#[cfg(target_os = "windows")]
impl WindowPosChangeGuard {
    fn enter(msg: u32) -> Self {
        use windows_sys::Win32::UI::WindowsAndMessaging::WM_WINDOWPOSCHANGED;

        let entered_windowpos = msg == WM_WINDOWPOSCHANGED;
        let prev = WINDOWPOS_CHANGE_DEPTH.with(|c| {
            let v = c.get();
            if entered_windowpos {
                c.set(v.saturating_add(1));
            }
            v
        });
        Self {
            entered_windowpos,
            can_flush_on_exit: prev == 0,
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for WindowPosChangeGuard {
    fn drop(&mut self) {
        if self.entered_windowpos {
            WINDOWPOS_CHANGE_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn handle_post_wndproc_cursor_and_leave(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    ret: windows_sys::Win32::Foundation::LRESULT,
) {
    const WM_MOUSELEAVE: u32 = 0x02A3;
    use windows_sys::Win32::UI::WindowsAndMessaging::{HCURSOR, IDC_ARROW, LoadCursorW, SetCursor};

    if msg == WM_GPUI_CURSOR_STYLE_CHANGED
        && ret == 0
        && should_apply_gpui_cursor_change_now(
            lparam,
            SIDE_PANEL_RESIZING.load(Ordering::Relaxed),
            WINDOW_CAPTION_DRAGGING.load(Ordering::Relaxed),
            unsafe { is_cursor_over_hwnd_client(hwnd) },
        )
    {
        // `gpui_platform_windows::handle_cursor_changed` updates `self.state.current_cursor`
        // but skips calling `SetCursor` whenever transitioning between two non-None cursors
        // (e.g. `IDC_ARROW <-> IDC_SIZEWE`), making cursor changes lag by one mouse movement
        // behind hover highlights. Apply the new cursor immediately while over our client area.
        unsafe {
            SetCursor(lparam as HCURSOR);
        }
    }

    if msg == WM_MOUSELEAVE {
        unsafe {
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::SetPropW(
                hwnd,
                WINDOW_MOUSE_LEFT_PROP.as_ptr(),
                std::ptr::dangling_mut::<std::ffi::c_void>(),
            );
        }
        if should_reset_cursor_on_mouse_leave(
            SIDE_PANEL_RESIZING.load(Ordering::Relaxed),
            WINDOW_CAPTION_DRAGGING.load(Ordering::Relaxed),
        ) {
            // When the pointer leaves GPUI chrome into a child CEF HWND (e.g. crossing the
            // side-panel resize handle onto blank web-page background), Chromium's child HWND
            // handles WM_SETCURSOR itself and may not re-issue SetCursor(IDC_ARROW) if Blink's
            // cached cursor was already kPointer. Reset immediately on WM_MOUSELEAVE so
            // IDC_SIZEWE never sticks over the page.
            unsafe {
                let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                if !arrow.is_null() {
                    SetCursor(arrow);
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn window_controls_diag_wndproc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetPropW, RemovePropW, WM_EXITSIZEMOVE, WM_MOUSEMOVE,
        WM_MOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_PAINT, WM_SIZE, WM_TIMER,
        WM_WINDOWPOSCHANGED,
    };

    let windowpos_guard = WindowPosChangeGuard::enter(msg);

    if msg == WM_APP_START_WINDOW_MOVE {
        unsafe { handle_start_window_move_msg(hwnd) };
        return 0;
    }
    if let Some(cursor_ret) = unsafe { handle_caption_drag_cursor_msg(msg, wparam, lparam) } {
        return cursor_ret;
    }
    if let Some(cursor_ret) = unsafe { handle_child_set_cursor_msg(hwnd, msg, wparam, lparam) } {
        return cursor_ret;
    }

    let orig = unsafe { GetPropW(hwnd, WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr()) };
    if msg == WM_NCDESTROY {
        if let Ok(mut map) = win_ctrl_hit_rects().lock() {
            map.remove(&(hwnd as usize));
        }
        unsafe {
            let _ = RemovePropW(hwnd, WINDOW_MOUSE_LEFT_PROP.as_ptr());
        }
        if !orig.is_null() {
            unsafe {
                let _ = RemovePropW(hwnd, WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr());
            }
        }
    }
    let mut ret = if orig.is_null() {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    } else {
        let orig_fn: unsafe extern "system" fn(
            windows_sys::Win32::Foundation::HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = unsafe { std::mem::transmute(orig) };
        if msg == WM_MOUSEMOVE {
            let reseed = unsafe { !RemovePropW(hwnd, WINDOW_MOUSE_LEFT_PROP.as_ptr()).is_null() };
            if reseed && wparam == 0 {
                // `gpui_platform_windows` keeps its cached `mouse_position` across `WM_MOUSELEAVE`
                // and silently drops the first `WM_MOUSEMOVE` when the pointer re-enters at the
                // exact same coordinates (e.g. moving horizontally between a side-panel resize
                // edge and the adjacent CEF child HWND). Prime the cached position off-screen
                // first so GPUI always processes the re-entry move.
                unsafe {
                    let _ = CallWindowProcW(
                        Some(orig_fn),
                        hwnd,
                        WM_MOUSEMOVE,
                        0,
                        OFF_SCREEN_MOUSEMOVE_LPARAM,
                    );
                }
            }
        }
        unsafe { CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam) }
    };

    let should_flush_overlays = windowpos_guard.can_flush_on_exit
        && matches!(
            msg,
            WM_WINDOWPOSCHANGED | WM_MOVE | WM_SIZE | WM_PAINT | WM_TIMER | WM_EXITSIZEMOVE
        );
    drop(windowpos_guard);
    if should_flush_overlays {
        // Track only `WM_WINDOWPOSCHANGED` nesting (which wraps `DefWindowProcW`'s synchronous
        // `WM_MOVE` + `WM_SIZE` pair) rather than generic `wndproc` depth: during Win32's modal
        // `DefWindowProcW(WM_NCLBUTTONDOWN)` / `WM_SYSCOMMAND` border-resize and move loops,
        // `WM_NCLBUTTONDOWN` stays on the call stack until mouse release while `AppCell` is not
        // borrowed, so flushing here moves/resizes floating overlays 1:1 on every drag step.
        crate::platform::scrim::flush_staged_customize_overlay_syncs();
    }

    if msg == WM_NCLBUTTONDOWN && wparam == 2 {
        // CallWindowProcW runs the modal SC_MOVE loop until mouse-up, so clear the flag once it returns.
        WINDOW_CAPTION_DRAGGING.store(false, Ordering::Relaxed);
    }
    unsafe {
        handle_post_wndproc_cursor_and_leave(hwnd, msg, lparam, ret);
    }
    if msg == WM_NCLBUTTONDOWN && matches!(wparam, 8 | 9 | 20) {
        // DefWindowProcW runs a modal non-client button tracking loop that consumes WM_LBUTTONUP
        // without forwarding a client MouseUpEvent to GPUI. Invalidate once it returns so
        // InteractiveMotion reconciles `pressed` even if the cursor did not move after release.
        unsafe {
            if windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(hwnd) != 0 {
                let _ =
                    windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
    }

    if msg == WM_NCHITTEST {
        ret = unsafe { override_window_controls_nchittest(hwnd, lparam, ret) };
    } else {
        unsafe { log_window_controls_diag_msg(hwnd, msg, wparam, lparam, ret) };
    }
    ret
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn ensure_window_controls_diag_hook(_hwnd_raw: usize) {}

#[cfg(target_os = "windows")]
pub(crate) fn ensure_window_controls_diag_hook(hwnd_raw: usize) {
    use windows_sys::Win32::Foundation::{HANDLE, HWND};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_WNDPROC, GetPropW, GetWindowLongPtrW, IsWindow, SetPropW, SetWindowLongPtrW,
    };

    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if IsWindow(hwnd) == 0
            || crate::platform::popups::is_hwnd_quiesced_for_removal(hwnd)
            || !GetPropW(hwnd, WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr()).is_null()
        {
            return;
        }
        let hook_fn: unsafe extern "system" fn(
            HWND,
            u32,
            windows_sys::Win32::Foundation::WPARAM,
            windows_sys::Win32::Foundation::LPARAM,
        ) -> windows_sys::Win32::Foundation::LRESULT = window_controls_diag_wndproc;
        let hook_addr = (hook_fn as usize).cast_signed();
        let cur_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if cur_proc != 0
            && cur_proc != hook_addr
            && SetPropW(
                hwnd,
                WINDOW_CONTROLS_ORIG_WNDPROC_PROP.as_ptr(),
                cur_proc as HANDLE,
            ) != 0
        {
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook_addr);
        }
    }
}
