#[cfg(target_os = "windows")]
use crate::common::{
    SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_live_gpui_window_hwnd, lock_live_smoke,
    pump_window_paint,
};
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, client_dims, find_cef_widget_child_hwnd, find_secondary_gpui_window_hwnd,
    lock_live_smoke_exclusive, post_left_click, window_rect,
};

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

    let _live_guard = lock_live_smoke_exclusive();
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

#[cfg(target_os = "windows")]
fn find_htmaxbutton_screen_point_at_y(
    hwnd: windows_sys::Win32::Foundation::HWND,
    client_y: i32,
) -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, SendMessageW, WM_NCHITTEST};

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        if GetClientRect(hwnd, &raw mut rc) == 0 {
            return None;
        }
    }
    let client_w = rc.right - rc.left;
    if client_w < 160 {
        return None;
    }
    let mut cx = client_w - 4;
    let min_x = (client_w - 240).max(0);
    while cx >= min_x {
        let mut pt = POINT { x: cx, y: client_y };
        unsafe {
            if ClientToScreen(hwnd, &raw mut pt) != 0 {
                let lo = u16::try_from(pt.x.cast_unsigned() & 0xFFFF).unwrap_or(0);
                let hi = u16::try_from(pt.y.cast_unsigned() & 0xFFFF).unwrap_or(0);
                let lparam = vetra_core::num::u32_to_isize((u32::from(hi) << 16) | u32::from(lo));
                let ht = SendMessageW(hwnd, WM_NCHITTEST, 0, lparam);
                if ht == 9 {
                    return Some((pt.x, pt.y));
                }
            }
        }
        cx -= 4;
    }
    None
}

#[cfg(target_os = "windows")]
fn post_nc_left_click(
    hwnd: windows_sys::Win32::Foundation::HWND,
    ht_code: usize,
    screen_x: i32,
    screen_y: i32,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSEMOVE,
    };
    let lo = u16::try_from(screen_x.cast_unsigned() & 0xFFFF).unwrap_or(0);
    let hi = u16::try_from(screen_y.cast_unsigned() & 0xFFFF).unwrap_or(0);
    let lparam = vetra_core::num::u32_to_isize((u32::from(hi) << 16) | u32::from(lo));
    unsafe {
        let _ = PostMessageW(hwnd, WM_NCMOUSEMOVE, ht_code, lparam);
        let _ = PostMessageW(hwnd, WM_NCLBUTTONDOWN, ht_code, lparam);
        let _ = PostMessageW(hwnd, WM_NCLBUTTONUP, ht_code, lparam);
    }
}

#[cfg(target_os = "windows")]
fn wait_htmaxbutton_screen_point(
    hwnd: windows_sys::Win32::Foundation::HWND,
    client_y: i32,
    timeout: Duration,
) -> Option<(i32, i32)> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(hwnd);
        if let Some(pt) = find_htmaxbutton_screen_point_at_y(hwnd, client_y) {
            return Some(pt);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

#[cfg(target_os = "windows")]
fn wait_zoomed_state(
    hwnd: windows_sys::Win32::Foundation::HWND,
    want_zoomed: bool,
    timeout: Duration,
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if (unsafe { IsZoomed(hwnd) } != 0) == want_zoomed {
            return true;
        }
        pump_window_paint(hwnd);
        std::thread::sleep(Duration::from_millis(40));
    }
    (unsafe { IsZoomed(hwnd) } != 0) == want_zoomed
}

#[cfg(target_os = "windows")]
#[test]
fn clicking_maximize_restore_window_control_toggles_maximized_state_in_stub() {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("window-controls-max-restore");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let hwnd = wait_for_opened_stub_hwnd(&mut session);

    // Wait for layout to publish window-control hit-test coordinates while the window is still
    // uncloaked off-screen so DWM delivers the post-move resize repaint promptly under load.
    let (mx1, my1) = wait_htmaxbutton_screen_point(hwnd, 20, Duration::from_secs(6))
        .unwrap_or_else(|| {
            let dims = crate::common::client_dims(hwnd);
            let rc = crate::common::window_rect(hwnd);
            let stdout = session.stdout();
            let stderr = session.stderr();
            panic!(
                "expected HTMAXBUTTON hit-test over maximize button (dims={dims:?}, rect=({},{},{},{}))\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
                rc.left, rc.top, rc.right, rc.bottom
            );
        });
    assert_eq!(
        unsafe { IsZoomed(hwnd) },
        0,
        "expected fresh stub window to start un-maximized"
    );

    // Keep the test window invisible to the desktop while maximizing/restoring onto the monitor.
    let cloak: u32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK as u32,
            (&raw const cloak).cast::<core::ffi::c_void>(),
            vetra_core::num::usize_to_u32(std::mem::size_of::<u32>()),
        );
    }

    // Step 1: click Maximize -> window becomes maximized.
    post_nc_left_click(hwnd, 9, mx1, my1);
    assert!(
        wait_zoomed_state(hwnd, true, Duration::from_secs(3)),
        "expected clicking HTMAXBUTTON on normal window to maximize it"
    );

    // Step 2: wait for maximized layout to refresh HTMAXBUTTON bounds, then click Restore.
    std::thread::sleep(Duration::from_millis(120));
    let (mx2, my2) = wait_htmaxbutton_screen_point(hwnd, 20, Duration::from_secs(4))
        .expect("expected HTMAXBUTTON hit-test over restore button");
    post_nc_left_click(hwnd, 9, mx2, my2);
    let restored = wait_zoomed_state(hwnd, false, Duration::from_secs(3));

    // Step 3: Fitts'-law top-edge click (`client_y = 0`) over HTMAXBUTTON also toggles maximize/restore.
    let mut top_edge_restore_ok = false;
    if restored {
        std::thread::sleep(Duration::from_millis(120));
        if let Some((tx1, ty1)) = find_htmaxbutton_screen_point_at_y(hwnd, 0) {
            post_nc_left_click(hwnd, 9, tx1, ty1);
            if wait_zoomed_state(hwnd, true, Duration::from_secs(3)) {
                std::thread::sleep(Duration::from_millis(120));
                if let Some((tx2, ty2)) = find_htmaxbutton_screen_point_at_y(hwnd, 0) {
                    post_nc_left_click(hwnd, 9, tx2, ty2);
                    top_edge_restore_ok = wait_zoomed_state(hwnd, false, Duration::from_secs(3));
                }
            }
        }
    }

    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        restored,
        "expected clicking HTMAXBUTTON on maximized window to restore it\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        top_edge_restore_ok,
        "expected top-edge (y=0) HTMAXBUTTON click to maximize and restore cleanly\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs(
        "window controls maximize/restore smoke test",
        &stdout,
        &stderr,
    );
}
