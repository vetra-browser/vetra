use crate::common::run_smoke_ext;
use std::time::Duration;

#[cfg(feature = "cef")]
use crate::common::{SmokeWorkDir, VetraSession, assert_no_fatal_logs, lock_live_smoke};
#[cfg(feature = "cef")]
use std::time::Instant;

#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    assert_live_gpui_window_has_icon_and_title, find_live_gpui_window_hwnd,
    is_chrome_widget_win_class,
};

#[test]
fn launches_with_stub_engine_without_panics() {
    let (stayed_alive, stdout, stderr) = run_smoke_ext(
        "stub",
        Duration::from_secs(10),
        &["GPUI window opened"],
        true,
    );
    assert!(
        stayed_alive,
        "vetra (stub) exited prematurely!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("GPUI window opened"),
        "expected GPUI window to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell") && !stderr.contains("panicked"),
        "unexpected panic or RefCell error\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(feature = "cef")]
#[test]
fn launches_with_cef_engine_without_panics_or_extension_errors() {
    let (stayed_alive, stdout, stderr) = run_smoke_ext(
        "cef",
        Duration::from_secs(12),
        &["CEF initialized", "GPUI window opened"],
        false,
    );
    assert!(
        stayed_alive,
        "vetra (cef) crashed or exited prematurely!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("CEF initialized"),
        "expected CEF to initialize\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("GPUI window opened"),
        "expected GPUI window to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("cef launch smoke test", &stdout, &stderr);
    assert!(
        !stderr.contains("external_registry_loader"),
        "CEF should not load host Chrome extensions from registry\nSTDERR:\n{stderr}"
    );
}

#[cfg(feature = "cef")]
#[test]
fn closes_tab_with_cef_engine_without_crash_or_hang() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("close");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");

    // Wait for GPUI window + initial CEF tab to come up, then trigger hot-reload of init.js
    // that closes the already-loaded active CEF tab and opens a new one.
    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline {
        let log = session.stdout();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    std::thread::sleep(Duration::from_millis(800));
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.open("https://example.com");
vetra.tabs.activate(0);
vetra.tabs.closeActive();
vetra.log("smoke-close-ok");
"#,
    );

    let deadline = Instant::now() + Duration::from_secs(6);
    let mut exited_early = false;
    let mut done_at: Option<Instant> = None;
    while Instant::now() < deadline {
        if !session.is_running() {
            exited_early = true;
            break;
        }
        let log = session.stdout();
        if log.contains("smoke-close-ok")
            && (log.contains("Requesting CEF try_close_browser")
                || log.contains("Unloading tab: closing CEF browser host"))
        {
            let since = *done_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(400) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        !exited_early,
        "vetra (cef) crashed or closed the main window when closing a tab!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Hot-reloaded init.js"),
        "expected init.js hot-reload to fire\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Requesting CEF try_close_browser")
            || stdout.contains("Unloading tab: closing CEF browser host"),
        "expected real CEF browser close to execute\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("smoke-close-ok"),
        "expected closeActiveTab script to finish\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("tab close", &stdout, &stderr);
}

#[cfg(feature = "cef")]
#[test]
fn full_tab_lifecycle_and_clean_exit_with_cef() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("lifecycle");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let ready_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < ready_deadline {
        let log = session.stdout();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(800));

    // Exercise open -> switch -> navigate -> unload inactive -> close tabs (leaving 1 open).
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.open("https://example.org");
vetra.tabs.activate(0);
vetra.tabs.navigate("https://example.com/#smoke");
vetra.tabs.unloadInactive();
vetra.tabs.closeActive();
vetra.log("smoke-lifecycle-ok");
"#,
    );

    let lifecycle_deadline = Instant::now() + Duration::from_secs(4);
    let mut exited_early = false;
    while Instant::now() < lifecycle_deadline {
        if !session.is_running() {
            exited_early = true;
            break;
        }
        if session.stdout().contains("smoke-lifecycle-ok") {
            std::thread::sleep(Duration::from_millis(600));
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(
        !exited_early && session.is_running(),
        "vetra crashed or exited unexpectedly during tab lifecycle!\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr()
    );

    #[cfg(target_os = "windows")]
    assert_live_gpui_window_has_icon_and_title(pid);

    // Now request a graceful window close (WM_CLOSE) and verify vetra exits cleanly without hanging.
    #[cfg(target_os = "windows")]
    let exited_cleanly = {
        let gpui_hwnd = find_live_gpui_window_hwnd(pid);
        session.close_gracefully(gpui_hwnd, Duration::from_secs(6))
    };
    #[cfg(not(target_os = "windows"))]
    let exited_cleanly = {
        let _ = pid;
        session.wait_for_exit(Duration::from_secs(6)).is_some()
    };

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        stdout.contains("smoke-lifecycle-ok"),
        "expected full lifecycle script to complete\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Requesting CEF try_close_browser")
            || stdout.contains("Unloading tab: closing CEF browser host"),
        "expected real CEF browser close during lifecycle\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung on graceful window close (WM_CLOSE)!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("lifecycle or exit", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirectCefChild {
    hwnd: usize,
    self_visible: bool,
    clips_siblings: bool,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn snapshot_direct_cef_children(
    parent_hwnd: windows_sys::Win32::Foundation::HWND,
) -> Vec<DirectCefChild> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_CHILD, GW_HWNDNEXT, GWL_STYLE, GetClassNameW, GetWindow, GetWindowLongPtrW,
        WS_CLIPSIBLINGS, WS_VISIBLE,
    };

    let mut out = Vec::new();
    let mut cur = unsafe { GetWindow(parent_hwnd, GW_CHILD) };
    while !cur.is_null() {
        let mut buf = [0u16; 64];
        let len = unsafe {
            GetClassNameW(
                cur,
                buf.as_mut_ptr(),
                vetra_core::num::usize_to_i32(buf.len()),
            )
        };
        if len > 0 {
            let class_name = String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)]);
            if class_name == "CefBrowserWindow" || is_chrome_widget_win_class(&class_name) {
                let style = unsafe { GetWindowLongPtrW(cur, GWL_STYLE) };
                out.push(DirectCefChild {
                    hwnd: cur as usize,
                    self_visible: (style & vetra_core::num::u32_to_isize(WS_VISIBLE)) != 0,
                    clips_siblings: (style & vetra_core::num::u32_to_isize(WS_CLIPSIBLINGS)) != 0,
                });
            }
        }
        cur = unsafe { GetWindow(cur, GW_HWNDNEXT) };
    }
    out
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "flat smoke-test sample of independent tab-handoff observations"
)]
struct HandoffSample {
    any_clips_siblings: bool,
    saw_overlap: bool,
    incoming_top: bool,
    settled: bool,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn sample_cef_tab_handoff(
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    incoming_hwnd: usize,
    expect_destroyed_outgoing: bool,
) -> HandoffSample {
    let mut sample = HandoffSample {
        any_clips_siblings: false,
        saw_overlap: false,
        incoming_top: false,
        settled: false,
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let children = snapshot_direct_cef_children(gpui_hwnd);
        sample.any_clips_siblings |= children.iter().any(|c| c.clips_siblings);
        let vis: Vec<usize> = children
            .iter()
            .filter(|c| c.self_visible)
            .map(|c| c.hwnd)
            .collect();
        if vis.len() == 2 {
            sample.saw_overlap = true;
            if vis.first().copied() == Some(incoming_hwnd) {
                sample.incoming_top = true;
            }
        } else if vis == vec![incoming_hwnd]
            && ((expect_destroyed_outgoing && children.len() == 1)
                || (!expect_destroyed_outgoing && sample.saw_overlap))
        {
            sample.settled = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    sample
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_second_live_tab_and_wait(
    work_dir: &SmokeWorkDir,
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    tab0_hwnd: usize,
) -> (usize, bool, bool) {
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"chrome://version\");\nvetra.log(\"smoke-switch-opened-tab1\");\n",
    );
    let mut tab1_hwnd = 0usize;
    let mut any_clips = false;
    let mut settled = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        let children = snapshot_direct_cef_children(gpui_hwnd);
        if children.len() == 2 {
            any_clips |= children.iter().any(|c| c.clips_siblings);
            if let Some(other) = children.iter().find(|c| c.hwnd != tab0_hwnd) {
                tab1_hwnd = other.hwnd;
            }
            let vis: Vec<usize> = children
                .iter()
                .filter(|c| c.self_visible)
                .map(|c| c.hwnd)
                .collect();
            if tab1_hwnd != 0 && vis == vec![tab1_hwnd] {
                settled = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    (tab1_hwnd, settled, any_clips)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn switches_live_cef_tabs_with_overlapped_z_order_and_unclipped_host() {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, WS_CLIPCHILDREN,
    };

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("tab-switch-flicker");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let mut gpui_hwnd: HWND = std::ptr::null_mut();
    let mut tab0_hwnd = 0usize;
    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline && session.is_running() {
        if session.stdout().contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            if !parent.is_null() {
                let children = snapshot_direct_cef_children(parent);
                if let Some(first_vis) = children.iter().find(|c| c.self_visible) {
                    gpui_hwnd = parent;
                    tab0_hwnd = first_vis.hwnd;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    assert!(
        !gpui_hwnd.is_null() && tab0_hwnd != 0,
        "expected GPUI window and live CEF child HWND"
    );
    std::thread::sleep(Duration::from_millis(120));
    let host_style = unsafe { GetWindowLongPtrW(gpui_hwnd, GWL_STYLE) };
    let host_clips_children = (host_style & vetra_core::num::u32_to_isize(WS_CLIPCHILDREN)) != 0;

    let (tab1_hwnd, settled_tab1_only, mut any_clips_siblings) =
        open_second_live_tab_and_wait(&work_dir, gpui_hwnd, tab0_hwnd);

    std::thread::sleep(Duration::from_millis(250));
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log(\"smoke-switch-activated-tab0\");\n",
    );
    let switch_sample = sample_cef_tab_handoff(gpui_hwnd, tab0_hwnd, false);
    any_clips_siblings |= switch_sample.any_clips_siblings;

    std::thread::sleep(Duration::from_millis(150));
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.closeActive();\nvetra.log(\"smoke-switch-closed-tab0\");\n",
    );
    let close_sample = sample_cef_tab_handoff(gpui_hwnd, tab1_hwnd, true);
    any_clips_siblings |= close_sample.any_clips_siblings;

    let exited_cleanly = session.close_gracefully(gpui_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        !host_clips_children,
        "GPUI host HWND must NOT set WS_CLIPCHILDREN\nSTDOUT:\n{stdout}"
    );
    assert!(
        settled_tab1_only,
        "expected second live tab to settle as sole visible CEF child"
    );
    assert!(
        !any_clips_siblings,
        "CEF child HWNDs must NOT set WS_CLIPSIBLINGS"
    );
    assert!(
        switch_sample.saw_overlap && switch_sample.incoming_top && switch_sample.settled,
        "expected overlapped tab0 handoff and clean settle ({}, {}, {})\nSTDOUT:\n{stdout}",
        switch_sample.saw_overlap,
        switch_sample.incoming_top,
        switch_sample.settled
    );
    assert!(
        close_sample.saw_overlap && close_sample.incoming_top && close_sample.settled,
        "expected overlapped close handoff to tab1 and clean destroy ({}, {}, {})\nSTDOUT:\n{stdout}",
        close_sample.saw_overlap,
        close_sample.incoming_top,
        close_sample.settled
    );
    assert!(
        exited_cleanly,
        "vetra hung on graceful window close (WM_CLOSE)\nSTDOUT:\n{stdout}"
    );
    assert_no_fatal_logs("tab switch smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
const DIRTY_BEFOREUNLOAD_HTML: &[u8] = br#"<!doctype html>
<html>
<head><title>Dirty Tab</title></head>
<body>
<input id="f" type="text" autofocus />
<script>
window.addEventListener('beforeunload', (e) => {
  e.preventDefault();
  e.returnValue = '';
});
</script>
</body>
</html>"#;

#[cfg(all(feature = "cef", target_os = "windows"))]
fn activate_dirty_cef_page(main_gpui_hwnd: windows_sys::Win32::Foundation::HWND, pid: u32) {
    use crate::common::{find_cef_widget_child_hwnd, focus_and_press_cef_key, post_left_click};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, WM_CHAR, WM_KEYDOWN, WM_KEYUP,
    };
    const VK_A: usize = 0x41;

    let cef_hwnd = find_cef_widget_child_hwnd(main_gpui_hwnd);
    if cef_hwnd.is_null() {
        let _ = focus_and_press_cef_key(pid, VK_A, 0x001E_0001);
    } else {
        post_left_click(cef_hwnd, 40, 24);
        std::thread::sleep(Duration::from_millis(60));
        unsafe {
            let _ = PostMessageW(cef_hwnd, WM_KEYDOWN, VK_A, 0x001E_0001);
            let _ = PostMessageW(cef_hwnd, WM_CHAR, 'a' as usize, 0x001E_0001);
            let _ = PostMessageW(
                cef_hwnd,
                WM_KEYUP,
                VK_A,
                vetra_core::num::u32_to_isize(0xC01E_0001u32),
            );
        }
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn post_modal_key(modal_hwnd: windows_sys::Win32::Foundation::HWND, vk: usize, scan: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
    let up_lparam =
        vetra_core::num::u32_to_isize(0xC000_0000u32 | vetra_core::num::isize_to_u32_low(scan));
    crate::common::pump_window_paint(modal_hwnd);
    unsafe {
        let _ = PostMessageW(modal_hwnd, WM_KEYDOWN, vk, scan);
        let _ = PostMessageW(modal_hwnd, WM_KEYUP, vk, up_lparam);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_beforeunload_prompt_and_modal(
    session: &mut VetraSession,
    pid: u32,
    timeout: Duration,
) -> (bool, bool) {
    let deadline = Instant::now() + timeout;
    let mut saw_prompt = false;
    let mut saw_modal = false;
    while Instant::now() < deadline && session.is_running() {
        if session
            .stdout()
            .contains("CEF requested beforeunload confirmation")
        {
            saw_prompt = true;
            if crate::common::find_all_gpui_window_hwnds(pid).len() >= 2 {
                saw_modal = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    (saw_prompt, saw_modal)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn confirm_beforeunload_modal_and_wait_exit(
    session: &mut VetraSession,
    pid: u32,
    main_gpui_hwnd: windows_sys::Win32::Foundation::HWND,
) -> (bool, bool) {
    const VK_RETURN: usize = 0x0D;
    let modal_hwnd = crate::common::find_all_gpui_window_hwnds(pid)
        .into_iter()
        .find(|&h| h != main_gpui_hwnd)
        .unwrap_or(std::ptr::null_mut());
    let still_alive = session.is_running();
    let exited_cleanly = if still_alive && !modal_hwnd.is_null() {
        crate::common::pump_window_paint(modal_hwnd);
        std::thread::sleep(Duration::from_millis(120));
        post_modal_key(modal_hwnd, VK_RETURN, 0x001C_0001);
        session
            .wait_for_exit(Duration::from_secs(6))
            .is_some_and(|s| s.success())
    } else {
        false
    };
    (still_alive, exited_cleanly)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn beforeunload_keeps_tab_open_until_confirmed_with_cef() {
    use crate::common::LocalHttpServer;

    let _live_guard = lock_live_smoke();
    let mut server = LocalHttpServer::start(|path| match path {
        "/" => (
            "200 OK",
            "text/html; charset=utf-8",
            DIRTY_BEFOREUNLOAD_HTML.to_vec(),
        ),
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    });
    let page_url = server.url("/");

    let work_dir = SmokeWorkDir::new("beforeunload");
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{page_url}\tBeforeUnload\n"),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline && session.is_running() {
        let log = session.stdout();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let main_gpui_hwnd = find_live_gpui_window_hwnd(pid);
    std::thread::sleep(Duration::from_millis(350));
    activate_dirty_cef_page(main_gpui_hwnd, pid);
    std::thread::sleep(Duration::from_millis(250));

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.closeActive();\nvetra.log(\"smoke-beforeunload-close-requested\");\n",
    );

    let (saw_prompt, saw_modal_window) =
        wait_beforeunload_prompt_and_modal(&mut session, pid, Duration::from_secs(6));
    let (still_alive_after_prompt, exited_cleanly) =
        confirm_beforeunload_modal_and_wait_exit(&mut session, pid, main_gpui_hwnd);
    let (stdout, stderr) = session.finish_and_read_logs();
    server.stop();

    assert!(
        stdout.contains("smoke-beforeunload-close-requested"),
        "expected init.js closeActive() call to execute\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_prompt,
        "expected CEF on_before_unload_dialog to fire instead of closing tab immediately\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_modal_window,
        "expected Vetra beforeunload modal dialog window to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        still_alive_after_prompt,
        "expected browser tab and window to remain open while beforeunload dialog is shown\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "expected confirming Leave on beforeunload dialog to close the last tab and exit cleanly\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("beforeunload smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn beforeunload_blocks_window_close_until_confirmed_with_cef() {
    use crate::common::LocalHttpServer;

    let _live_guard = lock_live_smoke();
    let mut server = LocalHttpServer::start(|path| match path {
        "/clean" => (
            "200 OK",
            "text/html; charset=utf-8",
            b"<!doctype html><html><head><title>Clean Tab</title></head><body>clean</body></html>"
                .to_vec(),
        ),
        _ => (
            "200 OK",
            "text/html; charset=utf-8",
            DIRTY_BEFOREUNLOAD_HTML.to_vec(),
        ),
    });

    let work_dir = SmokeWorkDir::new("beforeunload-window-close");
    let clean_url = server.url("/clean");
    let dirty_url = server.url("/dirty");
    work_dir.write_profile(
        "session.cfg",
        format!(
            "active_index = 1\ntab = 0\t{clean_url}\tClean Tab\ntab = 0\t{dirty_url}\tDirty Tab\n"
        ),
    );
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nunload_background_tabs_on_startup = false\nauto_load_unloaded_tabs = true\n",
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let load_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < load_deadline {
        let out = session.stdout();
        if out.contains("TabId(2) loading=false")
            || out.contains("title=\"Dirty Tab\"")
            || out.contains("Main frame finished loading")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let main_gpui_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(
        !main_gpui_hwnd.is_null(),
        "expected main browser window HWND"
    );

    std::thread::sleep(Duration::from_millis(350));
    activate_dirty_cef_page(main_gpui_hwnd, pid);
    std::thread::sleep(Duration::from_millis(250));

    crate::common::post_close(main_gpui_hwnd);
    let (saw_prompt, saw_modal_window) =
        wait_beforeunload_prompt_and_modal(&mut session, pid, Duration::from_secs(6));
    let (still_alive_after_prompt, exited_cleanly) =
        confirm_beforeunload_modal_and_wait_exit(&mut session, pid, main_gpui_hwnd);
    let (stdout, stderr) = session.finish_and_read_logs();
    server.stop();

    assert!(
        saw_prompt,
        "expected WM_CLOSE to trigger CEF beforeunload confirmation\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_modal_window,
        "expected Vetra beforeunload modal dialog window to open on WM_CLOSE\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        still_alive_after_prompt,
        "expected browser window to stay open while beforeunload dialog is shown\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "expected confirming Leave on beforeunload dialog to finish closing the window cleanly\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("beforeunload window close smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_beforeunload_prompt_count(session: &mut VetraSession, expected: usize, secs: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline && session.is_running() {
        if session
            .stdout()
            .matches("CEF requested beforeunload confirmation")
            .count()
            >= expected
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn beforeunload_two_dirty_tabs_both_prompt_on_window_close_with_cef() {
    use crate::common::{LocalHttpServer, find_all_gpui_window_hwnds};
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    const VK_RETURN: usize = 0x0D;

    let _live_guard = lock_live_smoke();
    let mut server = LocalHttpServer::start(|_path| {
        (
            "200 OK",
            "text/html; charset=utf-8",
            DIRTY_BEFOREUNLOAD_HTML.to_vec(),
        )
    });

    let work_dir = SmokeWorkDir::new("beforeunload-two-dirty");
    let dirty_url = server.url("/dirty");
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 1\ntab = 0\t{dirty_url}\tDirty 1\ntab = 0\t{dirty_url}\tDirty 2\n"),
    );
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nunload_background_tabs_on_startup = false\nauto_load_unloaded_tabs = true\n",
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let load_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < load_deadline {
        if session.stdout().matches("loading=false").count() >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let main_gpui_hwnd = find_live_gpui_window_hwnd(pid);
    std::thread::sleep(Duration::from_millis(250));
    activate_dirty_cef_page(main_gpui_hwnd, pid);
    std::thread::sleep(Duration::from_millis(180));

    work_dir.write_profile("init.js", "vetra.tabs.activate(0);\n");
    std::thread::sleep(Duration::from_millis(350));
    activate_dirty_cef_page(main_gpui_hwnd, pid);
    std::thread::sleep(Duration::from_millis(180));

    crate::common::post_close(main_gpui_hwnd);
    let saw_first = wait_beforeunload_prompt_count(&mut session, 1, 6);
    if saw_first {
        let mut ready_modal = std::ptr::null_mut();
        let modal_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < modal_deadline && session.is_running() {
            if let Some(candidate) = find_all_gpui_window_hwnds(pid)
                .into_iter()
                .find(|&h| h != main_gpui_hwnd && unsafe { IsWindowVisible(h) } != 0)
            {
                ready_modal = candidate;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if !ready_modal.is_null() {
            crate::common::pump_window_paint(ready_modal);
            std::thread::sleep(Duration::from_millis(60));
            post_modal_key(ready_modal, VK_RETURN, 0x001C_0001);
        }
    }

    let saw_second = wait_beforeunload_prompt_count(&mut session, 2, 6);
    let (stdout, stderr) = session.finish_and_read_logs();
    server.stop();

    assert!(
        saw_first,
        "expected first dirty tab to prompt beforeunload\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_second,
        "expected second dirty tab to prompt beforeunload while first is deferred\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("beforeunload two dirty tabs", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn trigger_f8_unload_and_wait_modal(session: &mut VetraSession, expected_count: usize) -> bool {
    use crate::common::{find_all_gpui_window_hwnds, focus_and_press_cef_key};
    const VK_F8: usize = 0x77;

    let pid = session.pid();
    let _ = focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
    let mut last_attempt = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && session.is_running() {
        let out = session.stdout();
        let prompt_count = out
            .matches("CEF requested beforeunload confirmation")
            .count();
        if prompt_count >= expected_count && find_all_gpui_window_hwnds(pid).len() >= 2 {
            return true;
        }
        let intercept_count = out.matches("Intercepted browser shortcut in CEF").count();
        if intercept_count < expected_count && last_attempt.elapsed() >= Duration::from_millis(750)
        {
            let _ = focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
            last_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn beforeunload_blocks_unload_tab_until_confirmed_with_cef() {
    use crate::common::{LocalHttpServer, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd};
    const VK_ESCAPE: usize = 0x1B;
    const VK_RETURN: usize = 0x0D;

    let _live_guard = lock_live_smoke();
    let mut server = LocalHttpServer::start(|_| {
        (
            "200 OK",
            "text/html; charset=utf-8",
            DIRTY_BEFOREUNLOAD_HTML.to_vec(),
        )
    });
    let url = server.url("/dirty");

    let work_dir = SmokeWorkDir::new("beforeunload-unload-tab");
    work_dir.write_profile("settings.cfg", "language = en\nshortcut.unload_tab = F8\n");
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{url}\tDirty Unload\n"),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let load_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < load_deadline && !session.stdout().contains("loading=false") {
        std::thread::sleep(Duration::from_millis(80));
    }

    let main_gpui_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!main_gpui_hwnd.is_null(), "expected main GPUI HWND");
    assert!(
        !find_cef_widget_child_hwnd(main_gpui_hwnd).is_null(),
        "expected live CEF widget HWND"
    );

    std::thread::sleep(Duration::from_millis(300));
    activate_dirty_cef_page(main_gpui_hwnd, pid);
    std::thread::sleep(Duration::from_millis(250));

    let saw_first_prompt = trigger_f8_unload_and_wait_modal(&mut session, 1);
    let kept_loaded_before_answer = !find_cef_widget_child_hwnd(main_gpui_hwnd).is_null();

    // Cancel first -> tab MUST remain loaded and re-prompt on the next unload attempt.
    if saw_first_prompt {
        std::thread::sleep(Duration::from_millis(120));
        if let Some(m) = find_all_gpui_window_hwnds(pid)
            .into_iter()
            .find(|&h| h != main_gpui_hwnd)
        {
            post_modal_key(m, VK_ESCAPE, 0x0001_0001);
        }
        let dl = Instant::now() + Duration::from_secs(2);
        while Instant::now() < dl && find_all_gpui_window_hwnds(pid).len() > 1 {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    std::thread::sleep(Duration::from_millis(120));
    let still_loaded_after_cancel = !find_cef_widget_child_hwnd(main_gpui_hwnd).is_null();

    // Trigger unload again -> confirm Leave -> tab MUST unload.
    let saw_second_prompt = trigger_f8_unload_and_wait_modal(&mut session, 2);
    if saw_second_prompt {
        std::thread::sleep(Duration::from_millis(120));
        if let Some(m) = find_all_gpui_window_hwnds(pid)
            .into_iter()
            .find(|&h| h != main_gpui_hwnd)
        {
            post_modal_key(m, VK_RETURN, 0x001C_0001);
        }
    }

    let unload_dl = Instant::now() + Duration::from_secs(6);
    let mut unloaded_after_leave = false;
    while Instant::now() < unload_dl && session.is_running() {
        if session.stdout().contains("Manually unloaded tab")
            && find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid)).is_null()
        {
            unloaded_after_leave = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    let exited_cleanly = session.close_gracefully(main_gpui_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();
    server.stop();

    assert!(
        saw_first_prompt && kept_loaded_before_answer && still_loaded_after_cancel,
        "expected F8 beforeunload prompt, stay loaded while open, and stay loaded after cancel ({saw_first_prompt}, {kept_loaded_before_answer}, {still_loaded_after_cancel})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_second_prompt && unloaded_after_leave && exited_cleanly,
        "expected re-prompt, unload on Leave, and clean exit ({saw_second_prompt}, {unloaded_after_leave}, {exited_cleanly})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("beforeunload unload tab", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[derive(Default)]
struct StartupStaggerCounters {
    active: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    bg0: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    bg2: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    bg3: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    arrival_order: std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl StartupStaggerCounters {
    fn start_server(&self, hold_port: u16) -> crate::common::LocalHttpServer {
        use std::sync::atomic::Ordering;
        let active = self.active.clone();
        let bg0 = self.bg0.clone();
        let bg2 = self.bg2.clone();
        let bg3 = self.bg3.clone();
        let arrival = self.arrival_order.clone();

        crate::common::LocalHttpServer::start(move |path| match path {
            "/active" => {
                active.fetch_add(1, Ordering::AcqRel);
                arrival.lock().expect("arrival lock").push("active");
                let html = format!(
                    "<!doctype html><html><head><title>Active 1</title></head><body>Active<img src=\"http://127.0.0.1:{hold_port}/hold.png\" /></body></html>"
                );
                ("200 OK", "text/html; charset=utf-8", html.into_bytes())
            }
            "/bg0" => {
                bg0.fetch_add(1, Ordering::AcqRel);
                arrival.lock().expect("arrival lock").push("bg0");
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    b"<!doctype html><html><head><title>Bg 0</title></head><body>Bg0</body></html>"
                        .to_vec(),
                )
            }
            "/bg2" => {
                bg2.fetch_add(1, Ordering::AcqRel);
                arrival.lock().expect("arrival lock").push("bg2");
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    b"<!doctype html><html><head><title>Bg 2</title></head><body>Bg2</body></html>"
                        .to_vec(),
                )
            }
            "/bg3" => {
                bg3.fetch_add(1, Ordering::AcqRel);
                arrival.lock().expect("arrival lock").push("bg3");
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    b"<!doctype html><html><head><title>Bg 3</title></head><body>Bg3</body></html>"
                        .to_vec(),
                )
            }
            _ => ("200 OK", "text/plain", b"ok".to_vec()),
        })
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_fast_relaunch_waits_for_shutdown_lock(work_dir: &SmokeWorkDir) {
    let guard = vetra_core::ProfileShutdownGuard::acquire(work_dir.profile_dir())
        .expect("acquire profile shutdown guard");
    let release_thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(guard);
    });

    let mut session2 =
        VetraSession::spawn_with(work_dir, "cef", "2", &[], &[("VETRA_LOG", "debug")]);
    release_thread.join().expect("join shutdown guard thread");

    let mut opened2 = false;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline && session2.is_running() {
        if session2.stdout().contains("GPUI window opened") {
            opened2 = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let hwnd2 = if opened2 {
        find_live_gpui_window_hwnd(session2.pid())
    } else {
        std::ptr::null_mut()
    };
    let clean2 = if hwnd2.is_null() {
        false
    } else {
        session2.close_gracefully(hwnd2, Duration::from_secs(6))
    };
    let (stdout2, stderr2) = session2.finish_and_read_logs();

    assert!(
        opened2 && clean2,
        "expected relaunched session2 to wait for background shutdown lock and open cleanly\nSTDOUT:\n{stdout2}\nSTDERR:\n{stderr2}"
    );
    assert!(
        stdout2.contains("Waited for exiting Vetra instance to finish background profile shutdown"),
        "expected debug log confirming session2 waited on ProfileShutdownGuard\nSTDOUT:\n{stdout2}"
    );
    assert_no_fatal_logs("fast relaunch session2", &stdout2, &stderr2);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_startup_queue_drain_and_close(
    work_dir: &SmokeWorkDir,
    mut session1: VetraSession,
    held_stream: Option<std::net::TcpStream>,
    counters: &StartupStaggerCounters,
) {
    use std::io::Write;
    use std::sync::atomic::Ordering;

    if let Some(mut stream) = held_stream {
        let _ = stream.write_all(
            b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        let _ = stream.flush();
    }
    work_dir.write_profile("init.js", "// clean\n");

    let drain_dl = Instant::now() + Duration::from_secs(10);
    while Instant::now() < drain_dl
        && (counters.bg0.load(Ordering::Acquire) < 1 || counters.bg2.load(Ordering::Acquire) < 1)
    {
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(
        counters.arrival_order.lock().expect("arrival lock").clone(),
        vec!["active", "bg3", "bg0", "bg2"],
        "expected active tab first, promoted Tab 3 second, then remaining queue [bg0, bg2] without duplicates"
    );
    assert_eq!(
        (
            counters.active.load(Ordering::Acquire),
            counters.bg0.load(Ordering::Acquire),
            counters.bg2.load(Ordering::Acquire),
            counters.bg3.load(Ordering::Acquire),
        ),
        (1, 1, 1, 1),
        "each restored tab must load exactly once"
    );

    let hwnd1 = find_live_gpui_window_hwnd(session1.pid());
    assert!(!hwnd1.is_null(), "expected live GPUI window on session1");
    let clean1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();
    assert!(
        clean1,
        "expected fast clean exit with 4 loaded web tabs\nSTDOUT:\n{stdout1}\nSTDERR:\n{stderr1}"
    );
    assert_no_fatal_logs("startup stagger session1", &stdout1, &stderr1);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn startup_staggers_background_tabs_promotes_out_of_order_click_and_coordinates_fast_relaunch_with_cef()
 {
    use std::net::TcpListener;
    use std::sync::atomic::Ordering;

    let _live_guard = lock_live_smoke();
    let hold_listener = TcpListener::bind("127.0.0.1:0").expect("bind hold listener");
    hold_listener
        .set_nonblocking(true)
        .expect("set hold listener nonblocking");
    let hold_port = hold_listener.local_addr().expect("hold addr").port();

    let counters = StartupStaggerCounters::default();
    let mut server = counters.start_server(hold_port);

    let work_dir = SmokeWorkDir::new("startup-stagger-and-fast-relaunch");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\n",
    );
    let (u_bg0, u_active, u_bg2, u_bg3) = (
        server.url("/bg0"),
        server.url("/active"),
        server.url("/bg2"),
        server.url("/bg3"),
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "active_index = 1\ntab = 0\t{u_bg0}\tBg 0\ntab = 0\t{u_active}\tActive 1\ntab = 0\t{u_bg2}\tBg 2\ntab = 0\t{u_bg3}\tBg 3\n"
        ),
    );

    let mut session1 = VetraSession::spawn(&work_dir, "cef");
    let mut held_stream = None;
    let active_dl = Instant::now() + Duration::from_secs(10);
    while Instant::now() < active_dl {
        assert!(session1.is_running(), "session1 exited early during boot");
        if held_stream.is_none()
            && let Ok((stream, _)) = hold_listener.accept()
        {
            held_stream = Some(stream);
        }
        if counters.active.load(Ordering::Acquire) >= 1 && held_stream.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(counters.active.load(Ordering::Acquire), 1);
    assert_eq!(
        (
            counters.bg0.load(Ordering::Acquire),
            counters.bg2.load(Ordering::Acquire),
            counters.bg3.load(Ordering::Acquire),
        ),
        (0, 0, 0),
        "background tabs must wait in StartupLoadQueue while active tab is loading"
    );

    // Promote Tab 3 out of order while background tabs are still queued.
    work_dir.write_profile("init.js", "vetra.tabs.activate(3);\n");
    let promote_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < promote_dl && counters.bg3.load(Ordering::Acquire) < 1 {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(counters.bg3.load(Ordering::Acquire), 1);

    verify_startup_queue_drain_and_close(&work_dir, session1, held_stream, &counters);
    verify_fast_relaunch_waits_for_shutdown_lock(&work_dir);
    server.stop();
}
