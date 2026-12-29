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
    fn cef_top_offset(
        gpui_hwnd: windows_sys::Win32::Foundation::HWND,
        cef_hwnd: windows_sys::Win32::Foundation::HWND,
    ) -> i32 {
        let parent_rc = window_rect(gpui_hwnd);
        let child_rc = window_rect(cef_hwnd);
        child_rc.top - parent_rc.top
    }

    let _live_guard = lock_live_smoke();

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
fn wait_internal_tab_state(
    session: &VetraSession,
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    marker: Option<&str>,
    want_cef_visible: bool,
    expected_title: &str,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let marker_ok = marker.is_none_or(|m| session.stdout().contains(m));
        let cef_visible = !find_cef_widget_child_hwnd(gpui_hwnd).is_null();
        if marker_ok
            && cef_visible == want_cef_visible
            && read_window_title(gpui_hwnd) == expected_title
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    false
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
    while Instant::now() < ready_deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        if session.stdout().contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            if !find_cef_widget_child_hwnd(parent).is_null() {
                gpui_hwnd = parent;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        !gpui_hwnd.is_null(),
        "expected initial visible CEF child HWND"
    );
    let initial_settings =
        std::fs::read_to_string(work_dir.profile_dir().join("settings.cfg")).ok();
    assert!(
        initial_settings
            .as_deref()
            .is_some_and(|raw| raw.contains("language = en")),
        "expected profile/settings.cfg with 'language = en', got {initial_settings:?}"
    );

    for (js, marker, title) in [
        (
            "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-internal-settings\");\n",
            "smoke-internal-settings",
            "Settings \u{2014} General • Vetra",
        ),
        (
            "vetra.tabs.open(\"vetra://about\");\nvetra.log(\"smoke-internal-about\");\n",
            "smoke-internal-about",
            "About • Vetra",
        ),
        (
            "vetra.tabs.open(\"vetra://credits\");\nvetra.log(\"smoke-internal-credits\");\n",
            "smoke-internal-credits",
            "Licenses • Vetra",
        ),
    ] {
        work_dir.write_profile("init.js", js);
        assert!(
            wait_internal_tab_state(&session, gpui_hwnd, Some(marker), false, title),
            "expected internal tab {marker} to hide CEF HWND and set title to {title:?}"
        );
    }

    work_dir.write_profile("settings.cfg", "language = ru\nauto_hide_tabs = false\n");
    assert!(
        wait_internal_tab_state(&session, gpui_hwnd, None, false, "Лицензии • Vetra"),
        "expected language = ru to retitle active Credits tab"
    );

    for (js, marker, want_cef, title) in [
        (
            "vetra.tabs.activate(2);\nvetra.log(\"smoke-internal-about-ru\");\n",
            "smoke-internal-about-ru",
            false,
            "О программе • Vetra",
        ),
        (
            "vetra.tabs.activate(1);\nvetra.log(\"smoke-internal-settings-ru\");\n",
            "smoke-internal-settings-ru",
            false,
            "Настройки \u{2014} Общие • Vetra",
        ),
        (
            "vetra.tabs.open(\"chrome://credits\");\nvetra.log(\"smoke-internal-chrome-credits\");\n",
            "smoke-internal-chrome-credits",
            true,
            "Credits • Vetra",
        ),
    ] {
        work_dir.write_profile("init.js", js);
        assert!(
            wait_internal_tab_state(&session, gpui_hwnd, Some(marker), want_cef, title),
            "expected {marker} to reach title {title:?} (want_cef={want_cef})"
        );
    }

    let (stdout, stderr) = session.finish_and_read_logs();
    assert_no_fatal_logs("internal tabs smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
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

#[cfg(all(feature = "cef", target_os = "windows"))]
fn primary_monitor_size(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
    };
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = vetra_core::num::usize_to_u32(std::mem::size_of::<MONITORINFO>());
        assert!(
            GetMonitorInfoW(monitor, &raw mut info) != 0,
            "GetMonitorInfoW failed"
        );
        (
            info.rcMonitor.right - info.rcMonitor.left,
            info.rcMonitor.bottom - info.rcMonitor.top,
        )
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_fullscreen_probe_server(
    page_ready: std::sync::Arc<std::sync::atomic::AtomicBool>,
    fs_events: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) -> LocalHttpServer {
    use std::sync::atomic::Ordering;
    LocalHttpServer::start(move |target| {
        if target == "/ready" {
            page_ready.store(true, Ordering::Release);
            ("200 OK", "text/plain", b"ok".to_vec())
        } else if let Some(rest) = target.strip_prefix("/fs-state?") {
            fs_events
                .lock()
                .expect("fs_events lock")
                .push(rest.to_string());
            ("200 OK", "text/plain", b"ok".to_vec())
        } else if let Some(err) = target.strip_prefix("/fs-error?") {
            fs_events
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
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
struct FullscreenHarness<'a> {
    work_dir: &'a SmokeWorkDir,
    session: &'a mut VetraSession,
    pid: u32,
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    monitor_w: i32,
    monitor_h: i32,
    initial_win_w: i32,
    initial_win_h: i32,
    initial_top_offset: i32,
    fs_events: &'a std::sync::Mutex<Vec<String>>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl FullscreenHarness<'_> {
    fn count_events(&self, needle: &str) -> usize {
        self.fs_events
            .lock()
            .expect("fs_events lock")
            .iter()
            .filter(|e| e.as_str() == needle)
            .count()
    }

    fn wait_restored_windowed(&mut self, expected_exits: usize, check_cef_offset: bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && self.session.is_running() {
            let gpui_rc = window_rect(self.gpui_hwnd);
            let win_w = gpui_rc.right - gpui_rc.left;
            let win_h = gpui_rc.bottom - gpui_rc.top;
            if self.count_events("active=false") >= expected_exits
                && win_w == self.initial_win_w
                && win_h == self.initial_win_h
            {
                if !check_cef_offset {
                    return true;
                }
                let live_cef = find_cef_widget_child_hwnd(self.gpui_hwnd);
                if !live_cef.is_null()
                    && (window_rect(live_cef).top - gpui_rc.top) == self.initial_top_offset
                {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    fn enter_fullscreen_and_wait_toast(
        &mut self,
        expected_enters: usize,
    ) -> windows_sys::Win32::Foundation::HWND {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_NOACTIVATE,
        };
        let cef = find_cef_widget_child_hwnd(self.gpui_hwnd);
        post_left_click(cef, 120, 120);
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && self.session.is_running() {
            let (cw, ch) = client_dims(self.gpui_hwnd);
            let cand = find_secondary_gpui_window_hwnd(self.pid, self.gpui_hwnd);
            if self.count_events("active=true") >= expected_enters
                && cw == self.monitor_w
                && ch == self.monitor_h
                && !cand.is_null()
            {
                let (_, th) = client_dims(cand);
                let ex = unsafe { GetWindowLongPtrW(cand, GWL_EXSTYLE) };
                if (ex & vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE)) != 0
                    && (36..=120).contains(&th)
                {
                    return cand;
                }
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        std::ptr::null_mut()
    }

    fn verify_initial_enter_and_dismiss_toast(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, IsWindow, MA_NOACTIVATE, PostMessageW, SendMessageW,
            WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_PAINT, WS_EX_NOACTIVATE,
        };

        let target_hwnd = find_cef_widget_child_hwnd(self.gpui_hwnd);
        post_left_click(target_hwnd, 120, 120);

        let enter_deadline = Instant::now() + Duration::from_secs(5);
        let mut expanded = false;
        let mut toast_hwnd = std::ptr::null_mut();
        let mut toast_client = (0, 0);
        let mut toast_noact = false;
        let mut toast_ma_noact = false;
        while Instant::now() < enter_deadline && self.session.is_running() {
            let gpui_rc = window_rect(self.gpui_hwnd);
            let (cw, ch) = client_dims(self.gpui_hwnd);
            let live_cef = find_cef_widget_child_hwnd(self.gpui_hwnd);
            let cand_toast = find_secondary_gpui_window_hwnd(self.pid, self.gpui_hwnd);
            if !cand_toast.is_null() {
                let cs = client_dims(cand_toast);
                toast_client = cs;
                let ex = unsafe { GetWindowLongPtrW(cand_toast, GWL_EXSTYLE) };
                if (ex & vetra_core::num::u32_to_isize(WS_EX_NOACTIVATE)) != 0
                    && (36..=120).contains(&cs.1)
                {
                    toast_hwnd = cand_toast;
                    toast_noact = true;
                    let ma = unsafe {
                        SendMessageW(
                            cand_toast,
                            WM_MOUSEACTIVATE,
                            self.gpui_hwnd as usize,
                            (vetra_core::num::u32_to_isize(WM_LBUTTONDOWN) << 16) | 1,
                        )
                    };
                    toast_ma_noact = ma == vetra_core::num::u32_to_isize(MA_NOACTIVATE);
                }
            }
            if self.count_events("active=true") >= 1
                && !live_cef.is_null()
                && !toast_hwnd.is_null()
                && toast_noact
            {
                let cef_rc = window_rect(live_cef);
                if cw == self.monitor_w
                    && ch == self.monitor_h
                    && (cef_rc.right - cef_rc.left) == self.monitor_w
                    && (cef_rc.bottom - cef_rc.top) == self.monitor_h
                    && (cef_rc.top - gpui_rc.top) == 0
                {
                    expanded = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }

        assert!(
            expanded,
            "expected GPUI window & CEF viewport to expand to full monitor"
        );
        assert!(
            (200..=1400).contains(&toast_client.0) && (36..=120).contains(&toast_client.1),
            "expected compact fullscreen toast card, got {toast_client:?}"
        );
        assert!(
            toast_noact && toast_ma_noact,
            "expected fullscreen toast WS_EX_NOACTIVATE ({toast_noact}) and MA_NOACTIVATE ({toast_ma_noact})"
        );

        // Click `×` on the fullscreen plaque -> dismisses only the plaque while staying fullscreen.
        let (tw, th) = client_dims(toast_hwnd);
        let scale = (vetra_core::num::i32_to_f32(th) / 40.0).max(0.5);
        let close_x = (tw - vetra_core::num::f32_to_i32((21.0 * scale).round())).max(1);
        pump_window_paint(toast_hwnd);
        post_left_click(toast_hwnd, close_x, (th / 2).max(1));
        let mut dismissed_only_toast = false;
        let dl = Instant::now() + Duration::from_secs(2);
        while Instant::now() < dl {
            unsafe {
                if IsWindow(toast_hwnd) != 0 {
                    let _ = PostMessageW(toast_hwnd, WM_PAINT, 0, 0);
                }
            }
            if find_secondary_gpui_window_hwnd(self.pid, self.gpui_hwnd).is_null() {
                let (cw, ch) = client_dims(self.gpui_hwnd);
                dismissed_only_toast = cw == self.monitor_w
                    && ch == self.monitor_h
                    && self.count_events("active=false") == 0;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            dismissed_only_toast,
            "expected clicking × on fullscreen plaque to dismiss only the plaque while staying fullscreen"
        );
    }

    fn verify_escape_and_toast_exit_link(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
        const VK_ESCAPE: usize = 0x1B;

        // 2. Click page button again -> exits HTML5 fullscreen cleanly.
        post_left_click(find_cef_widget_child_hwnd(self.gpui_hwnd), 120, 120);
        assert!(
            self.wait_restored_windowed(1, true),
            "expected clicking page toggle to exit HTML5 fullscreen and restore windowed size"
        );

        // 3. Re-enter -> click neutral plaque prefix -> press Escape -> exits fullscreen.
        let esc_toast = self.enter_fullscreen_and_wait_toast(2);
        assert!(
            !esc_toast.is_null(),
            "expected fullscreen toast on 2nd enter"
        );
        let (_, th) = client_dims(esc_toast);
        let scale = (vetra_core::num::i32_to_f32(th) / 40.0).max(0.5);
        pump_window_paint(esc_toast);
        post_left_click(
            esc_toast,
            vetra_core::num::f32_to_i32((24.0 * scale).round().max(2.0)),
            (th / 2).max(1),
        );
        std::thread::sleep(Duration::from_millis(60));
        pump_window_paint(esc_toast);
        unsafe {
            let _ = PostMessageW(esc_toast, WM_KEYDOWN, VK_ESCAPE, 0x0001_0001);
            let _ = PostMessageW(
                esc_toast,
                WM_KEYUP,
                VK_ESCAPE,
                vetra_core::num::u32_to_isize(0xC001_0001u32),
            );
        }
        assert!(
            self.wait_restored_windowed(2, true),
            "expected pressing Escape after clicking fullscreen plaque to exit fullscreen"
        );

        // 3b. Re-enter -> click inline "Exit" link on plaque -> exits fullscreen.
        let link_toast = self.enter_fullscreen_and_wait_toast(3);
        assert!(
            !link_toast.is_null(),
            "expected fullscreen toast on 3rd enter"
        );
        let (tw, th) = client_dims(link_toast);
        let scale = (vetra_core::num::i32_to_f32(th) / 40.0).max(0.5);
        let text_w = (vetra_core::num::i32_to_f32(tw) / scale - 68.0).max(100.0);
        let exit_x = vetra_core::num::f32_to_i32(((15.0 + 0.395 * text_w) * scale).round());
        pump_window_paint(link_toast);
        post_left_click(link_toast, exit_x, (th / 2).max(1));
        assert!(
            self.wait_restored_windowed(3, true),
            "expected clicking inline 'Exit' link on fullscreen plaque to exit fullscreen"
        );

        // 4. Re-enter -> open a new tab -> exits fullscreen & restores chrome.
        post_left_click(find_cef_widget_child_hwnd(self.gpui_hwnd), 120, 120);
        let dl = Instant::now() + Duration::from_secs(5);
        let mut reentered = false;
        while Instant::now() < dl {
            let (cw, ch) = client_dims(self.gpui_hwnd);
            if cw == self.monitor_w && ch == self.monitor_h {
                reentered = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        assert!(reentered, "expected 4th fullscreen enter before tab switch");
        self.work_dir.write_profile(
            "init.js",
            "vetra.tabs.open(\"vetra://about\");\nvetra.log(\"smoke-fs-tab-switch\");\n",
        );
        assert!(
            self.wait_restored_windowed(4, false),
            "expected switching tabs while in HTML5 fullscreen to exit fullscreen and restore windowed size"
        );
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn expands_window_and_cef_viewport_to_full_monitor_on_html5_fullscreen() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    let _live_guard = lock_live_smoke();
    let page_ready = Arc::new(AtomicBool::new(false));
    let fs_events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mut server = start_fullscreen_probe_server(page_ready.clone(), fs_events.clone());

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
    let nav_dl = Instant::now() + Duration::from_secs(8);
    while Instant::now() < nav_dl && !page_ready.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        page_ready.load(Ordering::Acquire),
        "fullscreen probe page did not finish loading"
    );
    std::thread::sleep(Duration::from_millis(200));

    let mut harness = FullscreenHarness {
        work_dir: &work_dir,
        session: &mut session,
        pid,
        gpui_hwnd,
        monitor_w,
        monitor_h,
        initial_win_w: initial_gpui_rc.right - initial_gpui_rc.left,
        initial_win_h: initial_gpui_rc.bottom - initial_gpui_rc.top,
        initial_top_offset,
        fs_events: &fs_events,
    };

    harness.verify_initial_enter_and_dismiss_toast();
    harness.verify_escape_and_toast_exit_link();

    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();
    assert_no_fatal_logs("CEF fullscreen smoke test", &stdout, &stderr);
}

#[cfg(target_os = "windows")]
fn wait_for_opened_stub_hwnd(session: &mut VetraSession) -> windows_sys::Win32::Foundation::HWND {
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
}

#[cfg(target_os = "windows")]
fn read_normal_frame_insets(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};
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
        let _ = GetWindowRect(hwnd, &raw mut win_rc);
        let _ = GetClientRect(hwnd, &raw mut client_rc);
        let border_w = ((win_rc.right - win_rc.left) - (client_rc.right - client_rc.left)).max(0);
        let border_h = ((win_rc.bottom - win_rc.top) - (client_rc.bottom - client_rc.top)).max(0);
        let left_off = border_w / 2;
        let top_off = border_h / 2;
        (left_off, top_off, border_w - left_off, border_h - top_off)
    }
}

#[cfg(target_os = "windows")]
fn read_normal_client_rect(
    hwnd: windows_sys::Win32::Foundation::HWND,
    insets: (i32, i32, i32, i32),
) -> ((i32, i32, i32, i32), u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, WINDOWPLACEMENT};
    unsafe {
        let (left_off, top_off, right_off, bottom_off) = insets;
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
        let _ = GetWindowPlacement(hwnd, &raw mut wp);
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
}

#[cfg(target_os = "windows")]
type WinRectTuple = (i32, i32, i32, i32);

#[cfg(target_os = "windows")]
fn run_placement_launch1_and_2(work_dir: &SmokeWorkDir) -> (WinRectTuple, WinRectTuple) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, HWND_BOTTOM, SWP_FRAMECHANGED, SWP_HIDEWINDOW,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, WS_MAXIMIZE,
    };

    let persist_env = [("VETRA_TEST_PERSIST_WINDOW", "1")];
    let mut session1 = VetraSession::spawn_with(work_dir, "stub", "1", &[], &persist_env);
    let hwnd1 = wait_for_opened_stub_hwnd(&mut session1);
    std::thread::sleep(Duration::from_millis(120));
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
    let clean1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();
    let session1_raw = work_dir.read_profile("session.cfg");
    assert!(
        clean1,
        "expected clean close on launch 1\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
    );
    assert!(
        session1_raw.contains("window_width =")
            && session1_raw.contains("window_maximized = false")
            && !session1_raw.contains("window_minimized"),
        "expected session.cfg after launch 1 close to contain saved window geometry, got:\n{session1_raw}"
    );

    let mut session2 = VetraSession::spawn_with(work_dir, "stub", "2", &[], &persist_env);
    let hwnd2 = wait_for_opened_stub_hwnd(&mut session2);
    std::thread::sleep(Duration::from_millis(120));
    let (restored_client_2, _) = read_normal_client_rect(hwnd2, read_normal_frame_insets(hwnd2));
    let expected_width_1 = expected_client_1.2 - expected_client_1.0;
    let expected_height_1 = expected_client_1.3 - expected_client_1.1;
    let restored_width_2 = restored_client_2.2 - restored_client_2.0;
    let restored_height_2 = restored_client_2.3 - restored_client_2.1;
    assert!(
        (restored_client_2.0 - expected_client_1.0).abs() <= 2
            && (restored_client_2.1 - expected_client_1.1).abs() <= 2
            && (restored_width_2 - expected_width_1).abs() <= 2
            && (restored_height_2 - expected_height_1).abs() <= 2,
        "expected launch 2 to restore saved client rect {expected_client_1:?}, got {restored_client_2:?}\nSESSION1:\n{session1_raw}"
    );

    unsafe {
        let style = GetWindowLongPtrW(hwnd2, GWL_STYLE);
        let _ = SetWindowLongPtrW(
            hwnd2,
            GWL_STYLE,
            style | vetra_core::num::u32_to_isize(WS_MAXIMIZE),
        );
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
    assert!(
        clean2,
        "expected clean close on launch 2\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        session2_raw.contains("window_maximized = true"),
        "expected session.cfg after launch 2 close to record window_maximized = true, got:\n{session2_raw}"
    );
    (normal_insets_1, expected_client_1)
}

#[cfg(target_os = "windows")]
#[test]
fn persists_and_restores_window_position_size_and_maximized_state_on_close() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, GetWindowPlacement, HWND_BOTTOM, IsIconic, SW_HIDE,
        SW_SHOWMAXIMIZED, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, WINDOWPLACEMENT,
        WPF_RESTORETOMAXIMIZED, WS_MAXIMIZE, WS_MINIMIZE,
    };

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("window-placement");
    let (normal_insets_1, expected_client_1) = run_placement_launch1_and_2(&work_dir);
    let expected_width_1 = expected_client_1.2 - expected_client_1.0;
    let expected_height_1 = expected_client_1.3 - expected_client_1.1;

    // Launch 3: disable `restore_previous_tabs = false` and verify bounds + maximized still restore.
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = false\n",
    );
    let persist_env = [("VETRA_TEST_PERSIST_WINDOW", "1")];
    let mut session3 = VetraSession::spawn_with(&work_dir, "stub", "3", &[], &persist_env);
    let hwnd3 = wait_for_opened_stub_hwnd(&mut session3);
    std::thread::sleep(Duration::from_millis(120));

    let (restored_client_3, show_cmd_3) = read_normal_client_rect(hwnd3, normal_insets_1);
    let restored_width_3 = restored_client_3.2 - restored_client_3.0;
    let restored_height_3 = restored_client_3.3 - restored_client_3.1;
    let style_3 = unsafe { GetWindowLongPtrW(hwnd3, GWL_STYLE) };
    let is_maximized_3 = (style_3 & vetra_core::num::u32_to_isize(WS_MAXIMIZE)) != 0
        || show_cmd_3 == SW_SHOWMAXIMIZED as u32;
    assert!(
        is_maximized_3
            && (restored_width_3 - expected_width_1).abs() <= 2
            && (restored_height_3 - expected_height_1).abs() <= 2,
        "expected launch 3 to restore maximized ({is_maximized_3}) and pre-maximize size ({restored_width_3}x{restored_height_3} vs {expected_width_1}x{expected_height_1})"
    );

    // Minimize maximized window while hidden, then close.
    unsafe {
        let base =
            GetWindowLongPtrW(hwnd3, GWL_STYLE) & !vetra_core::num::u32_to_isize(WS_MAXIMIZE);
        let _ = SetWindowLongPtrW(
            hwnd3,
            GWL_STYLE,
            base | vetra_core::num::u32_to_isize(WS_MINIMIZE),
        );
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
        wp.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
        if GetWindowPlacement(hwnd3, &raw mut wp) != 0 {
            wp.flags = WPF_RESTORETOMAXIMIZED;
            wp.showCmd = SW_HIDE as u32;
            let _ = SetWindowPlacement(hwnd3, &raw const wp);
        }
    }
    let clean3 = session3.close_gracefully(hwnd3, Duration::from_secs(6));
    let (stdout3, stderr3) = session3.finish_and_read_logs();
    let session3_raw = work_dir.read_profile("session.cfg");
    assert!(
        clean3,
        "expected clean close on launch 3\nSTDOUT3:\n{stdout3}\nSTDERR3:\n{stderr3}"
    );
    assert!(
        session3_raw.contains("window_minimized = true")
            && session3_raw.contains("window_maximized = true"),
        "expected session.cfg after launch 3 to record minimized + maximized, got:\n{session3_raw}"
    );

    // Launch 4: verify minimized state and restore-to-maximized flag are restored.
    let mut session4 = VetraSession::spawn_with(&work_dir, "stub", "4", &[], &persist_env);
    let hwnd4 = wait_for_opened_stub_hwnd(&mut session4);
    std::thread::sleep(Duration::from_millis(120));
    let is_minimized_4 = unsafe { IsIconic(hwnd4) != 0 };
    let mut wp4: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    wp4.length = vetra_core::num::usize_to_u32(std::mem::size_of::<WINDOWPLACEMENT>());
    let restore_to_max_4 = unsafe { GetWindowPlacement(hwnd4, &raw mut wp4) != 0 }
        && (wp4.flags & WPF_RESTORETOMAXIMIZED) != 0;
    let clean4 = session4.close_gracefully(hwnd4, Duration::from_secs(6));
    let (stdout4, stderr4) = session4.finish_and_read_logs();
    assert!(
        clean4,
        "expected clean close on launch 4\nSTDOUT4:\n{stdout4}\nSTDERR4:\n{stderr4}"
    );
    assert!(
        is_minimized_4 && restore_to_max_4,
        "expected launch 4 to restore minimized ({is_minimized_4}) and WPF_RESTORETOMAXIMIZED ({restore_to_max_4})"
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

    for _ in 0..4 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(40));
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
        let _ = PostMessageW(
            gpui_hwnd,
            WM_KEYUP,
            VK_F9 as usize,
            vetra_core::num::u32_to_isize(0xC043_0001u32),
        );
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
struct HoldSubresourceServer {
    port: u16,
    held: std::sync::Arc<std::sync::Mutex<Vec<std::net::TcpStream>>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl HoldSubresourceServer {
    fn start() -> Self {
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind slow subresource listener");
        listener
            .set_nonblocking(true)
            .expect("set hold listener nonblocking");
        let port = listener.local_addr().expect("hold addr").port();
        let held = Arc::new(Mutex::new(Vec::new()));
        let held_bg = held.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let thread = std::thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => held_bg.lock().expect("held lock").push(stream),
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            held,
            stop,
            thread: Some(thread),
        }
    }

    fn stop(mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        self.held.lock().expect("held lock").clear();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_busy_load_server(hold_port: u16) -> LocalHttpServer {
    LocalHttpServer::start(move |target| {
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
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn paints_background_browser_window_without_waiting_for_foreground_tab_loads() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SetWindowPos};

    let _live_guard = lock_live_smoke();
    let hold = HoldSubresourceServer::start();
    let mut server = start_busy_load_server(hold.port);

    let work_dir = SmokeWorkDir::new("bg-window-paint-under-load");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\n",
    );
    let (u1, u2, u3, u4) = (
        server.url("/busy?1"),
        server.url("/busy?2"),
        server.url("/busy?3"),
        server.url("/busy?4"),
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "[window]\nwindow_x = 120\nwindow_y = 80\nwindow_width = 1280\nwindow_height = 820\nwindow_maximized = false\nwindow_z_order = 0\nactive_index = 0\ntab = 0\t{u1}\tBusy 1\ntab = 0\t{u2}\tBusy 2\ntab = 0\t{u3}\tBusy 3\ntab = 0\t{u4}\tBusy 4\n\n[window]\nwindow_x = 160\nwindow_y = 120\nwindow_width = 1100\nwindow_height = 760\nwindow_maximized = false\nwindow_minimized = true\nwindow_z_order = 2\nactive_index = 0\ntab = 0\tvetra://settings\tSettings\n\n[window]\nwindow_x = 140\nwindow_y = 100\nwindow_width = 1280\nwindow_height = 820\nwindow_maximized = true\nwindow_z_order = 1\nactive_index = 0\ntab = 0\tvetra://newtab\tNew Tab\n"
        ),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let wait_dl = Instant::now() + Duration::from_secs(20);
    while Instant::now() < wait_dl
        && !work_dir
            .read_profile("vetra.log")
            .contains("GPUI window opened host_id=EngineHostId(3)")
    {
        assert!(
            session.is_running(),
            "vetra exited prematurely while opening 3 restored windows"
        );
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        work_dir
            .read_profile("vetra.log")
            .contains("GPUI window opened host_id=EngineHostId(3)"),
        "expected all 3 restored GPUI windows to open"
    );

    let (mut hwnd1, mut hwnd3): (
        windows_sys::Win32::Foundation::HWND,
        windows_sys::Win32::Foundation::HWND,
    ) = (std::ptr::null_mut(), std::ptr::null_mut());
    let find_dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < find_dl && (hwnd1.is_null() || hwnd3.is_null()) {
        for cand in find_all_gpui_window_hwnds(pid) {
            let title = read_window_title(cand);
            if title.starts_with("Busy") {
                hwnd1 = cand;
            } else if title == "New Tab • Vetra" {
                hwnd3 = cand;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        !hwnd1.is_null() && !hwnd3.is_null(),
        "expected Window 1 and Window 3 HWNDs"
    );

    let load_dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < load_dl && hold.held.lock().expect("held lock").is_empty() {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!hold.held.lock().expect("held lock").is_empty());

    let swp_ok = unsafe { SetWindowPos(hwnd3, hwnd1, -29_000, -29_000, 1640, 980, SWP_NOACTIVATE) };
    let mut painted_resized = false;
    let paint_dl = Instant::now() + Duration::from_millis(600);
    while Instant::now() < paint_dl {
        pump_window_paint(hwnd1);
        if work_dir.read_profile("vetra.log").lines().any(|line| {
            line.contains("host_id=EngineHostId(3) viewport=ViewportRect")
                && (line.contains("width: 1624")
                    || line.contains("width: 1640")
                    || line.contains("width: 16"))
        }) {
            painted_resized = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    hold.stop();
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        painted_resized,
        "expected background Window 3 to paint within 600ms (swp_ok={swp_ok})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs(
        "background window paint under load smoke test",
        &stdout,
        &stderr,
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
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
        let len = unsafe {
            GetClassNameW(
                hwnd,
                buf.as_mut_ptr(),
                vetra_core::num::usize_to_i32(buf.len()),
            )
        };
        if len > 0 {
            let class_name = String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)]);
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
            (&raw mut ctx).cast::<ChildSearch>() as isize,
        );
    }
    if ctx.render_hwnd.is_null() {
        ctx.widget_hwnd
    } else {
        ctx.render_hwnd
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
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

#[cfg(all(feature = "cef", target_os = "windows"))]
fn post_vk_down_up(hwnd: windows_sys::Win32::Foundation::HWND, vk: usize, scan: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
    let up =
        vetra_core::num::u32_to_isize(0xC000_0000u32 | vetra_core::num::isize_to_u32_low(scan));
    unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, vk, scan);
        let _ = PostMessageW(hwnd, WM_KEYUP, vk, up);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_newtab_reverse_focus_handoff(newtab_hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    const VK_F6: usize = 0x75;
    const VK_9: usize = 0x39;
    const VK_A: usize = 0x41;

    let mut live_cef = std::ptr::null_mut();
    let dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < dl {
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

    post_vk_down_up(newtab_hwnd, VK_F6, 0x0040_0001);
    std::thread::sleep(Duration::from_millis(120));
    pump_window_paint(newtab_hwnd);

    post_vk_down_up(live_cef, VK_9, 0x000A_0001);
    std::thread::sleep(Duration::from_millis(100));
    pump_window_paint(newtab_hwnd);
    assert_eq!(read_window_title(newtab_hwnd), "Typed From NewTab • Vetra");

    post_left_click(live_cef, 40, 24);
    let mut web_clicked = false;
    let click_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < click_dl {
        pump_window_paint(newtab_hwnd);
        if read_window_title(newtab_hwnd) == "WebClicked • Vetra" {
            web_clicked = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    post_vk_down_up(live_cef, VK_A, 0x001E_0001);
    post_vk_down_up(newtab_hwnd, VK_A, 0x001E_0001);
    std::thread::sleep(Duration::from_millis(120));
    pump_window_paint(newtab_hwnd);
    web_clicked
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_newtab_focus_server(
    bg_hits: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    typed_hits: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> LocalHttpServer {
    use std::sync::atomic::Ordering;
    LocalHttpServer::start(move |path| {
        if path.starts_with("/typed?q=") {
            typed_hits.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Typed From NewTab</title></head><body><script>window.addEventListener('mousedown',()=>{document.title='WebClicked';});</script>ok</body></html>"
                    .to_vec(),
            )
        } else if path.starts_with("/bg") {
            bg_hits.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Bg Web Tab</title></head><body><input id='q' autofocus><script>setTimeout(()=>document.getElementById('q').focus(),15);</script></body></html>"
                    .to_vec(),
            )
        } else {
            ("404 Not Found", "text/plain", b"not found".to_vec())
        }
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn seed_multi_window_newtab_focus_profile(work_dir: &SmokeWorkDir, server: &LocalHttpServer) {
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

    let (bg1, bg2, bg3) = (
        server.url("/bg?1"),
        server.url("/bg?2"),
        server.url("/bg?3"),
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "[window]\nwindow_x = 328\nwindow_y = 339\nwindow_width = 960\nwindow_height = 640\nwindow_maximized = false\nwindow_z_order = 1\nactive_index = 0\ntab = 0\t{bg1}\tBg 1\ntab = 0\t{bg2}\tBg 2\n\n[window]\nwindow_x = 281\nwindow_y = 98\nwindow_width = 960\nwindow_height = 640\nwindow_maximized = false\nwindow_z_order = 0\nactive_index = 1\ntab = 0\t{bg3}\tBg 3\ntab = 0\tvetra://newtab\tNew Tab\n"
        ),
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn restores_multi_window_newtab_address_focus_while_sibling_web_tabs_load() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    const VK_7: usize = 0x37;
    const VK_RETURN: usize = 0x0D;

    let _live_guard = lock_live_smoke();
    let bg_hits = Arc::new(AtomicUsize::new(0));
    let typed_hits = Arc::new(AtomicUsize::new(0));
    let mut server = start_newtab_focus_server(bg_hits.clone(), typed_hits.clone());

    let work_dir = SmokeWorkDir::new("multi-win-newtab-focus");
    seed_multi_window_newtab_focus_profile(&work_dir, &server);

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let mut newtab_hwnd = std::ptr::null_mut();
    let ready_dl = Instant::now() + Duration::from_secs(15);
    while Instant::now() < ready_dl {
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
    assert!(!newtab_hwnd.is_null() && bg_hits.load(Ordering::Acquire) >= 3);

    std::thread::sleep(Duration::from_millis(180));
    pump_window_paint(newtab_hwnd);
    let mut hidden_cef_child: windows_sys::Win32::Foundation::HWND = std::ptr::null_mut();
    let child_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < child_dl && hidden_cef_child.is_null() {
        hidden_cef_child = find_any_cef_child_hwnd(newtab_hwnd);
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        !hidden_cef_child.is_null(),
        "expected hidden background CEF child HWND"
    );
    assert!(has_disabled_ancestor_within(hidden_cef_child, newtab_hwnd));

    post_vk_down_up(hidden_cef_child, VK_7, 0x0008_0001);
    post_vk_down_up(hidden_cef_child, VK_RETURN, 0x001C_0001);

    let mut typed_without_click = false;
    let type_dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < type_dl {
        pump_window_paint(newtab_hwnd);
        if typed_hits.load(Ordering::Acquire) >= 1
            && read_window_title(newtab_hwnd) == "Typed From NewTab • Vetra"
        {
            typed_without_click = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    let web_input_after_click =
        typed_without_click && verify_newtab_reverse_focus_handoff(newtab_hwnd);
    server.stop();
    let plain_log = work_dir.read_profile("vetra.log");
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        typed_without_click,
        "expected typing in New Tab to submit search\nSTDOUT:\n{stdout}"
    );
    assert!(
        web_input_after_click,
        "expected clicking inside web page to blur address bar"
    );
    assert!(
        plain_log.contains("field=\"address\" key=9")
            && !plain_log.contains("field=\"address\" key=a"),
        "expected key=9 in address bar and key=a after click NOT in address bar\nLOG:\n{plain_log}"
    );
    assert_no_fatal_logs(
        "multi-window newtab address focus smoke test",
        &stdout,
        &stderr,
    );
}
