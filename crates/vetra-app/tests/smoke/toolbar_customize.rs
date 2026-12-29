#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item, client_dims,
    find_all_gpui_window_hwnds, find_cef_widget_child_hwnd, find_live_gpui_window_hwnd,
    lock_live_smoke, post_left_click, post_right_click, pump_window_paint, window_rect,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_toolbar_customize_palette(
    work_dir: &SmokeWorkDir,
    pid: u32,
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    menu_btn_x: i32,
    menu_btn_y: i32,
) -> (
    windows_sys::Win32::Foundation::HWND,
    windows_sys::Win32::Foundation::HWND,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, PostMessageW, WM_PAINT,
    };

    post_right_click(gpui_hwnd, menu_btn_x, menu_btn_y);
    let mut ctx_menu_hwnd = std::ptr::null_mut();
    let menu_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < menu_deadline {
        for cand in find_all_gpui_window_hwnds(pid) {
            if cand != gpui_hwnd {
                let (mw, _mh) = client_dims(cand);
                if (80..=360).contains(&mw) {
                    ctx_menu_hwnd = cand;
                    break;
                }
            }
        }
        if !ctx_menu_hwnd.is_null() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let mut palette_hwnd = std::ptr::null_mut();
    if !ctx_menu_hwnd.is_null() {
        click_popup_menu_item(work_dir, ctx_menu_hwnd, "toolbar-menu-customize");
        let palette_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < palette_deadline {
            unsafe {
                if IsWindow(ctx_menu_hwnd) != 0 {
                    let _ = PostMessageW(ctx_menu_hwnd, WM_PAINT, 0, 0);
                }
            }
            pump_window_paint(gpui_hwnd);
            for cand in find_all_gpui_window_hwnds(pid) {
                if cand != gpui_hwnd && unsafe { IsWindowVisible(cand) != 0 } {
                    let (mw, _mh) = client_dims(cand);
                    if mw >= 420 {
                        palette_hwnd = cand;
                        break;
                    }
                }
            }
            if !palette_hwnd.is_null() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    (ctx_menu_hwnd, palette_hwnd)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn click_palette_done_button(
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    palette_hwnd: windows_sys::Win32::Foundation::HWND,
) -> (bool, String) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, PostMessageW, WM_PAINT,
    };

    let vis_dl = Instant::now() + Duration::from_secs(2);
    while Instant::now() < vis_dl && unsafe { IsWindowVisible(palette_hwnd) == 0 } {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(20));
    }
    let (pw, ph) = client_dims(palette_hwnd);
    let pal_scale = (vetra_core::num::i32_to_f32(pw) / 468.0).max(0.5);
    let click_x = (pw - vetra_core::num::f32_to_i32((34.0 * pal_scale).round())).max(16);
    let click_y = (ph - vetra_core::num::f32_to_i32((28.0 * pal_scale).round())).max(16);
    let diag = format!(
        "pw={pw} ph={ph} pal_scale={pal_scale:.2} click=({click_x},{click_y}) vis={}",
        unsafe { IsWindowVisible(palette_hwnd) != 0 }
    );
    pump_window_paint(palette_hwnd);
    post_left_click(palette_hwnd, click_x, click_y);
    let close_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < close_dl {
        unsafe {
            if IsWindow(palette_hwnd) != 0 {
                let _ = PostMessageW(palette_hwnd, WM_PAINT, 0, 0);
            }
        }
        pump_window_paint(gpui_hwnd);
        if unsafe { IsWindow(palette_hwnd) == 0 } {
            return (true, diag);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    (false, diag)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn toolbar_customize_mode_keeps_cef_viewport_stationary() {
    use crate::common::child_window_rect_in_parent as child_rect_in_parent;

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("customize-viewport-steady");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nurl_bar_items = menu, reload, back, forward, address_bar\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn_with(&work_dir, "cef", "", &["about:blank"], &[]);
    let pid = session.pid();
    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    let mut cef_hwnd = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        if session.stdout().contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            let cef_child = find_cef_widget_child_hwnd(parent);
            if !cef_child.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = cef_child;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !gpui_hwnd.is_null() && !cef_hwnd.is_null(),
        "expected GPUI window and CEF child HWND"
    );

    let settle_dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < settle_dl {
        pump_window_paint(gpui_hwnd);
        let (cw, _) = client_dims(gpui_hwnd);
        if let Some(rc) = child_rect_in_parent(gpui_hwnd, cef_hwnd)
            && rc.2 == cw
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    for _ in 0..3 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(35));
    }
    let rect_before = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("initial CEF rect");
    let menu_btn_y = (rect_before.1 - 20).max(40);

    let (ctx_menu_hwnd, palette_hwnd) =
        open_toolbar_customize_palette(&work_dir, pid, gpui_hwnd, 24, menu_btn_y);
    for _ in 0..5 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(35));
    }
    let rect_during = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("customize CEF rect");

    let (exited_customize, palette_diag) = if palette_hwnd.is_null() {
        (false, String::new())
    } else {
        click_palette_done_button(gpui_hwnd, palette_hwnd)
    };
    for _ in 0..5 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(35));
    }
    let rect_after = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("post-customize CEF rect");

    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        !ctx_menu_hwnd.is_null() && !palette_hwnd.is_null(),
        "expected right-click toolbar menu to enter customize mode\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_customize,
        "expected 'Done customizing' to exit customize mode ({palette_diag})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        rect_during, rect_before,
        "entering toolbar customize mode should keep CEF viewport stationary at rest"
    );
    assert_eq!(
        rect_after, rect_before,
        "exiting toolbar customize mode shifted CEF viewport"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn find_and_close_widget_popover(
    pid: u32,
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    palette_hwnd: windows_sys::Win32::Foundation::HWND,
    ctx_menu_hwnd: windows_sys::Win32::Foundation::HWND,
) -> (bool, bool, bool, String) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, PostMessageW, WM_PAINT,
    };

    for _ in 0..5 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(35));
    }
    let mut popover_hwnd: windows_sys::Win32::Foundation::HWND = std::ptr::null_mut();
    let popover_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < popover_dl && popover_hwnd.is_null() {
        pump_window_paint(gpui_hwnd);
        for cand in find_all_gpui_window_hwnds(pid) {
            if cand != gpui_hwnd
                && cand != palette_hwnd
                && cand != ctx_menu_hwnd
                && unsafe { IsWindowVisible(cand) != 0 }
                && (180..=420).contains(&client_dims(cand).0)
            {
                popover_hwnd = cand;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if popover_hwnd.is_null() {
        return (false, false, false, "popover not found".to_string());
    }

    for _ in 0..4 {
        pump_window_paint(popover_hwnd);
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(35));
    }
    let (pw, ph) = client_dims(popover_hwnd);
    let pop_scale = (vetra_core::num::i32_to_f32(pw) / 232.0).max(0.5);
    let close_x = (pw - vetra_core::num::f32_to_i32((19.0 * pop_scale).round())).max(12);
    let close_y = vetra_core::num::f32_to_i32((19.0 * pop_scale).round());
    let diag = format!("pw={pw} ph={ph} pop_scale={pop_scale:.2} click=({close_x},{close_y})");
    post_left_click(popover_hwnd, close_x, close_y);
    let mut closed = false;
    let close_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < close_dl {
        unsafe {
            if IsWindow(popover_hwnd) != 0 {
                let _ = PostMessageW(popover_hwnd, WM_PAINT, 0, 0);
            }
        }
        pump_window_paint(gpui_hwnd);
        if unsafe { IsWindow(popover_hwnd) == 0 } {
            closed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    (true, closed, unsafe { IsWindow(palette_hwnd) != 0 }, diag)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn toolbar_widget_popover_close_button_dismisses_popover() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("widget-popover-close");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nurl_bar_items = menu, reload, back, forward, address_bar\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "expected GPUI window to open on stub engine"
    );
    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    for _ in 0..4 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(40));
    }

    let (win_w, _win_h) = client_dims(gpui_hwnd);
    let scale = (vetra_core::num::i32_to_f32(win_w) / 1280.0).max(0.5);
    let (ctx_menu_hwnd, palette_hwnd) = open_toolbar_customize_palette(
        &work_dir,
        pid,
        gpui_hwnd,
        vetra_core::num::f32_to_i32((24.0 * scale).round()),
        vetra_core::num::f32_to_i32((54.0 * scale).round()),
    );
    let (found_popover, popover_closed, palette_still_open, diag) = if palette_hwnd.is_null() {
        (false, false, false, String::new())
    } else {
        find_and_close_widget_popover(pid, gpui_hwnd, palette_hwnd, ctx_menu_hwnd)
    };

    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        !ctx_menu_hwnd.is_null() && !palette_hwnd.is_null(),
        "expected customize mode to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        found_popover,
        "expected entering customize mode from #nav-menu to auto-open widget popover ({diag})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        popover_closed,
        "expected close button in widget popover header to dismiss popover ({diag})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        palette_still_open,
        "expected closing widget popover to keep customize mode open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn find_visible_dimming_scrim_hwnd(
    target_pid: u32,
    owner_hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_HWNDNEXT, GW_OWNER, GetClassNameW, GetTopWindow, GetWindow, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    unsafe {
        let mut cur = GetTopWindow(std::ptr::null_mut());
        let mut guard = 0usize;
        while !cur.is_null() && guard < 4096 {
            let mut win_pid = 0u32;
            GetWindowThreadProcessId(cur, &raw mut win_pid);
            if win_pid == target_pid
                && IsWindowVisible(cur) != 0
                && GetWindow(cur, GW_OWNER) == owner_hwnd
            {
                let mut cls_buf = [0u16; 64];
                let len = GetClassNameW(cur, cls_buf.as_mut_ptr(), 64);
                if len > 0 {
                    let cls =
                        String::from_utf16_lossy(&cls_buf[..vetra_core::num::i32_to_usize(len)]);
                    if cls == "VetraDimmingScrim" {
                        return cur;
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDNEXT);
            guard += 1;
        }
        std::ptr::null_mut()
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn is_window_above_in_z_order(
    upper: windows_sys::Win32::Foundation::HWND,
    lower: windows_sys::Win32::Foundation::HWND,
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetWindow};

    unsafe {
        let mut cur = GetWindow(upper, GW_HWNDNEXT);
        let mut guard = 0usize;
        while !cur.is_null() && guard < 4096 {
            if cur == lower {
                return true;
            }
            cur = GetWindow(cur, GW_HWNDNEXT);
            guard += 1;
        }
        false
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn client_screen_origin_and_size(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;

    let (cw, ch) = client_dims(hwnd);
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        let _ = ClientToScreen(hwnd, &raw mut pt);
    }
    (pt.x, pt.y, cw, ch)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_recentered_palette_on_medium_resize(
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    palette_hwnd: windows_sys::Win32::Foundation::HWND,
    scrim_hwnd: windows_sys::Win32::Foundation::HWND,
    orig_pal_left: i32,
) -> (bool, String) {
    let mut diag = String::new();
    let dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < dl {
        pump_window_paint(gpui_hwnd);
        pump_window_paint(palette_hwnd);
        let (cl_x, _cl_y, cl_w, _cl_h) = client_screen_origin_and_size(gpui_hwnd);
        let pal_rc = window_rect(palette_hwnd);
        let sc_rc = window_rect(scrim_hwnd);
        let pal_w = pal_rc.right - pal_rc.left;
        let expected_pal_left = cl_x + (cl_w - pal_w) / 2;
        let z_above = is_window_above_in_z_order(palette_hwnd, scrim_hwnd);
        diag = format!(
            "client_left={cl_x} client_w={cl_w} pal_left={} expected_pal_left={expected_pal_left} orig_pal_left={orig_pal_left} scrim_left={} z_above={z_above}",
            pal_rc.left, sc_rc.left
        );
        if pal_rc.left != orig_pal_left
            && (pal_rc.left - expected_pal_left).abs() <= 4
            && (sc_rc.left - cl_x).abs() <= 4
            && z_above
        {
            return (true, diag);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    (false, diag)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_narrow_clamped_palette(
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    palette_hwnd: windows_sys::Win32::Foundation::HWND,
    scrim_hwnd: windows_sys::Win32::Foundation::HWND,
    max_narrow_pal_w: i32,
) -> (bool, String) {
    let mut narrow_diag = String::new();
    let resize_dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < resize_dl {
        pump_window_paint(gpui_hwnd);
        pump_window_paint(palette_hwnd);
        let (cl_x, _cl_y, win_client_w, win_client_h) = client_screen_origin_and_size(gpui_hwnd);
        let pal_rc = window_rect(palette_hwnd);
        let sc_rc = window_rect(scrim_hwnd);
        let pal_w = pal_rc.right - pal_rc.left;
        let pal_h = pal_rc.bottom - pal_rc.top;
        let expected_pal_left = cl_x + (win_client_w - pal_w) / 2;
        let z_above = is_window_above_in_z_order(palette_hwnd, scrim_hwnd);
        narrow_diag = format!(
            "client_left={cl_x} win_client=({win_client_w},{win_client_h}) pal_left={} expected_left={expected_pal_left} pal_size=({pal_w},{pal_h}) scrim_left={} z_above={z_above}",
            pal_rc.left, sc_rc.left
        );
        if pal_w < max_narrow_pal_w
            && pal_w <= win_client_w
            && pal_h <= win_client_h
            && (pal_rc.left - expected_pal_left).abs() <= 4
            && (sc_rc.left - cl_x).abs() <= 4
            && z_above
        {
            return (true, narrow_diag);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    (false, narrow_diag)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn restore_window_and_wait_palette_width(
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    palette_hwnd: windows_sys::Win32::Foundation::HWND,
    orig_win_rc: windows_sys::Win32::Foundation::RECT,
    min_restored_pal_w: i32,
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};

    unsafe {
        let _ = SetWindowPos(
            gpui_hwnd,
            std::ptr::null_mut(),
            orig_win_rc.left,
            orig_win_rc.top,
            orig_win_rc.right - orig_win_rc.left,
            orig_win_rc.bottom - orig_win_rc.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let restore_dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < restore_dl {
        pump_window_paint(gpui_hwnd);
        pump_window_paint(palette_hwnd);
        let (cl_x, _cl_y, cl_w, _cl_h) = client_screen_origin_and_size(gpui_hwnd);
        let pal_rc = window_rect(palette_hwnd);
        let pal_w = pal_rc.right - pal_rc.left;
        let expected_left = cl_x + (cl_w - pal_w) / 2;
        if pal_w >= min_restored_pal_w && (pal_rc.left - expected_left).abs() <= 4 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
struct CustomizeResizeVerification {
    medium: (bool, String),
    narrow: (bool, String),
    restored_recentered: bool,
    z_after_restore: bool,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn exercise_customize_palette_resize_stages(
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    palette_hwnd: windows_sys::Win32::Foundation::HWND,
    scrim_hwnd: windows_sys::Win32::Foundation::HWND,
    orig_win_rc: windows_sys::Win32::Foundation::RECT,
    scale: f32,
) -> CustomizeResizeVerification {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};

    let orig_pal_left = window_rect(palette_hwnd).left;
    let medium_w = vetra_core::num::f32_to_i32((840.0 * scale).round());
    let medium_h = vetra_core::num::f32_to_i32((640.0 * scale).round());
    unsafe {
        let _ = SetWindowPos(
            gpui_hwnd,
            std::ptr::null_mut(),
            orig_win_rc.left + 220,
            orig_win_rc.top + 30,
            medium_w,
            medium_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let medium = wait_for_recentered_palette_on_medium_resize(
        gpui_hwnd,
        palette_hwnd,
        scrim_hwnd,
        orig_pal_left,
    );

    let narrow_w = vetra_core::num::f32_to_i32((420.0 * scale).round());
    let short_h = vetra_core::num::f32_to_i32((360.0 * scale).round());
    unsafe {
        let _ = SetWindowPos(
            gpui_hwnd,
            std::ptr::null_mut(),
            orig_win_rc.left + 310,
            orig_win_rc.top + 45,
            narrow_w,
            short_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }

    let max_narrow_pal_w = vetra_core::num::f32_to_i32((460.0 * scale).round());
    let narrow =
        wait_for_narrow_clamped_palette(gpui_hwnd, palette_hwnd, scrim_hwnd, max_narrow_pal_w);

    let min_restored_pal_w = vetra_core::num::f32_to_i32((475.0 * scale).round());
    let restored_recentered = restore_window_and_wait_palette_width(
        gpui_hwnd,
        palette_hwnd,
        orig_win_rc,
        min_restored_pal_w,
    );
    let z_after_restore = is_window_above_in_z_order(palette_hwnd, scrim_hwnd);
    CustomizeResizeVerification {
        medium,
        narrow,
        restored_recentered,
        z_after_restore,
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn toolbar_customize_resize_keeps_palette_above_scrim_and_clamped() {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("customize-resize-zorder");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nurl_bar_items = menu, reload, back, forward, address_bar\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "expected GPUI window to open on stub engine"
    );
    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    for _ in 0..4 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(40));
    }

    let (orig_client_w, _orig_client_h) = client_dims(gpui_hwnd);
    let orig_win_rc = window_rect(gpui_hwnd);
    let scale = (vetra_core::num::i32_to_f32(orig_client_w) / 1280.0).max(0.5);
    let (ctx_menu_hwnd, palette_hwnd) = open_toolbar_customize_palette(
        &work_dir,
        pid,
        gpui_hwnd,
        vetra_core::num::f32_to_i32((24.0 * scale).round()),
        vetra_core::num::f32_to_i32((54.0 * scale).round()),
    );
    assert!(
        !ctx_menu_hwnd.is_null() && !palette_hwnd.is_null(),
        "expected customize mode to open"
    );
    let _ = find_and_close_widget_popover(pid, gpui_hwnd, palette_hwnd, ctx_menu_hwnd);

    let mut scrim_hwnd: windows_sys::Win32::Foundation::HWND = std::ptr::null_mut();
    let scrim_dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < scrim_dl && scrim_hwnd.is_null() {
        pump_window_paint(gpui_hwnd);
        pump_window_paint(palette_hwnd);
        scrim_hwnd = find_visible_dimming_scrim_hwnd(pid, gpui_hwnd);
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(!scrim_hwnd.is_null(), "expected visible VetraDimmingScrim");
    assert!(
        is_window_above_in_z_order(palette_hwnd, scrim_hwnd),
        "palette must sit strictly above dimming scrim before resize"
    );

    post_left_click(scrim_hwnd, 20, 20);
    for _ in 0..4 {
        pump_window_paint(gpui_hwnd);
        pump_window_paint(palette_hwnd);
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(
        unsafe { IsWindowVisible(palette_hwnd) != 0 }
            && is_window_above_in_z_order(palette_hwnd, scrim_hwnd),
        "clicking dimming scrim must keep palette visible and above scrim"
    );

    let res = exercise_customize_palette_resize_stages(
        gpui_hwnd,
        palette_hwnd,
        scrim_hwnd,
        orig_win_rc,
        scale,
    );
    let (exited_customize, exit_diag) = click_palette_done_button(gpui_hwnd, palette_hwnd);

    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        res.medium.0,
        "expected palette and scrim to move and recenter when left window edge moves without shrinking palette width ({})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        res.medium.1
    );
    assert!(
        res.narrow.0,
        "expected palette and scrim to recenter and clamp inside moved/narrowed window with palette above scrim ({})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        res.narrow.1
    );
    assert!(
        res.restored_recentered,
        "expected palette to recenter and restore full width after restoring window size\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        res.z_after_restore,
        "expected palette to remain above scrim after restoring window size\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_customize,
        "expected Save button to exit customize mode after resize ({exit_diag})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("customize resize and z-order smoke test", &stdout, &stderr);
}
