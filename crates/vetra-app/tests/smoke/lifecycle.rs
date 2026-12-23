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
        if log.contains("smoke-close-ok") && log.contains("Unloading tab: closing CEF browser host")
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
        stdout.contains("Unloading tab: closing CEF browser host"),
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
        stdout.contains("Unloading tab: closing CEF browser host"),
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
