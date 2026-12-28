#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_all_gpui_window_hwnds,
    find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, lock_live_smoke, post_left_click,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::{Arc, Mutex};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::HWND;

#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_BACK: usize = 0x08;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_TAB: usize = 0x09;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_RETURN: usize = 0x0D;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_ESCAPE: usize = 0x1B;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_SPACE: usize = 0x20;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_END: usize = 0x23;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_F7: usize = 0x76;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_F8: usize = 0x77;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_F9: usize = 0x78;

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_js_dialog_hwnd(
    session: &mut VetraSession,
    pid: u32,
    main_hwnd: HWND,
    timeout: Duration,
) -> Option<HWND> {
    wait_for_next_js_dialog_hwnd(session, pid, main_hwnd, None, timeout)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_next_js_dialog_hwnd(
    session: &mut VetraSession,
    pid: u32,
    main_hwnd: HWND,
    excluded_closing_hwnd: Option<HWND>,
    timeout: Duration,
) -> Option<HWND> {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !session.is_running() {
            return None;
        }
        if let Some(hwnd) = find_all_gpui_window_hwnds(pid).into_iter().find(|&h| {
            h != main_hwnd && Some(h) != excluded_closing_hwnd && unsafe { IsWindowVisible(h) != 0 }
        }) {
            return Some(hwnd);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    None
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_report(reports: &Mutex<Vec<String>>, expected: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if reports
            .lock()
            .expect("reports lock")
            .iter()
            .any(|r| r == expected)
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn post_gpui_key(hwnd: HWND, vk: usize, scan_lparam: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
    let up_lparam = vetra_core::num::u32_to_isize(
        0xC000_0000u32 | vetra_core::num::isize_to_u32_low(scan_lparam),
    );
    unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, vk, scan_lparam);
        let _ = PostMessageW(hwnd, WM_KEYUP, vk, up_lparam);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_js_dialog_server(reports: Arc<Mutex<Vec<String>>>) -> LocalHttpServer {
    LocalHttpServer::start(move |target| {
        if let Some(rest) = target.strip_prefix("/report?") {
            reports.lock().expect("reports lock").push(rest.to_string());
            return ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec());
        }
        match target {
            "/fg" => (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>FG</title></head><body style="margin:0">
<script>
window.runDraftPrompt = () => {
  const d = prompt("Draft check", "Alpha");
  fetch("/report?draft_prompt=" + encodeURIComponent(String(d)));
};
window.runDialogSequence = () => {
  alert("Hello from Vetra alert");
  fetch("/report?alert_done");
  const c1 = confirm("Confirm OK?");
  fetch("/report?confirm1=" + c1);
  const c2 = confirm("Confirm Cancel?");
  fetch("/report?confirm2=" + c2);
  const p1 = prompt("Your name?", "Alex");
  fetch("/report?prompt1=" + encodeURIComponent(String(p1)));
  const p2 = prompt("Cancel prompt?", "ignored");
  fetch("/report?prompt2=" + String(p2));
  let suppressedConfirm = true;
  for (let i = 0; i < 4; i++) {
    suppressedConfirm = confirm("Repeated spam #" + i);
  }
  fetch("/report?spam_after_suppress=" + String(suppressedConfirm));
};
</script>
<button id="seq" style="display:block;width:240px;height:80px" onclick="runDialogSequence()">Seq</button>
<button id="draft" style="display:block;width:240px;height:80px" onclick="runDraftPrompt()">Draft</button>
</body></html>"#
                    .to_vec(),
            ),
            "/bg" => (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>BG</title></head><body>
<script>
setTimeout(() => {
  alert("Background timer alert");
  fetch("/report?bg_alert_done");
}, 250);
</script>
</body></html>"#
                    .to_vec(),
            ),
            "/loop" => (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>LOOP</title></head><body>
<script>
setTimeout(() => {
  while (true) {
    alert("Infinite trap");
  }
}, 120);
</script>
</body></html>"#
                    .to_vec(),
            ),
            _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
        }
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
struct JsDialogHarness<'a> {
    work_dir: &'a SmokeWorkDir,
    session: VetraSession,
    pid: u32,
    main_hwnd: HWND,
    reports: &'a Mutex<Vec<String>>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl JsDialogHarness<'_> {
    fn wait_for_tab_switch(&self, target_substr: &str, after_len: usize) -> bool {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            let out = self.session.stdout();
            if out.len() > after_len && out[after_len..].contains(target_substr) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        false
    }

    fn wait_single_window(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if !self.session.is_running() {
                return false;
            }
            if find_all_gpui_window_hwnds(self.pid).len() == 1 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        false
    }

    fn switch_dialog_tab_and_check_reuse(
        &self,
        shared_dlg_hwnd: HWND,
        vk: usize,
        scan: isize,
        target_tab: &str,
    ) -> (bool, bool) {
        let log_len_before = self.session.stdout().len();
        post_gpui_key(shared_dlg_hwnd, vk, scan);
        let switched = self.wait_for_tab_switch(target_tab, log_len_before);
        std::thread::sleep(Duration::from_millis(80));
        let hwnds = find_all_gpui_window_hwnds(self.pid);
        let reused = hwnds.len() == 2 && hwnds.contains(&shared_dlg_hwnd);
        (switched, reused)
    }

    fn trigger_background_alert(&self, bg_url: &str) -> (bool, usize) {
        self.work_dir.write_profile(
            "init.js",
            format!(
                "vetra.tabs.open({bg_url:?});\nvetra.tabs.activate(0);\nvetra.log(\"smoke-bg-tab-opened\");\n"
            ),
        );
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut saw_bg_cef_jsdialog = false;
        while Instant::now() < deadline {
            if self.session.stdout().contains("CEF requested JS dialog") {
                saw_bg_cef_jsdialog = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        std::thread::sleep(Duration::from_millis(250));
        (
            saw_bg_cef_jsdialog,
            find_all_gpui_window_hwnds(self.pid).len(),
        )
    }

    fn run_tab_switch_reuse_and_draft_check(&mut self) -> bool {
        let cef_hwnd = find_cef_widget_child_hwnd(self.main_hwnd);
        assert!(!cef_hwnd.is_null(), "expected live CEF child HWND on /fg");
        post_left_click(cef_hwnd, 40, 120);

        let shared_dlg_hwnd = wait_for_js_dialog_hwnd(
            &mut self.session,
            self.pid,
            self.main_hwnd,
            Duration::from_secs(5),
        )
        .expect("expected prompt dialog HWND on Tab 0");
        std::thread::sleep(Duration::from_millis(100));
        post_gpui_key(shared_dlg_hwnd, VK_END, 0x014F_0001);
        std::thread::sleep(Duration::from_millis(40));
        post_gpui_key(shared_dlg_hwnd, VK_BACK, 0x000E_0001);
        std::thread::sleep(Duration::from_millis(40));
        post_gpui_key(shared_dlg_hwnd, VK_BACK, 0x000E_0001);
        std::thread::sleep(Duration::from_millis(60));

        let (sw1, reuse1) =
            self.switch_dialog_tab_and_check_reuse(shared_dlg_hwnd, VK_F7, 0x0041_0001, "TabId(2)");
        let (sw0, reuse0) =
            self.switch_dialog_tab_and_check_reuse(shared_dlg_hwnd, VK_F8, 0x0042_0001, "TabId(1)");
        let (sw1b, reuse1b) =
            self.switch_dialog_tab_and_check_reuse(shared_dlg_hwnd, VK_F7, 0x0041_0001, "TabId(2)");

        // Pressing Enter on the reused dialog HWND now confirms Tab 1's background alert.
        post_gpui_key(shared_dlg_hwnd, VK_RETURN, 0x001C_0001);
        let saw_bg_alert_done =
            wait_for_report(self.reports, "bg_alert_done", Duration::from_secs(5));
        let _ = self.wait_single_window(Duration::from_secs(4));

        // Pressing `PreviousTab` on `main_hwnd` switches back to Tab 0 and re-opens its prompt
        // with the edited `"Alp"` draft still intact.
        post_gpui_key(self.main_hwnd, VK_F8, 0x0042_0001);
        if let Some(dlg) = wait_for_js_dialog_hwnd(
            &mut self.session,
            self.pid,
            self.main_hwnd,
            Duration::from_secs(5),
        ) {
            std::thread::sleep(Duration::from_millis(80));
            post_gpui_key(dlg, VK_RETURN, 0x001C_0001);
        }
        let saw_draft_preserved =
            wait_for_report(self.reports, "draft_prompt=Alp", Duration::from_secs(5));
        let _ = self.wait_single_window(Duration::from_secs(4));

        sw1 && sw0
            && sw1b
            && reuse1
            && reuse0
            && reuse1b
            && saw_bg_alert_done
            && saw_draft_preserved
    }

    fn step_dialog(
        &mut self,
        prev_hwnd: Option<HWND>,
        keys: &[(usize, isize)],
        expected_report: &str,
    ) -> (Option<HWND>, bool) {
        let dlg = wait_for_next_js_dialog_hwnd(
            &mut self.session,
            self.pid,
            self.main_hwnd,
            prev_hwnd,
            Duration::from_secs(5),
        );
        if let Some(hwnd) = dlg {
            std::thread::sleep(Duration::from_millis(80));
            for &(vk, scan) in keys {
                post_gpui_key(hwnd, vk, scan);
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        let ok = wait_for_report(self.reports, expected_report, Duration::from_secs(5));
        (dlg, ok)
    }

    fn run_alert_confirm_prompt_suppress_sequence(&mut self) -> bool {
        std::thread::sleep(Duration::from_millis(120));
        let cef_hwnd = find_cef_widget_child_hwnd(self.main_hwnd);
        assert!(!cef_hwnd.is_null(), "expected live CEF child HWND on /fg");
        post_left_click(cef_hwnd, 40, 40);

        let (alert_dlg, saw_alert) =
            self.step_dialog(None, &[(VK_RETURN, 0x001C_0001)], "alert_done");
        let (confirm_ok_dlg, saw_confirm_ok) =
            self.step_dialog(alert_dlg, &[(VK_RETURN, 0x001C_0001)], "confirm1=true");
        let (confirm_cancel_dlg, saw_confirm_cancel) = self.step_dialog(
            confirm_ok_dlg,
            &[(VK_ESCAPE, 0x0001_0001)],
            "confirm2=false",
        );
        let (prompt_ok_dlg, saw_prompt_ok) = self.step_dialog(
            confirm_cancel_dlg,
            &[
                (VK_END, 0x014F_0001),
                (VK_BACK, 0x000E_0001),
                (VK_RETURN, 0x001C_0001),
            ],
            "prompt1=Ale",
        );
        let (prompt_cancel_dlg, saw_prompt_cancel) =
            self.step_dialog(prompt_ok_dlg, &[(VK_ESCAPE, 0x0001_0001)], "prompt2=null");
        let (_, saw_suppressed) = self.step_dialog(
            prompt_cancel_dlg,
            &[
                (VK_TAB, 0x000F_0001),
                (VK_SPACE, 0x0039_0001),
                (VK_RETURN, 0x001C_0001),
            ],
            "spam_after_suppress=false",
        );

        saw_alert
            && saw_confirm_ok
            && saw_confirm_cancel
            && saw_prompt_ok
            && saw_prompt_cancel
            && saw_suppressed
    }

    fn run_infinite_loop_escape_and_exit(&mut self, loop_url: &str) -> (bool, bool) {
        self.work_dir.write_profile(
            "init.js",
            format!("vetra.tabs.open({loop_url:?});\nvetra.log(\"smoke-loop-tab-opened\");\n"),
        );
        let loop_dlg = wait_for_js_dialog_hwnd(
            &mut self.session,
            self.pid,
            self.main_hwnd,
            Duration::from_secs(6),
        )
        .expect("expected Vetra JS dialog to open for /loop alert");
        std::thread::sleep(Duration::from_millis(80));
        post_gpui_key(loop_dlg, VK_F9, 0x0043_0001);
        let escaped_loop = self.wait_single_window(Duration::from_secs(6));

        self.work_dir.write_profile(
            "init.js",
            format!("vetra.tabs.open({loop_url:?});\nvetra.log(\"smoke-loop-exit-tab-opened\");\n"),
        );
        let loop_exit_dlg = wait_for_js_dialog_hwnd(
            &mut self.session,
            self.pid,
            self.main_hwnd,
            Duration::from_secs(6),
        )
        .expect("expected Vetra JS dialog to open for /loop exit check");
        std::thread::sleep(Duration::from_millis(80));
        let exited_from_dialog = self
            .session
            .close_gracefully(loop_exit_dlg, Duration::from_secs(8));

        (escaped_loop, exited_from_dialog)
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn js_dialogs_use_vetra_ui_defer_background_tabs_and_escape_infinite_alert_loops_with_cef() {
    let _live_guard = lock_live_smoke();
    let reports: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mut server = start_js_dialog_server(reports.clone());

    let fg_url = server.url("/fg");
    let bg_url = server.url("/bg");
    let loop_url = server.url("/loop");
    let work_dir = SmokeWorkDir::new("js-dialogs");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nshortcut.next_tab = Ctrl+Tab | F7\nshortcut.previous_tab = Ctrl+Shift+Tab | F8\nshortcut.close_tab = Ctrl+W | F9\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{fg_url}\tFG\n"),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline && session.is_running() {
        let log = session.stdout();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let main_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!main_hwnd.is_null(), "expected main GPUI HWND");

    let mut harness = JsDialogHarness {
        work_dir: &work_dir,
        session,
        pid,
        main_hwnd,
        reports: &reports,
    };

    let (saw_bg_cef_jsdialog, gpui_windows_while_bg) = harness.trigger_background_alert(&bg_url);
    let reuse_and_draft_ok = harness.run_tab_switch_reuse_and_draft_check();
    let sequence_ok = harness.run_alert_confirm_prompt_suppress_sequence();
    let (escaped_loop, exited_from_dialog) = harness.run_infinite_loop_escape_and_exit(&loop_url);

    let (stdout, stderr) = harness.session.finish_and_read_logs();
    server.stop();
    let recorded = reports.lock().expect("reports lock").clone();

    assert!(
        saw_bg_cef_jsdialog,
        "expected Vetra CEF JsdialogHandler::on_jsdialog to intercept alert()\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        gpui_windows_while_bg, 1,
        "background tab alert must not open a dialog window over the active tab"
    );
    assert!(
        reuse_and_draft_ok,
        "expected NextTab/PreviousTab shortcuts on JS dialog to switch tabs while reusing the dialog HWND in place and preserving prompt draft (reports={recorded:?})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        sequence_ok,
        "expected alert/confirm/prompt/suppress sequence to resolve cleanly, got {recorded:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        escaped_loop,
        "expected closing a tab trapped in `while (true) alert()` to dismiss the dialog and close the tab cleanly\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_from_dialog,
        "expected requesting window close directly on an open JS dialog trapped in `while (true) alert()` to exit the browser cleanly\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("js_dialogs smoke test", &stdout, &stderr);
}
