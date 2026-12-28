use crate::common::{SmokeWorkDir, VetraSession, assert_no_fatal_logs, lock_live_smoke};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use crate::common::find_live_gpui_window_hwnd;

#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, click_popup_menu_item, client_dims, find_all_gpui_window_hwnds,
    find_cef_widget_child_hwnd, find_secondary_gpui_window_hwnd, post_left_click, post_right_click,
    pump_window_paint, read_window_title, window_rect,
};

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn starts_with_tab_bar_hidden_when_auto_hide_enabled_in_settings() {
    let _live_guard = lock_live_smoke();

    fn cef_top_offset(
        gpui_hwnd: windows_sys::Win32::Foundation::HWND,
        cef_hwnd: windows_sys::Win32::Foundation::HWND,
    ) -> i32 {
        let parent_rc = window_rect(gpui_hwnd);
        let child_rc = window_rect(cef_hwnd);
        child_rc.top - parent_rc.top
    }

    let work_dir = SmokeWorkDir::new("autohide");
    work_dir.write_profile("settings.cfg", "auto_hide_tabs = true\n");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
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
            let candidate = find_cef_widget_child_hwnd(parent);
            if !candidate.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(
        !cef_hwnd.is_null(),
        "expected visible CEF child HWND inside GPUI host window"
    );
    std::thread::sleep(Duration::from_millis(300));
    let collapsed_offset = cef_top_offset(gpui_hwnd, cef_hwnd);

    // Reveal tab-bar via init.js hot-reload and verify CEF viewport shifts down by tab-bar height.
    work_dir.write_profile(
        "init.js",
        r#"
vetra.ui.setPanelVisible("tab-bar", true);
vetra.log("smoke-autohide-expanded");
"#,
    );

    let expanded_logged = session.wait_for_log("smoke-autohide-expanded", Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(250));
    let expanded_offset = cef_top_offset(gpui_hwnd, cef_hwnd);

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        expanded_logged,
        "expected init.js reveal log\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        expanded_offset >= collapsed_offset + 28,
        "expected startup auto_hide_tabs=true to hide tab-bar (collapsed_offset={collapsed_offset}, expanded_offset={expanded_offset})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("auto-hide smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn opens_settings_and_about_as_tabs_and_hides_cef_child_hwnd() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("internal-tabs");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    let mut cef_visible_initial = false;
    while Instant::now() < ready_deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        if session.stdout().contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            if !find_cef_widget_child_hwnd(parent).is_null() {
                gpui_hwnd = parent;
                cef_visible_initial = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        cef_visible_initial,
        "expected initial visible CEF child HWND"
    );
    let initial_settings_raw =
        std::fs::read_to_string(work_dir.profile_dir().join("settings.cfg")).ok();
    let settings_file_created = initial_settings_raw
        .as_deref()
        .is_some_and(|raw| raw.contains("language = en"));

    // 1. Open vetra://settings tab -> redirects to vetra://settings/general, CEF child HWND must be hidden and title becomes "Settings — General • Vetra".
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.open("vetra://settings");
vetra.log("smoke-internal-settings");
"#,
    );

    let mut settings_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if session.stdout().contains("smoke-internal-settings")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Settings \u{2014} General • Vetra"
        {
            settings_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 2. Open vetra://about tab -> CEF child HWND stays hidden and title becomes "About • Vetra".
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.open("vetra://about");
vetra.log("smoke-internal-about");
"#,
    );

    let mut about_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if session.stdout().contains("smoke-internal-about")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "About • Vetra"
        {
            about_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 2b. Open vetra://credits tab -> CEF child HWND stays hidden and title becomes "Licenses • Vetra".
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.open("vetra://credits");
vetra.log("smoke-internal-credits");
"#,
    );

    let mut credits_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if session.stdout().contains("smoke-internal-credits")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Licenses • Vetra"
        {
            credits_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 3. Switch language to Russian in settings.cfg -> active Credits tab, About tab, and Settings tab retitle live.
    work_dir.write_profile("settings.cfg", "language = ru\nauto_hide_tabs = false\n");

    let mut credits_ru_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Лицензии • Vetra"
        {
            credits_ru_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.activate(2);
vetra.log("smoke-internal-about-ru");
"#,
    );

    let mut about_ru_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if session.stdout().contains("smoke-internal-about-ru")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "О программе • Vetra"
        {
            about_ru_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.activate(1);
vetra.log("smoke-internal-settings-ru");
"#,
    );

    let mut settings_ru_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if session.stdout().contains("smoke-internal-settings-ru")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Настройки \u{2014} Общие • Vetra"
        {
            settings_ru_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 4. Open built-in Chromium credits (`chrome://credits`) -> CEF child HWND must become visible and render Credits.
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.open("chrome://credits");
vetra.log("smoke-internal-chrome-credits");
"#,
    );

    let mut back_to_web_ok = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if session.stdout().contains("smoke-internal-chrome-credits")
            && !find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            && read_window_title(gpui_hwnd) == "Credits • Vetra"
        {
            back_to_web_ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        settings_file_created,
        "expected profile/settings.cfg to exist on initial startup with 'language = en', got {initial_settings_raw:?}"
    );
    assert!(
        settings_ok,
        "expected vetra://settings tab to hide CEF HWND and set title to 'Settings — General • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        about_ok,
        "expected vetra://about tab to keep CEF HWND hidden and set title to 'About • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        credits_ok,
        "expected vetra://credits tab to keep CEF HWND hidden and set title to 'Licenses • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        credits_ru_ok,
        "expected switching language = ru to retitle active Credits tab to 'Лицензии • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        about_ru_ok,
        "expected already-open About tab to retitle to 'О программе • Vetra' after language switch\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        settings_ru_ok,
        "expected already-open Settings tab to retitle to 'Настройки — Общие • Vetra' after language switch\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        back_to_web_ok,
        "expected opening chrome://credits to show CEF child HWND and render 'Credits • Vetra'\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("internal tabs smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn expands_window_and_cef_viewport_to_full_monitor_on_html5_fullscreen() {
    let _live_guard = lock_live_smoke();
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, IsWindow, MA_NOACTIVATE, PostMessageW, SendMessageW,
        WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_PAINT, WS_EX_NOACTIVATE,
    };

    const FULLSCREEN_HTML: &[u8] = br#"<!doctype html>
<html><head><title>Fullscreen Probe</title>
<style>html,body{margin:0;padding:0;width:100%;height:100%;}</style>
</head><body>
<button id="toggle" style="position:fixed;inset:0;width:100vw;height:100vh;border:0;">FS</button>
<script>
window.addEventListener('load', () => {
  fetch('/ready');
});
document.getElementById('toggle').addEventListener('click', async () => {
  try {
    if (!document.fullscreenElement) {
      await document.documentElement.requestFullscreen();
    } else {
      await document.exitFullscreen();
    }
  } catch (err) {
    fetch('/fs-error?msg=' + encodeURIComponent(String(err)));
  }
});
document.addEventListener('fullscreenchange', () => {
  const active = Boolean(document.fullscreenElement);
  fetch('/fs-state?active=' + active);
});
</script>
</body></html>"#;

    fn primary_monitor_size(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            assert!(
                GetMonitorInfoW(monitor, &mut info) != 0,
                "GetMonitorInfoW failed"
            );
            (
                info.rcMonitor.right - info.rcMonitor.left,
                info.rcMonitor.bottom - info.rcMonitor.top,
            )
        }
    }

    let page_ready = Arc::new(AtomicBool::new(false));
    let page_ready_for_server = page_ready.clone();
    let fs_events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let fs_events_for_server = fs_events.clone();

    let mut server = LocalHttpServer::start(move |target| {
        if target == "/ready" {
            page_ready_for_server.store(true, Ordering::Release);
            ("200 OK", "text/plain", b"ok".to_vec())
        } else if let Some(rest) = target.strip_prefix("/fs-state?") {
            fs_events_for_server
                .lock()
                .expect("fs_events lock")
                .push(rest.to_string());
            ("200 OK", "text/plain", b"ok".to_vec())
        } else if let Some(err) = target.strip_prefix("/fs-error?") {
            fs_events_for_server
                .lock()
                .expect("fs_events lock")
                .push(format!("error:{err}"));
            ("200 OK", "text/plain", b"ok".to_vec())
        } else if target == "/fullscreen" {
            (
                "200 OK",
                "text/html; charset=utf-8",
                FULLSCREEN_HTML.to_vec(),
            )
        } else {
            ("404 Not Found", "text/plain", b"not found".to_vec())
        }
    });

    let work_dir = SmokeWorkDir::new("fullscreen");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd = std::ptr::null_mut();
    let mut cef_hwnd = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely before GPUI window opened"
        );
        if session.stdout().contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            let candidate = find_cef_widget_child_hwnd(parent);
            if !candidate.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(!cef_hwnd.is_null(), "expected visible CEF child HWND");
    std::thread::sleep(Duration::from_millis(300));

    let (monitor_w, monitor_h) = primary_monitor_size(gpui_hwnd);
    let initial_gpui_rc = window_rect(gpui_hwnd);
    let initial_cef_rc = window_rect(cef_hwnd);
    let initial_win_w = initial_gpui_rc.right - initial_gpui_rc.left;
    let initial_win_h = initial_gpui_rc.bottom - initial_gpui_rc.top;
    let initial_top_offset = initial_cef_rc.top - initial_gpui_rc.top;
    assert!(
        initial_top_offset >= 50,
        "expected initial CEF viewport below #chrome, got top offset {initial_top_offset}"
    );

    let probe_url = server.url("/fullscreen");
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{probe_url}\");\n"),
    );

    let nav_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < nav_deadline {
        if page_ready.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        page_ready.load(Ordering::Acquire),
        "fullscreen probe page did not finish loading"
    );
    std::thread::sleep(Duration::from_millis(200));

    // 1. Click page button -> enters HTML5 fullscreen; window & CEF child HWND must fill full monitor.
    let target_hwnd = find_cef_widget_child_hwnd(gpui_hwnd);
    post_left_click(target_hwnd, 120, 120);

    let enter_deadline = Instant::now() + Duration::from_secs(5);
    let mut entered_js = false;
    let mut expanded_to_monitor = false;
    let mut toast_client_during_fs: Option<(i32, i32)> = None;
    let mut toast_hwnd_initial = std::ptr::null_mut();
    let mut toast_has_noactivate_exstyle = false;
    let mut toast_returns_ma_noactivate = false;
    while Instant::now() < enter_deadline {
        if !session.is_running() {
            break;
        }
        entered_js = fs_events
            .lock()
            .expect("fs_events lock")
            .iter()
            .any(|e| e == "active=true");
        let gpui_rc = window_rect(gpui_hwnd);
        let (gpui_client_w, gpui_client_h) = client_dims(gpui_hwnd);
        let live_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        let toast_hwnd = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !toast_hwnd.is_null() {
            let cs = client_dims(toast_hwnd);
            toast_client_during_fs = Some(cs);
            let ex_style = unsafe { GetWindowLongPtrW(toast_hwnd, GWL_EXSTYLE) };
            let has_noact = (ex_style & (WS_EX_NOACTIVATE as isize)) != 0;
            if has_noact && (36..=120).contains(&cs.1) {
                toast_hwnd_initial = toast_hwnd;
                toast_has_noactivate_exstyle = true;
                let ma = unsafe {
                    SendMessageW(
                        toast_hwnd,
                        WM_MOUSEACTIVATE,
                        gpui_hwnd as usize,
                        ((WM_LBUTTONDOWN as isize) << 16) | 1,
                    )
                };
                toast_returns_ma_noactivate = ma == MA_NOACTIVATE as isize;
            }
        }
        if entered_js
            && !live_cef.is_null()
            && !toast_hwnd_initial.is_null()
            && toast_has_noactivate_exstyle
        {
            let cef_rc = window_rect(live_cef);
            let cef_w = cef_rc.right - cef_rc.left;
            let cef_h = cef_rc.bottom - cef_rc.top;
            let top_offset = cef_rc.top - gpui_rc.top;
            if gpui_client_w == monitor_w
                && gpui_client_h == monitor_h
                && cef_w == monitor_w
                && cef_h == monitor_h
                && top_offset == 0
            {
                expanded_to_monitor = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    // 1b. Clicking `×` on the fullscreen plaque must dismiss ONLY the plaque without leaving fullscreen.
    let mut dismissed_toast_without_exiting_fs = false;
    if expanded_to_monitor && !toast_hwnd_initial.is_null() {
        let (tw, th) = client_dims(toast_hwnd_initial);
        let scale = (th as f32 / 40.0).max(0.5);
        let close_x = (tw - (21.0 * scale).round() as i32).max(1);
        let close_y = (th / 2).max(1);
        unsafe {
            let _ = windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                toast_hwnd_initial,
                std::ptr::null(),
                0,
            );
            let _ = SendMessageW(toast_hwnd_initial, WM_PAINT, 0, 0);
        }
        post_left_click(toast_hwnd_initial, close_x, close_y);
        let dismiss_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < dismiss_deadline {
            unsafe {
                if IsWindow(toast_hwnd_initial) != 0 {
                    let _ = PostMessageW(toast_hwnd_initial, WM_PAINT, 0, 0);
                }
            }
            if find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null() {
                let (cw, ch) = client_dims(gpui_hwnd);
                let any_exit = fs_events
                    .lock()
                    .expect("fs_events lock")
                    .iter()
                    .any(|e| e == "active=false");
                if cw == monitor_w && ch == monitor_h && !any_exit {
                    dismissed_toast_without_exiting_fs = true;
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    let fs_gpui_rc = window_rect(gpui_hwnd);
    let fs_client = client_dims(gpui_hwnd);
    let live_cef_during_fs = find_cef_widget_child_hwnd(gpui_hwnd);
    let fs_cef_rc = if !live_cef_during_fs.is_null() {
        window_rect(live_cef_during_fs)
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        }
    };

    // 2. Click page button again -> exits HTML5 fullscreen; window & #chrome restore cleanly.
    if entered_js && !live_cef_during_fs.is_null() {
        post_left_click(live_cef_during_fs, 120, 120);
    }

    let exit_deadline = Instant::now() + Duration::from_secs(5);
    let mut restored_windowed = false;
    while Instant::now() < exit_deadline {
        if !expanded_to_monitor || !session.is_running() {
            break;
        }
        let exited_js = fs_events
            .lock()
            .expect("fs_events lock")
            .iter()
            .any(|e| e == "active=false");
        let gpui_rc = window_rect(gpui_hwnd);
        let live_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        if exited_js && !live_cef.is_null() {
            let cef_rc = window_rect(live_cef);
            let win_w = gpui_rc.right - gpui_rc.left;
            let win_h = gpui_rc.bottom - gpui_rc.top;
            let top_offset = cef_rc.top - gpui_rc.top;
            if win_w == initial_win_w && win_h == initial_win_h && top_offset == initial_top_offset
            {
                restored_windowed = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    // 3. Re-enter HTML5 fullscreen, then press Escape on CEF child HWND -> renderer exits DOM
    //    fullscreen and host window + #chrome restore cleanly.
    let mut restored_on_escape = false;
    if restored_windowed {
        let esc_enter_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        post_left_click(esc_enter_cef, 120, 120);
        let esc_enter_deadline = Instant::now() + Duration::from_secs(5);
        let mut entered_for_esc = false;
        let mut esc_toast_hwnd = std::ptr::null_mut();
        while Instant::now() < esc_enter_deadline {
            let enter_count = fs_events
                .lock()
                .expect("fs_events lock")
                .iter()
                .filter(|e| e.as_str() == "active=true")
                .count();
            let (cw, ch) = client_dims(gpui_hwnd);
            let candidate_toast = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
            if enter_count >= 2 && cw == monitor_w && ch == monitor_h && !candidate_toast.is_null()
            {
                let (_, th) = client_dims(candidate_toast);
                let ex_style = unsafe { GetWindowLongPtrW(candidate_toast, GWL_EXSTYLE) };
                let has_noact = (ex_style & (WS_EX_NOACTIVATE as isize)) != 0;
                if has_noact && (36..=120).contains(&th) {
                    esc_toast_hwnd = candidate_toast;
                    entered_for_esc = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(40));
        }

        if entered_for_esc {
            // Click neutral prefix text on the plaque first, then press Escape (must still exit!).
            if !esc_toast_hwnd.is_null() {
                let (_, th) = client_dims(esc_toast_hwnd);
                let scale = (th as f32 / 40.0).max(0.5);
                let bg_x = (24.0 * scale).round().max(2.0) as i32;
                let bg_y = (th / 2).max(1);
                unsafe {
                    let _ = windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                        esc_toast_hwnd,
                        std::ptr::null(),
                        0,
                    );
                    let _ = SendMessageW(esc_toast_hwnd, WM_PAINT, 0, 0);
                }
                post_left_click(esc_toast_hwnd, bg_x, bg_y);
                std::thread::sleep(Duration::from_millis(60));
                unsafe {
                    let _ = windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                        esc_toast_hwnd,
                        std::ptr::null(),
                        0,
                    );
                    let _ = SendMessageW(esc_toast_hwnd, WM_PAINT, 0, 0);
                }
            }

            const VK_ESCAPE: usize = 0x1B;
            let esc_target = if !esc_toast_hwnd.is_null() {
                // Also exercises FullscreenToastView's own Escape fallback directly on the plaque!
                esc_toast_hwnd
            } else {
                find_cef_widget_child_hwnd(gpui_hwnd)
            };
            unsafe {
                let _ = PostMessageW(esc_target, WM_KEYDOWN, VK_ESCAPE, 0x0001_0001);
                let _ = PostMessageW(esc_target, WM_KEYUP, VK_ESCAPE, 0xC001_0001u32 as isize);
            }
            let esc_exit_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < esc_exit_deadline {
                let gpui_rc = window_rect(gpui_hwnd);
                let win_w = gpui_rc.right - gpui_rc.left;
                let win_h = gpui_rc.bottom - gpui_rc.top;
                let exited_count = fs_events
                    .lock()
                    .expect("fs_events lock")
                    .iter()
                    .filter(|e| e.as_str() == "active=false")
                    .count();
                let live_cef = find_cef_widget_child_hwnd(gpui_hwnd);
                if exited_count >= 2 && !live_cef.is_null() {
                    let cef_rc = window_rect(live_cef);
                    let top_offset = cef_rc.top - gpui_rc.top;
                    if win_w == initial_win_w
                        && win_h == initial_win_h
                        && top_offset == initial_top_offset
                    {
                        restored_on_escape = true;
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }

    // 3b. Re-enter HTML5 fullscreen, then click the inline "Exit" link on the plaque -> must exit
    //     renderer fullscreen and restore windowed size + #chrome purely via mouse click.
    let mut restored_on_toast_exit_link = false;
    if restored_on_escape {
        let link_enter_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        post_left_click(link_enter_cef, 120, 120);
        let link_enter_deadline = Instant::now() + Duration::from_secs(5);
        let mut link_toast_hwnd = std::ptr::null_mut();
        while Instant::now() < link_enter_deadline {
            let enter_count = fs_events
                .lock()
                .expect("fs_events lock")
                .iter()
                .filter(|e| e.as_str() == "active=true")
                .count();
            let (cw, ch) = client_dims(gpui_hwnd);
            let candidate_toast = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
            if enter_count >= 3 && cw == monitor_w && ch == monitor_h && !candidate_toast.is_null()
            {
                let (_, th) = client_dims(candidate_toast);
                let ex_style = unsafe { GetWindowLongPtrW(candidate_toast, GWL_EXSTYLE) };
                let has_noact = (ex_style & (WS_EX_NOACTIVATE as isize)) != 0;
                if has_noact && (36..=120).contains(&th) {
                    link_toast_hwnd = candidate_toast;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(40));
        }

        if !link_toast_hwnd.is_null() {
            let (tw, th) = client_dims(link_toast_hwnd);
            let scale = (th as f32 / 40.0).max(0.5);
            let tw_logical = tw as f32 / scale;
            let text_w_logical = (tw_logical - 68.0).max(100.0);
            let exit_link_x = ((15.0 + 0.395 * text_w_logical) * scale).round() as i32;
            let exit_link_y = (th / 2).max(1);
            unsafe {
                let _ = windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                    link_toast_hwnd,
                    std::ptr::null(),
                    0,
                );
                let _ = SendMessageW(link_toast_hwnd, WM_PAINT, 0, 0);
            }
            post_left_click(link_toast_hwnd, exit_link_x, exit_link_y);
            let link_exit_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < link_exit_deadline {
                let gpui_rc = window_rect(gpui_hwnd);
                let win_w = gpui_rc.right - gpui_rc.left;
                let win_h = gpui_rc.bottom - gpui_rc.top;
                let exited_count = fs_events
                    .lock()
                    .expect("fs_events lock")
                    .iter()
                    .filter(|e| e.as_str() == "active=false")
                    .count();
                let live_cef = find_cef_widget_child_hwnd(gpui_hwnd);
                if exited_count >= 3 && !live_cef.is_null() {
                    let cef_rc = window_rect(live_cef);
                    let top_offset = cef_rc.top - gpui_rc.top;
                    if win_w == initial_win_w
                        && win_h == initial_win_h
                        && top_offset == initial_top_offset
                    {
                        restored_on_toast_exit_link = true;
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }

    // 4. Re-enter HTML5 fullscreen, then open a new tab -> must exit fullscreen & restore chrome.
    let mut restored_on_tab_switch = false;
    if restored_on_toast_exit_link {
        let reenter_cef = find_cef_widget_child_hwnd(gpui_hwnd);
        post_left_click(reenter_cef, 120, 120);
        let reenter_deadline = Instant::now() + Duration::from_secs(5);
        let mut reentered = false;
        while Instant::now() < reenter_deadline {
            let (cw, ch) = client_dims(gpui_hwnd);
            if cw == monitor_w && ch == monitor_h {
                reentered = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
        }

        if reentered {
            work_dir.write_profile(
                "init.js",
                "vetra.tabs.open(\"vetra://about\");\nvetra.log(\"smoke-fs-tab-switch\");\n",
            );

            let switch_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < switch_deadline {
                let gpui_rc = window_rect(gpui_hwnd);
                let win_w = gpui_rc.right - gpui_rc.left;
                let win_h = gpui_rc.bottom - gpui_rc.top;
                let exited_count = fs_events
                    .lock()
                    .expect("fs_events lock")
                    .iter()
                    .filter(|e| e.as_str() == "active=false")
                    .count();
                if win_w == initial_win_w && win_h == initial_win_h && exited_count >= 4 {
                    restored_on_tab_switch = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }

    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();
    let recorded_events = fs_events.lock().expect("fs_events lock").clone();

    assert!(
        entered_js,
        "expected click on page to enter HTML5 fullscreen in CEF, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        expanded_to_monitor,
        "expected GPUI window & CEF viewport to expand to full monitor ({monitor_w}x{monitor_h}) with 0 top offset, got gpui_client={fs_client:?}, gpui_rc=({}, {}, {}, {}), cef_rc=({}, {}, {}, {}), events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        fs_gpui_rc.left,
        fs_gpui_rc.top,
        fs_gpui_rc.right,
        fs_gpui_rc.bottom,
        fs_cef_rc.left,
        fs_cef_rc.top,
        fs_cef_rc.right,
        fs_cef_rc.bottom,
    );
    let (toast_w, toast_h) = toast_client_during_fs.unwrap_or((0, 0));
    assert!(
        (200..=1400).contains(&toast_w) && (36..=120).contains(&toast_h),
        "expected fullscreen exit toast popup HWND to size cleanly to compact card (~40px logical height), got client_size={toast_client_during_fs:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        toast_has_noactivate_exstyle && toast_returns_ma_noactivate,
        "expected fullscreen toast popup HWND to carry WS_EX_NOACTIVATE ({toast_has_noactivate_exstyle}) and answer WM_MOUSEACTIVATE with MA_NOACTIVATE ({toast_returns_ma_noactivate})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        dismissed_toast_without_exiting_fs,
        "expected clicking × on fullscreen plaque to dismiss only the plaque while keeping HTML5 fullscreen active, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        restored_windowed,
        "expected exiting HTML5 fullscreen to restore windowed size ({initial_win_w}x{initial_win_h}) and #chrome offset ({initial_top_offset}), events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        restored_on_escape,
        "expected pressing Escape after clicking fullscreen plaque to exit renderer fullscreen and restore windowed size + #chrome offset, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        restored_on_toast_exit_link,
        "expected clicking inline 'Exit' link on fullscreen plaque to exit renderer fullscreen and restore windowed size + #chrome offset, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        restored_on_tab_switch,
        "expected switching tabs while in HTML5 fullscreen to exit renderer fullscreen and restore windowed size, events={recorded_events:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("CEF fullscreen smoke test", &stdout, &stderr);
}

#[cfg(target_os = "windows")]
#[test]
fn persists_and_restores_window_position_size_and_maximized_state_on_close() {
    let _live_guard = lock_live_smoke();
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
        HWND_BOTTOM, IsIconic, SW_HIDE, SW_SHOWMAXIMIZED, SWP_FRAMECHANGED, SWP_HIDEWINDOW,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPlacement,
        SetWindowPos, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED, WS_MAXIMIZE, WS_MINIMIZE,
    };

    let work_dir = SmokeWorkDir::new("window-placement");

    let wait_for_opened_hwnd = |session: &mut VetraSession| -> HWND {
        let pid = session.pid();
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            assert!(
                session.is_running(),
                "vetra exited early while waiting for GPUI window"
            );
            if session.stdout().contains("GPUI window opened") {
                let candidate = find_live_gpui_window_hwnd(pid);
                if !candidate.is_null() {
                    return candidate;
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        panic!("timed out waiting for GPUI window to open");
    };

    let read_normal_frame_insets = |hwnd: HWND| -> (i32, i32, i32, i32) {
        unsafe {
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
            let _ = GetWindowRect(hwnd, &mut win_rc);
            let _ = GetClientRect(hwnd, &mut client_rc);
            let border_w =
                ((win_rc.right - win_rc.left) - (client_rc.right - client_rc.left)).max(0);
            let border_h =
                ((win_rc.bottom - win_rc.top) - (client_rc.bottom - client_rc.top)).max(0);
            let left_off = border_w / 2;
            let top_off = border_h / 2;
            let right_off = border_w - left_off;
            let bottom_off = border_h - top_off;
            (left_off, top_off, right_off, bottom_off)
        }
    };

    let read_normal_client_rect =
        |hwnd: HWND, frame_insets: (i32, i32, i32, i32)| -> ((i32, i32, i32, i32), u32) {
            unsafe {
                let (left_off, top_off, right_off, bottom_off) = frame_insets;
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                let _ = GetWindowPlacement(hwnd, &mut wp);
                let nr = wp.rcNormalPosition;
                (
                    (
                        nr.left + left_off,
                        nr.top + top_off,
                        nr.right - right_off,
                        nr.bottom - bottom_off,
                    ),
                    wp.showCmd,
                )
            }
        };

    // --- Launch 1: move & resize window, then close via WM_CLOSE ---
    let persist_env = [("VETRA_TEST_PERSIST_WINDOW", "1")];
    let mut session1 = VetraSession::spawn_with(&work_dir, "stub", "1", &[], &persist_env);
    let hwnd1 = wait_for_opened_hwnd(&mut session1);
    std::thread::sleep(Duration::from_millis(120));

    // Move & resize to a distinct outer rect while keeping window hidden (`SWP_HIDEWINDOW | SWP_NOACTIVATE`).
    unsafe {
        let _ = SetWindowPos(
            hwnd1,
            HWND_BOTTOM,
            180,
            140,
            1040,
            700,
            SWP_NOACTIVATE | SWP_HIDEWINDOW,
        );
    }
    std::thread::sleep(Duration::from_millis(120));
    let normal_insets_1 = read_normal_frame_insets(hwnd1);
    let (expected_client_1, _) = read_normal_client_rect(hwnd1, normal_insets_1);
    let expected_w_1 = expected_client_1.2 - expected_client_1.0;
    let expected_h_1 = expected_client_1.3 - expected_client_1.1;

    let clean1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();
    let session1_raw = work_dir.read_profile("session.cfg");

    // --- Launch 2: verify restored bounds match Launch 1, then maximize and close ---
    let mut session2 = VetraSession::spawn_with(&work_dir, "stub", "2", &[], &persist_env);
    let hwnd2 = wait_for_opened_hwnd(&mut session2);
    std::thread::sleep(Duration::from_millis(120));

    let (restored_client_2, _) = read_normal_client_rect(hwnd2, read_normal_frame_insets(hwnd2));
    let restored_w_2 = restored_client_2.2 - restored_client_2.0;
    let restored_h_2 = restored_client_2.3 - restored_client_2.1;

    // Mark window maximized while staying hidden, then close immediately.
    unsafe {
        let style = GetWindowLongPtrW(hwnd2, GWL_STYLE);
        let _ = SetWindowLongPtrW(hwnd2, GWL_STYLE, style | (WS_MAXIMIZE as isize));
        let _ = SetWindowPos(
            hwnd2,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE,
        );
    }
    let clean2 = session2.close_gracefully(hwnd2, Duration::from_secs(6));
    let (stdout2, stderr2) = session2.finish_and_read_logs();
    let session2_raw = work_dir.read_profile("session.cfg");

    // --- Launch 3: disable `restore_previous_tabs = false` and verify window bounds + maximized state STILL restore ---
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = false\n",
    );

    let mut session3 = VetraSession::spawn_with(&work_dir, "stub", "3", &[], &persist_env);
    let hwnd3 = wait_for_opened_hwnd(&mut session3);
    std::thread::sleep(Duration::from_millis(120));

    // Reuse Launch 1's windowed frame insets: maximized frameless windows include an extra
    // top resize-frame adjustment in `WM_NCCALCSIZE` that does not apply to `rcNormalPosition`.
    let (restored_client_3, show_cmd_3) = read_normal_client_rect(hwnd3, normal_insets_1);
    let restored_w_3 = restored_client_3.2 - restored_client_3.0;
    let restored_h_3 = restored_client_3.3 - restored_client_3.1;
    let style_3 = unsafe { GetWindowLongPtrW(hwnd3, GWL_STYLE) };
    let is_maximized_3 =
        (style_3 & (WS_MAXIMIZE as isize)) != 0 || show_cmd_3 == SW_SHOWMAXIMIZED as u32;
    // Minimize the maximized window while keeping it hidden, then close.
    unsafe {
        let base_style = GetWindowLongPtrW(hwnd3, GWL_STYLE) & !(WS_MAXIMIZE as isize);
        let _ = SetWindowLongPtrW(hwnd3, GWL_STYLE, base_style | (WS_MINIMIZE as isize));
        let _ = SetWindowPos(
            hwnd3,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE,
        );
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(hwnd3, &mut wp) != 0 {
            wp.flags = WPF_RESTORETOMAXIMIZED;
            wp.showCmd = SW_HIDE as u32;
            let _ = SetWindowPlacement(hwnd3, &wp);
        }
    }
    let clean3 = session3.close_gracefully(hwnd3, Duration::from_secs(6));
    let (stdout3, stderr3) = session3.finish_and_read_logs();
    let session3_raw = work_dir.read_profile("session.cfg");

    // --- Launch 4: verify minimized state and restore-to-maximized flag are restored ---
    let mut session4 = VetraSession::spawn_with(&work_dir, "stub", "4", &[], &persist_env);
    let hwnd4 = wait_for_opened_hwnd(&mut session4);
    std::thread::sleep(Duration::from_millis(120));

    let is_minimized_4 = unsafe { IsIconic(hwnd4) != 0 };
    let mut wp4: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    wp4.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    let wp4_ok = unsafe { GetWindowPlacement(hwnd4, &mut wp4) != 0 };
    let restore_to_max_4 = wp4_ok && (wp4.flags & WPF_RESTORETOMAXIMIZED) != 0;
    let clean4 = session4.close_gracefully(hwnd4, Duration::from_secs(6));
    let (stdout4, stderr4) = session4.finish_and_read_logs();

    assert!(
        clean1 && clean2 && clean3 && clean4,
        "expected clean close across all 4 launches ({clean1}, {clean2}, {clean3}, {clean4})\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}\nSTDOUT3:\n{stdout3}\nSTDERR3:\n{stderr3}\nSTDOUT4:\n{stdout4}\nSTDERR4:\n{stderr4}"
    );
    assert!(
        session1_raw.contains("window_width =")
            && session1_raw.contains("window_maximized = false")
            && !session1_raw.contains("window_minimized"),
        "expected session.cfg after launch 1 close to contain saved window geometry, got:\n{session1_raw}"
    );
    assert!(
        (restored_client_2.0 - expected_client_1.0).abs() <= 2
            && (restored_client_2.1 - expected_client_1.1).abs() <= 2
            && (restored_w_2 - expected_w_1).abs() <= 2
            && (restored_h_2 - expected_h_1).abs() <= 2,
        "expected launch 2 to restore saved client rect {expected_client_1:?} ({expected_w_1}x{expected_h_1}), got {restored_client_2:?} ({restored_w_2}x{restored_h_2})\nSESSION1:\n{session1_raw}"
    );
    assert!(
        session2_raw.contains("window_maximized = true"),
        "expected session.cfg after launch 2 close to record window_maximized = true, got:\n{session2_raw}"
    );
    assert!(
        is_maximized_3
            && (restored_w_3 - expected_w_1).abs() <= 2
            && (restored_h_3 - expected_h_1).abs() <= 2,
        "expected launch 3 (with restore_previous_tabs=false) to still restore maximized state ({is_maximized_3}) and pre-maximize size ({restored_w_3}x{restored_h_3} vs {expected_w_1}x{expected_h_1})\nSESSION2:\n{session2_raw}"
    );
    assert!(
        session3_raw.contains("window_minimized = true")
            && session3_raw.contains("window_maximized = true"),
        "expected session.cfg after launch 3 close to record window_minimized = true and window_maximized = true, got:\n{session3_raw}"
    );
    assert!(
        is_minimized_4 && restore_to_max_4,
        "expected launch 4 to restore minimized ({is_minimized_4}) and WPF_RESTORETOMAXIMIZED ({restore_to_max_4})\nSESSION3:\n{session3_raw}"
    );
}

#[test]
fn tab_bar_shrinks_scrolls_and_renders_width_sliders_with_many_tabs() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("tab-overflow");
    let mut session = VetraSession::spawn(&work_dir, "stub");

    // Freshly relinked 80+ MB debug `vetra.exe` can spend ~10.5s in cold Windows Defender PE scan
    // before `main()` starts (~0.4s after `main()` to open the GPUI window).
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(20)),
        "expected GPUI window to open"
    );

    let seeded_settings = work_dir.read_profile("settings.cfg");
    assert!(
        seeded_settings.contains("tab_min_width = 80")
            && seeded_settings.contains("tab_max_width = 240"),
        "expected seeded settings.cfg to contain default tab min/max widths, got:\n{seeded_settings}"
    );

    // Open 24 tabs + `vetra://settings`, jump to tab 0, jump back to settings, and close a tab
    // to exercise shrinking, overflow scroll buttons, auto-reveal scroll, and settings sliders.
    work_dir.write_profile(
        "init.js",
        r#"
for (let i = 0; i < 22; i++) {
    vetra.tabs.open("https://example.com/page-" + i);
}
vetra.tabs.open("vetra://settings");
vetra.tabs.activate(0);
vetra.tabs.activate(23);
vetra.log("smoke-overflow-tabs-ready");
"#,
    );
    assert!(
        session.wait_for_log("smoke-overflow-tabs-ready", Duration::from_secs(5)),
        "expected init.js overflow burst to complete"
    );

    // Hot-reload `settings.cfg` into `tab_min_width = auto`..160px mode and widen `.tab` padding in
    // `theme.css` while 24 tabs and `vetra://settings` are mounted to verify live adaptive floor
    // clamping + `Авто` slider readout without panics or borrow conflicts.
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = true\ntab_min_width = auto\ntab_max_width = 160\n",
    );
    let seeded_theme = work_dir.read_profile("theme.css");
    assert!(
        seeded_theme.starts_with("/* Vetra user theme overrides"),
        "expected overrides-only user theme template on startup"
    );
    work_dir.write_profile(
        "theme.css",
        ".tab {\n    padding: 5px 16px 5px 16px;\n    gap: 8px;\n}\n",
    );

    let reloaded = session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4));
    let theme_reloaded = session.wait_for_log("Hot-reloaded theme.css", Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(250));
    assert!(
        session.is_running(),
        "vetra exited unexpectedly after compact tab width settle"
    );

    // Close 19 tabs so the strip exits overflow and animates scroll buttons smoothly back to 0px.
    work_dir.write_profile(
        "init.js",
        r#"
for (let i = 0; i < 19; i++) {
    vetra.tabs.closeActive();
}
vetra.log("smoke-overflow-collapsed-back");
"#,
    );

    let collapsed_back =
        session.wait_for_log("smoke-overflow-collapsed-back", Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(240));
    assert!(
        session.is_running(),
        "vetra exited unexpectedly after scroll-button exit animation"
    );

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        reloaded && theme_reloaded && collapsed_back,
        "expected settings.cfg + theme.css hot-reload and overflow exit (settings={reloaded}, theme={theme_reloaded}, collapsed={collapsed_back})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("tab overflow smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn toolbar_customize_mode_keeps_cef_viewport_stationary() {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsWindow, PostMessageW, WM_PAINT,
    };

    fn child_rect_in_parent(
        parent: windows_sys::Win32::Foundation::HWND,
        child: windows_sys::Win32::Foundation::HWND,
    ) -> Option<(i32, i32, i32, i32)> {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            if GetWindowRect(child, &mut rc) == 0 {
                return None;
            }
            let mut pt = POINT {
                x: rc.left,
                y: rc.top,
            };
            if ScreenToClient(parent, &mut pt) == 0 {
                return None;
            }
            Some((pt.x, pt.y, rc.right - rc.left, rc.bottom - rc.top))
        }
    }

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
        "expected initial GPUI window and live CEF child HWND"
    );

    for _ in 0..4 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(40));
    }
    let rect_before = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("initial CEF rect");
    let menu_btn_y = (rect_before.1 - 20).max(40);

    // 1. Right-click `#nav-menu` to open `ToolbarContextMenuView` and click item 1 ("Customize toolbar").
    post_right_click(gpui_hwnd, 24, menu_btn_y);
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
    let mut rect_during = rect_before;
    if !ctx_menu_hwnd.is_null() {
        click_popup_menu_item(&work_dir, ctx_menu_hwnd, "toolbar-menu-customize");
        let palette_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < palette_deadline {
            unsafe {
                if IsWindow(ctx_menu_hwnd) != 0 {
                    let _ = PostMessageW(ctx_menu_hwnd, WM_PAINT, 0, 0);
                }
            }
            pump_window_paint(gpui_hwnd);
            for cand in find_all_gpui_window_hwnds(pid) {
                if cand != gpui_hwnd
                    && unsafe {
                        windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(cand) != 0
                    }
                {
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
        for _ in 0..5 {
            pump_window_paint(gpui_hwnd);
            std::thread::sleep(Duration::from_millis(35));
        }
        rect_during = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("customize CEF rect");
    }

    // 2. Click "Done" at the bottom-right of `CustomizeToolbarBarView` to exit customize mode.
    let entered_customize = !palette_hwnd.is_null();
    let mut exited_customize = false;
    let mut rect_after = rect_during;
    let mut palette_diag = String::new();
    if entered_customize {
        let vis_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < vis_deadline
            && unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(palette_hwnd) == 0
            }
        {
            pump_window_paint(gpui_hwnd);
            std::thread::sleep(Duration::from_millis(20));
        }
        let (pw, ph) = client_dims(palette_hwnd);
        let pal_scale = (pw as f32 / 468.0).max(0.5);
        let click_x = (pw - (34.0 * pal_scale).round() as i32).max(16);
        let click_y = (ph - (28.0 * pal_scale).round() as i32).max(16);
        let vis = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(palette_hwnd) != 0
        };
        palette_diag = format!(
            "pw={pw} ph={ph} pal_scale={pal_scale:.2} click=({click_x},{click_y}) vis={vis}"
        );
        pump_window_paint(palette_hwnd);
        post_left_click(palette_hwnd, click_x, click_y);
        let close_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < close_deadline {
            unsafe {
                if IsWindow(palette_hwnd) != 0 {
                    let _ = PostMessageW(palette_hwnd, WM_PAINT, 0, 0);
                }
            }
            pump_window_paint(gpui_hwnd);
            if unsafe { IsWindow(palette_hwnd) == 0 } {
                exited_customize = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        for _ in 0..5 {
            pump_window_paint(gpui_hwnd);
            std::thread::sleep(Duration::from_millis(35));
        }
        rect_after = child_rect_in_parent(gpui_hwnd, cef_hwnd).expect("post-customize CEF rect");
    }

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        !ctx_menu_hwnd.is_null() && entered_customize,
        "expected right-click toolbar menu to enter customize mode\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_customize,
        "expected 'Done customizing' to exit customize mode ({palette_diag})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        rect_during, rect_before,
        "entering toolbar customize mode shifted/resized CEF viewport (before={rect_before:?}, during={rect_during:?})"
    );
    assert_eq!(
        rect_after, rect_before,
        "exiting toolbar customize mode shifted/resized CEF viewport (before={rect_before:?}, after={rect_after:?})"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn toolbar_widget_popover_close_button_dismisses_popover() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, PostMessageW, WM_PAINT,
    };

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("widget-popover-close");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nurl_bar_items = menu, reload, back, forward, address_bar\n",
    );
    work_dir.seed_blank_session();

    // Pure chrome/popup interaction: run on the lightweight stub engine instead of booting Chromium.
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
    let scale = (win_w as f32 / 1280.0).max(0.5);
    let menu_btn_x = (24.0 * scale).round() as i32;
    let menu_btn_y = (54.0 * scale).round() as i32;

    // 1. Right-click `#nav-menu` and enter customize mode.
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
        click_popup_menu_item(&work_dir, ctx_menu_hwnd, "toolbar-menu-customize");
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

    let mut popover_hwnd = std::ptr::null_mut();
    let mut popover_closed = false;
    let mut palette_still_open = false;
    let mut diag = String::new();
    if !palette_hwnd.is_null() {
        for _ in 0..5 {
            pump_window_paint(gpui_hwnd);
            std::thread::sleep(Duration::from_millis(35));
        }

        // 2. Entering customize mode from `#nav-menu`'s context menu auto-opens its widget popover.
        let popover_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < popover_deadline {
            pump_window_paint(gpui_hwnd);
            for cand in find_all_gpui_window_hwnds(pid) {
                if cand != gpui_hwnd
                    && cand != palette_hwnd
                    && cand != ctx_menu_hwnd
                    && unsafe { IsWindowVisible(cand) != 0 }
                {
                    let (mw, _mh) = client_dims(cand);
                    if (180..=420).contains(&mw) {
                        popover_hwnd = cand;
                        break;
                    }
                }
            }
            if !popover_hwnd.is_null() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if popover_hwnd.is_null() {
            let cands: Vec<String> = find_all_gpui_window_hwnds(pid)
                .into_iter()
                .map(|h| {
                    let (w, ht) = client_dims(h);
                    let vis = unsafe { IsWindowVisible(h) != 0 };
                    format!("{h:?}:({w}x{ht},vis={vis})")
                })
                .collect();
            diag = format!("gpui={gpui_hwnd:?} palette={palette_hwnd:?} cands={cands:?}");
        }

        // 3. Click the top-right close button (`22x22` inside `8px` padding) on the header row.
        if !popover_hwnd.is_null() {
            for _ in 0..4 {
                pump_window_paint(popover_hwnd);
                pump_window_paint(gpui_hwnd);
                std::thread::sleep(Duration::from_millis(35));
            }
            let (pw, ph) = client_dims(popover_hwnd);
            let pop_scale = (pw as f32 / 232.0).max(0.5);
            let close_x = (pw - (19.0 * pop_scale).round() as i32).max(12);
            let close_y = (19.0 * pop_scale).round() as i32;
            diag = format!("pw={pw} ph={ph} pop_scale={pop_scale:.2} click=({close_x},{close_y})");
            post_left_click(popover_hwnd, close_x, close_y);
            let close_deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < close_deadline {
                unsafe {
                    if IsWindow(popover_hwnd) != 0 {
                        let _ = PostMessageW(popover_hwnd, WM_PAINT, 0, 0);
                    }
                }
                pump_window_paint(gpui_hwnd);
                if unsafe { IsWindow(popover_hwnd) == 0 } {
                    popover_closed = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            palette_still_open = unsafe { IsWindow(palette_hwnd) != 0 };
        }
    }

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        !ctx_menu_hwnd.is_null() && !palette_hwnd.is_null(),
        "expected customize mode to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !popover_hwnd.is_null(),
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
#[test]
fn reopen_closed_tab_shortcut_restores_closed_tab_in_stub() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F9;
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("reopen-closed-stub");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nshortcut.reopen_closed_tab = Ctrl+Shift+T | F9\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "expected GPUI window to open on stub engine"
    );
    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    pump_window_paint(gpui_hwnd);

    // 1. Open `vetra://about`, confirm title updates to "About • Vetra".
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://about\");\nvetra.log(\"smoke-opened-about\");\n",
    );
    assert!(session.wait_for_log("smoke-opened-about", Duration::from_secs(4)));
    let opened_deadline = Instant::now() + Duration::from_secs(4);
    let mut saw_about = false;
    while Instant::now() < opened_deadline {
        pump_window_paint(gpui_hwnd);
        if read_window_title(gpui_hwnd).contains("About") {
            saw_about = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    // 2. Close the active `vetra://about` tab.
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.closeActive();\nvetra.log(\"smoke-closed-about\");\n",
    );
    assert!(session.wait_for_log("smoke-closed-about", Duration::from_secs(4)));
    let closed_deadline = Instant::now() + Duration::from_secs(4);
    let mut closed_about = false;
    while Instant::now() < closed_deadline {
        pump_window_paint(gpui_hwnd);
        if !read_window_title(gpui_hwnd).contains("About") {
            closed_about = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    // 3. Press F9 (bound to `reopen_closed_tab`) and verify `vetra://about` is restored.
    unsafe {
        let _ = PostMessageW(gpui_hwnd, WM_KEYDOWN, VK_F9 as usize, 0x0043_0001);
        let _ = PostMessageW(gpui_hwnd, WM_KEYUP, VK_F9 as usize, 0xC043_0001u32 as isize);
    }
    let reopen_deadline = Instant::now() + Duration::from_secs(4);
    let mut reopened_about = false;
    while Instant::now() < reopen_deadline {
        pump_window_paint(gpui_hwnd);
        if read_window_title(gpui_hwnd).contains("About") {
            reopened_about = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        saw_about && closed_about && reopened_about,
        "expected reopen_closed_tab shortcut to restore vetra://about (saw={saw_about}, closed={closed_about}, reopened={reopened_about})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("reopen closed tab smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn paints_background_browser_window_without_waiting_for_foreground_tab_loads() {
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use windows_sys::Win32::Graphics::Gdi::{RDW_INTERNALPAINT, RDW_INVALIDATE, RedrawWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SetWindowPos};

    let _live_guard = lock_live_smoke();

    // Hold subresource connections open until the test finishes so all 4 web tabs in Window 1
    // stay `is_loading = true` throughout the assertion window.
    let hold_listener = TcpListener::bind("127.0.0.1:0").expect("bind slow subresource listener");
    hold_listener
        .set_nonblocking(true)
        .expect("set hold listener nonblocking");
    let hold_port = hold_listener.local_addr().expect("hold addr").port();
    let held_streams: Arc<Mutex<Vec<std::net::TcpStream>>> = Arc::new(Mutex::new(Vec::new()));
    let held_for_thread = held_streams.clone();
    let stop_hold = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_hold_for_thread = stop_hold.clone();
    let hold_thread = std::thread::spawn(move || {
        while !stop_hold_for_thread.load(std::sync::atomic::Ordering::Acquire) {
            match hold_listener.accept() {
                Ok((stream, _)) => {
                    held_for_thread.lock().expect("held lock").push(stream);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let mut server = LocalHttpServer::start(move |target| {
        if target.starts_with("/busy") {
            let html = format!(
                r#"<!doctype html><html><head><title>BusyLoad</title></head><body>
<img src="http://127.0.0.1:{hold_port}/hang.png">
<script>
let n = 0;
function churn() {{
  for (let i = 0; i < 6; i++) {{
    n++;
    document.title = "BusyLoad " + n;
    fetch("/ping?n=" + n).catch(() => {{}});
  }}
  setTimeout(churn, 0);
}}
churn();
</script></body></html>"#
            );
            ("200 OK", "text/html; charset=utf-8", html.into_bytes())
        } else {
            ("200 OK", "text/plain", b"ok".to_vec())
        }
    });

    let work_dir = SmokeWorkDir::new("bg-window-paint-under-load");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\n",
    );
    let u1 = server.url("/busy?1");
    let u2 = server.url("/busy?2");
    let u3 = server.url("/busy?3");
    let u4 = server.url("/busy?4");
    work_dir.write_profile(
        "session.cfg",
        format!(
            "[window]\nwindow_x = 120\nwindow_y = 80\nwindow_width = 1280\nwindow_height = 820\nwindow_maximized = false\nwindow_z_order = 0\nactive_index = 0\ntab = 0\t{u1}\tBusy 1\ntab = 0\t{u2}\tBusy 2\ntab = 0\t{u3}\tBusy 3\ntab = 0\t{u4}\tBusy 4\n\n[window]\nwindow_x = 160\nwindow_y = 120\nwindow_width = 1100\nwindow_height = 760\nwindow_maximized = false\nwindow_minimized = true\nwindow_z_order = 2\nactive_index = 0\ntab = 0\tvetra://settings\tSettings\n\n[window]\nwindow_x = 140\nwindow_y = 100\nwindow_width = 1280\nwindow_height = 820\nwindow_maximized = true\nwindow_z_order = 1\nactive_index = 0\ntab = 0\tvetra://newtab\tNew Tab\n"
        ),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let wait_deadline = Instant::now() + Duration::from_secs(20);
    let mut all_three_opened = false;
    while Instant::now() < wait_deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely while opening 3 restored windows"
        );
        if work_dir
            .read_profile("vetra.log")
            .contains("GPUI window opened host_id=EngineHostId(3)")
        {
            all_three_opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        all_three_opened,
        "expected all 3 restored GPUI windows to open\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );

    let mut hwnd1 = std::ptr::null_mut();
    let mut hwnd3 = std::ptr::null_mut();
    let find_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < find_deadline {
        for cand in find_all_gpui_window_hwnds(pid) {
            let title = read_window_title(cand);
            if title.starts_with("Busy") {
                hwnd1 = cand;
            } else if title == "New Tab • Vetra" {
                hwnd3 = cand;
            }
        }
        if !hwnd1.is_null() && !hwnd3.is_null() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        !hwnd1.is_null() && !hwnd3.is_null(),
        "expected to locate Window 1 (Busy*) and Window 3 (New Tab • Vetra)"
    );

    // Wait until at least one `/hang.png` request is held open so Window 1 is actively loading.
    let load_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < load_deadline {
        if !held_streams.lock().expect("held lock").is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !held_streams.lock().expect("held lock").is_empty(),
        "expected Window 1 tabs to hold in-flight /hang.png loads"
    );

    // Stack `hwnd3` beneath `hwnd1` and resize `hwnd3` to 1640x980 WITHOUT calling
    // `SendMessageW(WM_PAINT)` or `RedrawWindow` on `hwnd3` from the test — Vetra's own event loop
    // must observe the bounds change and paint `hwnd3` while `hwnd1` is continuously loading and
    // invalidating on top in Z-order.
    let swp_ok = unsafe { SetWindowPos(hwnd3, hwnd1, -29_000, -29_000, 1640, 980, SWP_NOACTIVATE) };

    let mut painted_resized_while_loading = false;
    let paint_deadline = Instant::now() + Duration::from_millis(600);
    while Instant::now() < paint_deadline {
        unsafe {
            let _ = RedrawWindow(
                hwnd1,
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE | RDW_INTERNALPAINT,
            );
        }
        let out = work_dir.read_profile("vetra.log");
        let host3_resized = out.lines().any(|line| {
            line.contains("host_id=EngineHostId(3) viewport=ViewportRect")
                && (line.contains("width: 1624")
                    || line.contains("width: 1640")
                    || line.contains("width: 16"))
        });
        if host3_resized {
            painted_resized_while_loading = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    stop_hold.store(true, std::sync::atomic::Ordering::Release);
    held_streams.lock().expect("held lock").clear();
    let _ = hold_thread.join();
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        painted_resized_while_loading,
        "expected background Window 3 (below Window 1 in Z-order) to receive WM_PAINT and update its viewport within 600ms while Window 1's 4 tabs are still loading (swp_ok={swp_ok})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs(
        "background window paint under load smoke test",
        &stdout,
        &stderr,
    );
}

#[cfg(target_os = "windows")]
#[test]
fn restores_multi_window_newtab_address_focus_while_sibling_web_tabs_load() {
    let _live_guard = lock_live_smoke();
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};

    let bg_hits = Arc::new(AtomicUsize::new(0));
    let bg_hits_for_srv = bg_hits.clone();
    let typed_hits = Arc::new(AtomicUsize::new(0));
    let typed_hits_for_srv = typed_hits.clone();

    let mut server = LocalHttpServer::start(move |path| {
        if path.starts_with("/typed?q=") {
            typed_hits_for_srv.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Typed From NewTab</title></head><body><script>window.addEventListener('mousedown',()=>{document.title='WebClicked';});</script>ok</body></html>"
                    .to_vec(),
            )
        } else if path.starts_with("/bg") {
            bg_hits_for_srv.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Bg Web Tab</title></head><body><input id='q' autofocus><script>setTimeout(()=>document.getElementById('q').focus(),15);</script></body></html>"
                    .to_vec(),
            )
        } else {
            ("404 Not Found", "text/plain", b"not found".to_vec())
        }
    });

    let work_dir = SmokeWorkDir::new("multi-win-newtab-focus");
    let mut cfg = vetra_core::AppSettings {
        restore_previous_tabs: true,
        unload_background_tabs_on_startup: false,
        ..Default::default()
    };
    let custom_id = cfg
        .search_engines
        .add_custom(
            &vetra_core::SearchEngineDraft {
                name: "Local Typed".to_string(),
                keyword: "lt".to_string(),
                url_template: format!("{}=%s", server.url("/typed?q")),
            },
            vetra_core::Language::English,
        )
        .expect("add custom search engine");
    assert!(cfg.search_engines.set_default(&custom_id));
    work_dir.write_profile("settings.cfg", cfg.serialize());

    // Window 1 (`window_z_order = 1`, background window) loads two live `<input autofocus>` web tabs;
    // Window 2 (`window_z_order = 0`, top window) loads a background `<input autofocus>` web tab
    // alongside an active `vetra://newtab`.
    let bg1 = server.url("/bg?1");
    let bg2 = server.url("/bg?2");
    let bg3 = server.url("/bg?3");
    work_dir.write_profile(
        "session.cfg",
        format!(
            "[window]\nwindow_x = 328\nwindow_y = 339\nwindow_width = 960\nwindow_height = 640\nwindow_maximized = false\nwindow_z_order = 1\nactive_index = 0\ntab = 0\t{bg1}\tBg 1\ntab = 0\t{bg2}\tBg 2\n\n[window]\nwindow_x = 281\nwindow_y = 98\nwindow_width = 960\nwindow_height = 640\nwindow_maximized = false\nwindow_z_order = 0\nactive_index = 1\ntab = 0\t{bg3}\tBg 3\ntab = 0\tvetra://newtab\tNew Tab\n"
        ),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let mut newtab_hwnd = std::ptr::null_mut();
    let ready_deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < ready_deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely during multi-window startup"
        );
        for cand in find_all_gpui_window_hwnds(pid) {
            if read_window_title(cand) == "New Tab • Vetra" {
                newtab_hwnd = cand;
            }
        }
        if !newtab_hwnd.is_null() && bg_hits.load(Ordering::Acquire) >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        !newtab_hwnd.is_null() && bg_hits.load(Ordering::Acquire) >= 3,
        "expected both restored windows and all 3 live web tabs to load (newtab_hwnd={newtab_hwnd:?}, bg_hits={})\nLOG:\n{}",
        bg_hits.load(Ordering::Acquire),
        work_dir.read_profile("vetra.log")
    );

    // Give CEF navigation commits and delayed JS `.focus()` a settle beat, locate the hidden
    // background CEF child HWND inside `newtab_hwnd`, and post `'7'` + `Enter` directly to that
    // CEF child HWND (modeling Win32 delivering keystrokes when Chromium's child widget grabbed
    // thread `GetFocus()` while `vetra://newtab`'s address bar cursor is blinking).
    std::thread::sleep(Duration::from_millis(180));
    pump_window_paint(newtab_hwnd);

    fn find_any_cef_child_hwnd(
        parent_hwnd: windows_sys::Win32::Foundation::HWND,
    ) -> windows_sys::Win32::Foundation::HWND {
        use crate::common::is_chrome_widget_win_class;
        use windows_sys::Win32::Foundation::{HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW};
        use windows_sys::core::BOOL;

        struct ChildSearch {
            render_hwnd: HWND,
            widget_hwnd: HWND,
        }

        unsafe extern "system" fn enum_any_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = unsafe { &mut *(lparam as *mut ChildSearch) };
            let mut buf = [0u16; 64];
            let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if len > 0 {
                let class_name = String::from_utf16_lossy(&buf[..len as usize]);
                if class_name == "Chrome_RenderWidgetHostHWND" {
                    ctx.render_hwnd = hwnd;
                    return 0;
                }
                if is_chrome_widget_win_class(&class_name) && ctx.widget_hwnd.is_null() {
                    ctx.widget_hwnd = hwnd;
                }
            }
            1
        }

        let mut ctx = ChildSearch {
            render_hwnd: std::ptr::null_mut(),
            widget_hwnd: std::ptr::null_mut(),
        };
        unsafe {
            let _ = EnumChildWindows(
                parent_hwnd,
                Some(enum_any_child),
                &mut ctx as *mut ChildSearch as isize,
            );
        }
        if !ctx.render_hwnd.is_null() {
            ctx.render_hwnd
        } else {
            ctx.widget_hwnd
        }
    }

    let mut hidden_cef_child = std::ptr::null_mut();
    let child_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < child_deadline {
        hidden_cef_child = find_any_cef_child_hwnd(newtab_hwnd);
        if !hidden_cef_child.is_null() {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    fn has_disabled_ancestor_within(
        mut hwnd: windows_sys::Win32::Foundation::HWND,
        stop_root: windows_sys::Win32::Foundation::HWND,
    ) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetParent;
        while !hwnd.is_null() && hwnd != stop_root {
            if unsafe { IsWindowEnabled(hwnd) } == 0 {
                return true;
            }
            hwnd = unsafe { GetParent(hwnd) };
        }
        false
    }

    assert!(
        !hidden_cef_child.is_null(),
        "expected hidden background CEF child HWND inside newtab_hwnd"
    );
    assert!(
        has_disabled_ancestor_within(hidden_cef_child, newtab_hwnd),
        "hidden background CEF child HWND (or its CefBrowserWindow host) must be disabled (WS_DISABLED) so Chromium SetFocus cannot activate an inactive parent window"
    );

    const VK_7: usize = 0x37;
    const VK_RETURN: usize = 0x0D;
    unsafe {
        let _ = PostMessageW(hidden_cef_child, WM_KEYDOWN, VK_7, 0x0008_0001);
        let _ = PostMessageW(hidden_cef_child, WM_KEYUP, VK_7, 0xC008_0001u32 as isize);
        let _ = PostMessageW(hidden_cef_child, WM_KEYDOWN, VK_RETURN, 0x001C_0001);
        let _ = PostMessageW(
            hidden_cef_child,
            WM_KEYUP,
            VK_RETURN,
            0xC01C_0001u32 as isize,
        );
    }

    let mut typed_without_click = false;
    let type_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < type_deadline {
        pump_window_paint(newtab_hwnd);
        if typed_hits.load(Ordering::Acquire) >= 1
            && read_window_title(newtab_hwnd) == "Typed From NewTab • Vetra"
        {
            typed_without_click = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    // Verify reverse handoff too: press `F6` (`FocusAddressBar`) so GPUI chrome claims focus
    // (`chrome_claims_focus = true`), confirm a stray key sent to `live_cef` goes to the address
    // bar instead of the web `<input>`, then click inside `live_cef` and confirm `WebViewFocused`
    // releases focus back to the web `<input>`.
    let mut web_input_after_click = false;
    if typed_without_click {
        let mut live_cef = std::ptr::null_mut();
        let live_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < live_deadline {
            live_cef = find_cef_widget_child_hwnd(newtab_hwnd);
            if !live_cef.is_null() {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        assert!(
            !live_cef.is_null(),
            "expected visible live CEF child HWND after navigating from New Tab"
        );
        assert!(
            !has_disabled_ancestor_within(live_cef, newtab_hwnd),
            "visible active CEF child HWND and its CefBrowserWindow host must be enabled after showing"
        );

        const VK_F6: usize = 0x75;
        const VK_9: usize = 0x39;
        unsafe {
            let _ = PostMessageW(newtab_hwnd, WM_KEYDOWN, VK_F6, 0x0040_0001);
            let _ = PostMessageW(newtab_hwnd, WM_KEYUP, VK_F6, 0xC040_0001u32 as isize);
        }
        std::thread::sleep(Duration::from_millis(120));
        pump_window_paint(newtab_hwnd);

        // While address bar is focused via F6, a key targeting `live_cef` must go to the address
        // bar (`Typed From NewTab` title unchanged) instead of firing DOM `keydown` on the page.
        unsafe {
            let _ = PostMessageW(live_cef, WM_KEYDOWN, VK_9, 0x000A_0001);
            let _ = PostMessageW(live_cef, WM_KEYUP, VK_9, 0xC00A_0001u32 as isize);
        }
        std::thread::sleep(Duration::from_millis(100));
        pump_window_paint(newtab_hwnd);
        assert_eq!(read_window_title(newtab_hwnd), "Typed From NewTab • Vetra");

        // Clicking inside `live_cef` delivers `mousedown` to the page AND emits `WebViewFocused`,
        // blurring the address bar so subsequent keys on `live_cef` or `newtab_hwnd` are no longer
        // captured as `field="address"` text input.
        post_left_click(live_cef, 40, 24);
        let click_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < click_deadline {
            pump_window_paint(newtab_hwnd);
            if read_window_title(newtab_hwnd) == "WebClicked • Vetra" {
                web_input_after_click = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }

        const VK_A: usize = 0x41;
        unsafe {
            let _ = PostMessageW(live_cef, WM_KEYDOWN, VK_A, 0x001E_0001);
            let _ = PostMessageW(live_cef, WM_KEYUP, VK_A, 0xC01E_0001u32 as isize);
            let _ = PostMessageW(newtab_hwnd, WM_KEYDOWN, VK_A, 0x001E_0001);
            let _ = PostMessageW(newtab_hwnd, WM_KEYUP, VK_A, 0xC01E_0001u32 as isize);
        }
        std::thread::sleep(Duration::from_millis(120));
        pump_window_paint(newtab_hwnd);
    }

    server.stop();
    let plain_log = work_dir.read_profile("vetra.log");
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        typed_without_click,
        "expected typing directly into top restored New Tab window (without clicking address bar) to submit search while sibling CEF tabs loaded (typed_hits={})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        typed_hits.load(Ordering::Acquire),
    );
    assert!(
        web_input_after_click,
        "expected clicking inside active web page to reach page and blur address bar\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        plain_log.contains("field=\"address\" key=9")
            && !plain_log.contains("field=\"address\" key=a"),
        "expected key=9 while F6-focused to enter address bar and key=a after clicking webview NOT to enter blurred address bar\nLOG:\n{plain_log}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs(
        "multi-window newtab address focus smoke test",
        &stdout,
        &stderr,
    );
}
