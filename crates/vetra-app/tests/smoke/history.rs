#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_and_wait_window_title,
    find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, lock_live_smoke, post_left_click,
    pump_window_paint, read_window_title,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::HWND;

#[cfg(all(feature = "cef", target_os = "windows"))]
fn child_rect_in_parent(parent: HWND, child: HWND) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    unsafe {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(child, &raw mut rc) == 0 {
            return None;
        }
        let mut pt = POINT { x: 0, y: 0 };
        if ClientToScreen(child, &raw mut pt) == 0 || ScreenToClient(parent, &raw mut pt) == 0 {
            return None;
        }
        Some((pt.x, pt.y, rc.right - rc.left, rc.bottom - rc.top))
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
struct HistoryNavUrls {
    url1: String,
    url2: String,
    url3: String,
    url_untouched: String,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_history_cfg(
    work_dir: &SmokeWorkDir,
    hwnd: HWND,
    timeout: Duration,
    pred: impl Fn(&vetra_core::BrowsingHistory) -> bool,
) -> vetra_core::BrowsingHistory {
    let mut latest = vetra_core::BrowsingHistory::new();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(hwnd);
        latest = vetra_core::BrowsingHistory::load_from_file(
            &work_dir.profile_dir().join("history.cfg"),
        );
        if pred(&latest) {
            return latest;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    latest
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn run_history_launch1(
    work_dir: &SmokeWorkDir,
    urls: &HistoryNavUrls,
) -> vetra_core::BrowsingHistory {
    let mut session1 = VetraSession::spawn_with(work_dir, "cef", "1", &[], &[]);
    let mut hwnd1 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(session1.is_running(), "launch 1 exited early");
        if session1.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session1.pid());
            if !candidate.is_null() && read_window_title(candidate) == "History Step One • Vetra"
            {
                hwnd1 = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        !hwnd1.is_null(),
        "expected Launch 1 to restore and load initial /step1 tab"
    );

    let nav_and_wait = |target_url: &str, marker: &str, expected_title: &str| -> bool {
        work_dir.write_profile(
            "init.js",
            format!("vetra.tabs.navigate(\"{target_url}\");\nvetra.log(\"{marker}\");\n"),
        );
        let dl = Instant::now() + Duration::from_secs(6);
        while Instant::now() < dl {
            if session1.stdout().contains(marker) && read_window_title(hwnd1) == expected_title {
                std::thread::sleep(Duration::from_millis(120));
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    };

    let ok_step2_first = nav_and_wait(&urls.url2, "hist-nav-step2-a", "History Step Two • Vetra");
    let ok_step2_dup = nav_and_wait(&urls.url2, "hist-nav-step2-dup", "History Step Two • Vetra");
    let ok_step3 = nav_and_wait(&urls.url3, "hist-nav-step3", "History Step Three • Vetra");
    let ok_step2_revisit = nav_and_wait(&urls.url2, "hist-nav-step2-b", "History Step Two • Vetra");

    work_dir.write_profile("init.js", "// clean startup\n");
    std::thread::sleep(Duration::from_millis(120));
    let clean1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();

    let saved_history =
        vetra_core::BrowsingHistory::load_from_file(&work_dir.profile_dir().join("history.cfg"));
    let saved_session =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .expect("expected session.cfg after launch 1");

    assert!(
        ok_step2_first && ok_step2_dup && ok_step3 && ok_step2_revisit && clean1,
        "Launch 1 navigation steps or clean close failed\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
    );
    let hist1_urls: Vec<(&str, &str)> = saved_history
        .entries()
        .iter()
        .map(|e| (e.url.as_str(), e.title.as_str()))
        .collect();
    assert_eq!(
        hist1_urls,
        vec![
            (urls.url2.as_str(), "History Step Two"),
            (urls.url3.as_str(), "History Step Three"),
            (urls.url2.as_str(), "History Step Two"),
            (urls.url1.as_str(), "History Step One"),
        ],
        "expected history.cfg to record loaded restored active tab (/step1), skip unloaded background tab (/untouched), collapse consecutive /step2, and keep /step2 -> /step3 -> /step2"
    );
    assert_eq!(saved_session.tabs.len(), 2);
    let saved_tab0 = &saved_session.tabs[0];
    let saved_nav_urls: Vec<&str> = saved_tab0.history.iter().map(|h| h.url.as_str()).collect();
    assert_eq!(
        saved_nav_urls,
        vec![
            urls.url1.as_str(),
            urls.url2.as_str(),
            urls.url3.as_str(),
            urls.url2.as_str()
        ],
        "expected session.cfg to persist full 4-step per-tab navigation stack"
    );
    assert_eq!(saved_tab0.history_index, 3);
    assert_no_fatal_logs("launch1", &stdout1, &stderr1);
    saved_history
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_launch2_restore_and_untouched(
    work_dir: &SmokeWorkDir,
    session2: &VetraSession,
    hwnd2: HWND,
    saved_history_1: &vetra_core::BrowsingHistory,
    urls: &HistoryNavUrls,
) {
    let hist_restore = wait_history_cfg(work_dir, hwnd2, Duration::from_secs(3), |h| {
        h.len() == 4 && h.entries()[0].visited_at_ms > saved_history_1.entries()[0].visited_at_ms
    });
    assert_eq!(
        hist_restore.len(),
        4,
        "expected restoring active /step2 on Launch 2 to update timestamp without duplicating"
    );

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(1);\nvetra.log(\"hist-activate-untouched-tab1\");\n",
    );
    let mut loaded_untouched = false;
    let dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < dl {
        if session2.stdout().contains("hist-activate-untouched-tab1")
            && read_window_title(hwnd2) == "Untouched Background • Vetra"
        {
            loaded_untouched = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let hist_untouched = wait_history_cfg(work_dir, hwnd2, Duration::from_secs(3), |h| {
        h.entries()
            .first()
            .is_some_and(|e| e.url == urls.url_untouched && e.title == "Untouched Background")
    });
    assert!(
        loaded_untouched
            && hist_untouched
                .entries()
                .iter()
                .map(|e| e.url.as_str())
                .collect::<Vec<_>>()
                == vec![
                    urls.url_untouched.as_str(),
                    urls.url2.as_str(),
                    urls.url3.as_str(),
                    urls.url2.as_str(),
                    urls.url1.as_str(),
                ],
        "expected activating unloaded background tab (/untouched) to load and record it in history (loaded={loaded_untouched}, entries={:?})",
        hist_untouched.entries()
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_launch2_reload_history_dedup(
    work_dir: &SmokeWorkDir,
    session2: &VetraSession,
    hwnd2: HWND,
    reload_xy: (i32, i32),
    urls: &HistoryNavUrls,
) {
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log(\"hist-back-to-tab0-for-reload\");\n",
    );
    let mut switched_back = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        if session2.stdout().contains("hist-back-to-tab0-for-reload")
            && read_window_title(hwnd2) == "History Step Two • Vetra"
        {
            switched_back = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    pump_window_paint(hwnd2);
    post_left_click(hwnd2, reload_xy.0, reload_xy.1);
    let hist_reload = wait_history_cfg(work_dir, hwnd2, Duration::from_secs(3), |h| {
        h.len() == 6 && h.entries().first().is_some_and(|e| e.url == urls.url2)
    });
    let first_reload_ts = hist_reload.entries().first().map_or(0, |e| e.visited_at_ms);
    assert!(
        switched_back
            && hist_reload
                .entries()
                .iter()
                .map(|e| e.url.as_str())
                .collect::<Vec<_>>()
                == vec![
                    urls.url2.as_str(),
                    urls.url_untouched.as_str(),
                    urls.url2.as_str(),
                    urls.url3.as_str(),
                    urls.url2.as_str(),
                    urls.url1.as_str(),
                ],
        "expected clicking #nav-reload on live Tab 0 (/step2) after /untouched to append a new top /step2 entry (switched={switched_back}, entries={:?})",
        hist_reload.entries()
    );

    std::thread::sleep(Duration::from_millis(20));
    pump_window_paint(hwnd2);
    post_left_click(hwnd2, reload_xy.0, reload_xy.1);
    let hist_reload2 = wait_history_cfg(work_dir, hwnd2, Duration::from_secs(3), |h| {
        h.len() == 6
            && h.entries()
                .first()
                .is_some_and(|e| e.url == urls.url2 && e.visited_at_ms > first_reload_ts)
    });
    assert!(
        hist_reload2.len() == 6
            && hist_reload2
                .entries()
                .first()
                .is_some_and(|e| e.url == urls.url2 && e.visited_at_ms > first_reload_ts),
        "expected consecutive #nav-reload while /step2 is already on top to update timestamp in place (first_ts={first_reload_ts}, entries={:?})",
        hist_reload2.entries()
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
struct HistoryToolbarButtons {
    back: (i32, i32),
    forward: (i32, i32),
    history: (i32, i32),
    reload: (i32, i32),
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_launch2_back_forward_and_history_page(
    work_dir: &SmokeWorkDir,
    hwnd2: HWND,
    buttons: &HistoryToolbarButtons,
) {
    let back_to_step3 = click_and_wait_window_title(
        hwnd2,
        buttons.back,
        "History Step Three • Vetra",
        Duration::from_secs(6),
    );
    std::thread::sleep(Duration::from_millis(100));
    let back_to_step2 = click_and_wait_window_title(
        hwnd2,
        buttons.back,
        "History Step Two • Vetra",
        Duration::from_secs(6),
    );
    std::thread::sleep(Duration::from_millis(100));
    let forward_to_step3 = click_and_wait_window_title(
        hwnd2,
        buttons.forward,
        "History Step Three • Vetra",
        Duration::from_secs(6),
    );
    std::thread::sleep(Duration::from_millis(100));
    let opened_history_page = click_and_wait_window_title(
        hwnd2,
        buttons.history,
        "History • Vetra",
        Duration::from_secs(6),
    );
    let cef_hidden_on_history = find_cef_widget_child_hwnd(hwnd2).is_null();
    let saved_hist_before_never =
        vetra_core::BrowsingHistory::load_from_file(&work_dir.profile_dir().join("history.cfg"));

    assert!(
        back_to_step3 && back_to_step2 && forward_to_step3,
        "expected #nav-back x2 and #nav-forward after browser restart to step through restored stack (back3={back_to_step3}, back2={back_to_step2}, fwd3={forward_to_step3})"
    );
    assert!(
        opened_history_page && cef_hidden_on_history,
        "expected #nav-history toolbar button to open vetra://history and hide CEF child HWND (opened={opened_history_page}, hidden={cef_hidden_on_history})"
    );
    assert!(
        !saved_hist_before_never
            .entries()
            .iter()
            .any(|e| e.url.starts_with("vetra://")),
        "internal vetra://history page must never be recorded into history.cfg"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_launch2_never_retention_and_exit(
    work_dir: &SmokeWorkDir,
    mut session2: VetraSession,
    hwnd2: HWND,
    back_xy: (i32, i32),
    urls: &HistoryNavUrls,
) {
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = true\nhistory_retention = never\nurl_bar_items = back, forward, history, reload, address_bar, menu\n",
    );
    let reloaded_never = session2.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4));
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log(\"hist-activated-tab0-under-never\");\n",
    );
    let mut reactivated = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        if session2
            .stdout()
            .contains("hist-activated-tab0-under-never")
            && read_window_title(hwnd2) == "History Step Three • Vetra"
        {
            reactivated = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let back_in_ram = reactivated
        && click_and_wait_window_title(
            hwnd2,
            back_xy,
            "History Step Two • Vetra",
            Duration::from_secs(6),
        );
    work_dir.write_profile("init.js", "// clean exit\n");

    let clean2 = session2.close_gracefully(hwnd2, Duration::from_secs(6));
    let (stdout2, stderr2) = session2.finish_and_read_logs();

    let saved_history_2 =
        vetra_core::BrowsingHistory::load_from_file(&work_dir.profile_dir().join("history.cfg"));
    let raw_session_2 = work_dir.read_profile("session.cfg");
    let saved_session_2 =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .expect("expected session.cfg after launch 2");

    assert!(
        reloaded_never && back_in_ram,
        "expected switching to history_retention=never to keep live in-memory Back working in open Tab 0 (reloaded={reloaded_never}, reactivated={reactivated}, back_in_ram={back_in_ram})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        saved_history_2.is_empty(),
        "expected history_retention=never to clear history.cfg on disk"
    );
    let saved2_urls: Vec<&str> = saved_session_2
        .tabs
        .iter()
        .map(|t| t.url.as_str())
        .collect();
    assert_eq!(
        saved2_urls,
        vec![
            urls.url2.as_str(),
            urls.url_untouched.as_str(),
            "vetra://history"
        ],
        "expected session.cfg under history_retention=never to preserve open tabs' current URLs"
    );
    assert!(
        !saved_session_2.has_tab_history() && !raw_session_2.contains("tab_nav"),
        "expected session.cfg under history_retention=never to strip all per-tab Back/Forward chains:\n{raw_session_2}"
    );
    assert!(
        clean2,
        "Launch 2 hung or failed on clean WM_CLOSE exit\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert_no_fatal_logs("launch2", &stdout2, &stderr2);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_history_nav_server() -> LocalHttpServer {
    LocalHttpServer::start(|path| {
        let (status, body): (&str, &[u8]) = match path {
            "/step1" => (
                "200 OK",
                b"<!doctype html><html><head><title>History Step One</title></head><body>step 1</body></html>",
            ),
            "/step2" => (
                "200 OK",
                b"<!doctype html><html><head><title>History Step Two</title></head><body>step 2</body></html>",
            ),
            "/step3" => (
                "200 OK",
                b"<!doctype html><html><head><title>History Step Three</title></head><body>step 3</body></html>",
            ),
            "/untouched" => (
                "200 OK",
                b"<!doctype html><html><head><title>Untouched Background</title></head><body>untouched</body></html>",
            ),
            _ => ("404 Not Found", b"not found"),
        };
        (status, "text/html; charset=utf-8", body.to_vec())
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn persistent_history_and_cross_restart_tab_back_forward_work_end_to_end() {
    let _live_guard = lock_live_smoke();
    let mut server = start_history_nav_server();

    let work_dir = SmokeWorkDir::new("persistent-history-nav");
    let urls = HistoryNavUrls {
        url1: server.url("/step1"),
        url2: server.url("/step2"),
        url3: server.url("/step3"),
        url_untouched: server.url("/untouched"),
    };
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = true\nurl_bar_items = back, forward, history, reload, address_bar, menu\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "active_index = 0\ntab = 0\t{}\tSeeded One\ntab = 0\t{}\tSeeded Untouched\n",
            urls.url1, urls.url_untouched
        ),
    );

    let saved_history_1 = run_history_launch1(&work_dir, &urls);

    let mut session2 = VetraSession::spawn_with(&work_dir, "cef", "2", &[], &[]);
    let mut hwnd2 = std::ptr::null_mut();
    let mut cef_hwnd2 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(session2.is_running(), "launch 2 exited early");
        if session2.stdout().contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(session2.pid());
            let cef_child = find_cef_widget_child_hwnd(parent);
            if !parent.is_null()
                && !cef_child.is_null()
                && read_window_title(parent) == "History Step Two • Vetra"
            {
                hwnd2 = parent;
                cef_hwnd2 = cef_child;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        !hwnd2.is_null() && !cef_hwnd2.is_null(),
        "expected Launch 2 to restore active /step2 tab with live CEF child HWND"
    );

    for _ in 0..4 {
        pump_window_paint(hwnd2);
        std::thread::sleep(Duration::from_millis(40));
    }
    let cef_rect = child_rect_in_parent(hwnd2, cef_hwnd2).expect("Launch 2 CEF rect");
    let scale = (vetra_core::num::i32_to_f32(cef_rect.1) / 87.0).clamp(0.75, 4.0);
    let url_bar_y = (cef_rect.1 - vetra_core::num::f32_to_i32((23.0 * scale).round())).max(20);
    let buttons = HistoryToolbarButtons {
        back: (
            vetra_core::num::f32_to_i32((25.0 * scale).round()),
            url_bar_y,
        ),
        forward: (
            vetra_core::num::f32_to_i32((65.0 * scale).round()),
            url_bar_y,
        ),
        history: (
            vetra_core::num::f32_to_i32((105.0 * scale).round()),
            url_bar_y,
        ),
        reload: (
            vetra_core::num::f32_to_i32((145.0 * scale).round()),
            url_bar_y,
        ),
    };

    verify_launch2_restore_and_untouched(&work_dir, &session2, hwnd2, &saved_history_1, &urls);
    verify_launch2_reload_history_dedup(&work_dir, &session2, hwnd2, buttons.reload, &urls);
    verify_launch2_back_forward_and_history_page(&work_dir, hwnd2, &buttons);
    verify_launch2_never_retention_and_exit(&work_dir, session2, hwnd2, buttons.back, &urls);
    server.stop();
}
