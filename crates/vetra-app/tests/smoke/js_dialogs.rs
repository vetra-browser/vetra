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
fn wait_for_js_dialog_hwnd(
    session: &mut VetraSession,
    pid: u32,
    main_hwnd: windows_sys::Win32::Foundation::HWND,
    timeout: Duration,
) -> Option<windows_sys::Win32::Foundation::HWND> {
    wait_for_next_js_dialog_hwnd(session, pid, main_hwnd, None, timeout)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_next_js_dialog_hwnd(
    session: &mut VetraSession,
    pid: u32,
    main_hwnd: windows_sys::Win32::Foundation::HWND,
    excluded_closing_hwnd: Option<windows_sys::Win32::Foundation::HWND>,
    timeout: Duration,
) -> Option<windows_sys::Win32::Foundation::HWND> {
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
fn wait_for_report(reports: &Arc<Mutex<Vec<String>>>, expected: &str, timeout: Duration) -> bool {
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
fn post_gpui_key(hwnd: windows_sys::Win32::Foundation::HWND, vk: usize, scan_lparam: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
    let up_lparam = (0xC000_0000u32 | (scan_lparam as u32)) as isize;
    unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, vk, scan_lparam);
        let _ = PostMessageW(hwnd, WM_KEYUP, vk, up_lparam);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn js_dialogs_use_vetra_ui_defer_background_tabs_and_escape_infinite_alert_loops_with_cef() {
    const VK_BACK: usize = 0x08;
    const VK_TAB: usize = 0x09;
    const VK_RETURN: usize = 0x0D;
    const VK_ESCAPE: usize = 0x1B;
    const VK_SPACE: usize = 0x20;
    const VK_END: usize = 0x23;
    const VK_F7: usize = 0x76;
    const VK_F8: usize = 0x77;
    const VK_F9: usize = 0x78;

    let _live_guard = lock_live_smoke();
    let reports: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let reports_for_srv = reports.clone();

    let mut server = LocalHttpServer::start(move |target| {
        if let Some(rest) = target.strip_prefix("/report?") {
            reports_for_srv
                .lock()
                .expect("reports lock")
                .push(rest.to_string());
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
    });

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
    while Instant::now() < ready_deadline {
        if !session.is_running() {
            break;
        }
        let log = session.stdout();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let main_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!main_hwnd.is_null(), "expected main GPUI HWND");

    // 1. Open `/bg` in Tab 1 and immediately reactivate Tab 0 (`/fg`) before `/bg`'s 250ms timer
    //    fires. When `/bg` calls `alert()` in the background, NO modal window may pop over `/fg`.
    work_dir.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.open({bg_url:?});
vetra.tabs.activate(0);
vetra.log("smoke-bg-tab-opened");
"#
        ),
    );
    let bg_req_deadline = Instant::now() + Duration::from_secs(8);
    let mut saw_bg_cef_jsdialog = false;
    while Instant::now() < bg_req_deadline {
        if session.stdout().contains("CEF requested JS dialog") {
            saw_bg_cef_jsdialog = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    std::thread::sleep(Duration::from_millis(250));
    let gpui_windows_while_bg = find_all_gpui_window_hwnds(pid);

    // 2. Trigger `prompt("Draft check", "Alpha")` on Tab 0 (`/fg`) while Tab 1 (`/bg`) also has
    //    its pending `alert()`. Edit `"Alpha"` -> `"Alp"`, then switch Tab 0 -> Tab 1 (`NextTab`),
    //    Tab 1 -> Tab 0 (`PreviousTab`), and Tab 0 -> Tab 1 (`NextTab`) via keyboard shortcuts
    //    sent directly to the open JS dialog window, verifying the exact same dialog HWND is
    //    reused in place without teardown/recreate flicker and Tab 0's draft is preserved.
    let cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(!cef_hwnd.is_null(), "expected live CEF child HWND on /fg");
    post_left_click(cef_hwnd, 40, 120);

    let tab0_draft_dlg =
        wait_for_js_dialog_hwnd(&mut session, pid, main_hwnd, Duration::from_secs(5));
    assert!(
        tab0_draft_dlg.is_some(),
        "expected prompt dialog HWND on Tab 0"
    );
    let shared_dlg_hwnd = tab0_draft_dlg.unwrap();
    std::thread::sleep(Duration::from_millis(100));
    post_gpui_key(shared_dlg_hwnd, VK_END, 0x014F_0001);
    std::thread::sleep(Duration::from_millis(40));
    post_gpui_key(shared_dlg_hwnd, VK_BACK, 0x000E_0001);
    std::thread::sleep(Duration::from_millis(40));
    post_gpui_key(shared_dlg_hwnd, VK_BACK, 0x000E_0001);
    std::thread::sleep(Duration::from_millis(60));

    let wait_for_tab_switch = |session: &VetraSession, target_substr: &str, after_len: usize| {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            let out = session.stdout();
            if out.len() > after_len && out[after_len..].contains(target_substr) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        false
    };

    let log_len_before_next1 = session.stdout().len();
    post_gpui_key(shared_dlg_hwnd, VK_F7, 0x0041_0001);
    let switched_to_tab1 = wait_for_tab_switch(&session, "TabId(2)", log_len_before_next1);
    std::thread::sleep(Duration::from_millis(80));
    let hwnds_after_next1 = find_all_gpui_window_hwnds(pid);
    let reused_hwnd_on_next1 =
        hwnds_after_next1.len() == 2 && hwnds_after_next1.contains(&shared_dlg_hwnd);

    let log_len_before_prev = session.stdout().len();
    post_gpui_key(shared_dlg_hwnd, VK_F8, 0x0042_0001);
    let switched_back_to_tab0 = wait_for_tab_switch(&session, "TabId(1)", log_len_before_prev);
    std::thread::sleep(Duration::from_millis(80));
    let hwnds_after_prev = find_all_gpui_window_hwnds(pid);
    let reused_hwnd_on_prev =
        hwnds_after_prev.len() == 2 && hwnds_after_prev.contains(&shared_dlg_hwnd);

    let log_len_before_next2 = session.stdout().len();
    post_gpui_key(shared_dlg_hwnd, VK_F7, 0x0041_0001);
    let switched_to_tab1_again = wait_for_tab_switch(&session, "TabId(2)", log_len_before_next2);
    std::thread::sleep(Duration::from_millis(80));
    let hwnds_after_next2 = find_all_gpui_window_hwnds(pid);
    let reused_hwnd_on_next2 =
        hwnds_after_next2.len() == 2 && hwnds_after_next2.contains(&shared_dlg_hwnd);

    // Pressing Enter on the reused dialog HWND now confirms Tab 1's background alert.
    post_gpui_key(shared_dlg_hwnd, VK_RETURN, 0x001C_0001);
    let saw_bg_alert_done = wait_for_report(&reports, "bg_alert_done", Duration::from_secs(5));
    let close_bg_dlg_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < close_bg_dlg_deadline {
        if find_all_gpui_window_hwnds(pid).len() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    // Pressing `PreviousTab` on `main_hwnd` switches back to Tab 0 and re-opens its prompt with
    // the edited `"Alp"` draft still intact.
    post_gpui_key(main_hwnd, VK_F8, 0x0042_0001);
    let reopened_draft_dlg =
        wait_for_js_dialog_hwnd(&mut session, pid, main_hwnd, Duration::from_secs(5));
    if let Some(dlg) = reopened_draft_dlg {
        std::thread::sleep(Duration::from_millis(80));
        post_gpui_key(dlg, VK_RETURN, 0x001C_0001);
    }
    let saw_draft_preserved = wait_for_report(&reports, "draft_prompt=Alp", Duration::from_secs(5));
    let draft_close_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < draft_close_deadline {
        if find_all_gpui_window_hwnds(pid).len() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    // 3. Click `#seq` on Tab 0 (`/fg`) and step through alert -> confirm(OK) ->
    //    confirm(Escape) -> prompt(edit "Alex" -> "Ale" + Enter) -> prompt(Escape -> null).
    std::thread::sleep(Duration::from_millis(120));
    let cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(!cef_hwnd.is_null(), "expected live CEF child HWND on /fg");
    post_left_click(cef_hwnd, 40, 40);

    // 3a. alert("Hello from Vetra alert") -> Enter
    let alert_dlg = wait_for_js_dialog_hwnd(&mut session, pid, main_hwnd, Duration::from_secs(5));
    if let Some(dlg) = alert_dlg {
        std::thread::sleep(Duration::from_millis(80));
        post_gpui_key(dlg, VK_RETURN, 0x001C_0001);
    }
    let saw_alert_done = wait_for_report(&reports, "alert_done", Duration::from_secs(5));

    // 3b. confirm("Confirm OK?") -> Enter => true
    let confirm1_dlg = wait_for_next_js_dialog_hwnd(
        &mut session,
        pid,
        main_hwnd,
        alert_dlg,
        Duration::from_secs(5),
    );
    if let Some(dlg) = confirm1_dlg {
        std::thread::sleep(Duration::from_millis(80));
        post_gpui_key(dlg, VK_RETURN, 0x001C_0001);
    }
    let saw_confirm1 = wait_for_report(&reports, "confirm1=true", Duration::from_secs(5));

    // 3c. Switch `page_dialog_position = center` live via settings.cfg while confirm("Confirm Cancel?")
    //     is open, then press Escape => false.
    let confirm2_dlg = wait_for_next_js_dialog_hwnd(
        &mut session,
        pid,
        main_hwnd,
        confirm1_dlg,
        Duration::from_secs(5),
    );
    work_dir.write_profile(
        "settings.cfg",
        "language = en\npage_dialog_position = center\nshortcut.next_tab = Ctrl+Tab | F7\nshortcut.previous_tab = Ctrl+Shift+Tab | F8\nshortcut.close_tab = Ctrl+W | F9\n",
    );
    let saw_center_hot_reload =
        session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4));
    if let Some(dlg) = confirm2_dlg {
        std::thread::sleep(Duration::from_millis(80));
        post_gpui_key(dlg, VK_ESCAPE, 0x0001_0001);
    }
    let saw_confirm2 = wait_for_report(&reports, "confirm2=false", Duration::from_secs(5));

    // 3d. prompt("Your name?", "Alex") -> End, Backspace ("Ale"), Enter => "Ale"
    let prompt1_dlg = wait_for_next_js_dialog_hwnd(
        &mut session,
        pid,
        main_hwnd,
        confirm2_dlg,
        Duration::from_secs(5),
    );
    if let Some(dlg) = prompt1_dlg {
        std::thread::sleep(Duration::from_millis(100));
        post_gpui_key(dlg, VK_END, 0x014F_0001);
        std::thread::sleep(Duration::from_millis(40));
        post_gpui_key(dlg, VK_BACK, 0x000E_0001);
        std::thread::sleep(Duration::from_millis(40));
        post_gpui_key(dlg, VK_RETURN, 0x001C_0001);
    }
    let saw_prompt1 = wait_for_report(&reports, "prompt1=Ale", Duration::from_secs(5));

    // 3e. prompt("Cancel prompt?", "ignored") -> Escape => null
    let prompt2_dlg = wait_for_next_js_dialog_hwnd(
        &mut session,
        pid,
        main_hwnd,
        prompt1_dlg,
        Duration::from_secs(5),
    );
    if let Some(dlg) = prompt2_dlg {
        std::thread::sleep(Duration::from_millis(80));
        post_gpui_key(dlg, VK_ESCAPE, 0x0001_0001);
    }
    let saw_prompt2 = wait_for_report(&reports, "prompt2=null", Duration::from_secs(5));

    // 3f. Repeated confirm loop: Tab from OK -> SuppressCheckbox, Space to check it, Enter to
    //     confirm #0 -> remaining #1..#3 are suppressed automatically (`confirm` returns `false`).
    let spam0_dlg = wait_for_next_js_dialog_hwnd(
        &mut session,
        pid,
        main_hwnd,
        prompt2_dlg,
        Duration::from_secs(5),
    );
    if let Some(dlg) = spam0_dlg {
        std::thread::sleep(Duration::from_millis(80));
        post_gpui_key(dlg, VK_TAB, 0x000F_0001);
        std::thread::sleep(Duration::from_millis(40));
        post_gpui_key(dlg, VK_SPACE, 0x0039_0001);
        std::thread::sleep(Duration::from_millis(40));
        post_gpui_key(dlg, VK_RETURN, 0x001C_0001);
    }
    let saw_spam_suppressed = wait_for_report(
        &reports,
        "spam_after_suppress=false",
        Duration::from_secs(5),
    );

    // 4. Open `/loop` (`while (true) alert("Infinite trap")`) and verify closing the tab
    //    breaks out of the infinite alert loop immediately without hanging the browser.
    work_dir.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.open({loop_url:?});
vetra.log("smoke-loop-tab-opened");
"#
        ),
    );
    let loop_dlg = wait_for_js_dialog_hwnd(&mut session, pid, main_hwnd, Duration::from_secs(6));
    assert!(
        loop_dlg.is_some(),
        "expected Vetra JS dialog to open for /loop alert"
    );
    std::thread::sleep(Duration::from_millis(80));
    post_gpui_key(loop_dlg.unwrap(), VK_F9, 0x0043_0001);
    let escape_deadline = Instant::now() + Duration::from_secs(6);
    let mut escaped_loop_cleanly = false;
    while Instant::now() < escape_deadline {
        if !session.is_running() {
            break;
        }
        if find_all_gpui_window_hwnds(pid).len() == 1 {
            escaped_loop_cleanly = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    // 5. Open `/loop` (`while (true) alert("Infinite trap")`) a second time and request window
    //    close (`WM_CLOSE`, matching `Alt+F4`) directly on the open JS dialog HWND — verifying
    //    that exiting the browser is never blocked by an active or infinite JS dialog.
    work_dir.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.open({loop_url:?});
vetra.log("smoke-loop-exit-tab-opened");
"#
        ),
    );
    let loop_exit_dlg =
        wait_for_js_dialog_hwnd(&mut session, pid, main_hwnd, Duration::from_secs(6));
    assert!(
        loop_exit_dlg.is_some(),
        "expected Vetra JS dialog to open for /loop exit check"
    );
    std::thread::sleep(Duration::from_millis(80));
    let exited_browser_from_dialog =
        session.close_gracefully(loop_exit_dlg.unwrap(), Duration::from_secs(8));

    let (stdout, stderr) = session.finish_and_read_logs();
    server.stop();
    let recorded = reports.lock().expect("reports lock").clone();

    assert!(
        saw_bg_cef_jsdialog,
        "expected Vetra CEF JsdialogHandler::on_jsdialog to intercept alert()\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        gpui_windows_while_bg.len(),
        1,
        "background tab alert must not open a dialog window over the active tab"
    );
    assert!(
        switched_to_tab1
            && switched_back_to_tab0
            && switched_to_tab1_again
            && reused_hwnd_on_next1
            && reused_hwnd_on_prev
            && reused_hwnd_on_next2
            && saw_bg_alert_done
            && saw_draft_preserved,
        "expected NextTab/PreviousTab shortcuts on JS dialog to switch tabs while reusing the dialog HWND in place and preserving prompt draft (sw1={switched_to_tab1}, sw0={switched_back_to_tab0}, sw1b={switched_to_tab1_again}, reuse=({reused_hwnd_on_next1}, {reused_hwnd_on_prev}, {reused_hwnd_on_next2}), bg_done={saw_bg_alert_done}, draft={saw_draft_preserved}, reports={recorded:?})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_center_hot_reload
            && saw_alert_done
            && saw_confirm1
            && saw_confirm2
            && saw_prompt1
            && saw_prompt2
            && saw_spam_suppressed,
        "expected alert/confirm/prompt/suppress sequence + live center position hot-reload to resolve cleanly, got {recorded:?} (hot_reload={saw_center_hot_reload})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        escaped_loop_cleanly,
        "expected closing a tab trapped in `while (true) alert()` to dismiss the dialog and close the tab cleanly\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_browser_from_dialog,
        "expected requesting window close directly on an open JS dialog trapped in `while (true) alert()` to exit the browser cleanly\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("js_dialogs smoke test", &stdout, &stderr);
}
