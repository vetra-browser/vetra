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
#[test]
fn switches_live_cef_tabs_with_overlapped_z_order_and_unclipped_host() {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_CHILD, GW_HWNDNEXT, GWL_STYLE, GetClassNameW, GetWindow, GetWindowLongPtrW,
        WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
    };

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct DirectCefChild {
        hwnd: usize,
        self_visible: bool,
        clips_siblings: bool,
    }

    fn snapshot_direct_cef_children(parent_hwnd: HWND) -> Vec<DirectCefChild> {
        let mut out = Vec::new();
        let mut cur = unsafe { GetWindow(parent_hwnd, GW_CHILD) };
        while !cur.is_null() {
            let mut buf = [0u16; 64];
            let len = unsafe { GetClassNameW(cur, buf.as_mut_ptr(), buf.len() as i32) };
            if len > 0 {
                let class_name = String::from_utf16_lossy(&buf[..len as usize]);
                if class_name == "CefBrowserWindow" || is_chrome_widget_win_class(&class_name) {
                    let style = unsafe { GetWindowLongPtrW(cur, GWL_STYLE) };
                    out.push(DirectCefChild {
                        hwnd: cur as usize,
                        self_visible: (style & (WS_VISIBLE as isize)) != 0,
                        clips_siblings: (style & (WS_CLIPSIBLINGS as isize)) != 0,
                    });
                }
            }
            cur = unsafe { GetWindow(cur, GW_HWNDNEXT) };
        }
        out
    }

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("tab-switch-flicker");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let mut gpui_hwnd: HWND = std::ptr::null_mut();
    let mut tab0_hwnd = 0usize;
    let ready_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < ready_deadline {
        if !session.is_running() {
            break;
        }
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

    let mut host_clips_children = true;
    let mut tab1_hwnd = 0usize;
    let mut settled_tab1_only = false;
    let mut saw_overlapped_handoff_to_tab0 = false;
    let mut tab0_top_during_handoff = false;
    let mut any_clips_siblings = false;
    let mut settled_tab0_only = false;
    let mut saw_overlapped_close_to_tab1 = false;
    let mut tab1_top_during_close = false;
    let mut settled_after_close = false;

    if !gpui_hwnd.is_null() && tab0_hwnd != 0 {
        // Give CEF at least a couple of ticks so any host style hook would have run.
        std::thread::sleep(Duration::from_millis(120));
        let host_style = unsafe { GetWindowLongPtrW(gpui_hwnd, GWL_STYLE) };
        host_clips_children = (host_style & (WS_CLIPCHILDREN as isize)) != 0;

        // Open a second live web tab (`chrome://version` loads locally with zero network dependency).
        work_dir.write_profile(
            "init.js",
            r#"
vetra.tabs.open("chrome://version");
vetra.log("smoke-switch-opened-tab1");
"#,
        );

        let open_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < open_deadline {
            let children = snapshot_direct_cef_children(gpui_hwnd);
            if children.len() == 2 {
                any_clips_siblings |= children.iter().any(|c| c.clips_siblings);
                if let Some(other) = children.iter().find(|c| c.hwnd != tab0_hwnd) {
                    tab1_hwnd = other.hwnd;
                }
                let vis: Vec<usize> = children
                    .iter()
                    .filter(|c| c.self_visible)
                    .map(|c| c.hwnd)
                    .collect();
                if tab1_hwnd != 0 && vis == vec![tab1_hwnd] {
                    settled_tab1_only = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }

        // Let `chrome://version` finish initial rendering, then switch back to already-live Tab 0
        // and sample direct CEF child HWNDs at 2ms cadence across the handoff + settle phases.
        std::thread::sleep(Duration::from_millis(250));
        work_dir.write_profile(
            "init.js",
            r#"
vetra.tabs.activate(0);
vetra.log("smoke-switch-activated-tab0");
"#,
        );

        let switch_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < switch_deadline {
            let children = snapshot_direct_cef_children(gpui_hwnd);
            any_clips_siblings |= children.iter().any(|c| c.clips_siblings);
            let vis: Vec<usize> = children
                .iter()
                .filter(|c| c.self_visible)
                .map(|c| c.hwnd)
                .collect();
            if vis.len() == 2 {
                saw_overlapped_handoff_to_tab0 = true;
                if vis.first().copied() == Some(tab0_hwnd) {
                    tab0_top_during_handoff = true;
                }
            } else if saw_overlapped_handoff_to_tab0 && vis == vec![tab0_hwnd] {
                settled_tab0_only = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }

        // Now close active Tab 0 while Tab 1 is alive and hidden; Tab 0 must stay visible
        // underneath Tab 1 during the grace window so closing an active tab never flashes
        // the bare theme backdrop before Tab 1 commits its DirectComposition frame.
        std::thread::sleep(Duration::from_millis(150));
        work_dir.write_profile(
            "init.js",
            r#"
vetra.tabs.closeActive();
vetra.log("smoke-switch-closed-tab0");
"#,
        );

        let close_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < close_deadline {
            let children = snapshot_direct_cef_children(gpui_hwnd);
            any_clips_siblings |= children.iter().any(|c| c.clips_siblings);
            let vis: Vec<usize> = children
                .iter()
                .filter(|c| c.self_visible)
                .map(|c| c.hwnd)
                .collect();
            if vis.len() == 2 {
                saw_overlapped_close_to_tab1 = true;
                if vis.first().copied() == Some(tab1_hwnd) {
                    tab1_top_during_close = true;
                }
            } else if children.len() == 1 && vis == vec![tab1_hwnd] {
                settled_after_close = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    let exited_cleanly = session.close_gracefully(gpui_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        !gpui_hwnd.is_null() && tab0_hwnd != 0,
        "expected initial GPUI window and live CEF child HWND\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !host_clips_children,
        "GPUI WS_EX_NOREDIRECTIONBITMAP host HWND must NOT set WS_CLIPCHILDREN (which punches a see-through DWM hole during tab switches)\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        settled_tab1_only,
        "expected second live tab to settle as the sole visible CEF child HWND\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !any_clips_siblings,
        "CEF child HWNDs must NOT set WS_CLIPSIBLINGS (which clips the outgoing tab before the incoming tab commits its DirectComposition frame)\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_overlapped_handoff_to_tab0 && tab0_top_during_handoff,
        "expected incoming tab HWND at HWND_TOP while outgoing tab stays visible underneath during handoff (saw_overlap={saw_overlapped_handoff_to_tab0}, tab0_top={tab0_top_during_handoff})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        settled_tab0_only,
        "expected outgoing tab HWND to hide cleanly after handoff grace expires\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_overlapped_close_to_tab1 && tab1_top_during_close,
        "expected closing active tab HWND to stay visible underneath incoming live tab at HWND_TOP during close handoff (saw_overlap={saw_overlapped_close_to_tab1}, tab1_top={tab1_top_during_close})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        settled_after_close,
        "expected closed tab HWND to be destroyed cleanly after close handoff grace expires\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung on graceful window close (WM_CLOSE)\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("tab switch smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn beforeunload_keeps_tab_open_until_confirmed_with_cef() {
    use crate::common::{LocalHttpServer, focus_and_press_cef_key};

    let _live_guard = lock_live_smoke();
    let mut server = LocalHttpServer::start(|path| match path {
        "/" => (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html>
<html><body>
<input id="field" type="text" autofocus />
<script>
window.addEventListener("beforeunload", (e) => {
  e.preventDefault();
  e.returnValue = "";
});
</script>
</body></html>"#
                .to_vec(),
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
    while Instant::now() < ready_deadline {
        if !session.is_running() {
            break;
        }
        let log = session.stdout();
        if log.contains("GPUI window opened") && log.contains("TabId(1) loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Capture the main browser HWND before the `beforeunload` modal popup opens (both are `Zed::Window`).
    let main_gpui_hwnd = find_live_gpui_window_hwnd(pid);

    // Trigger user activation in the page so Chromium honors the `beforeunload` handler.
    // Click inside the input and send a real character (`'a'`), retrying briefly until Aura's
    // render widget surface is ready.
    const VK_A: usize = 0x41;
    std::thread::sleep(Duration::from_millis(350));
    {
        use crate::common::{find_cef_widget_child_hwnd, post_left_click};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            PostMessageW, WM_CHAR, WM_KEYDOWN, WM_KEYUP,
        };
        let cef_hwnd = find_cef_widget_child_hwnd(main_gpui_hwnd);
        if !cef_hwnd.is_null() {
            post_left_click(cef_hwnd, 40, 24);
            std::thread::sleep(Duration::from_millis(60));
            unsafe {
                let _ = PostMessageW(cef_hwnd, WM_KEYDOWN, VK_A, 0x001E_0001);
                let _ = PostMessageW(cef_hwnd, WM_CHAR, 'a' as usize, 0x001E_0001);
                let _ = PostMessageW(cef_hwnd, WM_KEYUP, VK_A, 0xC01E_0001u32 as isize);
            }
        } else {
            let _ = focus_and_press_cef_key(pid, VK_A, 0x001E_0001);
        }
    }
    std::thread::sleep(Duration::from_millis(250));

    // Request closing the active tab; it must remain open and trigger the custom modal instead
    // of closing before the user answers the confirmation dialog.
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.closeActive();
vetra.log("smoke-beforeunload-close-requested");
"#,
    );

    let prompt_deadline = Instant::now() + Duration::from_secs(6);
    let mut saw_prompt = false;
    let mut saw_modal_window = false;
    while Instant::now() < prompt_deadline {
        if !session.is_running() {
            break;
        }
        if session
            .stdout()
            .contains("CEF requested beforeunload confirmation")
        {
            saw_prompt = true;
            if crate::common::find_all_gpui_window_hwnds(pid).len() >= 2 {
                saw_modal_window = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    let modal_hwnd = crate::common::find_all_gpui_window_hwnds(pid)
        .into_iter()
        .find(|h| *h != main_gpui_hwnd)
        .unwrap_or(std::ptr::null_mut());
    let still_alive_after_prompt = session.is_running();
    let exited_cleanly = if still_alive_after_prompt && !modal_hwnd.is_null() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
        const VK_RETURN: usize = 0x0D;
        std::thread::sleep(Duration::from_millis(120));
        unsafe {
            let _ = PostMessageW(modal_hwnd, WM_KEYDOWN, VK_RETURN, 0x001C_0001);
            let _ = PostMessageW(modal_hwnd, WM_KEYUP, VK_RETURN, 0xC01C_0001u32 as isize);
        }
        session
            .wait_for_exit(Duration::from_secs(6))
            .is_some_and(|s| s.success())
    } else {
        false
    };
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
    use crate::common::{
        LocalHttpServer, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd,
        find_live_gpui_window_hwnd, post_left_click,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, WM_CHAR, WM_CLOSE, WM_KEYDOWN, WM_KEYUP,
    };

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
            br#"<!doctype html>
<html>
<head><title>Dirty Tab</title></head>
<body>
<input id="f" autofocus />
<script>
window.addEventListener('beforeunload', (e) => {
  e.preventDefault();
  e.returnValue = '';
});
</script>
</body>
</html>"#
                .to_vec(),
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

    // Wait for the dirty tab to finish loading.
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

    // Trigger user activation on the dirty tab so Chromium honors `beforeunload`.
    const VK_A: usize = 0x41;
    std::thread::sleep(Duration::from_millis(350));
    let cef_hwnd = find_cef_widget_child_hwnd(main_gpui_hwnd);
    if !cef_hwnd.is_null() {
        post_left_click(cef_hwnd, 40, 24);
        std::thread::sleep(Duration::from_millis(60));
        unsafe {
            let _ = PostMessageW(cef_hwnd, WM_KEYDOWN, VK_A, 0x001E_0001);
            let _ = PostMessageW(cef_hwnd, WM_CHAR, 'a' as usize, 0x001E_0001);
            let _ = PostMessageW(cef_hwnd, WM_KEYUP, VK_A, 0xC01E_0001u32 as isize);
        }
    }
    std::thread::sleep(Duration::from_millis(250));

    // Close the main window directly via WM_CLOSE (simulates clicking X / Alt+F4).
    // Tab 0 (clean) approves first, then Tab 1 (dirty) must block closing with a modal dialog.
    unsafe {
        let _ = PostMessageW(main_gpui_hwnd, WM_CLOSE, 0, 0);
    }

    let prompt_deadline = Instant::now() + Duration::from_secs(6);
    let mut saw_prompt = false;
    let mut saw_modal_window = false;
    while Instant::now() < prompt_deadline {
        if !session.is_running() {
            break;
        }
        if session
            .stdout()
            .contains("CEF requested beforeunload confirmation")
        {
            saw_prompt = true;
            if find_all_gpui_window_hwnds(pid).len() >= 2 {
                saw_modal_window = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    let modal_hwnd = find_all_gpui_window_hwnds(pid)
        .into_iter()
        .find(|h| *h != main_gpui_hwnd)
        .unwrap_or(std::ptr::null_mut());
    let still_alive_after_prompt = session.is_running();
    let exited_cleanly = if still_alive_after_prompt && !modal_hwnd.is_null() {
        const VK_RETURN: usize = 0x0D;
        crate::common::pump_window_paint(modal_hwnd);
        std::thread::sleep(Duration::from_millis(120));
        crate::common::pump_window_paint(modal_hwnd);
        unsafe {
            let _ = PostMessageW(modal_hwnd, WM_KEYDOWN, VK_RETURN, 0x001C_0001);
            let _ = PostMessageW(modal_hwnd, WM_KEYUP, VK_RETURN, 0xC01C_0001u32 as isize);
        }
        session
            .wait_for_exit(Duration::from_secs(6))
            .is_some_and(|s| s.success())
    } else {
        false
    };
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
#[test]
fn beforeunload_two_dirty_tabs_both_prompt_on_window_close_with_cef() {
    use crate::common::{
        LocalHttpServer, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd,
        find_live_gpui_window_hwnd, post_left_click,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindowVisible, PostMessageW, WM_CHAR, WM_CLOSE, WM_KEYDOWN, WM_KEYUP,
    };

    let _live_guard = lock_live_smoke();
    let mut server = LocalHttpServer::start(|_path| {
        (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html>
<html>
<head><title>Dirty Tab</title></head>
<body>
<input id="f" autofocus />
<script>
window.addEventListener('beforeunload', (e) => {
  e.preventDefault();
  e.returnValue = '';
});
</script>
</body>
</html>"#
                .to_vec(),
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
    const VK_A: usize = 0x41;
    const VK_RETURN: usize = 0x0D;
    let activate_and_type = |hwnd| {
        let cef_hwnd = find_cef_widget_child_hwnd(hwnd);
        if !cef_hwnd.is_null() {
            post_left_click(cef_hwnd, 40, 24);
            std::thread::sleep(Duration::from_millis(80));
            unsafe {
                let _ = PostMessageW(cef_hwnd, WM_KEYDOWN, VK_A, 0x001E_0001);
                let _ = PostMessageW(cef_hwnd, WM_CHAR, 'a' as usize, 0x001E_0001);
                let _ = PostMessageW(cef_hwnd, WM_KEYUP, VK_A, 0xC01E_0001u32 as isize);
            }
            std::thread::sleep(Duration::from_millis(180));
        }
    };

    // Dirty tab 2 (currently active).
    std::thread::sleep(Duration::from_millis(250));
    activate_and_type(main_gpui_hwnd);

    // Switch to tab 1 via init.js and dirty it too.
    work_dir.write_profile("init.js", "vetra.tabs.activate(0);\n");
    std::thread::sleep(Duration::from_millis(350));
    activate_and_type(main_gpui_hwnd);

    // Now close the window via WM_CLOSE: tab 1 should prompt first.
    unsafe {
        let _ = PostMessageW(main_gpui_hwnd, WM_CLOSE, 0, 0);
    }

    let wait_for_prompts = |session: &mut VetraSession, expected: usize, secs: u64| -> bool {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < deadline {
            if !session.is_running() {
                break;
            }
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
    };

    let saw_first = wait_for_prompts(&mut session, 1, 6);
    if saw_first {
        let mut ready_modal = std::ptr::null_mut();
        let modal_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < modal_deadline && session.is_running() {
            if let Some(candidate) = find_all_gpui_window_hwnds(pid)
                .into_iter()
                .find(|h| *h != main_gpui_hwnd && unsafe { IsWindowVisible(*h) } != 0)
            {
                ready_modal = candidate;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if !ready_modal.is_null() {
            crate::common::pump_window_paint(ready_modal);
            std::thread::sleep(Duration::from_millis(60));
            crate::common::pump_window_paint(ready_modal);
            unsafe {
                let _ = PostMessageW(ready_modal, WM_KEYDOWN, VK_RETURN, 0x001C_0001);
                let _ = PostMessageW(ready_modal, WM_KEYUP, VK_RETURN, 0xC01C_0001u32 as isize);
            }
        }
    }

    let saw_second = wait_for_prompts(&mut session, 2, 6);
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
#[test]
fn beforeunload_blocks_unload_tab_until_confirmed_with_cef() {
    use crate::common::{
        LocalHttpServer, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd,
        find_live_gpui_window_hwnd, focus_and_press_cef_key, post_left_click,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, WM_CHAR, WM_KEYDOWN, WM_KEYUP,
    };

    let _live_guard = lock_live_smoke();
    let mut server = LocalHttpServer::start(|_| {
        (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html>
<html>
<head><title>Dirty Unload</title></head>
<body>
<input id="f" type="text" autofocus />
<script>
window.addEventListener('beforeunload', (e) => {
  e.preventDefault();
  e.returnValue = '';
});
</script>
</body>
</html>"#
                .to_vec(),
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
    while Instant::now() < load_deadline {
        if session.stdout().contains("loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let main_gpui_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!main_gpui_hwnd.is_null(), "expected main GPUI HWND");
    let cef_hwnd = find_cef_widget_child_hwnd(main_gpui_hwnd);
    assert!(!cef_hwnd.is_null(), "expected live CEF widget HWND");

    // Trigger user activation in the page so Chromium honors the `beforeunload` handler.
    std::thread::sleep(Duration::from_millis(300));
    post_left_click(cef_hwnd, 40, 24);
    std::thread::sleep(Duration::from_millis(80));
    const VK_A: usize = 0x41;
    unsafe {
        let _ = PostMessageW(cef_hwnd, WM_KEYDOWN, VK_A, 0x001E_0001);
        let _ = PostMessageW(cef_hwnd, WM_CHAR, 'a' as usize, 0x001E_0001);
        let _ = PostMessageW(cef_hwnd, WM_KEYUP, VK_A, 0xC01E_0001u32 as isize);
    }
    std::thread::sleep(Duration::from_millis(250));

    // Trigger manual tab unload via hot-key F8.
    const VK_F8: usize = 0x77;
    const VK_ESCAPE: usize = 0x1B;
    const VK_RETURN: usize = 0x0D;
    let trigger_f8_and_wait_for_modal =
        |session: &mut VetraSession, expected_count: usize| -> bool {
            let _ = focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
            let mut last_attempt = Instant::now();
            let deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < deadline {
                if !session.is_running() {
                    return false;
                }
                let out = session.stdout();
                let prompt_count = out
                    .matches("CEF requested beforeunload confirmation")
                    .count();
                if prompt_count >= expected_count && find_all_gpui_window_hwnds(pid).len() >= 2 {
                    return true;
                }
                let intercept_count = out.matches("Intercepted browser shortcut in CEF").count();
                if intercept_count < expected_count
                    && last_attempt.elapsed() >= Duration::from_millis(750)
                {
                    let _ = focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
                    last_attempt = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            false
        };

    let saw_first_prompt = trigger_f8_and_wait_for_modal(&mut session, 1);
    let kept_loaded_before_answer = !find_cef_widget_child_hwnd(main_gpui_hwnd).is_null();

    // Cancel first -> tab MUST remain loaded and re-prompt on the next unload attempt.
    if saw_first_prompt {
        std::thread::sleep(Duration::from_millis(120));
        if let Some(modal_hwnd) = find_all_gpui_window_hwnds(pid)
            .into_iter()
            .find(|h| *h != main_gpui_hwnd)
        {
            crate::common::pump_window_paint(modal_hwnd);
            unsafe {
                let _ = PostMessageW(modal_hwnd, WM_KEYDOWN, VK_ESCAPE, 0x0001_0001);
                let _ = PostMessageW(modal_hwnd, WM_KEYUP, VK_ESCAPE, 0xC001_0001u32 as isize);
            }
        }
        let close_modal_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < close_modal_deadline && find_all_gpui_window_hwnds(pid).len() > 1 {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    std::thread::sleep(Duration::from_millis(120));
    let still_loaded_after_cancel = !find_cef_widget_child_hwnd(main_gpui_hwnd).is_null();

    // Trigger unload again -> must re-prompt; confirm Leave -> tab MUST unload.
    let saw_second_prompt = trigger_f8_and_wait_for_modal(&mut session, 2);
    if saw_second_prompt {
        std::thread::sleep(Duration::from_millis(120));
        if let Some(modal_hwnd) = find_all_gpui_window_hwnds(pid)
            .into_iter()
            .find(|h| *h != main_gpui_hwnd)
        {
            crate::common::pump_window_paint(modal_hwnd);
            unsafe {
                let _ = PostMessageW(modal_hwnd, WM_KEYDOWN, VK_RETURN, 0x001C_0001);
                let _ = PostMessageW(modal_hwnd, WM_KEYUP, VK_RETURN, 0xC01C_0001u32 as isize);
            }
        }
    }

    let unload_deadline = Instant::now() + Duration::from_secs(6);
    let mut unloaded_after_leave = false;
    while Instant::now() < unload_deadline {
        if !session.is_running() {
            break;
        }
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
        saw_first_prompt,
        "expected manual unload via F8 to request beforeunload confirmation\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        kept_loaded_before_answer,
        "expected tab to stay loaded while beforeunload dialog is open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        still_loaded_after_cancel,
        "expected cancelling beforeunload to keep tab loaded\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_second_prompt,
        "expected second manual unload attempt to re-prompt beforeunload\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        unloaded_after_leave,
        "expected confirming Leave to unload the tab and hide CEF HWND\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "expected clean exit after unloading dirty tab\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("beforeunload unload tab", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn startup_staggers_background_tabs_promotes_out_of_order_click_and_coordinates_fast_relaunch_with_cef()
 {
    use crate::common::LocalHttpServer;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    let _live_guard = lock_live_smoke();

    // Dedicated subresource hold listener so Tab 1 (`/active`) stays `is_loading = true`
    // without blocking `LocalHttpServer`'s single-thread accept loop.
    let hold_listener = TcpListener::bind("127.0.0.1:0").expect("bind hold listener");
    hold_listener
        .set_nonblocking(true)
        .expect("set hold listener nonblocking");
    let hold_port = hold_listener.local_addr().expect("hold addr").port();

    let active_hits = Arc::new(AtomicUsize::new(0));
    let bg0_hits = Arc::new(AtomicUsize::new(0));
    let bg2_hits = Arc::new(AtomicUsize::new(0));
    let bg3_hits = Arc::new(AtomicUsize::new(0));
    let arrival_order: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));

    let active_hits_srv = active_hits.clone();
    let bg0_hits_srv = bg0_hits.clone();
    let bg2_hits_srv = bg2_hits.clone();
    let bg3_hits_srv = bg3_hits.clone();
    let arrival_srv = arrival_order.clone();

    let mut server = LocalHttpServer::start(move |path| match path {
        "/active" => {
            active_hits_srv.fetch_add(1, Ordering::AcqRel);
            arrival_srv.lock().expect("arrival lock").push("active");
            let html = format!(
                "<!doctype html><html><head><title>Active 1</title></head><body>Active<img src=\"http://127.0.0.1:{hold_port}/hold.png\" /></body></html>"
            );
            ("200 OK", "text/html; charset=utf-8", html.into_bytes())
        }
        "/bg0" => {
            bg0_hits_srv.fetch_add(1, Ordering::AcqRel);
            arrival_srv.lock().expect("arrival lock").push("bg0");
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Bg 0</title></head><body>Bg0</body></html>"
                    .to_vec(),
            )
        }
        "/bg2" => {
            bg2_hits_srv.fetch_add(1, Ordering::AcqRel);
            arrival_srv.lock().expect("arrival lock").push("bg2");
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Bg 2</title></head><body>Bg2</body></html>"
                    .to_vec(),
            )
        }
        "/bg3" => {
            bg3_hits_srv.fetch_add(1, Ordering::AcqRel);
            arrival_srv.lock().expect("arrival lock").push("bg3");
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Bg 3</title></head><body>Bg3</body></html>"
                    .to_vec(),
            )
        }
        _ => ("200 OK", "text/plain", b"ok".to_vec()),
    });

    let work_dir = SmokeWorkDir::new("startup-stagger-and-fast-relaunch");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\n",
    );
    let u_bg0 = server.url("/bg0");
    let u_active = server.url("/active");
    let u_bg2 = server.url("/bg2");
    let u_bg3 = server.url("/bg3");
    work_dir.write_profile(
        "session.cfg",
        format!(
            "active_index = 1\ntab = 0\t{u_bg0}\tBg 0\ntab = 0\t{u_active}\tActive 1\ntab = 0\t{u_bg2}\tBg 2\ntab = 0\t{u_bg3}\tBg 3\n"
        ),
    );

    let mut session1 = VetraSession::spawn(&work_dir, "cef");
    let pid1 = session1.pid();

    // 1. Wait for `/active` and its held subresource connection; verify zero background tabs
    //    stampede on Frame 0 while `/active` is loading.
    let mut held_stream = None;
    let active_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < active_deadline {
        assert!(session1.is_running(), "session1 exited early during boot");
        if held_stream.is_none()
            && let Ok((stream, _)) = hold_listener.accept()
        {
            held_stream = Some(stream);
        }
        if active_hits.load(Ordering::Acquire) >= 1 && held_stream.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        active_hits.load(Ordering::Acquire),
        1,
        "expected active tab to start loading immediately on Frame 0"
    );
    assert_eq!(
        (
            bg0_hits.load(Ordering::Acquire),
            bg2_hits.load(Ordering::Acquire),
            bg3_hits.load(Ordering::Acquire),
        ),
        (0, 0, 0),
        "background tabs must wait in StartupLoadQueue while active tab is loading"
    );

    // 2. User activates Tab 3 (`/bg3`) out of order while Tab 0, Tab 2, Tab 3 are still queued!
    work_dir.write_profile("init.js", "vetra.tabs.activate(3);\n");
    let promote_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < promote_deadline {
        if bg3_hits.load(Ordering::Acquire) >= 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        bg3_hits.load(Ordering::Acquire),
        1,
        "out-of-order activation of Tab 3 must load /bg3 immediately without waiting for queue"
    );

    // Release `/active`'s held subresource and clear `init.js` before relaunch.
    if let Some(mut stream) = held_stream.take() {
        let _ = stream.write_all(
            b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        let _ = stream.flush();
    }
    work_dir.write_profile("init.js", "// clean\n");

    // 3. Remaining queued tabs (`/bg0`, `/bg2`) must finish loading in order without re-loading `/bg3`.
    let drain_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < drain_deadline {
        if bg0_hits.load(Ordering::Acquire) >= 1 && bg2_hits.load(Ordering::Acquire) >= 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let recorded_order = arrival_order.lock().expect("arrival lock").clone();
    assert_eq!(
        recorded_order,
        vec!["active", "bg3", "bg0", "bg2"],
        "expected active tab first, promoted Tab 3 second, then remaining queue [bg0, bg2] without duplicates"
    );
    assert_eq!(
        (
            active_hits.load(Ordering::Acquire),
            bg0_hits.load(Ordering::Acquire),
            bg2_hits.load(Ordering::Acquire),
            bg3_hits.load(Ordering::Acquire),
        ),
        (1, 1, 1, 1),
        "each restored tab must load exactly once"
    );

    let hwnd1 = find_live_gpui_window_hwnd(pid1);
    assert!(!hwnd1.is_null(), "expected live GPUI window on session1");
    let clean1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();
    assert!(
        clean1,
        "expected fast clean exit with 4 loaded web tabs\nSTDOUT:\n{stdout1}\nSTDERR:\n{stderr1}"
    );
    assert_no_fatal_logs("startup stagger session1", &stdout1, &stderr1);

    // 4. Simulate an immediate relaunch while the previous process's background shutdown lock
    //    (`.shutdown.lock`) is still held for ~300ms; the new launch must wait cleanly and open.
    let guard = vetra_core::ProfileShutdownGuard::acquire(work_dir.profile_dir())
        .expect("acquire profile shutdown guard");
    let release_thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(guard);
    });

    let mut session2 =
        VetraSession::spawn_with(&work_dir, "cef", "2", &[], &[("VETRA_LOG", "debug")]);
    release_thread.join().expect("join shutdown guard thread");

    let mut opened2 = false;
    let open2_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < open2_deadline {
        if !session2.is_running() {
            break;
        }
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
    let clean2 = if !hwnd2.is_null() {
        session2.close_gracefully(hwnd2, Duration::from_secs(6))
    } else {
        false
    };
    let (stdout2, stderr2) = session2.finish_and_read_logs();
    server.stop();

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
