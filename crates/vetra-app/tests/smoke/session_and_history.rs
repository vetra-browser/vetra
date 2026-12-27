#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    client_dims, find_cef_widget_child_hwnd, find_live_gpui_window_hwnd,
    find_secondary_gpui_window_hwnd, lock_live_smoke, post_left_click, post_right_click,
    pump_window_paint, read_popup_menu_snapshot, read_window_title,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::Arc;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn restores_previous_tabs_on_startup_by_default_and_skips_when_disabled_in_cef() {
    let _live_guard = lock_live_smoke();

    let alpha_hits = Arc::new(AtomicUsize::new(0));
    let alpha_hits_srv = alpha_hits.clone();
    let alpha_icon_hits = Arc::new(AtomicUsize::new(0));
    let alpha_icon_hits_srv = alpha_icon_hits.clone();
    let beta_hits = Arc::new(AtomicUsize::new(0));
    let beta_hits_srv = beta_hits.clone();

    let mut server = LocalHttpServer::start(move |path| match path {
        "/alpha" => {
            alpha_hits_srv.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>Session Alpha Title</title><link rel="icon" type="image/svg+xml" href="/alpha-icon.svg"></head><body>alpha</body></html>"#.to_vec(),
            )
        }
        "/alpha-icon.svg" => {
            alpha_icon_hits_srv.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "image/svg+xml",
                br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="#3b82f6"/></svg>"##.to_vec(),
            )
        }
        "/beta" => {
            beta_hits_srv.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Session Beta Title</title></head><body>beta</body></html>".to_vec(),
            )
        }
        _ => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"not found".to_vec(),
        ),
    });

    let work_dir = SmokeWorkDir::new("restore-session");
    let alpha_url = server.url("/alpha");
    let beta_url = server.url("/beta");

    // --- Launch 1: default settings (`restore_previous_tabs = true`), seed custom tabs & close cleanly ---
    let mut session1 = VetraSession::spawn_with(&work_dir, "cef", "1", &[], &[]);
    let mut hwnd1 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(session1.is_running(), "launch 1 exited early");
        if session1.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session1.pid());
            if !candidate.is_null() {
                hwnd1 = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(!hwnd1.is_null(), "expected GPUI HWND on launch 1");

    let initial_settings = work_dir.read_profile("settings.cfg");
    let default_enabled = initial_settings.contains("restore_previous_tabs = true")
        && initial_settings.contains("unload_background_tabs_on_startup = false");

    work_dir.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.navigate("{alpha_url}");
vetra.tabs.open("{beta_url}");
vetra.tabs.open("vetra://about");
vetra.tabs.activate(1);
vetra.log("smoke-session-seeded");
"#
        ),
    );

    let mut seeded_beta_title = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        let log = session1.stdout();
        if log.contains("smoke-session-seeded")
            && alpha_hits.load(Ordering::Acquire) >= 1
            && log.contains("Updated tab favicon")
            && read_window_title(hwnd1) == "Session Beta Title • Vetra"
        {
            seeded_beta_title = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Clear init.js before restarting so Launch 2 does not execute tab commands from init.js.
    work_dir.write_profile("init.js", "// clean startup\n");
    std::thread::sleep(Duration::from_millis(150));
    let clean1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();
    let saved_session_raw = work_dir.read_profile("session.cfg");
    let cached_alpha_favicon =
        vetra_core::FaviconCache::load_from_file(&work_dir.profile_dir().join("favicons.cache"))
            .get(&alpha_url)
            .is_some();

    // --- Launch 2: explicitly opt into `unload_background_tabs_on_startup = true` and verify
    // previous active tab loads, background tab stays lazy-unloaded + cached favicon, and internal tab restores ---
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = true\n",
    );
    let alpha_before_2 = alpha_hits.load(Ordering::Acquire);
    let alpha_icon_before_2 = alpha_icon_hits.load(Ordering::Acquire);
    let beta_before_2 = beta_hits.load(Ordering::Acquire);

    let mut session2 = VetraSession::spawn_with(&work_dir, "cef", "2", &[], &[]);
    let mut hwnd2 = std::ptr::null_mut();
    let mut restored_active_beta = false;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(session2.is_running(), "launch 2 exited early");
        if session2.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session2.pid());
            if !candidate.is_null() {
                hwnd2 = candidate;
                if beta_hits.load(Ordering::Acquire) > beta_before_2
                    && read_window_title(hwnd2) == "Session Beta Title • Vetra"
                {
                    restored_active_beta = true;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Background tab 0 (/alpha) must stay unloaded (0 page or favicon network hits) until explicitly activated.
    let alpha_stayed_unloaded_on_boot = alpha_hits.load(Ordering::Acquire) == alpha_before_2
        && alpha_icon_hits.load(Ordering::Acquire) == alpha_icon_before_2;

    // Activate restored tab 0 (/alpha) and verify it loads on demand; then activate restored tab 2 (vetra://about).
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.activate(0);
vetra.log("smoke-restored-tab0");
"#,
    );

    let mut restored_tab0_alpha = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if session2.stdout().contains("smoke-restored-tab0")
            && alpha_hits.load(Ordering::Acquire) > alpha_before_2
            && read_window_title(hwnd2) == "Session Alpha Title • Vetra"
        {
            restored_tab0_alpha = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.activate(2);
vetra.log("smoke-restored-tab2");
"#,
    );

    let mut restored_tab2_about = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if session2.stdout().contains("smoke-restored-tab2")
            && read_window_title(hwnd2) == "About • Vetra"
        {
            restored_tab2_about = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    work_dir.write_profile("init.js", "// clean startup\n");
    let clean2 = session2.close_gracefully(hwnd2, Duration::from_secs(6));
    let (stdout2, stderr2) = session2.finish_and_read_logs();

    // --- Launch 3: disable `restore_previous_tabs = false` and verify session.cfg is ignored ---
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = false\n",
    );

    let alpha_before_3 = alpha_hits.load(Ordering::Acquire);
    let beta_before_3 = beta_hits.load(Ordering::Acquire);

    let mut session3 = VetraSession::spawn_with(&work_dir, "cef", "3", &[], &[]);
    let mut hwnd3 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(session3.is_running(), "launch 3 exited early");
        if session3.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session3.pid());
            if !candidate.is_null() {
                hwnd3 = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Try activating index 2 (which existed only in the 3-tab saved session).
    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.activate(2);
vetra.log("smoke-disabled-restore-checked");
"#,
    );

    let disabled_probe_ran =
        session3.wait_for_log("smoke-disabled-restore-checked", Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(200));
    let title3 = if hwnd3.is_null() {
        String::new()
    } else {
        read_window_title(hwnd3)
    };
    let no_saved_hits_on_launch3 = alpha_hits.load(Ordering::Acquire) == alpha_before_3
        && beta_hits.load(Ordering::Acquire) == beta_before_3;
    let clean3 = session3.close_gracefully(hwnd3, Duration::from_secs(6));
    let (stdout3, stderr3) = session3.finish_and_read_logs();

    server.stop();

    assert!(
        default_enabled,
        "expected default settings.cfg to contain 'restore_previous_tabs = true' and 'unload_background_tabs_on_startup = false', got:\n{initial_settings}"
    );
    assert!(
        seeded_beta_title && clean1,
        "launch 1 failed to seed session or close cleanly (seeded={seeded_beta_title}, clean1={clean1})\nSESSION:\n{saved_session_raw}\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
    );
    assert!(
        saved_session_raw.contains("active_index = 1")
            && saved_session_raw.contains("/alpha")
            && saved_session_raw.contains("/beta")
            && saved_session_raw.contains("vetra://about"),
        "expected session.cfg to persist all tabs and active_index = 1, got:\n{saved_session_raw}"
    );
    assert!(
        cached_alpha_favicon,
        "expected Launch 1 to persist /alpha favicon into profile/favicons.cache\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
    );
    assert!(
        restored_active_beta
            && alpha_stayed_unloaded_on_boot
            && restored_tab0_alpha
            && restored_tab2_about
            && clean2,
        "launch 2 restore checks failed (active_beta={restored_active_beta}, alpha_lazy={alpha_stayed_unloaded_on_boot}, tab0={restored_tab0_alpha}, tab2_about={restored_tab2_about}, clean2={clean2})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        disabled_probe_ran
            && no_saved_hits_on_launch3
            && title3 != "About • Vetra"
            && title3 != "Session Alpha Title • Vetra"
            && title3 != "Session Beta Title • Vetra"
            && clean3,
        "launch 3 with restore_previous_tabs=false should ignore saved session (probe={disabled_probe_ran}, no_hits={no_saved_hits_on_launch3}, title3={title3:?}, clean3={clean3})\nSTDOUT3:\n{stdout3}\nSTDERR3:\n{stderr3}"
    );
    for (idx, (out, err)) in [
        (&stdout1, &stderr1),
        (&stdout2, &stderr2),
        (&stdout3, &stderr3),
    ]
    .into_iter()
    .enumerate()
    {
        assert_no_fatal_logs(&format!("session restore launch #{}", idx + 1), out, err);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn tab_context_menu_unloads_active_tab_to_placeholder_reloads_and_respects_auto_load_setting() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, PostMessageW, WM_PAINT,
    };

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("tab-context-menu");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn_with(&work_dir, "cef", "", &["about:blank"], &[]);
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
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !gpui_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    // Paint the hidden main window so `#tab-bar` hitboxes are populated, then right-click Tab 0.
    pump_window_paint(gpui_hwnd);
    let mut menu_hwnd = std::ptr::null_mut();
    let open_deadline = Instant::now() + Duration::from_secs(4);
    post_right_click(gpui_hwnd, 48, 16);
    while Instant::now() < open_deadline {
        let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !candidate.is_null() && unsafe { IsWindowVisible(candidate) } != 0 {
            let (mw, mh) = client_dims(candidate);
            if (200..=550).contains(&mw) && (280..=720).contains(&mh) {
                menu_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let opened_menu_1 = !menu_hwnd.is_null();

    // Click "Unload tab" dynamically by item ID in the live rendered context menu.
    let mut unloaded_active_to_placeholder = false;
    if opened_menu_1 {
        click_popup_menu_item(&work_dir, menu_hwnd, "tab-ctx-unload");
        let unload_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < unload_deadline {
            unsafe {
                if IsWindow(menu_hwnd) != 0 {
                    let _ = PostMessageW(menu_hwnd, WM_PAINT, 0, 0);
                }
                let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            }
            if find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null()
                && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            {
                unloaded_active_to_placeholder = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    // Right-click the unloaded active Tab 0 again -> click "Reload" (item 1: logical y = 21 out of 486) to wake it.
    let mut reloaded_from_context_menu = false;
    let mut wake_diag = String::new();
    if unloaded_active_to_placeholder {
        pump_window_paint(gpui_hwnd);
        post_right_click(gpui_hwnd, 48, 16);
        let mut menu2 = std::ptr::null_mut();
        let menu2_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < menu2_deadline {
            let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
            if !candidate.is_null() && unsafe { IsWindowVisible(candidate) } != 0 {
                let (mw, mh) = client_dims(candidate);
                if (200..=550).contains(&mw) && (280..=720).contains(&mh) {
                    menu2 = candidate;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !menu2.is_null() {
            let (mw, mh) = client_dims(menu2);
            click_popup_menu_item(&work_dir, menu2, "tab-ctx-reload");
            let wake_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < wake_deadline {
                unsafe {
                    if IsWindow(menu2) != 0 {
                        let _ = PostMessageW(menu2, WM_PAINT, 0, 0);
                    }
                    let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
                }
                if find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null()
                    && !find_cef_widget_child_hwnd(gpui_hwnd).is_null()
                {
                    reloaded_from_context_menu = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            if !reloaded_from_context_menu {
                let sec = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
                let cef = find_cef_widget_child_hwnd(gpui_hwnd);
                wake_diag = format!(
                    "menu2={menu2:?} dims=({mw},{mh}) sec_after={sec:?} cef_after={cef:?} gpui_vis={} children=[{}]",
                    unsafe { IsWindowVisible(gpui_hwnd) },
                    crate::common::describe_child_hwnds(gpui_hwnd)
                );
            }
        } else {
            wake_diag = "menu2 was null".to_string();
        }
    }

    // Turn `auto_load_unloaded_tabs = false` via live settings.cfg hot-reload, open Tab 1,
    // unload inactive Tab 0, and switch back to Tab 0 -> must stay on placeholder (no live CEF HWND)!
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = true\nauto_load_unloaded_tabs = false\n",
    );
    let saw_settings_reload =
        session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4));

    work_dir.write_profile(
        "init.js",
        r#"
vetra.tabs.open("about:blank");
vetra.tabs.unloadInactive();
vetra.tabs.activate(0);
vetra.log("smoke-switched-to-unloaded-tab0");
"#,
    );

    let mut stayed_on_placeholder = false;
    let placeholder_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < placeholder_deadline {
        if session.stdout().contains("smoke-switched-to-unloaded-tab0")
            && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
        {
            stayed_on_placeholder = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let exited_cleanly = session.close_gracefully(gpui_hwnd, Duration::from_secs(8));
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        opened_menu_1,
        "expected right-click on tab to open TabContextMenuView popup window\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        unloaded_active_to_placeholder,
        "expected clicking 'Unload tab' on active tab to close menu and tear down visible CEF HWND into placeholder\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        reloaded_from_context_menu,
        "expected clicking 'Reload' in context menu on unloaded active tab to recreate live CEF HWND ({wake_diag})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saw_settings_reload && stayed_on_placeholder,
        "expected switching to unloaded tab with auto_load_unloaded_tabs=false to keep CEF HWND hidden on placeholder (reloaded_cfg={saw_settings_reload}, placeholder={stayed_on_placeholder})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung or failed on clean WM_CLOSE exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("tab context menu smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn main_menu_exit_item_saves_session_and_closes_browser_cleanly() {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsWindow, PostMessageW, WM_PAINT,
    };

    fn child_top_in_parent(
        parent: windows_sys::Win32::Foundation::HWND,
        child: windows_sys::Win32::Foundation::HWND,
    ) -> Option<i32> {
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
            Some(pt.y)
        }
    }

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("main-menu-exit");
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nrestore_previous_tabs = true\nurl_bar_items = menu, address_bar, back, forward, reload\n",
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

    // Invalidate + paint the hidden main window at its current client size so right-anchored `#nav-menu` hitboxes match `cw`.
    pump_window_paint(gpui_hwnd);
    let cef_top = child_top_in_parent(gpui_hwnd, cef_hwnd)
        .filter(|&y| y > 30)
        .unwrap_or(77);
    // `#nav-menu` is first in `#url-bar` (`padding-left: 8px`, button ~34x26 logical px).
    let menu_btn_x = 26;
    let menu_btn_y = (cef_top - 22).max(40);

    // 1. Open main menu -> click "Настройки" so session becomes dirty with 2 tabs.
    post_left_click(gpui_hwnd, menu_btn_x, menu_btn_y);
    let mut menu1_hwnd = std::ptr::null_mut();
    let open1_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < open1_deadline {
        let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !candidate.is_null() {
            let (mw, _mh) = client_dims(candidate);
            if (150..=450).contains(&mw) {
                menu1_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let mut menu1_dims = (0, 0);
    let mut expected_menu_height_px = 0;
    let mut opened_settings_tab = false;
    if !menu1_hwnd.is_null() {
        menu1_dims = client_dims(menu1_hwnd);
        let menu1_snap = read_popup_menu_snapshot(&work_dir, menu1_hwnd);
        let expected_logical_h = vetra_ui::widgets::menu_popup_height_with_two_line(
            menu1_snap.one_line_items,
            menu1_snap.two_line_items,
            menu1_snap.dividers,
        );
        expected_menu_height_px = (expected_logical_h * menu1_snap.scale_factor).round() as i32;
        let settings_item = click_popup_menu_item(&work_dir, menu1_hwnd, "Настройки");
        assert_eq!(settings_item.id, "menu-settings");
        let settings_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < settings_deadline {
            unsafe {
                if IsWindow(menu1_hwnd) != 0 {
                    let _ = PostMessageW(menu1_hwnd, WM_PAINT, 0, 0);
                }
                let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
            }
            if find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null()
                && find_cef_widget_child_hwnd(gpui_hwnd).is_null()
            {
                opened_settings_tab = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    // 2. Wait briefly past menu close-reopen debounce, reopen main menu, and click "Выйти" by label.
    let mut has_expected_height = false;
    let mut clicked_exit = false;
    if !menu1_hwnd.is_null() {
        has_expected_height = (menu1_dims.1 - expected_menu_height_px).abs() <= 2;
    }
    if opened_settings_tab && has_expected_height {
        std::thread::sleep(Duration::from_millis(280));
        pump_window_paint(gpui_hwnd);
        post_left_click(gpui_hwnd, menu_btn_x, menu_btn_y);
        let mut menu2_hwnd = std::ptr::null_mut();
        let open2_deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < open2_deadline {
            let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
            if !candidate.is_null() {
                let (mw, _mh) = client_dims(candidate);
                if (150..=450).contains(&mw) {
                    menu2_hwnd = candidate;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !menu2_hwnd.is_null() {
            let exit_item = click_popup_menu_item(&work_dir, menu2_hwnd, "Выйти");
            assert_eq!(exit_item.id, "menu-exit");
            clicked_exit = true;
            const WM_NCHITTEST_MSG: u32 = 0x0084;
            for _ in 0..10 {
                unsafe {
                    if IsWindow(menu2_hwnd) != 0 {
                        let _ = PostMessageW(menu2_hwnd, WM_PAINT, 0, 0);
                    }
                    if IsWindow(gpui_hwnd) != 0 {
                        let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
                        let _ = PostMessageW(gpui_hwnd, WM_NCHITTEST_MSG, 0, (40 << 16) | 200);
                    }
                }
                if !session.is_running() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        }
    }

    let exited_via_menu = clicked_exit
        && (!session.is_running()
            || session
                .wait_for_exit(Duration::from_secs(8))
                .is_some_and(|s| s.success()));
    let (stdout, stderr) = session.finish_and_read_logs();
    let saved_session = work_dir.read_profile("session.cfg");

    assert!(
        !menu1_hwnd.is_null(),
        "expected clicking #nav-menu to open MenuPopupView HWND\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        has_expected_height,
        "expected MenuPopupView client height to match its rendered items/dividers (~{expected_menu_height_px}px), got {:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        menu1_dims
    );
    assert!(
        opened_settings_tab,
        "expected clicking 'Настройки' in main menu to open vetra://settings tab\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        clicked_exit && exited_via_menu,
        "expected clicking 'Выйти' in main menu to exit Vetra cleanly without WM_CLOSE\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        saved_session.contains("about:blank") && saved_session.contains("vetra://settings/general"),
        "expected exiting via main menu 'Выйти' to flush unsaved session tabs to session.cfg, got:\n{saved_session}"
    );
    assert_no_fatal_logs("main menu exit smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn persistent_history_and_cross_restart_tab_back_forward_work_end_to_end() {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    fn child_rect_in_parent(
        parent: windows_sys::Win32::Foundation::HWND,
        child: windows_sys::Win32::Foundation::HWND,
    ) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClientRect(child, &mut rc) == 0 {
                return None;
            }
            let mut pt = POINT { x: 0, y: 0 };
            if ClientToScreen(child, &mut pt) == 0 {
                return None;
            }
            if ScreenToClient(parent, &mut pt) == 0 {
                return None;
            }
            Some((pt.x, pt.y, rc.right - rc.left, rc.bottom - rc.top))
        }
    }

    let _live_guard = lock_live_smoke();

    let mut server = LocalHttpServer::start(|path| {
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
    });

    let work_dir = SmokeWorkDir::new("persistent-history-nav");
    let url1 = server.url("/step1");
    let url2 = server.url("/step2");
    let url3 = server.url("/step3");
    let url_untouched = server.url("/untouched");

    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = true\nurl_bar_items = back, forward, history, reload, address_bar, menu\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "active_index = 0\ntab = 0\t{url1}\tSeeded One\ntab = 0\t{url_untouched}\tSeeded Untouched\n"
        ),
    );

    // --- Launch 1: build navigation stack [step1, step2, step3, *step2] and record history.cfg ---
    let mut session1 = VetraSession::spawn_with(&work_dir, "cef", "1", &[], &[]);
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

    let nav_and_wait =
        |session: &VetraSession, target_url: &str, marker: &str, expected_title: &str| -> bool {
            work_dir.write_profile(
                "init.js",
                format!("vetra.tabs.navigate(\"{target_url}\");\nvetra.log(\"{marker}\");\n"),
            );
            let step_deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < step_deadline {
                if session.stdout().contains(marker) && read_window_title(hwnd1) == expected_title {
                    // Allow HistoryEntriesReceived tick to settle before next navigation.
                    std::thread::sleep(Duration::from_millis(120));
                    return true;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            false
        };

    let ok_step2_first = nav_and_wait(
        &session1,
        &url2,
        "hist-nav-step2-a",
        "History Step Two • Vetra",
    );
    // Consecutive same-URL visit must collapse in-place (rule 1-b).
    let ok_step2_dup = nav_and_wait(
        &session1,
        &url2,
        "hist-nav-step2-dup",
        "History Step Two • Vetra",
    );
    let ok_step3 = nav_and_wait(
        &session1,
        &url3,
        "hist-nav-step3",
        "History Step Three • Vetra",
    );
    // Non-consecutive revisit (step2 -> step3 -> step2) must record a new top visit while keeping earlier step2.
    let ok_step2_revisit = nav_and_wait(
        &session1,
        &url2,
        "hist-nav-step2-b",
        "History Step Two • Vetra",
    );

    work_dir.write_profile("init.js", "// clean startup\n");
    std::thread::sleep(Duration::from_millis(120));
    let clean1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();

    let saved_history_1 =
        vetra_core::BrowsingHistory::load_from_file(&work_dir.profile_dir().join("history.cfg"));
    let saved_session_1 =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .expect("expected session.cfg after launch 1");

    // --- Launch 2: verify Back/Forward across browser restart + `#nav-history` opening `vetra://history` ---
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
    let scale = (cef_rect.1 as f32 / 87.0).clamp(0.75, 4.0);
    let url_bar_y = (cef_rect.1 - (23.0 * scale).round() as i32).max(20);
    let back_xy = ((25.0 * scale).round() as i32, url_bar_y);
    let forward_xy = ((65.0 * scale).round() as i32, url_bar_y);
    let history_xy = ((105.0 * scale).round() as i32, url_bar_y);
    let reload_xy = ((145.0 * scale).round() as i32, url_bar_y);

    let click_toolbar_and_wait = |(x, y): (i32, i32), expected_title: &str| -> bool {
        pump_window_paint(hwnd2);
        post_left_click(hwnd2, x, y);
        let step_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < step_deadline {
            pump_window_paint(hwnd2);
            if read_window_title(hwnd2) == expected_title {
                std::thread::sleep(Duration::from_millis(100));
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    };

    // 0. Wait for Launch 2 active tab restore flush: restoring /step2 must update timestamp in
    //    place without duplicating (still 4 entries, /untouched still absent).
    let mut history_after_launch2_restore = vetra_core::BrowsingHistory::new();
    let restore_flush_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < restore_flush_deadline {
        pump_window_paint(hwnd2);
        history_after_launch2_restore = vetra_core::BrowsingHistory::load_from_file(
            &work_dir.profile_dir().join("history.cfg"),
        );
        if history_after_launch2_restore.len() == 4
            && history_after_launch2_restore.entries()[0].visited_at_ms
                > saved_history_1.entries()[0].visited_at_ms
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // Activate unloaded background Tab 1 (/untouched) -> now it loads and enters history at top!
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(1);\nvetra.log(\"hist-activate-untouched-tab1\");\n",
    );
    let mut loaded_untouched_tab = false;
    let untouched_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < untouched_deadline {
        if session2.stdout().contains("hist-activate-untouched-tab1")
            && read_window_title(hwnd2) == "Untouched Background • Vetra"
        {
            loaded_untouched_tab = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut history_after_untouched_load = vetra_core::BrowsingHistory::new();
    let untouched_flush_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < untouched_flush_deadline {
        pump_window_paint(hwnd2);
        history_after_untouched_load = vetra_core::BrowsingHistory::load_from_file(
            &work_dir.profile_dir().join("history.cfg"),
        );
        if history_after_untouched_load
            .entries()
            .first()
            .is_some_and(|e| e.url == url_untouched && e.title == "Untouched Background")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // Switch back to already-loaded Tab 0 (/step2) and click Reload (#nav-reload): because
    // /untouched is now at the top of history, reloading /step2 must append a NEW /step2 entry
    // at the top (6 entries) while leaving the older /step2 entries below /untouched intact!
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log(\"hist-back-to-tab0-for-reload\");\n",
    );
    let mut switched_back_tab0 = false;
    let tab0_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < tab0_deadline {
        if session2.stdout().contains("hist-back-to-tab0-for-reload")
            && read_window_title(hwnd2) == "History Step Two • Vetra"
        {
            switched_back_tab0 = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    pump_window_paint(hwnd2);
    post_left_click(hwnd2, reload_xy.0, reload_xy.1);
    let mut history_after_live_reload = vetra_core::BrowsingHistory::new();
    let reload_flush_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < reload_flush_deadline {
        pump_window_paint(hwnd2);
        history_after_live_reload = vetra_core::BrowsingHistory::load_from_file(
            &work_dir.profile_dir().join("history.cfg"),
        );
        if history_after_live_reload.len() == 6
            && history_after_live_reload
                .entries()
                .first()
                .is_some_and(|e| e.url == url2)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let first_reload_top_ts = history_after_live_reload
        .entries()
        .first()
        .map(|e| e.visited_at_ms)
        .unwrap_or(0);

    // Clicking Reload (#nav-reload) a second consecutive time while /step2 is already at the top
    // must update the top entry's timestamp in place WITHOUT adding a 7th row!
    std::thread::sleep(Duration::from_millis(20));
    pump_window_paint(hwnd2);
    post_left_click(hwnd2, reload_xy.0, reload_xy.1);
    let mut history_after_consecutive_reload = vetra_core::BrowsingHistory::new();
    let reload2_flush_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < reload2_flush_deadline {
        pump_window_paint(hwnd2);
        history_after_consecutive_reload = vetra_core::BrowsingHistory::load_from_file(
            &work_dir.profile_dir().join("history.cfg"),
        );
        if history_after_consecutive_reload.len() == 6
            && history_after_consecutive_reload
                .entries()
                .first()
                .is_some_and(|e| e.url == url2 && e.visited_at_ms > first_reload_top_ts)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // 1. Click Back (#nav-back): /step2 (idx 3) -> /step3 (idx 2) across restart!
    let back_to_step3 = click_toolbar_and_wait(back_xy, "History Step Three • Vetra");
    // 2. Click Back (#nav-back) again: /step3 (idx 2) -> /step2 (idx 1) across restart!
    let back_to_step2 = click_toolbar_and_wait(back_xy, "History Step Two • Vetra");
    // 3. Click Forward (#nav-forward): /step2 (idx 1) -> /step3 (idx 2) without CEF stack inversion!
    let forward_to_step3 = click_toolbar_and_wait(forward_xy, "History Step Three • Vetra");
    // 4. Click optional History toolbar button (#nav-history): opens `vetra://history` tab!
    let opened_history_page = click_toolbar_and_wait(history_xy, "History • Vetra");
    let cef_hidden_on_history = find_cef_widget_child_hwnd(hwnd2).is_null();
    let saved_history_before_never =
        vetra_core::BrowsingHistory::load_from_file(&work_dir.profile_dir().join("history.cfg"));

    // 5. Switch `history_retention = never`: global `history.cfg` is wiped and `session.cfg`
    //    omits `tab_nav` trails on disk, while live open Tab 0 STILL steps Back in memory!
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = true\nhistory_retention = never\nurl_bar_items = back, forward, history, reload, address_bar, menu\n",
    );
    let reloaded_never_setting =
        session2.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4));

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log(\"hist-activated-tab0-under-never\");\n",
    );
    let activate_deadline = Instant::now() + Duration::from_secs(5);
    let mut reactivated_tab0 = false;
    while Instant::now() < activate_deadline {
        if session2
            .stdout()
            .contains("hist-activated-tab0-under-never")
            && read_window_title(hwnd2) == "History Step Three • Vetra"
        {
            reactivated_tab0 = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let back_in_ram_under_never =
        reactivated_tab0 && click_toolbar_and_wait(back_xy, "History Step Two • Vetra");
    work_dir.write_profile("init.js", "// clean exit\n");

    let clean2 = session2.close_gracefully(hwnd2, Duration::from_secs(6));
    let (stdout2, stderr2) = session2.finish_and_read_logs();
    server.stop();

    let saved_history_2 =
        vetra_core::BrowsingHistory::load_from_file(&work_dir.profile_dir().join("history.cfg"));
    let raw_session_2 = work_dir.read_profile("session.cfg");
    let saved_session_2 =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .expect("expected session.cfg after launch 2");

    assert!(
        ok_step2_first && ok_step2_dup && ok_step3 && ok_step2_revisit && clean1,
        "Launch 1 navigation steps or clean close failed\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
    );
    let hist1_urls: Vec<(&str, &str)> = saved_history_1
        .entries()
        .iter()
        .map(|e| (e.url.as_str(), e.title.as_str()))
        .collect();
    assert_eq!(
        hist1_urls,
        vec![
            (url2.as_str(), "History Step Two"),
            (url3.as_str(), "History Step Three"),
            (url2.as_str(), "History Step Two"),
            (url1.as_str(), "History Step One"),
        ],
        "expected history.cfg to record loaded restored active tab (/step1), skip unloaded background tab (/untouched), collapse consecutive /step2, and keep /step2 -> /step3 -> /step2"
    );
    assert_eq!(saved_session_1.tabs.len(), 2);
    let saved_tab0 = &saved_session_1.tabs[0];
    let saved_nav_urls: Vec<&str> = saved_tab0.history.iter().map(|h| h.url.as_str()).collect();
    assert_eq!(
        saved_nav_urls,
        vec![url1.as_str(), url2.as_str(), url3.as_str(), url2.as_str()],
        "expected session.cfg to persist full 4-step per-tab navigation stack"
    );
    assert_eq!(saved_tab0.history_index, 3);

    assert_eq!(
        history_after_launch2_restore.len(),
        4,
        "expected restoring active /step2 on Launch 2 to update timestamp without duplicating"
    );
    assert!(
        loaded_untouched_tab
            && history_after_untouched_load
                .entries()
                .iter()
                .map(|e| e.url.as_str())
                .collect::<Vec<_>>()
                == vec![
                    url_untouched.as_str(),
                    url2.as_str(),
                    url3.as_str(),
                    url2.as_str(),
                    url1.as_str(),
                ],
        "expected activating unloaded background tab (/untouched) to load and record it in history (loaded={loaded_untouched_tab}, entries={:?})",
        history_after_untouched_load.entries()
    );
    assert!(
        switched_back_tab0
            && history_after_live_reload
                .entries()
                .iter()
                .map(|e| e.url.as_str())
                .collect::<Vec<_>>()
                == vec![
                    url2.as_str(),
                    url_untouched.as_str(),
                    url2.as_str(),
                    url3.as_str(),
                    url2.as_str(),
                    url1.as_str(),
                ],
        "expected clicking #nav-reload on live Tab 0 (/step2) after /untouched to append a new top /step2 entry while keeping older /step2 entries below /untouched (switched={switched_back_tab0}, entries={:?})",
        history_after_live_reload.entries()
    );
    assert!(
        history_after_consecutive_reload.len() == 6
            && history_after_consecutive_reload
                .entries()
                .first()
                .is_some_and(|e| e.url == url2 && e.visited_at_ms > first_reload_top_ts),
        "expected consecutive #nav-reload while /step2 is already on top to update timestamp in place without adding a 7th row (first_ts={first_reload_top_ts}, entries={:?})",
        history_after_consecutive_reload.entries()
    );

    assert!(
        back_to_step3 && back_to_step2 && forward_to_step3,
        "expected #nav-back x2 and #nav-forward after browser restart to step through restored stack (back3={back_to_step3}, back2={back_to_step2}, fwd3={forward_to_step3})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        opened_history_page && cef_hidden_on_history,
        "expected #nav-history toolbar button to open vetra://history and hide CEF child HWND (opened={opened_history_page}, hidden={cef_hidden_on_history})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert!(
        !saved_history_before_never
            .entries()
            .iter()
            .any(|e| e.url.starts_with("vetra://")),
        "internal vetra://history page must never be recorded into history.cfg"
    );
    assert!(
        reloaded_never_setting && back_in_ram_under_never,
        "expected switching to history_retention=never to keep live in-memory Back working in open Tab 0 (reloaded={reloaded_never_setting}, reactivated={reactivated_tab0}, back_in_ram={back_in_ram_under_never})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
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
        vec![url2.as_str(), url_untouched.as_str(), "vetra://history"],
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
    for (label, out, err) in [
        ("launch1", &stdout1, &stderr1),
        ("launch2", &stdout2, &stderr2),
    ] {
        assert_no_fatal_logs(label, out, err);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn tab_context_menu_move_transfers_live_cef_tab_between_windows_without_reload() {
    use crate::common::find_all_gpui_window_hwnds;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, IsWindow, IsWindowVisible, PostMessageW, WM_PAINT, WS_POPUP,
    };

    let _live_guard = lock_live_smoke();

    let live_loads = Arc::new(AtomicUsize::new(0));
    let live_loads_srv = live_loads.clone();
    let ping_hits = Arc::new(AtomicUsize::new(0));
    let ping_hits_srv = ping_hits.clone();

    let mut server = LocalHttpServer::start(move |target| {
        if target.starts_with("/live") {
            let n = live_loads_srv.fetch_add(1, Ordering::AcqRel) + 1;
            let body = format!(
                r#"<!doctype html><html><head><title>Live Move Probe #{n}</title></head>
<body><script>
window.__vetraMoveToken = {n};
fetch('/ping?load=' + window.__vetraMoveToken).catch(() => {{}});
setInterval(() => {{
  fetch('/ping?load=' + window.__vetraMoveToken).catch(() => {{}});
}}, 120);
</script>Live Move Probe #{n}</body></html>"#
            );
            ("200 OK", "text/html; charset=utf-8", body.into_bytes())
        } else if target.starts_with("/ping") {
            ping_hits_srv.fetch_add(1, Ordering::AcqRel);
            ("200 OK", "text/plain", b"pong".to_vec())
        } else {
            ("200 OK", "text/plain", b"ok".to_vec())
        }
    });

    let live_url = server.url("/live");
    let work_dir = SmokeWorkDir::new("tab-move-live-transfer");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "active_index = 0\ntab = 0\t{live_url}\tLive Move Probe #1\ntab = 0\tvetra://about\tAbout\n"
        ),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let mut win1_hwnd: HWND = std::ptr::null_mut();
    let ready_deadline = Instant::now() + Duration::from_secs(14);
    while Instant::now() < ready_deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely while loading /live"
        );
        if live_loads.load(Ordering::Acquire) >= 1 && ping_hits.load(Ordering::Acquire) >= 1 {
            let cand = find_live_gpui_window_hwnd(pid);
            if !cand.is_null()
                && !find_cef_widget_child_hwnd(cand).is_null()
                && read_window_title(cand) == "Live Move Probe #1 • Vetra"
            {
                win1_hwnd = cand;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        !win1_hwnd.is_null(),
        "expected Window 1 to load /live with live CEF child HWND (loads={}, pings={})\nSTDOUT:\n{}\nSTDERR:\n{}",
        live_loads.load(Ordering::Acquire),
        ping_hits.load(Ordering::Acquire),
        session.stdout(),
        session.stderr()
    );

    // Helper to locate a newly opened popup HWND excluding known windows.
    let wait_for_popup = |known: &[HWND], min_h: i32, max_h: i32| -> HWND {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            for &h in known {
                if !h.is_null() && unsafe { IsWindow(h) } != 0 {
                    unsafe {
                        let _ = PostMessageW(h, WM_PAINT, 0, 0);
                    }
                }
            }
            for cand in find_all_gpui_window_hwnds(pid) {
                if known.contains(&cand) || unsafe { IsWindowVisible(cand) } == 0 {
                    continue;
                }
                let style = unsafe { GetWindowLongPtrW(cand, GWL_STYLE) } as u32;
                if (style & WS_POPUP) == 0 {
                    continue;
                }
                let (cw, ch) = client_dims(cand);
                if (80..=760).contains(&cw) && (min_h..=max_h).contains(&ch) {
                    return cand;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        std::ptr::null_mut()
    };

    // 1. Right-click Tab 0 in Window 1 -> click "Move" -> click "To new window" in SubmenuPopupView.
    pump_window_paint(win1_hwnd);
    post_right_click(win1_hwnd, 48, 16);
    let menu1 = wait_for_popup(&[win1_hwnd], 280, 760);
    assert!(
        !menu1.is_null(),
        "expected TabContextMenuView popup on Window 1 Tab 0"
    );

    click_popup_menu_item(&work_dir, menu1, "Move");

    let sub1 = wait_for_popup(&[win1_hwnd, menu1], 120, 340);
    assert!(
        !sub1.is_null(),
        "expected Move SubmenuPopupView to open after clicking Move on Window 1"
    );

    click_popup_menu_item(&work_dir, sub1, "To new window");

    // Wait for Window 2 to open and adopt the live CEF child HWND without reloading `/live`.
    let mut win2_hwnd: HWND = std::ptr::null_mut();
    let transfer1_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < transfer1_deadline {
        unsafe {
            if IsWindow(sub1) != 0 {
                let _ = PostMessageW(sub1, WM_PAINT, 0, 0);
            }
            if IsWindow(menu1) != 0 {
                let _ = PostMessageW(menu1, WM_PAINT, 0, 0);
            }
            let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
        }
        for cand in find_all_gpui_window_hwnds(pid) {
            if cand == win1_hwnd || cand == menu1 || cand == sub1 {
                continue;
            }
            let (cw, ch) = client_dims(cand);
            if cw >= 700 && ch >= 500 {
                unsafe {
                    let _ = PostMessageW(cand, WM_PAINT, 0, 0);
                }
                if !find_cef_widget_child_hwnd(cand).is_null()
                    && read_window_title(cand) == "Live Move Probe #1 • Vetra"
                {
                    win2_hwnd = cand;
                    break;
                }
            }
        }
        if !win2_hwnd.is_null() && read_window_title(win1_hwnd) == "About • Vetra" {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        !win2_hwnd.is_null()
            && !find_cef_widget_child_hwnd(win2_hwnd).is_null()
            && find_cef_widget_child_hwnd(win1_hwnd).is_null()
            && read_window_title(win1_hwnd) == "About • Vetra",
        "expected Move -> To new window to reparent live CEF child HWND into Window 2 and leave Window 1 on About (win2={win2_hwnd:?}, win1_title={:?})\nSTDOUT:\n{}\nSTDERR:\n{}",
        read_window_title(win1_hwnd),
        session.stdout(),
        session.stderr()
    );

    // Confirm `/live` was NOT reloaded and its live JS interval keeps pinging from Window 2.
    let pings_before = ping_hits.load(Ordering::Acquire);
    let ping_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < ping_deadline && ping_hits.load(Ordering::Acquire) <= pings_before {
        std::thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(
        live_loads.load(Ordering::Acquire),
        1,
        "expected Move -> To new window to transfer tab live without reloading /live"
    );
    assert!(
        ping_hits.load(Ordering::Acquire) > pings_before,
        "expected transferred CEF tab JS setInterval to keep firing in Window 2"
    );

    // 2. Window 2 has only 1 tab, yet Window 1 is open -> Move must be enabled and list Window 1
    //    as a two-line row ("Window with 1 tab" / subtitle "About").
    pump_window_paint(win2_hwnd);
    post_right_click(win2_hwnd, 48, 16);
    let menu2 = wait_for_popup(&[win1_hwnd, win2_hwnd, menu1, sub1], 280, 760);
    assert!(
        !menu2.is_null(),
        "expected TabContextMenuView popup on single-tab Window 2"
    );

    click_popup_menu_item(&work_dir, menu2, "Move");

    let sub2 = wait_for_popup(&[win1_hwnd, win2_hwnd, menu1, sub1, menu2], 160, 420);
    assert!(
        !sub2.is_null(),
        "expected Move SubmenuPopupView to open on single-tab Window 2 when another window exists"
    );

    let win1_target = click_popup_menu_item(&work_dir, sub2, "Window with 1 tab");
    assert_eq!(win1_target.id, "tab-move-win-0");
    assert_eq!(win1_target.subtitle, "About");

    // Wait for Window 1 to re-adopt `/live` as its active tab and for emptied Window 2 to close.
    let mut transferred_back = false;
    let transfer2_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < transfer2_deadline {
        unsafe {
            if IsWindow(sub2) != 0 {
                let _ = PostMessageW(sub2, WM_PAINT, 0, 0);
            }
            if IsWindow(menu2) != 0 {
                let _ = PostMessageW(menu2, WM_PAINT, 0, 0);
            }
            if IsWindow(win2_hwnd) != 0 {
                let _ = PostMessageW(win2_hwnd, WM_PAINT, 0, 0);
            }
            let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
        }
        if unsafe { IsWindow(win2_hwnd) } == 0
            && !find_cef_widget_child_hwnd(win1_hwnd).is_null()
            && read_window_title(win1_hwnd) == "Live Move Probe #1 • Vetra"
        {
            transferred_back = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    let pings_before_back = ping_hits.load(Ordering::Acquire);
    let ping2_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < ping2_deadline && ping_hits.load(Ordering::Acquire) <= pings_before_back
    {
        std::thread::sleep(Duration::from_millis(40));
    }
    let loads_final = live_loads.load(Ordering::Acquire);
    let pings_after_back = ping_hits.load(Ordering::Acquire);

    let clean_close = session.close_gracefully(win1_hwnd, Duration::from_secs(8));
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        transferred_back,
        "expected Move -> Window with 1 tab to transfer live CEF tab back to Window 1 and close emptied Window 2 (win2_alive={}, win1_title={:?}, win1_children=[{}])\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        unsafe { IsWindow(win2_hwnd) != 0 },
        read_window_title(win1_hwnd),
        crate::common::describe_child_hwnds(win1_hwnd)
    );
    assert_eq!(
        loads_final, 1,
        "expected round-trip cross-window Move transfer to keep /live load count at 1 without reload"
    );
    assert!(
        pings_after_back > pings_before_back,
        "expected live JS setInterval to keep firing after transferring back to Window 1"
    );
    assert!(
        clean_close,
        "expected clean WM_CLOSE after cross-window tab transfers\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("cross-window tab move smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn anonymous_window_opens_via_shortcut_applies_os_privacy_and_skips_session_persistence_in_cef() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetPropW, GetWindowDisplayAffinity, IsWindow, PostMessageW, WDA_EXCLUDEFROMCAPTURE,
        WDA_MONITOR, WM_CLOSE,
    };

    let _live_guard = lock_live_smoke();

    let mut server = LocalHttpServer::start(move |path| {
        match path {
        "/regular" => (
            "200 OK",
            "text/html; charset=utf-8",
            b"<!doctype html><html><head><title>Regular Tab Page</title></head><body>regular</body></html>".to_vec(),
        ),
        _ => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"not found".to_vec(),
        ),
    }
    });

    let work_dir = SmokeWorkDir::new("anonymous-window");
    let regular_url = server.url("/regular");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nshortcut.new_anonymous_window = f8\n",
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let mut regular_hwnd = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(session.is_running(), "vetra exited early");
        if session.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(pid);
            if !candidate.is_null() {
                regular_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !regular_hwnd.is_null(),
        "expected regular GPUI window\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr()
    );

    work_dir.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.navigate("{regular_url}");
vetra.log("smoke-anon-regular-ready");
"#
        ),
    );
    let mut loaded_regular = false;
    let load_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < load_deadline {
        assert!(
            session.is_running(),
            "vetra exited early while loading /regular"
        );
        if session.stdout().contains("smoke-anon-regular-ready")
            && !find_cef_widget_child_hwnd(regular_hwnd).is_null()
            && read_window_title(regular_hwnd) == "Regular Tab Page • Vetra"
        {
            loaded_regular = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        loaded_regular,
        "expected regular GPUI window with loaded /regular page (title={:?})\nSTDOUT:\n{}\nSTDERR:\n{}",
        read_window_title(regular_hwnd),
        session.stdout(),
        session.stderr()
    );

    // Trigger NewAnonymousWindow (F8) from inside the live CEF child HWND.
    const VK_F8: usize = 0x77;
    std::thread::sleep(Duration::from_millis(120));
    assert!(
        crate::common::focus_and_press_cef_key(pid, VK_F8, 0x0042_0001),
        "expected live CEF child HWND to accept F8"
    );
    let mut last_attempt = Instant::now();
    let mut anon_hwnd = std::ptr::null_mut();
    let anon_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < anon_deadline {
        assert!(
            session.is_running(),
            "vetra exited early while opening anonymous window"
        );
        let candidate = find_secondary_gpui_window_hwnd(pid, regular_hwnd);
        if !candidate.is_null() {
            anon_hwnd = candidate;
            break;
        }
        if last_attempt.elapsed() >= Duration::from_millis(750) {
            let _ = crate::common::focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
            last_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !anon_hwnd.is_null(),
        "expected anonymous secondary GPUI window to open via shortcut\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr()
    );

    // Wait briefly for `apply_anonymous_window_privacy` after window registration.
    let mut affinity: u32 = 0;
    let mut has_iconic_hook = false;
    let mut anon_title = String::new();
    let prop_name: Vec<u16> = "VetraAnonOrigWndProc\0".encode_utf16().collect();
    let priv_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < priv_deadline {
        anon_title = read_window_title(anon_hwnd);
        let mut cur_aff: u32 = 0;
        let ok = unsafe { GetWindowDisplayAffinity(anon_hwnd, &mut cur_aff) };
        if ok != 0 {
            affinity = cur_aff;
        }
        has_iconic_hook = !unsafe { GetPropW(anon_hwnd, prop_name.as_ptr()) }.is_null();
        if anon_title == "Anonymous window • Vetra"
            && (affinity == WDA_EXCLUDEFROMCAPTURE || affinity == WDA_MONITOR)
            && has_iconic_hook
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    assert_eq!(
        anon_title, "Anonymous window • Vetra",
        "anonymous window must always display its fixed anonymous title"
    );
    assert!(
        affinity == WDA_EXCLUDEFROMCAPTURE || affinity == WDA_MONITOR,
        "expected WDA_EXCLUDEFROMCAPTURE or WDA_MONITOR on anonymous window, got 0x{affinity:x}"
    );
    assert!(
        has_iconic_hook,
        "expected DWM iconic thumbnail privacy subclass to be installed on anonymous window"
    );

    // Close the anonymous window directly — it must close without a multi-window confirm dialog
    // and without writing itself to session.cfg.
    unsafe {
        let _ = PostMessageW(anon_hwnd, WM_CLOSE, 0, 0);
    }
    let close_anon_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < close_anon_deadline && unsafe { IsWindow(anon_hwnd) } != 0 {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        unsafe { IsWindow(anon_hwnd) },
        0,
        "anonymous window should close cleanly on WM_CLOSE"
    );

    // Close the regular window cleanly and verify session.cfg contains only the regular window.
    let clean_close = session.close_gracefully(regular_hwnd, Duration::from_secs(8));
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();
    let saved_session =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .expect("expected valid session.cfg");

    assert!(
        clean_close,
        "expected clean close of regular window after closing anonymous window\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        saved_session.all_windows().len(),
        1,
        "anonymous window must never be persisted to session.cfg"
    );
    assert_no_fatal_logs("anonymous window smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn search_settings_fetches_standalone_favicons_and_switches_search_engine_in_cef() {
    let _live_guard = lock_live_smoke();

    let fav_hits = Arc::new(AtomicUsize::new(0));
    let fav_hits_srv = fav_hits.clone();
    let custom_fav_hits = Arc::new(AtomicUsize::new(0));
    let custom_fav_hits_srv = custom_fav_hits.clone();
    let custom_search_hits = Arc::new(AtomicUsize::new(0));
    let custom_search_hits_srv = custom_search_hits.clone();

    let mut server = LocalHttpServer::start(move |path| {
        if path.starts_with("/favicons/") {
            if path == "/favicons/custom-1.ico" {
                custom_fav_hits_srv.fetch_add(1, Ordering::AcqRel);
            } else {
                fav_hits_srv.fetch_add(1, Ordering::AcqRel);
            }
            if path == "/favicons/brave.ico" {
                return (
                    "404 Not Found",
                    "text/html; charset=utf-8",
                    b"<!DOCTYPE html><html><body>404 Not Found</body></html>".to_vec(),
                );
            }
            return (
                "200 OK",
                "image/svg+xml",
                br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="#2563eb"/></svg>"##.to_vec(),
            );
        }
        if path.starts_with("/custom-search?q=") {
            if path == "/custom-search?q=hello+world" {
                custom_search_hits_srv.fetch_add(1, Ordering::AcqRel);
            }
            return (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!DOCTYPE html><html><head><title>Custom Search Hit</title></head><body>ok</body></html>"
                    .to_vec(),
            );
        }
        (
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"not found".to_vec(),
        )
    });

    let work_dir = SmokeWorkDir::new("search-settings-favicons");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nauto_hide_tabs = false\n",
    );
    let fav_base = server.url("/favicons");

    let mut session = VetraSession::spawn_with(
        &work_dir,
        "cef",
        "1",
        &[],
        &[
            ("VETRA_LOG", "debug"),
            ("VETRA_TEST_SEARCH_FAVICON_BASE_URL", fav_base.as_str()),
        ],
    );

    let mut hwnd = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(session.is_running(), "vetra exited early on startup");
        if session.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session.pid());
            if !candidate.is_null() {
                hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(!hwnd.is_null(), "expected GPUI HWND");

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-settings-ready\");\n",
    );

    let deadline = Instant::now() + Duration::from_secs(6);
    let mut opened_settings = false;
    while Instant::now() < deadline {
        pump_window_paint(hwnd);
        if session.stdout().contains("smoke-settings-ready")
            && read_window_title(hwnd) == "Settings \u{2014} General • Vetra"
        {
            opened_settings = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(opened_settings, "expected vetra://settings tab to open");

    let (cw, _ch) = client_dims(hwnd);
    let wr = crate::common::window_rect(hwnd);
    let scale = ((wr.right - wr.left) as f32 / 1280.0).clamp(0.75, 3.0);
    let logical_cw = cw as f32 / scale;
    let col_left = 236.0 + ((logical_cw - 236.0 - 15.0) - 760.0).max(0.0) * 0.5;
    let card_left = col_left + 36.0;
    let card_right = card_left + 688.0;

    // Click "Search" (`SettingsSection::Search`, second item in the left sidebar).
    let sidebar_x = (118.0_f32 * scale).round() as i32;
    let search_nav_y = (266.0_f32 * scale).round() as i32;
    pump_window_paint(hwnd);
    post_left_click(hwnd, sidebar_x, search_nav_y);

    let mut fetched_favicons = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        pump_window_paint(hwnd);
        if fav_hits.load(Ordering::Acquire) >= 7
            && session.stdout().contains("Cached standalone site favicon")
        {
            fetched_favicons = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        fetched_favicons,
        "expected standalone CEF favicon fetches for all 7 search engines (hits={})\nSTDOUT:\n{}",
        fav_hits.load(Ordering::Acquire),
        session.stdout()
    );

    // 1. Click row 1 (`DuckDuckGo`) in the top full-width list of `SearchEngineListCard` to
    //    inspect it in the bottom editor pane, then click "Set as default" in the editor header.
    let list_row_x = ((card_left + 200.0) * scale).round() as i32;
    let ddg_row_y = (340.0_f32 * scale).round() as i32;
    pump_window_paint(hwnd);
    post_left_click(hwnd, list_row_x, ddg_row_y);
    std::thread::sleep(Duration::from_millis(80));
    pump_window_paint(hwnd);

    let set_default_btn_x = ((card_right - 65.0) * scale).round() as i32;
    let set_default_btn_y = (567.0_f32 * scale).round() as i32;
    post_left_click(hwnd, set_default_btn_x, set_default_btn_y);

    let mut switched_to_ddg = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        pump_window_paint(hwnd);
        if work_dir
            .read_profile("settings.cfg")
            .contains("search_engine = duckduckgo")
        {
            switched_to_ddg = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    // 1b. Click "Delete" on the inspected DuckDuckGo entry -> must open a confirmation dialog
    //     instead of deleting immediately; cancelling keeps DuckDuckGo, and confirming deletes
    //     DuckDuckGo and moves default back to Google.
    let delete_btn_x = ((card_left + 54.0) * scale).round() as i32;
    let delete_btn_y = (788.0_f32 * scale).round() as i32;
    let modal_cancel_x = (290.0_f32 * scale).round() as i32;
    let modal_confirm_x = (368.0_f32 * scale).round() as i32;
    let modal_footer_y = (138.0_f32 * scale).round() as i32;

    let wait_for_delete_modal = |main_hwnd| {
        let dl = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < dl {
            pump_window_paint(main_hwnd);
            if let Some(m) = crate::common::find_all_gpui_window_hwnds(session.pid())
                .into_iter()
                .find(|h| *h != main_hwnd)
            {
                return Some(m);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        None
    };

    pump_window_paint(hwnd);
    post_left_click(hwnd, delete_btn_x, delete_btn_y);
    let cancel_modal_hwnd = wait_for_delete_modal(hwnd);
    let kept_before_confirm = work_dir
        .read_profile("settings.cfg")
        .contains("search_engine = duckduckgo");

    let mut cancelled_delete_cleanly = false;
    if let Some(m_hwnd) = cancel_modal_hwnd {
        std::thread::sleep(Duration::from_millis(120));
        pump_window_paint(m_hwnd);
        post_left_click(m_hwnd, modal_cancel_x, modal_footer_y);
        let dl = Instant::now() + Duration::from_secs(3);
        while Instant::now() < dl {
            pump_window_paint(hwnd);
            if crate::common::find_all_gpui_window_hwnds(session.pid()).len() == 1 {
                cancelled_delete_cleanly = work_dir
                    .read_profile("settings.cfg")
                    .contains("search_engine = duckduckgo");
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    let mut confirmed_delete_cleanly = false;
    if cancelled_delete_cleanly {
        pump_window_paint(hwnd);
        post_left_click(hwnd, delete_btn_x, delete_btn_y);
        if let Some(m_hwnd) = wait_for_delete_modal(hwnd) {
            std::thread::sleep(Duration::from_millis(120));
            pump_window_paint(m_hwnd);
            post_left_click(m_hwnd, modal_confirm_x, modal_footer_y);
            let dl = Instant::now() + Duration::from_secs(4);
            while Instant::now() < dl {
                pump_window_paint(hwnd);
                let raw_cfg = work_dir.read_profile("settings.cfg");
                if crate::common::find_all_gpui_window_hwnds(session.pid()).len() == 1
                    && raw_cfg.contains("search_engine = google")
                    && !raw_cfg.contains("search_engine.item = duckduckgo |")
                {
                    confirmed_delete_cleanly = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    }

    // 2. Hot-reload a custom search engine (`custom-1`, keyword `loc`, `%s` template) into
    //    `settings.cfg`, verify standalone favicon fetch fires for the custom origin, and verify
    //    keyword search (`loc hello world`) navigates to the substituted `%s` URL in live CEF.
    let mut cfg = vetra_core::AppSettings::parse(&work_dir.read_profile("settings.cfg"));
    let custom_url_template = format!("{}=%s", server.url("/custom-search?q"));
    let custom_origin = format!(
        "{}/",
        vetra_core::url_origin_key(&custom_url_template).unwrap()
    );
    cfg.search_engines
        .add_custom(
            &vetra_core::SearchEngineDraft {
                name: "Local Search".to_string(),
                keyword: "loc".to_string(),
                url_template: custom_url_template,
            },
            vetra_core::Language::English,
        )
        .expect("add custom search engine");
    work_dir.write_profile("settings.cfg", cfg.serialize());

    let mut fetched_custom_favicon = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        pump_window_paint(hwnd);
        if custom_fav_hits.load(Ordering::Acquire) >= 1 {
            fetched_custom_favicon = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"loc hello world\");\nvetra.log(\"smoke-custom-kw-opened\");\n",
    );
    let mut custom_kw_navigated = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        pump_window_paint(hwnd);
        if custom_search_hits.load(Ordering::Acquire) >= 1
            && read_window_title(hwnd) == "Custom Search Hit • Vetra"
        {
            custom_kw_navigated = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    work_dir.write_profile("init.js", "// clean exit\n");

    let clean_close = session.close_gracefully(hwnd, Duration::from_secs(6));
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        switched_to_ddg,
        "expected inspecting DuckDuckGo and clicking Set as default in Search settings editor to persist search_engine = duckduckgo\nsettings.cfg:\n{}\nSTDOUT:\n{stdout}",
        work_dir.read_profile("settings.cfg")
    );
    assert!(
        cancel_modal_hwnd.is_some() && kept_before_confirm,
        "expected clicking Delete on a search engine to open a confirmation modal before removing it (modal={:?}, kept_before_confirm={kept_before_confirm})\nsettings.cfg:\n{}\nSTDOUT:\n{stdout}",
        cancel_modal_hwnd,
        work_dir.read_profile("settings.cfg")
    );
    assert!(
        cancelled_delete_cleanly,
        "expected clicking Cancel on the delete confirmation modal to dismiss the dialog and keep DuckDuckGo intact\nsettings.cfg:\n{}\nSTDOUT:\n{stdout}",
        work_dir.read_profile("settings.cfg")
    );
    assert!(
        confirmed_delete_cleanly,
        "expected confirming Delete on the modal to remove DuckDuckGo and fall back default to Google\nsettings.cfg:\n{}\nSTDOUT:\n{stdout}",
        work_dir.read_profile("settings.cfg")
    );
    assert!(
        fetched_custom_favicon,
        "expected standalone CEF favicon fetch for custom added search engine (custom_fav_hits={})\nSTDOUT:\n{stdout}",
        custom_fav_hits.load(Ordering::Acquire)
    );
    assert!(
        custom_kw_navigated,
        "expected keyword search `loc hello world` to expand %s and load custom search engine in CEF (hits={}, title={:?})\nSTDOUT:\n{stdout}",
        custom_search_hits.load(Ordering::Acquire),
        "Custom Search Hit • Vetra"
    );
    assert!(
        clean_close,
        "expected clean close after standalone CEF favicon fetches\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );

    let fav_cache =
        vetra_core::FaviconCache::load_from_file(&work_dir.profile_dir().join("favicons.cache"));
    assert!(
        fav_cache.get("https://www.google.com/").is_some()
            && fav_cache.get("https://duckduckgo.com/").is_some()
            && fav_cache.get(&custom_origin).is_some(),
        "expected valid built-in and custom standalone favicons to persist in favicons.cache"
    );
    assert!(
        fav_cache.get("https://search.brave.com/").is_none(),
        "expected 404 HTML favicon response to be rejected without polluting favicons.cache"
    );
    assert_no_fatal_logs(
        "search settings standalone favicon smoke test",
        &stdout,
        &stderr,
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn settings_section_paths_step_back_forward_open_in_new_tab_and_restore_on_restart() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("settings-section-paths");
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nauto_hide_tabs = false\nrestore_previous_tabs = true\nhide_back_when_empty = false\nhide_forward_when_empty = false\n",
    );
    let mut session1 = VetraSession::spawn(&work_dir, "cef");
    let mut hwnd1 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(
            session1.is_running(),
            "vetra exited prematurely on Launch 1"
        );
        if session1.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session1.pid());
            if !candidate.is_null() {
                hwnd1 = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(!hwnd1.is_null(), "expected GPUI window on Launch 1");

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-settings-paths-ready\");\n",
    );
    let mut opened_settings = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        pump_window_paint(hwnd1);
        if session1.stdout().contains("smoke-settings-paths-ready")
            && read_window_title(hwnd1) == "Настройки \u{2014} Общие • Vetra"
        {
            opened_settings = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        opened_settings,
        "expected Settings — General window on Launch 1"
    );
    work_dir.write_profile("init.js", "// idle\n");

    let wr = crate::common::window_rect(hwnd1);
    let scale = ((wr.right - wr.left) as f32 / 1280.0).clamp(0.75, 3.0);
    let sidebar_x = (118.0_f32 * scale).round() as i32;
    let general_nav_y = (224.0_f32 * scale).round() as i32;
    let tabs_nav_y = (350.0_f32 * scale).round() as i32;
    let sites_nav_y = (392.0_f32 * scale).round() as i32;
    let url_bar_y = (58.0_f32 * scale).round() as i32;
    let back_xy = ((25.0_f32 * scale).round() as i32, url_bar_y);
    let forward_xy = ((65.0_f32 * scale).round() as i32, url_bar_y);

    let click_and_wait_title = |hwnd, (x, y): (i32, i32), expected: &str| -> bool {
        pump_window_paint(hwnd);
        post_left_click(hwnd, x, y);
        let dl = Instant::now() + Duration::from_secs(5);
        while Instant::now() < dl {
            pump_window_paint(hwnd);
            if read_window_title(hwnd) == expected {
                return true;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        false
    };

    // 1. Click "Вкладки и панели" -> `/tabs`, then click "Общие" -> `/general`, then "Вкладки и панели" -> `/tabs`.
    assert!(
        click_and_wait_title(
            hwnd1,
            (sidebar_x, tabs_nav_y),
            "Настройки \u{2014} Вкладки и панели • Vetra"
        ),
        "expected clicking 'Вкладки и панели' in sidebar to navigate to vetra://settings/tabs"
    );
    assert!(
        click_and_wait_title(
            hwnd1,
            (sidebar_x, general_nav_y),
            "Настройки \u{2014} Общие • Vetra"
        ),
        "expected clicking 'Общие' after `/tabs` to navigate to vetra://settings/general"
    );
    assert!(
        click_and_wait_title(
            hwnd1,
            (sidebar_x, tabs_nav_y),
            "Настройки \u{2014} Вкладки и панели • Vetra"
        ),
        "expected clicking 'Вкладки и панели' again to navigate to vetra://settings/tabs"
    );

    // 2. Step Back -> "Общие", then Forward -> "Вкладки и панели".
    assert!(
        click_and_wait_title(hwnd1, back_xy, "Настройки \u{2014} Общие • Vetra"),
        "expected Back button to return to previous Settings section ('Общие')"
    );
    assert!(
        click_and_wait_title(
            hwnd1,
            forward_xy,
            "Настройки \u{2014} Вкладки и панели • Vetra"
        ),
        "expected Forward button to advance back to 'Вкладки и панели'"
    );

    // 3. Middle-click "Сайты" in sidebar -> opens a background tab at `vetra://settings/sites`
    //    while keeping the current tab on `vetra://settings/tabs`.
    pump_window_paint(hwnd1);
    crate::common::post_middle_click(hwnd1, sidebar_x, sites_nav_y);
    let mut middle_opened_sites_tab = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        pump_window_paint(hwnd1);
        let raw_sess = work_dir.read_profile("session.cfg");
        if raw_sess.contains("vetra://settings/sites")
            && raw_sess.contains("vetra://settings/tabs")
            && read_window_title(hwnd1) == "Настройки \u{2014} Вкладки и панели • Vetra"
        {
            middle_opened_sites_tab = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let closed1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();
    assert!(
        closed1,
        "expected clean close on Launch 1\nSTDOUT:\n{stdout1}\nSTDERR:\n{stderr1}"
    );
    assert!(
        middle_opened_sites_tab,
        "expected middle-clicking 'Сайты' in sidebar to open background vetra://settings/sites tab while keeping active vetra://settings/tabs\nsession.cfg:\n{}",
        work_dir.read_profile("session.cfg")
    );
    assert_no_fatal_logs("settings section paths Launch 1", &stdout1, &stderr1);

    // 4. Launch 2: restarting the browser restores the active tab directly on `vetra://settings/tabs`,
    //    and pressing Back still steps back to `vetra://settings/general`.
    let mut session2 = VetraSession::spawn(&work_dir, "cef");
    let mut hwnd2 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(
            session2.is_running(),
            "vetra exited prematurely on Launch 2"
        );
        if session2.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session2.pid());
            if !candidate.is_null() {
                pump_window_paint(candidate);
                if read_window_title(candidate) == "Настройки \u{2014} Вкладки и панели • Vetra"
                {
                    hwnd2 = candidate;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        !hwnd2.is_null(),
        "expected Launch 2 to restore directly into 'Настройки — Вкладки и панели'\nsession.cfg:\n{}",
        work_dir.read_profile("session.cfg")
    );
    let back_after_restart =
        click_and_wait_title(hwnd2, back_xy, "Настройки \u{2014} Общие • Vetra");
    let closed2 = session2.close_gracefully(hwnd2, Duration::from_secs(6));
    let (stdout2, stderr2) = session2.finish_and_read_logs();
    assert!(
        back_after_restart,
        "expected Back button after restart to step back from `/tabs` to `/general`\nSTDOUT:\n{stdout2}"
    );
    assert!(
        closed2,
        "expected clean close on Launch 2\nSTDOUT:\n{stdout2}\nSTDERR:\n{stderr2}"
    );
    assert_no_fatal_logs("settings section paths Launch 2", &stdout2, &stderr2);
}
