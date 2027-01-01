use super::controls_hook::{
    ChildSetCursorOverride, pack_lparam_i16, resolve_child_set_cursor_override,
    should_apply_gpui_cursor_change_now, should_reset_cursor_on_mouse_leave,
};
use super::{
    ensure_window_controls_diag_hook, hide_window_immediately_for_exit, set_side_panel_resizing,
    set_window_cloaked, show_initial_window_at_z_order, update_non_minimized_windows,
};
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{RDW_INVALIDATE, RedrawWindow, ValidateRect};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HWND_TOP,
    RegisterClassW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW,
    SetWindowPos, WM_PAINT, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    WS_VISIBLE,
};

const HOST_CLASS_NAME: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'P' as u16,
    b'a' as u16,
    b'i' as u16,
    b'n' as u16,
    b't' as u16,
    b'H' as u16,
    b'o' as u16,
    b's' as u16,
    b't' as u16,
    b'T' as u16,
    b'e' as u16,
    b's' as u16,
    b't' as u16,
    0,
];
const CHILD_CLASS_NAME: &[u16] = &[
    b'V' as u16,
    b'e' as u16,
    b't' as u16,
    b'r' as u16,
    b'a' as u16,
    b'P' as u16,
    b'a' as u16,
    b'i' as u16,
    b'n' as u16,
    b't' as u16,
    b'C' as u16,
    b'h' as u16,
    b'i' as u16,
    b'l' as u16,
    b'd' as u16,
    b'T' as u16,
    b'e' as u16,
    b's' as u16,
    b't' as u16,
    0,
];

unsafe extern "system" fn validating_host_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_PAINT {
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const AtomicUsize;
        if !ptr.is_null() {
            unsafe { (*ptr).fetch_add(1, Ordering::Relaxed) };
        }
        unsafe {
            let _ = ValidateRect(hwnd, std::ptr::null());
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn unvalidated_cef_child_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_PAINT {
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const AtomicUsize;
        if !ptr.is_null() {
            unsafe { (*ptr).fetch_add(1, Ordering::Relaxed) };
        }
        // Intentionally return 0 WITHOUT calling BeginPaint / ValidateRect, mirroring
        // an external-message-pump Chromium/CEF child HWND whose dirty region stays active
        // until a later `do_message_loop_work()` turn.
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn ensure_test_window_classes() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let host_wc = WNDCLASSW {
            lpfnWndProc: Some(validating_host_wndproc),
            hInstance: hinst,
            lpszClassName: HOST_CLASS_NAME.as_ptr(),
            ..std::mem::zeroed()
        };
        let _ = RegisterClassW(&raw const host_wc);
        let child_wc = WNDCLASSW {
            lpfnWndProc: Some(unvalidated_cef_child_wndproc),
            hInstance: hinst,
            lpszClassName: CHILD_CLASS_NAME.as_ptr(),
            ..std::mem::zeroed()
        };
        let _ = RegisterClassW(&raw const child_wc);
    });
}

struct DestroyHwndGuard(HWND);
impl Drop for DestroyHwndGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

unsafe fn create_test_host_hwnd(x: i32, y: i32, style: u32, label: &str) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            HOST_CLASS_NAME.as_ptr(),
            HOST_CLASS_NAME.as_ptr(),
            style,
            x,
            y,
            320,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        assert!(!hwnd.is_null(), "failed to create {label} test HWND");
        hwnd
    }
}

unsafe fn create_test_child_hwnd(parent: HWND) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            0,
            CHILD_CLASS_NAME.as_ptr(),
            CHILD_CLASS_NAME.as_ptr(),
            WS_CHILD | WS_VISIBLE,
            0,
            40,
            320,
            160,
            parent,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        assert!(!hwnd.is_null(), "failed to create child test HWND");
        hwnd
    }
}

#[test]
fn update_non_minimized_windows_paints_lower_z_order_window_despite_unvalidated_cef_child() {
    ensure_test_window_classes();
    let fg_paints = AtomicUsize::new(0);
    let bg_paints = AtomicUsize::new(0);
    let child_paints = AtomicUsize::new(0);

    unsafe {
        // Intentionally omit `WS_CLIPCHILDREN` to match Vetra's unclipped GPUI host backdrop.
        let host_style = WS_POPUP | WS_VISIBLE;
        let lower_hwnd = create_test_host_hwnd(-28_000, -28_000, host_style, "background");
        let _bg_guard = DestroyHwndGuard(lower_hwnd);
        let upper_hwnd = create_test_host_hwnd(-27_500, -28_000, host_style, "foreground");
        let _fg_guard = DestroyHwndGuard(upper_hwnd);
        let hwnd_child = create_test_child_hwnd(upper_hwnd);

        // Place `upper_hwnd` strictly above `lower_hwnd` in Z-order.
        let swp = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
        let _ = SetWindowPos(upper_hwnd, HWND_TOP, 0, 0, 0, 0, swp);
        let _ = SetWindowPos(lower_hwnd, upper_hwnd, 0, 0, 0, 0, swp);

        // Clear any initial creation invalidations before attaching counters.
        for hwnd in [upper_hwnd, hwnd_child, lower_hwnd] {
            let _ = ValidateRect(hwnd, std::ptr::null());
        }
        let _ = SetWindowLongPtrW(upper_hwnd, GWLP_USERDATA, &raw const fg_paints as isize);
        let _ = SetWindowLongPtrW(lower_hwnd, GWLP_USERDATA, &raw const bg_paints as isize);
        let _ = SetWindowLongPtrW(hwnd_child, GWLP_USERDATA, &raw const child_paints as isize);

        // 1. A forced host flush (`pending_paint_flush = true`) must repaint the GPUI host
        //    without recursively invalidating or forcing `WM_PAINT` onto child CEF HWNDs.
        update_non_minimized_windows(&[(upper_hwnd as usize, true)]);
        assert_eq!(fg_paints.load(Ordering::Relaxed), 1);
        assert_eq!(
            child_paints.load(Ordering::Relaxed),
            0,
            "forced host flush must pass RDW_NOCHILDREN so CEF child HWNDs are not dirtied"
        );

        // 2. Across 10 simulated `VSyncProvider` VBlanks (where `gpui_platform_windows` calls
        //    `RedrawWindow(hwnd, None, None, RDW_INVALIDATE)` without `RDW_NOCHILDREN`,
        //    leaving `hwnd_child` dirty above `lower_hwnd`), BOTH `upper_hwnd` AND `lower_hwnd`
        //    must receive `WM_PAINT` on every single frame with zero Z-order starvation.
        fg_paints.store(0, Ordering::Relaxed);
        bg_paints.store(0, Ordering::Relaxed);
        child_paints.store(0, Ordering::Relaxed);

        for frame in 1..=10 {
            let _ = RedrawWindow(
                upper_hwnd,
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE,
            );
            let _ = RedrawWindow(
                lower_hwnd,
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE,
            );
            update_non_minimized_windows(&[
                (lower_hwnd as usize, false),
                (upper_hwnd as usize, false),
            ]);
            assert_eq!(
                fg_paints.load(Ordering::Relaxed),
                frame,
                "foreground window missed WM_PAINT on frame {frame}"
            );
            assert_eq!(
                bg_paints.load(Ordering::Relaxed),
                frame,
                "background window starved of WM_PAINT on frame {frame}"
            );
        }

        // 3. Between VBlanks (when neither host HWND has been invalidated again), calling
        //    `update_non_minimized_windows` with `force_flush = false` must be a pure no-op.
        update_non_minimized_windows(&[(lower_hwnd as usize, false), (upper_hwnd as usize, false)]);
        assert_eq!(fg_paints.load(Ordering::Relaxed), 10);
        assert_eq!(bg_paints.load(Ordering::Relaxed), 10);
    }
}

#[test]
fn show_initial_window_at_z_order_applies_windowed_bounds_when_created_hidden() {
    use gpui::{WindowBounds, bounds, point, px, size};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    ensure_test_window_classes();
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        // Created hidden (`!WS_VISIBLE`) at placeholder coordinates, mirroring `show: false`
        // in `gpui_platform_windows` when `defer_show` is enabled during multi-window startup.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            HOST_CLASS_NAME.as_ptr(),
            HOST_CLASS_NAME.as_ptr(),
            WS_POPUP,
            -28_000,
            -28_000,
            320,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        assert!(!hwnd.is_null(), "failed to create hidden test HWND");
        let _guard = DestroyHwndGuard(hwnd);

        let target = WindowBounds::Windowed(bounds(
            point(px(-27_400.0), px(-27_100.0)),
            size(px(640.0), px(420.0)),
        ));
        show_initial_window_at_z_order(hwnd as usize, target, 1.0, false, None, false);

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        assert_ne!(GetWindowRect(hwnd, &raw mut rc), 0);
        assert_eq!(rc.left, -27_400);
        assert_eq!(rc.top, -27_100);
        assert_eq!(rc.right - rc.left, 640);
        assert_eq!(rc.bottom - rc.top, 420);
    }
}

#[test]
fn set_window_cloaked_toggles_dwm_cloak_attribute() {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};

    ensure_test_window_classes();
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            HOST_CLASS_NAME.as_ptr(),
            HOST_CLASS_NAME.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            -28_000,
            -28_000,
            200,
            160,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        assert!(!hwnd.is_null(), "failed to create test HWND");
        let _guard = DestroyHwndGuard(hwnd);

        let read_cloaked = || -> u32 {
            let mut val: u32 = 0;
            let hr = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&raw mut val).cast::<core::ffi::c_void>(),
                vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
            );
            assert_eq!(
                hr, 0,
                "DwmGetWindowAttribute(DWMWA_CLOAKED) failed: {hr:#x}"
            );
            val
        };

        set_window_cloaked(hwnd as usize, true);
        assert_ne!(
            read_cloaked(),
            0,
            "expected DWMWA_CLOAKED != 0 after cloaking"
        );
        set_window_cloaked(hwnd as usize, false);
        assert_eq!(
            read_cloaked(),
            0,
            "expected DWMWA_CLOAKED == 0 after uncloaking"
        );
    }
}

#[test]
fn hide_window_immediately_for_exit_clears_visible_state_synchronously() {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    ensure_test_window_classes();
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            HOST_CLASS_NAME.as_ptr(),
            HOST_CLASS_NAME.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            -28_000,
            -28_000,
            200,
            160,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        assert!(!hwnd.is_null(), "failed to create test HWND");
        let _guard = DestroyHwndGuard(hwnd);
        assert_ne!(IsWindowVisible(hwnd), 0);

        hide_window_immediately_for_exit(hwnd as usize);
        assert_eq!(
            IsWindowVisible(hwnd),
            0,
            "expected window to become hidden immediately upon exit commitment"
        );
    }
}

#[test]
fn child_set_cursor_override_resets_stale_cursor_for_cef_and_locks_resize() {
    let host_hwnd = 0x1000_usize;
    let cef_child_hwnd = 0x2000_usize;

    // Child HWND (CEF) bubbling HTCLIENT WM_SETCURSOR resets to arrow instead of stale GPUI cursor.
    assert_eq!(
        resolve_child_set_cursor_override(host_hwnd, cef_child_hwnd, 1, false),
        Some(ChildSetCursorOverride::Arrow)
    );
    // Host HWND itself lets GPUI handle its own cursor (including resize handle hover).
    assert_eq!(
        resolve_child_set_cursor_override(host_hwnd, host_hwnd, 1, false),
        None
    );
    // Active side-panel resize locks IDC_SIZEWE over both host and child HWNDs.
    assert_eq!(
        resolve_child_set_cursor_override(host_hwnd, cef_child_hwnd, 1, true),
        Some(ChildSetCursorOverride::SizeWE)
    );
    assert_eq!(
        resolve_child_set_cursor_override(host_hwnd, host_hwnd, 1, true),
        Some(ChildSetCursorOverride::SizeWE)
    );
    // Non-client borders (e.g. HTLEFT = 10) always pass through to Windows.
    assert_eq!(
        resolve_child_set_cursor_override(host_hwnd, cef_child_hwnd, 10, false),
        None
    );
    assert_eq!(
        resolve_child_set_cursor_override(host_hwnd, host_hwnd, 10, true),
        None
    );

    assert!(should_reset_cursor_on_mouse_leave(false, false));
    assert!(!should_reset_cursor_on_mouse_leave(true, false));
    assert!(!should_reset_cursor_on_mouse_leave(false, true));

    assert!(should_apply_gpui_cursor_change_now(
        0x1234, false, false, true
    ));
    assert!(!should_apply_gpui_cursor_change_now(0, false, false, true));
    assert!(!should_apply_gpui_cursor_change_now(
        0x1234, true, false, true
    ));
    assert!(!should_apply_gpui_cursor_change_now(
        0x1234, false, true, true
    ));
    assert!(!should_apply_gpui_cursor_change_now(
        0x1234, false, false, false
    ));
}

#[test]
fn win32_wndproc_resets_stale_sizewe_cursor_on_mouseleave_and_child_setcursor() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursor, IDC_ARROW, IDC_SIZEWE, LoadCursorW, SendMessageW, SetCursor, WM_SETCURSOR,
    };
    const WM_MOUSELEAVE: u32 = 0x02A3;

    ensure_test_window_classes();
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            HOST_CLASS_NAME.as_ptr(),
            HOST_CLASS_NAME.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            -28_000,
            -28_000,
            200,
            160,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        assert!(!hwnd.is_null(), "failed to create test HWND");
        let _guard = DestroyHwndGuard(hwnd);
        ensure_window_controls_diag_hook(hwnd as usize);

        let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        let sizewe = LoadCursorW(std::ptr::null_mut(), IDC_SIZEWE);
        assert!(!arrow.is_null() && !sizewe.is_null());

        // 1. WM_MOUSELEAVE resets stale IDC_SIZEWE back to IDC_ARROW when not resizing.
        set_side_panel_resizing(false);
        SetCursor(sizewe);
        let _ = SendMessageW(hwnd, WM_MOUSELEAVE, 0, 0);
        assert_eq!(
            GetCursor(),
            arrow,
            "WM_MOUSELEAVE must reset IDC_SIZEWE to IDC_ARROW"
        );

        // 2. Child-originated HTCLIENT WM_SETCURSOR resets stale IDC_SIZEWE back to IDC_ARROW.
        SetCursor(sizewe);
        let child_wparam = (hwnd as usize).wrapping_add(0x100);
        let _ = SendMessageW(hwnd, WM_SETCURSOR, child_wparam, 1);
        assert_eq!(
            GetCursor(),
            arrow,
            "child WM_SETCURSOR must reset IDC_SIZEWE to IDC_ARROW"
        );

        // 3. Active side-panel resize holds IDC_SIZEWE on WM_MOUSELEAVE & WM_SETCURSOR,
        //    and finishing resize resets back to IDC_ARROW.
        set_side_panel_resizing(true);
        SetCursor(arrow);
        let _ = SendMessageW(hwnd, WM_SETCURSOR, child_wparam, 1);
        assert_eq!(
            GetCursor(),
            sizewe,
            "active side-panel resize must hold IDC_SIZEWE"
        );
        let _ = SendMessageW(hwnd, WM_MOUSELEAVE, 0, 0);
        assert_eq!(
            GetCursor(),
            sizewe,
            "WM_MOUSELEAVE must not clear IDC_SIZEWE during active resize"
        );
        set_side_panel_resizing(false);
        assert_eq!(
            GetCursor(),
            arrow,
            "ending side-panel resize must reset IDC_SIZEWE to IDC_ARROW"
        );
    }
}

#[test]
fn win32_wndproc_reseeds_first_mousemove_after_mouseleave() {
    use std::sync::Mutex;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GWLP_WNDPROC, SendMessageW, SetWindowLongPtrW, WM_MOUSEMOVE,
    };
    const WM_MOUSELEAVE: u32 = 0x02A3;

    static RECORDED_MOVES: Mutex<Vec<isize>> = Mutex::new(Vec::new());

    unsafe extern "system" fn recording_wndproc(
        hwnd: windows_sys::Win32::Foundation::HWND,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        if msg == WM_MOUSEMOVE
            && let Ok(mut list) = RECORDED_MOVES.lock()
        {
            list.push(lparam);
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    ensure_test_window_classes();
    if let Ok(mut list) = RECORDED_MOVES.lock() {
        list.clear();
    }
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            HOST_CLASS_NAME.as_ptr(),
            HOST_CLASS_NAME.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            -28_000,
            -28_000,
            200,
            160,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        assert!(!hwnd.is_null(), "failed to create test HWND");
        let _guard = DestroyHwndGuard(hwnd);
        let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, recording_wndproc as *const () as isize);
        ensure_window_controls_diag_hook(hwnd as usize);

        let same_pos = pack_lparam_i16(240, 100);
        // Normal move before any leave: forwarded once with exact coordinate.
        let _ = SendMessageW(hwnd, WM_MOUSEMOVE, 0, same_pos);
        // Pointer leaves into CEF child HWND and re-enters at the exact same coordinate.
        let _ = SendMessageW(hwnd, WM_MOUSELEAVE, 0, 0);
        let _ = SendMessageW(hwnd, WM_MOUSEMOVE, 0, same_pos);
        // Subsequent move inside the window does not reseed again.
        let next_pos = pack_lparam_i16(239, 100);
        let _ = SendMessageW(hwnd, WM_MOUSEMOVE, 0, next_pos);

        let moves = RECORDED_MOVES.lock().expect("lock recorded moves").clone();
        assert_eq!(
            moves.len(),
            4,
            "first WM_MOUSEMOVE after WM_MOUSELEAVE must prepend an off-screen reseed move; got {moves:?}"
        );
        assert_eq!(moves[0], same_pos);
        assert_ne!(moves[1], same_pos);
        assert_eq!(moves[2], same_pos);
        assert_eq!(moves[3], next_pos);
    }
}
