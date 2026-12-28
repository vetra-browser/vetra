#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    client_dims, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd,
    find_live_gpui_window_hwnd, find_secondary_gpui_window_hwnd, lock_live_smoke, pack_lparam,
    post_left_click, post_right_click, pump_window_paint, read_popup_menu_snapshot,
    read_window_title,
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
fn wait_gpui_hwnd(session: &mut VetraSession, timeout: Duration, label: &str) -> HWND {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        assert!(session.is_running(), "{label} exited early");
        if session.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session.pid());
            if !candidate.is_null() {
                return candidate;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    std::ptr::null_mut()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_gpui_and_cef_hwnd(session: &mut VetraSession, timeout: Duration) -> (HWND, HWND) {
    let pid = session.pid();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        let out = session.stdout();
        if out.contains("GPUI window opened") && out.contains("loading=false") {
            let parent = find_live_gpui_window_hwnd(pid);
            let cef_child = find_cef_widget_child_hwnd(parent);
            if !cef_child.is_null() {
                return (parent, cef_child);
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    (std::ptr::null_mut(), std::ptr::null_mut())
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn click_and_wait_window_title(
    hwnd: HWND,
    xy: (i32, i32),
    expected: &str,
    timeout: Duration,
) -> bool {
    pump_window_paint(hwnd);
    post_left_click(hwnd, xy.0, xy.1);
    let dl = Instant::now() + timeout;
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if read_window_title(hwnd) == expected {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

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

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_popup_window_matching(pid: u32, known: &[HWND], min_h: i32, max_h: i32) -> HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, IsWindow, IsWindowVisible, PostMessageW, WM_PAINT, WS_POPUP,
    };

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
            let style =
                vetra_core::num::isize_to_u32_low(unsafe { GetWindowLongPtrW(cand, GWL_STYLE) });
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
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn move_tab_to_new_window_via_menu(
    work_dir: &SmokeWorkDir,
    session: &VetraSession,
    win1_hwnd: HWND,
    live_loads: &AtomicUsize,
    ping_hits: &AtomicUsize,
) -> (HWND, HWND, HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_PAINT};

    let pid = session.pid();
    pump_window_paint(win1_hwnd);
    post_right_click(win1_hwnd, 48, 16);
    let menu1 = wait_popup_window_matching(pid, &[win1_hwnd], 280, 760);
    assert!(
        !menu1.is_null(),
        "expected TabContextMenuView popup on Window 1 Tab 0"
    );
    click_popup_menu_item(work_dir, menu1, "Move");
    let sub1 = wait_popup_window_matching(pid, &[win1_hwnd, menu1], 120, 340);
    assert!(
        !sub1.is_null(),
        "expected Move SubmenuPopupView to open after clicking Move on Window 1"
    );
    click_popup_menu_item(work_dir, sub1, "To new window");

    let mut win2_hwnd: HWND = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        for h in [sub1, menu1, win1_hwnd] {
            if unsafe { IsWindow(h) } != 0 {
                unsafe {
                    let _ = PostMessageW(h, WM_PAINT, 0, 0);
                }
            }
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

    let pings_before = ping_hits.load(Ordering::Acquire);
    let ping_dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < ping_dl && ping_hits.load(Ordering::Acquire) <= pings_before {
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
    (win2_hwnd, menu1, sub1)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn move_tab_back_to_window1_via_menu(
    work_dir: &SmokeWorkDir,
    pid: u32,
    win1_hwnd: HWND,
    win2_hwnd: HWND,
    prev_popups: (HWND, HWND),
) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_PAINT};

    pump_window_paint(win2_hwnd);
    post_right_click(win2_hwnd, 48, 16);
    let menu2 = wait_popup_window_matching(
        pid,
        &[win1_hwnd, win2_hwnd, prev_popups.0, prev_popups.1],
        280,
        760,
    );
    assert!(
        !menu2.is_null(),
        "expected TabContextMenuView popup on single-tab Window 2"
    );
    click_popup_menu_item(work_dir, menu2, "Move");
    let sub2 = wait_popup_window_matching(
        pid,
        &[win1_hwnd, win2_hwnd, prev_popups.0, prev_popups.1, menu2],
        160,
        420,
    );
    assert!(
        !sub2.is_null(),
        "expected Move SubmenuPopupView to open on single-tab Window 2 when another window exists"
    );
    let win1_target = click_popup_menu_item(work_dir, sub2, "Window with 1 tab");
    assert_eq!(win1_target.id, "tab-move-win-0");
    assert_eq!(win1_target.subtitle, "About");

    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        for h in [sub2, menu2, win2_hwnd, win1_hwnd] {
            if unsafe { IsWindow(h) } != 0 {
                unsafe {
                    let _ = PostMessageW(h, WM_PAINT, 0, 0);
                }
            }
        }
        if unsafe { IsWindow(win2_hwnd) } == 0
            && !find_cef_widget_child_hwnd(win1_hwnd).is_null()
            && read_window_title(win1_hwnd) == "Live Move Probe #1 • Vetra"
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_live_move_server(
    live_loads: Arc<AtomicUsize>,
    ping_hits: Arc<AtomicUsize>,
) -> LocalHttpServer {
    LocalHttpServer::start(move |target| {
        if target.starts_with("/live") {
            let n = live_loads.fetch_add(1, Ordering::AcqRel) + 1;
            let body = format!(
                r"<!doctype html><html><head><title>Live Move Probe #{n}</title></head>
<body><script>
window.__vetraMoveToken = {n};
fetch('/ping?load=' + window.__vetraMoveToken).catch(() => {{}});
setInterval(() => {{
  fetch('/ping?load=' + window.__vetraMoveToken).catch(() => {{}});
}}, 120);
</script>Live Move Probe #{n}</body></html>"
            );
            ("200 OK", "text/html; charset=utf-8", body.into_bytes())
        } else if target.starts_with("/ping") {
            ping_hits.fetch_add(1, Ordering::AcqRel);
            ("200 OK", "text/plain", b"pong".to_vec())
        } else {
            ("200 OK", "text/plain", b"ok".to_vec())
        }
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn tab_context_menu_move_transfers_live_cef_tab_between_windows_without_reload() {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

    let _live_guard = lock_live_smoke();
    let live_loads = Arc::new(AtomicUsize::new(0));
    let ping_hits = Arc::new(AtomicUsize::new(0));
    let mut server = start_live_move_server(live_loads.clone(), ping_hits.clone());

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
        "expected Window 1 to load /live with live CEF child HWND"
    );

    let (win2_hwnd, menu1, sub1) =
        move_tab_to_new_window_via_menu(&work_dir, &session, win1_hwnd, &live_loads, &ping_hits);
    let transferred_back =
        move_tab_back_to_window1_via_menu(&work_dir, pid, win1_hwnd, win2_hwnd, (menu1, sub1));

    let pings_before_back = ping_hits.load(Ordering::Acquire);
    let ping2_dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < ping2_dl && ping_hits.load(Ordering::Acquire) <= pings_before_back {
        std::thread::sleep(Duration::from_millis(40));
    }
    let loads_final = live_loads.load(Ordering::Acquire);
    let pings_after_back = ping_hits.load(Ordering::Acquire);

    let clean_close = session.close_gracefully(win1_hwnd, Duration::from_secs(8));
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        transferred_back,
        "expected Move -> Window with 1 tab to transfer live CEF tab back and close Window 2 (win2_alive={}, title={:?})\nSTDOUT:\n{stdout}",
        unsafe { IsWindow(win2_hwnd) != 0 },
        read_window_title(win1_hwnd),
    );
    assert_eq!(
        loads_final, 1,
        "expected round-trip Move transfer without reload"
    );
    assert!(
        pings_after_back > pings_before_back,
        "expected JS setInterval to keep firing"
    );
    assert!(
        clean_close,
        "expected clean WM_CLOSE after cross-window tab transfers"
    );
    assert_no_fatal_logs("cross-window tab move smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_and_close_anonymous_window(anon_hwnd: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetPropW, GetWindowDisplayAffinity, IsWindow, PostMessageW, WDA_EXCLUDEFROMCAPTURE,
        WDA_MONITOR, WM_CLOSE,
    };

    let mut affinity: u32 = 0;
    let mut has_iconic_hook = false;
    let mut anon_title = String::new();
    let prop_name: Vec<u16> = "VetraAnonOrigWndProc\0".encode_utf16().collect();
    let priv_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < priv_deadline {
        anon_title = read_window_title(anon_hwnd);
        let mut cur_aff: u32 = 0;
        if unsafe { GetWindowDisplayAffinity(anon_hwnd, &raw mut cur_aff) } != 0 {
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

    unsafe {
        let _ = PostMessageW(anon_hwnd, WM_CLOSE, 0, 0);
    }
    let close_dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < close_dl && unsafe { IsWindow(anon_hwnd) } != 0 {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        unsafe { IsWindow(anon_hwnd) },
        0,
        "anonymous window should close cleanly on WM_CLOSE"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_anonymous_window_via_f8(session: &mut VetraSession, regular_hwnd: HWND) -> HWND {
    const VK_F8: usize = 0x77;
    let pid = session.pid();
    std::thread::sleep(Duration::from_millis(120));
    assert!(
        crate::common::focus_and_press_cef_key(pid, VK_F8, 0x0042_0001),
        "expected live CEF child HWND to accept F8"
    );
    let mut last_attempt = Instant::now();
    let anon_dl = Instant::now() + Duration::from_secs(10);
    while Instant::now() < anon_dl {
        assert!(
            session.is_running(),
            "vetra exited early while opening anonymous window"
        );
        let candidate = find_secondary_gpui_window_hwnd(pid, regular_hwnd);
        if !candidate.is_null() {
            return candidate;
        }
        if last_attempt.elapsed() >= Duration::from_millis(750) {
            let _ = crate::common::focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
            last_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    std::ptr::null_mut()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn anonymous_window_opens_via_shortcut_applies_os_privacy_and_skips_session_persistence_in_cef() {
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
    let regular_hwnd = wait_gpui_hwnd(&mut session, Duration::from_secs(12), "vetra");
    assert!(!regular_hwnd.is_null(), "expected regular GPUI window");

    work_dir.write_profile(
        "init.js",
        format!(
            "vetra.tabs.navigate(\"{regular_url}\");\nvetra.log(\"smoke-anon-regular-ready\");\n"
        ),
    );
    let mut loaded_regular = false;
    let load_dl = Instant::now() + Duration::from_secs(10);
    while Instant::now() < load_dl {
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
        "expected regular GPUI window with loaded /regular page"
    );

    let anon_hwnd = open_anonymous_window_via_f8(&mut session, regular_hwnd);
    assert!(
        !anon_hwnd.is_null(),
        "expected anonymous secondary GPUI window to open via F8"
    );
    verify_and_close_anonymous_window(anon_hwnd);

    let clean_close = session.close_gracefully(regular_hwnd, Duration::from_secs(8));
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();
    let saved_session =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .expect("expected valid session.cfg");

    assert!(
        clean_close,
        "expected clean close of regular window\nSTDOUT:\n{stdout}"
    );
    assert_eq!(
        saved_session.all_windows().len(),
        1,
        "anonymous window must never be persisted to session.cfg"
    );
    assert_no_fatal_logs("anonymous window smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[derive(Default)]
struct SearchFavCounters {
    fav: Arc<AtomicUsize>,
    custom_fav: Arc<AtomicUsize>,
    custom_search: Arc<AtomicUsize>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl SearchFavCounters {
    fn start_server(&self) -> LocalHttpServer {
        let fav_hits = self.fav.clone();
        let custom_fav_hits = self.custom_fav.clone();
        let custom_search_hits = self.custom_search.clone();

        LocalHttpServer::start(move |path| {
            if path.starts_with("/favicons/") {
                if path == "/favicons/custom-1.ico" {
                    custom_fav_hits.fetch_add(1, Ordering::AcqRel);
                } else {
                    fav_hits.fetch_add(1, Ordering::AcqRel);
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
                    custom_search_hits.fetch_add(1, Ordering::AcqRel);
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
        })
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_set_ddg_default(
    work_dir: &SmokeWorkDir,
    hwnd: HWND,
    card_left: f32,
    card_right: f32,
    scale: f32,
) {
    let list_row_x = vetra_core::num::f32_to_i32(((card_left + 200.0) * scale).round());
    let ddg_row_y = vetra_core::num::f32_to_i32((340.0_f32 * scale).round());
    pump_window_paint(hwnd);
    post_left_click(hwnd, list_row_x, ddg_row_y);
    std::thread::sleep(Duration::from_millis(80));
    pump_window_paint(hwnd);

    let set_default_x = vetra_core::num::f32_to_i32(((card_right - 65.0) * scale).round());
    let set_default_y = vetra_core::num::f32_to_i32((567.0_f32 * scale).round());
    post_left_click(hwnd, set_default_x, set_default_y);

    let mut switched = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if work_dir
            .read_profile("settings.cfg")
            .contains("search_engine = duckduckgo")
        {
            switched = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        switched,
        "expected clicking Set as default for DuckDuckGo to persist search_engine = duckduckgo\nsettings.cfg:\n{}",
        work_dir.read_profile("settings.cfg")
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_delete_ddg_confirmation_modal(
    work_dir: &SmokeWorkDir,
    pid: u32,
    hwnd: HWND,
    card_left: f32,
    scale: f32,
) {
    let delete_x = vetra_core::num::f32_to_i32(((card_left + 54.0) * scale).round());
    let delete_y = vetra_core::num::f32_to_i32((788.0_f32 * scale).round());
    let cancel_x = vetra_core::num::f32_to_i32((290.0_f32 * scale).round());
    let confirm_x = vetra_core::num::f32_to_i32((368.0_f32 * scale).round());
    let footer_y = vetra_core::num::f32_to_i32((138.0_f32 * scale).round());

    let wait_modal = || {
        let dl = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < dl {
            pump_window_paint(hwnd);
            if let Some(m) = find_all_gpui_window_hwnds(pid)
                .into_iter()
                .find(|&h| h != hwnd)
            {
                return Some(m);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        None
    };

    pump_window_paint(hwnd);
    post_left_click(hwnd, delete_x, delete_y);
    let m_hwnd = wait_modal().expect("expected delete confirmation modal");
    assert!(
        work_dir
            .read_profile("settings.cfg")
            .contains("search_engine = duckduckgo")
    );

    std::thread::sleep(Duration::from_millis(120));
    pump_window_paint(m_hwnd);
    post_left_click(m_hwnd, cancel_x, footer_y);
    let mut cancelled = false;
    let dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if find_all_gpui_window_hwnds(pid).len() == 1 {
            cancelled = work_dir
                .read_profile("settings.cfg")
                .contains("search_engine = duckduckgo");
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        cancelled,
        "expected Cancel on delete modal to keep DuckDuckGo intact"
    );

    pump_window_paint(hwnd);
    post_left_click(hwnd, delete_x, delete_y);
    let confirm_modal = wait_modal().expect("expected delete confirmation modal to reopen");
    std::thread::sleep(Duration::from_millis(120));
    pump_window_paint(confirm_modal);
    post_left_click(confirm_modal, confirm_x, footer_y);
    let mut confirmed = false;
    let dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        let raw_cfg = work_dir.read_profile("settings.cfg");
        if find_all_gpui_window_hwnds(pid).len() == 1
            && raw_cfg.contains("search_engine = google")
            && !raw_cfg.contains("search_engine.item = duckduckgo |")
        {
            confirmed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        confirmed,
        "expected confirming Delete to remove DuckDuckGo and fall back to Google"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_custom_search_favicon_and_keyword(
    work_dir: &SmokeWorkDir,
    hwnd: HWND,
    custom_search_base: &str,
    counters: &SearchFavCounters,
) -> String {
    let mut cfg = vetra_core::AppSettings::parse(&work_dir.read_profile("settings.cfg"));
    let custom_url_template = format!("{custom_search_base}=%s");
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

    let mut fetched_custom = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if counters.custom_fav.load(Ordering::Acquire) >= 1 {
            fetched_custom = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        fetched_custom,
        "expected standalone CEF favicon fetch for custom added search engine (custom_fav_hits={})",
        counters.custom_fav.load(Ordering::Acquire)
    );

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"loc hello world\");\nvetra.log(\"smoke-custom-kw-opened\");\n",
    );
    let mut custom_kw_navigated = false;
    let dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if counters.custom_search.load(Ordering::Acquire) >= 1
            && read_window_title(hwnd) == "Custom Search Hit • Vetra"
        {
            custom_kw_navigated = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    work_dir.write_profile("init.js", "// clean exit\n");
    assert!(
        custom_kw_navigated,
        "expected keyword search `loc hello world` to expand %s and load custom search engine in CEF (hits={})",
        counters.custom_search.load(Ordering::Acquire)
    );
    custom_origin
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn search_settings_fetches_standalone_favicons_and_switches_search_engine_in_cef() {
    let _live_guard = lock_live_smoke();
    let counters = SearchFavCounters::default();
    let mut server = counters.start_server();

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
    let hwnd = wait_gpui_hwnd(&mut session, Duration::from_secs(12), "vetra");
    assert!(!hwnd.is_null(), "expected GPUI HWND");

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-settings-ready\");\n",
    );
    let mut opened_settings = false;
    let dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < dl {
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
    let scale = (vetra_core::num::i32_to_f32(wr.right - wr.left) / 1280.0).clamp(0.75, 3.0);
    let logical_cw = vetra_core::num::i32_to_f32(cw) / scale;
    let card_left = 236.0 + ((logical_cw - 236.0 - 15.0) - 760.0).max(0.0) * 0.5 + 36.0;
    let card_right = card_left + 688.0;

    pump_window_paint(hwnd);
    post_left_click(
        hwnd,
        vetra_core::num::f32_to_i32((118.0_f32 * scale).round()),
        vetra_core::num::f32_to_i32((266.0_f32 * scale).round()),
    );

    let mut fetched_favicons = false;
    let dl = Instant::now() + Duration::from_secs(8);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if counters.fav.load(Ordering::Acquire) >= 7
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
        counters.fav.load(Ordering::Acquire),
        session.stdout()
    );

    verify_set_ddg_default(&work_dir, hwnd, card_left, card_right, scale);
    verify_delete_ddg_confirmation_modal(&work_dir, session.pid(), hwnd, card_left, scale);
    let custom_origin = verify_custom_search_favicon_and_keyword(
        &work_dir,
        hwnd,
        &server.url("/custom-search?q"),
        &counters,
    );

    let clean_close = session.close_gracefully(hwnd, Duration::from_secs(6));
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();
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
fn verify_settings_paths_launch2_restore(work_dir: &SmokeWorkDir, back_xy: (i32, i32)) {
    let mut session2 = VetraSession::spawn(work_dir, "cef");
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
                if read_window_title(candidate) == "Настройки \u{2014} Вкладки • Vetra"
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
        "expected Launch 2 to restore directly into 'Настройки — Вкладки'\nsession.cfg:\n{}",
        work_dir.read_profile("session.cfg")
    );
    let back_after_restart = click_and_wait_window_title(
        hwnd2,
        back_xy,
        "Настройки \u{2014} Общие • Vetra",
        Duration::from_secs(5),
    );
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
    let hwnd1 = wait_gpui_hwnd(&mut session1, Duration::from_secs(12), "Launch 1");
    assert!(!hwnd1.is_null(), "expected GPUI window on Launch 1");

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-settings-paths-ready\");\n",
    );
    let mut opened_settings = false;
    let dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < dl {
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
    let scale = (vetra_core::num::i32_to_f32(wr.right - wr.left) / 1280.0).clamp(0.75, 3.0);
    let px_s = |v: f32| vetra_core::num::f32_to_i32((v * scale).round());
    let (sidebar_x, general_nav_y, tabs_nav_y, sites_nav_y, url_bar_y) = (
        px_s(118.0),
        px_s(224.0),
        px_s(350.0),
        px_s(392.0),
        px_s(58.0),
    );
    let back_xy = (px_s(25.0), url_bar_y);
    let forward_xy = (px_s(65.0), url_bar_y);

    for (xy, title, msg) in [
        (
            (sidebar_x, tabs_nav_y),
            "Настройки \u{2014} Вкладки • Vetra",
            "clicking 'Вкладки'",
        ),
        (
            (sidebar_x, general_nav_y),
            "Настройки \u{2014} Общие • Vetra",
            "clicking 'Общие'",
        ),
        (
            (sidebar_x, tabs_nav_y),
            "Настройки \u{2014} Вкладки • Vetra",
            "clicking 'Вкладки' again",
        ),
        (back_xy, "Настройки \u{2014} Общие • Vetra", "clicking Back"),
        (
            forward_xy,
            "Настройки \u{2014} Вкладки • Vetra",
            "clicking Forward",
        ),
    ] {
        assert!(
            click_and_wait_window_title(hwnd1, xy, title, Duration::from_secs(5)),
            "expected {msg} to reach {title}"
        );
    }

    // Middle-click "Сайты" in sidebar -> opens background tab at `vetra://settings/sites`.
    pump_window_paint(hwnd1);
    crate::common::post_middle_click(hwnd1, sidebar_x, sites_nav_y);
    let mut middle_opened_sites = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        pump_window_paint(hwnd1);
        let raw_sess = work_dir.read_profile("session.cfg");
        if raw_sess.contains("vetra://settings/sites")
            && raw_sess.contains("vetra://settings/tabs")
            && read_window_title(hwnd1) == "Настройки \u{2014} Вкладки • Vetra"
        {
            middle_opened_sites = true;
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
        middle_opened_sites,
        "expected middle-clicking 'Сайты' in sidebar to open background vetra://settings/sites tab\nsession.cfg:\n{}",
        work_dir.read_profile("session.cfg")
    );
    assert_no_fatal_logs("settings section paths Launch 1", &stdout1, &stderr1);

    verify_settings_paths_launch2_restore(&work_dir, back_xy);
}
