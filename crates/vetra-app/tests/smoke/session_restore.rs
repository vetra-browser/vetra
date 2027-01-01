#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    client_dims, find_cef_widget_child_hwnd, find_live_gpui_window_hwnd,
    find_secondary_gpui_window_hwnd, lock_live_smoke, pack_lparam, post_left_click,
    post_right_click, pump_window_paint, read_popup_menu_snapshot, read_window_title,
    wait_gpui_and_cef_hwnd, wait_gpui_hwnd,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::Arc;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::HWND;

#[cfg(all(feature = "cef", target_os = "windows"))]
#[derive(Default)]
struct RestoreCounters {
    alpha: Arc<AtomicUsize>,
    alpha_icon: Arc<AtomicUsize>,
    beta: Arc<AtomicUsize>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl RestoreCounters {
    fn start_server(&self) -> LocalHttpServer {
        let alpha = self.alpha.clone();
        let alpha_icon = self.alpha_icon.clone();
        let beta = self.beta.clone();

        LocalHttpServer::start(move |path| match path {
            "/alpha" => {
                alpha.fetch_add(1, Ordering::AcqRel);
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    br#"<!doctype html><html><head><title>Session Alpha Title</title><link rel="icon" type="image/svg+xml" href="/alpha-icon.svg"></head><body>alpha</body></html>"#.to_vec(),
                )
            }
            "/alpha-icon.svg" => {
                alpha_icon.fetch_add(1, Ordering::AcqRel);
                (
                    "200 OK",
                    "image/svg+xml",
                    br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="#3b82f6"/></svg>"##.to_vec(),
                )
            }
            "/beta" => {
                beta.fetch_add(1, Ordering::AcqRel);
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
        })
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn run_restore_launch1_seed(
    work_dir: &SmokeWorkDir,
    alpha_url: &str,
    beta_url: &str,
    counters: &RestoreCounters,
) {
    let mut session1 = VetraSession::spawn_with(work_dir, "cef", "1", &[], &[]);
    let hwnd1 = wait_gpui_hwnd(&mut session1, Duration::from_secs(12), "launch 1");
    assert!(!hwnd1.is_null(), "expected GPUI HWND on launch 1");

    let initial_settings = work_dir.read_profile("settings.cfg");
    assert!(
        initial_settings.contains("restore_previous_tabs = true")
            && initial_settings.contains("unload_background_tabs_on_startup = false"),
        "expected default settings.cfg to contain 'restore_previous_tabs = true' and 'unload_background_tabs_on_startup = false', got:\n{initial_settings}"
    );

    work_dir.write_profile(
        "init.js",
        format!(
            "vetra.tabs.navigate(\"{alpha_url}\");\nvetra.tabs.open(\"{beta_url}\");\nvetra.tabs.open(\"vetra://about\");\nvetra.tabs.activate(1);\nvetra.log(\"smoke-session-seeded\");\n"
        ),
    );
    let mut seeded = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        let log = session1.stdout();
        if log.contains("smoke-session-seeded")
            && counters.alpha.load(Ordering::Acquire) >= 1
            && log.contains("Updated tab favicon")
            && read_window_title(hwnd1) == "Session Beta Title • Vetra"
        {
            seeded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    work_dir.write_profile("init.js", "// clean startup\n");
    std::thread::sleep(Duration::from_millis(150));
    let clean1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();
    let saved_session_raw = work_dir.read_profile("session.cfg");
    let cached_alpha_favicon =
        vetra_core::FaviconCache::load_from_file(&work_dir.profile_dir().join("favicons.cache"))
            .get(alpha_url)
            .is_some();

    assert!(
        seeded && clean1,
        "launch 1 failed to seed session or close cleanly (seeded={seeded}, clean1={clean1})\nSESSION:\n{saved_session_raw}\nSTDOUT1:\n{stdout1}\nSTDERR1:\n{stderr1}"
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
    assert_no_fatal_logs("session restore launch #1", &stdout1, &stderr1);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn run_restore_launch2_lazy_unload(work_dir: &SmokeWorkDir, counters: &RestoreCounters) {
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = true\n",
    );
    let alpha_before = counters.alpha.load(Ordering::Acquire);
    let alpha_icon_before = counters.alpha_icon.load(Ordering::Acquire);
    let beta_before = counters.beta.load(Ordering::Acquire);

    let mut session2 = VetraSession::spawn_with(work_dir, "cef", "2", &[], &[]);
    let mut hwnd2 = std::ptr::null_mut();
    let mut restored_active_beta = false;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(session2.is_running(), "launch 2 exited early");
        if session2.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session2.pid());
            if !candidate.is_null() {
                hwnd2 = candidate;
                if counters.beta.load(Ordering::Acquire) > beta_before
                    && read_window_title(hwnd2) == "Session Beta Title • Vetra"
                {
                    restored_active_beta = true;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let alpha_lazy = counters.alpha.load(Ordering::Acquire) == alpha_before
        && counters.alpha_icon.load(Ordering::Acquire) == alpha_icon_before;

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log(\"smoke-restored-tab0\");\n",
    );
    let mut restored_tab0 = false;
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if session2.stdout().contains("smoke-restored-tab0")
            && counters.alpha.load(Ordering::Acquire) > alpha_before
            && read_window_title(hwnd2) == "Session Alpha Title • Vetra"
        {
            restored_tab0 = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(2);\nvetra.log(\"smoke-restored-tab2\");\n",
    );
    let mut restored_tab2 = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if session2.stdout().contains("smoke-restored-tab2")
            && read_window_title(hwnd2) == "About • Vetra"
        {
            restored_tab2 = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    work_dir.write_profile("init.js", "// clean startup\n");
    let clean2 = session2.close_gracefully(hwnd2, Duration::from_secs(6));
    let (stdout2, stderr2) = session2.finish_and_read_logs();
    assert!(
        restored_active_beta && alpha_lazy && restored_tab0 && restored_tab2 && clean2,
        "launch 2 restore checks failed (active_beta={restored_active_beta}, alpha_lazy={alpha_lazy}, tab0={restored_tab0}, tab2_about={restored_tab2}, clean2={clean2})\nSTDOUT2:\n{stdout2}\nSTDERR2:\n{stderr2}"
    );
    assert_no_fatal_logs("session restore launch #2", &stdout2, &stderr2);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn run_restore_launch3_disabled(work_dir: &SmokeWorkDir, counters: &RestoreCounters) {
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nauto_hide_tabs = false\nrestore_previous_tabs = false\n",
    );
    let alpha_before = counters.alpha.load(Ordering::Acquire);
    let beta_before = counters.beta.load(Ordering::Acquire);

    let mut session3 = VetraSession::spawn_with(work_dir, "cef", "3", &[], &[]);
    let hwnd3 = wait_gpui_hwnd(&mut session3, Duration::from_secs(12), "launch 3");
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(2);\nvetra.log(\"smoke-disabled-restore-checked\");\n",
    );
    let probe_ran = session3.wait_for_log("smoke-disabled-restore-checked", Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(200));
    let title3 = if hwnd3.is_null() {
        String::new()
    } else {
        read_window_title(hwnd3)
    };
    let no_hits = counters.alpha.load(Ordering::Acquire) == alpha_before
        && counters.beta.load(Ordering::Acquire) == beta_before;
    let clean3 = session3.close_gracefully(hwnd3, Duration::from_secs(6));
    let (stdout3, stderr3) = session3.finish_and_read_logs();

    assert!(
        probe_ran
            && no_hits
            && title3 != "About • Vetra"
            && title3 != "Session Alpha Title • Vetra"
            && title3 != "Session Beta Title • Vetra"
            && clean3,
        "launch 3 with restore_previous_tabs=false should ignore saved session (probe={probe_ran}, no_hits={no_hits}, title3={title3:?}, clean3={clean3})\nSTDOUT3:\n{stdout3}\nSTDERR3:\n{stderr3}"
    );
    assert_no_fatal_logs("session restore launch #3", &stdout3, &stderr3);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn restores_previous_tabs_on_startup_by_default_and_skips_when_disabled_in_cef() {
    let _live_guard = lock_live_smoke();
    let counters = RestoreCounters::default();
    let mut server = counters.start_server();

    let work_dir = SmokeWorkDir::new("restore-session");
    let alpha_url = server.url("/alpha");
    let beta_url = server.url("/beta");

    run_restore_launch1_seed(&work_dir, &alpha_url, &beta_url, &counters);
    run_restore_launch2_lazy_unload(&work_dir, &counters);
    run_restore_launch3_disabled(&work_dir, &counters);
    server.stop();
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_tab0_context_menu(pid: u32, gpui_hwnd: HWND) -> HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    pump_window_paint(gpui_hwnd);
    post_right_click(gpui_hwnd, 48, 16);
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !candidate.is_null() && unsafe { IsWindowVisible(candidate) } != 0 {
            let (mw, mh) = client_dims(candidate);
            if (200..=550).contains(&mw) && (280..=720).contains(&mh) {
                return candidate;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    std::ptr::null_mut()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_menu_action_cef_state(
    pid: u32,
    gpui_hwnd: HWND,
    menu_hwnd: HWND,
    want_cef_present: bool,
    timeout: Duration,
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_PAINT};

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        unsafe {
            if IsWindow(menu_hwnd) != 0 {
                let _ = PostMessageW(menu_hwnd, WM_PAINT, 0, 0);
            }
            let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
        }
        let menu_closed = find_secondary_gpui_window_hwnd(pid, gpui_hwnd).is_null();
        let cef_present = !find_cef_widget_child_hwnd(gpui_hwnd).is_null();
        if menu_closed && cef_present == want_cef_present {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn tab_context_menu_unloads_active_tab_to_placeholder_reloads_and_respects_auto_load_setting() {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("tab-context-menu");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn_with(&work_dir, "cef", "", &["about:blank"], &[]);
    let pid = session.pid();
    let (gpui_hwnd, _) = wait_gpui_and_cef_hwnd(&mut session, Duration::from_secs(12));
    assert!(
        !gpui_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    // 1. Right-click Tab 0 and click "Unload tab".
    let menu_hwnd = open_tab0_context_menu(pid, gpui_hwnd);
    let opened_menu_1 = !menu_hwnd.is_null();
    let unloaded_active = if opened_menu_1 {
        click_popup_menu_item(&work_dir, menu_hwnd, "tab-ctx-unload");
        wait_menu_action_cef_state(pid, gpui_hwnd, menu_hwnd, false, Duration::from_secs(4))
    } else {
        false
    };

    // 2. Right-click unloaded Tab 0 and click "Reload" to wake it.
    let mut reloaded_from_menu = false;
    let mut wake_diag = String::new();
    if unloaded_active {
        let menu2 = open_tab0_context_menu(pid, gpui_hwnd);
        if menu2.is_null() {
            wake_diag = "menu2 was null".to_string();
        } else {
            let (mw, mh) = client_dims(menu2);
            click_popup_menu_item(&work_dir, menu2, "tab-ctx-reload");
            reloaded_from_menu =
                wait_menu_action_cef_state(pid, gpui_hwnd, menu2, true, Duration::from_secs(5));
            if !reloaded_from_menu {
                wake_diag = format!(
                    "menu2={menu2:?} dims=({mw},{mh}) sec_after={:?} cef_after={:?} gpui_vis={} children=[{}]",
                    find_secondary_gpui_window_hwnd(pid, gpui_hwnd),
                    find_cef_widget_child_hwnd(gpui_hwnd),
                    unsafe { IsWindowVisible(gpui_hwnd) },
                    crate::common::describe_child_hwnds(gpui_hwnd)
                );
            }
        }
    }

    // 3. Turn `auto_load_unloaded_tabs = false`, unload Tab 0, switch back -> stays placeholder.
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = true\nauto_load_unloaded_tabs = false\n",
    );
    let saw_settings_reload =
        session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4));
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"about:blank\");\nvetra.tabs.unloadInactive();\nvetra.tabs.activate(0);\nvetra.log(\"smoke-switched-to-unloaded-tab0\");\n",
    );
    let mut stayed_on_placeholder = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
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
        unloaded_active,
        "expected clicking 'Unload tab' on active tab to close menu and tear down visible CEF HWND into placeholder\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        reloaded_from_menu,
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
fn child_top_in_parent(parent: HWND, child: HWND) -> Option<i32> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        if GetWindowRect(child, &raw mut rc) == 0 {
            return None;
        }
        let mut pt = POINT {
            x: rc.left,
            y: rc.top,
        };
        if ScreenToClient(parent, &raw mut pt) == 0 {
            return None;
        }
        Some(pt.y)
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_main_menu_popup(pid: u32, gpui_hwnd: HWND, btn_xy: (i32, i32)) -> HWND {
    pump_window_paint(gpui_hwnd);
    post_left_click(gpui_hwnd, btn_xy.0, btn_xy.1);
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !candidate.is_null() {
            let (mw, _mh) = client_dims(candidate);
            if (150..=450).contains(&mw) {
                return candidate;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    std::ptr::null_mut()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn click_exit_in_main_menu_and_pump(
    work_dir: &SmokeWorkDir,
    session: &mut VetraSession,
    pid: u32,
    gpui_hwnd: HWND,
    menu_btn: (i32, i32),
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_PAINT};
    const WM_NCHITTEST_MSG: u32 = 0x0084;

    std::thread::sleep(Duration::from_millis(280));
    let menu2_hwnd = open_main_menu_popup(pid, gpui_hwnd, menu_btn);
    if menu2_hwnd.is_null() {
        return false;
    }
    let exit_item = click_popup_menu_item(work_dir, menu2_hwnd, "Выйти");
    assert_eq!(exit_item.id, "menu-exit");
    for _ in 0..10 {
        unsafe {
            if IsWindow(menu2_hwnd) != 0 {
                let _ = PostMessageW(menu2_hwnd, WM_PAINT, 0, 0);
            }
            if IsWindow(gpui_hwnd) != 0 {
                let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
                let _ = PostMessageW(gpui_hwnd, WM_NCHITTEST_MSG, 0, pack_lparam(200, 40));
            }
        }
        if !session.is_running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    true
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn main_menu_exit_item_saves_session_and_closes_browser_cleanly() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("main-menu-exit");
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nrestore_previous_tabs = true\nurl_bar_items = menu, address_bar, back, forward, reload\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn_with(&work_dir, "cef", "", &["about:blank"], &[]);
    let pid = session.pid();
    let (gpui_hwnd, cef_hwnd) = wait_gpui_and_cef_hwnd(&mut session, Duration::from_secs(12));
    assert!(
        !gpui_hwnd.is_null() && !cef_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    pump_window_paint(gpui_hwnd);
    let cef_top = child_top_in_parent(gpui_hwnd, cef_hwnd)
        .filter(|&y| y > 30)
        .unwrap_or(77);
    let menu_btn = (26, (cef_top - 22).max(40));

    let menu1_hwnd = open_main_menu_popup(pid, gpui_hwnd, menu_btn);
    let mut menu1_dims = (0, 0);
    let mut expected_height_px = 0;
    let mut opened_settings = false;
    if !menu1_hwnd.is_null() {
        menu1_dims = client_dims(menu1_hwnd);
        let snap = read_popup_menu_snapshot(&work_dir, menu1_hwnd);
        let expected_logical_h = vetra_ui::widgets::menu_popup_height_with_two_line(
            snap.one_line_items,
            snap.two_line_items,
            snap.dividers,
        );
        expected_height_px =
            vetra_core::num::f32_to_i32((expected_logical_h * snap.scale_factor).round());
        let settings_item = click_popup_menu_item(&work_dir, menu1_hwnd, "Настройки");
        assert_eq!(settings_item.id, "menu-settings");
        opened_settings =
            wait_menu_action_cef_state(pid, gpui_hwnd, menu1_hwnd, false, Duration::from_secs(4));
    }

    let has_expected_height =
        !menu1_hwnd.is_null() && (menu1_dims.1 - expected_height_px).abs() <= 2;
    let clicked_exit = opened_settings
        && has_expected_height
        && click_exit_in_main_menu_and_pump(&work_dir, &mut session, pid, gpui_hwnd, menu_btn);

    let exited_via_menu = clicked_exit
        && (!session.is_running()
            || session
                .wait_for_exit(Duration::from_secs(8))
                .is_some_and(|s| s.success()));
    let (stdout, stderr) = session.finish_and_read_logs();
    let saved_session = work_dir.read_profile("session.cfg");

    assert!(
        !menu1_hwnd.is_null(),
        "expected MenuPopupView HWND\nSTDOUT:\n{stdout}"
    );
    assert!(
        has_expected_height,
        "expected MenuPopupView height (~{expected_height_px}px), got {menu1_dims:?}\nSTDOUT:\n{stdout}"
    );
    assert!(
        opened_settings,
        "expected clicking 'Настройки' to open vetra://settings tab"
    );
    assert!(
        clicked_exit && exited_via_menu,
        "expected clicking 'Выйти' in main menu to exit Vetra cleanly\nSTDOUT:\n{stdout}"
    );
    assert!(
        saved_session.contains("about:blank") && saved_session.contains("vetra://settings/general"),
        "expected exiting via main menu 'Выйти' to flush unsaved session tabs, got:\n{saved_session}"
    );
    assert_no_fatal_logs("main menu exit smoke test", &stdout, &stderr);
}
