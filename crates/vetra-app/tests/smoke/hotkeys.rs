#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    client_dims, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd,
    find_live_gpui_window_hwnd, focus_and_press_cef_key, lock_live_smoke, post_right_click,
    pump_window_paint, read_popup_menu_snapshot, window_rect,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::Arc;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_render_widget_hwnd(
    session: &mut VetraSession,
    marker: Option<&str>,
    timeout: Duration,
) -> windows_sys::Win32::Foundation::HWND {
    let pid = session.pid();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !session.is_running() {
            return std::ptr::null_mut();
        }
        let log = session.stdout();
        let ready = match marker {
            Some(m) => log.contains(m),
            None => log.contains("GPUI window opened") && log.contains("TabId(1) loading=false"),
        };
        if ready {
            let gpui_hwnd = find_live_gpui_window_hwnd(pid);
            let candidate = find_cef_widget_child_hwnd(gpui_hwnd);
            if !candidate.is_null() {
                return candidate;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    std::ptr::null_mut()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn intercepts_hotkey_right_after_launch_when_cef_child_hwnd_receives_key_event() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("hotkey");

    // Pre-seed init.js before launching vetra so we test initial startup registration
    // (without any Alt-Tab or hot-reload) when the CEF child HWND receives key events.
    work_dir.seed_blank_session();
    work_dir.write_profile(
        "init.js",
        r#"
let visible = true;
vetra.bind("Ctrl+B", () => {
    visible = !visible;
    vetra.ui.setPanelVisible("tab-bar", visible);
});
vetra.bind("F9", () => {
    visible = !visible;
    vetra.ui.setPanelVisible("tab-bar", visible);
    vetra.log(`smoke-cef-hotkey-visible:${visible}`);
});
"#,
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let cef_hwnd = wait_for_render_widget_hwnd(&mut session, None, Duration::from_secs(20));
    assert!(
        !cef_hwnd.is_null(),
        "expected visible Chrome_RenderWidgetHostHWND inside GPUI host window\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );

    // Post an inert (4, 4) click to focus `RenderWidgetHostViewAura` inside Aura's internal
    // `FocusController` (without stealing desktop focus, since `gpui_hwnd` has `WS_EX_NOACTIVATE`),
    // then post F9 directly to the live CEF render-widget HWND.
    // Retry every 750ms ONLY while no F9 interception has occurred yet (under load, Aura's
    // hit-test surface may not be ready for the first 120ms focus click).
    const VK_F9: usize = 0x78;
    std::thread::sleep(Duration::from_millis(120));
    assert!(
        focus_and_press_cef_key(pid, VK_F9, 0x0043_0001),
        "expected live CEF child HWND and successful PostMessageW"
    );
    let mut last_attempt = Instant::now();

    let hotkey_deadline = Instant::now() + Duration::from_secs(6);
    let mut intercepted = false;
    while Instant::now() < hotkey_deadline {
        if !session.is_running() {
            break;
        }
        let log = session.stdout();
        if log.contains("smoke-cef-hotkey-visible:false") {
            intercepted = true;
            break;
        }
        if !log.contains("Intercepted browser shortcut in CEF")
            && last_attempt.elapsed() >= Duration::from_millis(750)
        {
            let _ = focus_and_press_cef_key(pid, VK_F9, 0x0043_0001);
            last_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        intercepted,
        "expected CEF KeyboardHandler::on_pre_key_event to intercept F9 right after launch!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        stdout.matches("smoke-cef-hotkey-visible:false").count(),
        1,
        "expected hotkey to fire exactly once (no double dispatch)!\nSTDOUT:\n{stdout}"
    );
    assert_no_fatal_logs("CEF hotkey interception", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn custom_shortcut_settings_intercept_in_cef_and_hot_reload_live() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("custom-shortcuts");
    work_dir.write_profile(
        "settings.cfg",
        "auto_load_unloaded_tabs = false\nshortcut.new_tab = F9\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let cef_hwnd = wait_for_render_widget_hwnd(&mut session, None, Duration::from_secs(20));
    assert!(
        !cef_hwnd.is_null(),
        "expected visible Chrome_RenderWidgetHostHWND for TabId(1)\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );

    const VK_F8: usize = 0x77;
    const VK_F9: usize = 0x78;

    // 1. Press custom `shortcut.new_tab = F9` inside focused CEF child HWND -> opens TabId(2)
    //    (`vetra://newtab`, hiding TabId(1)'s CEF child HWND).
    //    Retry every 750ms ONLY while no F9 interception has occurred yet (under heavy parallel
    //    load Aura's hit-test surface or desktop modifier state may miss the first 120ms tick).
    std::thread::sleep(Duration::from_millis(120));
    let _ = focus_and_press_cef_key(pid, VK_F9, 0x0043_0001);
    let mut last_f9_attempt = Instant::now();

    let tab2_deadline = Instant::now() + Duration::from_secs(8);
    let mut tab2_ready = false;
    while Instant::now() < tab2_deadline {
        if !session.is_running() {
            break;
        }
        let log = session.stdout();
        let f9_intercepted =
            log.contains("Intercepted browser shortcut in CEF") && log.contains("f9");
        if f9_intercepted && log.contains("Activated tab") && log.contains("TabId(2)") {
            tab2_ready = true;
            break;
        }
        if !f9_intercepted && last_f9_attempt.elapsed() >= Duration::from_millis(750) {
            let _ = focus_and_press_cef_key(pid, VK_F9, 0x0043_0001);
            last_f9_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        tab2_ready,
        "expected custom shortcut.new_tab = F9 intercepted in CEF to open TabId(2) (vetra://newtab)!\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );

    // 2. Hot-reload `settings.cfg` adding `shortcut.unload_tab = F8`, switch back to live TabId(1),
    //    then press F8 inside TabId(1)'s CEF child HWND -> unloads TabId(1) into placeholder.
    work_dir.write_profile(
        "settings.cfg",
        "auto_load_unloaded_tabs = false\nshortcut.new_tab = F9\nshortcut.unload_tab = F8\n",
    );
    assert!(
        session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(5)),
        "expected settings.cfg hot-reload after updating shortcuts"
    );

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log(\"smoke-reactivated-tab0\");\n",
    );
    let tab0_hwnd = wait_for_render_widget_hwnd(
        &mut session,
        Some("smoke-reactivated-tab0"),
        Duration::from_secs(5),
    );
    assert!(
        !tab0_hwnd.is_null(),
        "expected TabId(1) Chrome_RenderWidgetHostHWND to reappear after reactivating tab 0"
    );

    std::thread::sleep(Duration::from_millis(200));
    let _ = focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
    let mut last_f8_attempt = Instant::now();

    let unload_deadline = Instant::now() + Duration::from_secs(6);
    let mut unloaded_via_f8 = false;
    while Instant::now() < unload_deadline {
        if !session.is_running() {
            break;
        }
        let log = session.stdout();
        let f8_intercepted =
            log.contains("Intercepted browser shortcut in CEF") && log.contains("f8");
        if log.contains("Manually unloaded tab")
            && find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid)).is_null()
        {
            unloaded_via_f8 = true;
            break;
        }
        if !f8_intercepted && last_f8_attempt.elapsed() >= Duration::from_millis(750) {
            let _ = focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
            last_f8_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    let exited_cleanly = session.close_gracefully(gpui_hwnd, Duration::from_secs(8));
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        unloaded_via_f8,
        "expected hot-reloaded shortcut.unload_tab = F8 to unload active TabId(3) and hide CEF HWND!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung or failed on clean WM_CLOSE exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("custom shortcut smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn reload_ignore_cache_works_via_reload_button_context_menu_and_cef_shortcut() {
    let _live_guard = lock_live_smoke();
    let total_page_requests = Arc::new(AtomicUsize::new(0));
    let conditional_304_requests = Arc::new(AtomicUsize::new(0));
    let bypass_cache_requests = Arc::new(AtomicUsize::new(0));

    let total_c = total_page_requests.clone();
    let cond_c = conditional_304_requests.clone();
    let bypass_c = bypass_cache_requests.clone();

    let server = LocalHttpServer::start_with_request(move |target, raw_req| match target {
        "/cached" => {
            let n = total_c.fetch_add(1, Ordering::AcqRel) + 1;
            let lower = raw_req.to_ascii_lowercase();
            let has_no_cache =
                lower.contains("cache-control: no-cache") || lower.contains("pragma: no-cache");
            let has_etag = lower.contains("if-none-match:");
            if has_no_cache {
                bypass_c.fetch_add(1, Ordering::AcqRel);
            } else if has_etag {
                cond_c.fetch_add(1, Ordering::AcqRel);
                return (
                    "304 Not Modified",
                    "text/html; charset=utf-8",
                    vec![
                        ("ETag", "\"v1\"".to_string()),
                        ("Cache-Control", "public, max-age=3600".to_string()),
                    ],
                    Vec::new(),
                );
            }
            (
                "200 OK",
                "text/html; charset=utf-8",
                vec![
                    ("ETag", "\"v1\"".to_string()),
                    ("Cache-Control", "public, max-age=3600".to_string()),
                ],
                format!("<!doctype html><title>Cache v{n}</title><h1>v{n}</h1>").into_bytes(),
            )
        }
        _ => (
            "404 Not Found",
            "text/plain",
            Vec::new(),
            b"not found".to_vec(),
        ),
    });

    let work_dir = SmokeWorkDir::new("reload-ignore-cache");
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nrestore_previous_tabs = true\nurl_bar_items = reload, address_bar, menu\n",
    );
    let cached_url = server.url("/cached");
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{cached_url}\tCache\n"),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let cef_hwnd = wait_for_render_widget_hwnd(&mut session, None, Duration::from_secs(20));
    assert!(
        !cef_hwnd.is_null(),
        "expected visible CEF child HWND for /cached\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );

    let init_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < init_deadline && total_page_requests.load(Ordering::Acquire) == 0 {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        total_page_requests.load(Ordering::Acquire),
        1,
        "expected initial /cached load to hit server once"
    );
    assert_eq!(bypass_cache_requests.load(Ordering::Acquire), 0);

    // 1. Standard F5 reload performs conditional revalidation (If-None-Match -> 304 Not Modified)
    //    without sending Cache-Control: no-cache.
    const VK_F5: usize = 0x74;
    const VK_F8: usize = 0x77;
    std::thread::sleep(Duration::from_millis(120));
    let _ = focus_and_press_cef_key(pid, VK_F5, 0x003F_0001);
    let mut last_f5 = Instant::now();
    let f5_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < f5_deadline && conditional_304_requests.load(Ordering::Acquire) == 0 {
        if last_f5.elapsed() >= Duration::from_millis(750) {
            let _ = focus_and_press_cef_key(pid, VK_F5, 0x003F_0001);
            last_f5 = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        conditional_304_requests.load(Ordering::Acquire) >= 1,
        "expected standard F5 reload to send conditional If-None-Match request"
    );
    assert_eq!(
        bypass_cache_requests.load(Ordering::Acquire),
        0,
        "standard F5 reload must NOT send Cache-Control: no-cache"
    );

    // 2. Right-click `#nav-reload` (first item in url-bar) -> opens ToolbarContextMenuView with
    //    "Обновить без кэша" + divider + "Настроить панель инструментов".
    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    for _ in 0..3 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(30));
    }
    let parent_rc = window_rect(gpui_hwnd);
    let child_rc = window_rect(find_cef_widget_child_hwnd(gpui_hwnd));
    let reload_btn_y = ((child_rc.top - parent_rc.top) - 20).max(40);

    let wait_for_popup_hwnd = |pid: u32, main_hwnd| -> windows_sys::Win32::Foundation::HWND {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            for cand in find_all_gpui_window_hwnds(pid) {
                if cand != main_hwnd {
                    let (mw, _mh) = client_dims(cand);
                    if (80..=400).contains(&mw) {
                        return cand;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        std::ptr::null_mut()
    };

    post_right_click(gpui_hwnd, 24, reload_btn_y);
    let reload_menu_hwnd = wait_for_popup_hwnd(pid, gpui_hwnd);
    assert!(
        !reload_menu_hwnd.is_null(),
        "expected ToolbarContextMenuView popup on right-clicking #nav-reload"
    );
    let snap = read_popup_menu_snapshot(&work_dir, reload_menu_hwnd);
    assert_eq!(
        snap.items.len(),
        2,
        "expected 2 items in Reload button context menu, got {:?}",
        snap.items
    );
    assert_eq!(snap.dividers, 1);
    let reload_no_cache_item = snap
        .find_item("toolbar-menu-reload-ignore-cache")
        .expect("expected toolbar-menu-reload-ignore-cache in Reload button context menu");
    assert_eq!(reload_no_cache_item.label, "Обновить без кэша");
    assert!(!reload_no_cache_item.disabled);

    click_popup_menu_item(
        &work_dir,
        reload_menu_hwnd,
        "toolbar-menu-reload-ignore-cache",
    );
    let menu_reload_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < menu_reload_deadline && bypass_cache_requests.load(Ordering::Acquire) < 1
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        bypass_cache_requests.load(Ordering::Acquire),
        1,
        "expected clicking 'Обновить без кэша' in Reload button context menu to send Cache-Control: no-cache"
    );

    // 3. Hot-reload `shortcut.reload_tab_ignore_cache = F8` and trigger it inside focused CEF child HWND.
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nrestore_previous_tabs = true\nurl_bar_items = reload, address_bar, menu\nshortcut.reload_tab_ignore_cache = F8\n",
    );
    assert!(
        session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(5)),
        "expected settings.cfg hot-reload for shortcut.reload_tab_ignore_cache"
    );
    std::thread::sleep(Duration::from_millis(120));
    let _ = focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
    let mut last_f8 = Instant::now();
    let sc_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < sc_deadline && bypass_cache_requests.load(Ordering::Acquire) < 2 {
        if last_f8.elapsed() >= Duration::from_millis(750) {
            let _ = focus_and_press_cef_key(pid, VK_F8, 0x0042_0001);
            last_f8 = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        bypass_cache_requests.load(Ordering::Acquire) >= 2,
        "expected shortcut.reload_tab_ignore_cache intercepted in CEF to send Cache-Control: no-cache"
    );

    // 4. Open internal `vetra://settings` tab -> right-clicking `#nav-reload` disables "Обновить без кэша".
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-opened-settings\");\n",
    );
    assert!(
        session.wait_for_log("smoke-opened-settings", Duration::from_secs(4)),
        "expected init.js to open vetra://settings"
    );
    std::thread::sleep(Duration::from_millis(200));
    for _ in 0..3 {
        pump_window_paint(gpui_hwnd);
        std::thread::sleep(Duration::from_millis(30));
    }
    post_right_click(gpui_hwnd, 24, reload_btn_y);
    let internal_menu_hwnd = wait_for_popup_hwnd(pid, gpui_hwnd);
    assert!(
        !internal_menu_hwnd.is_null(),
        "expected Reload button context menu to open on vetra://settings"
    );
    let internal_snap = read_popup_menu_snapshot(&work_dir, internal_menu_hwnd);
    let disabled_item = internal_snap
        .find_item("toolbar-menu-reload-ignore-cache")
        .expect("expected toolbar-menu-reload-ignore-cache row on vetra://settings");
    assert!(
        disabled_item.disabled,
        "expected 'Обновить без кэша' to be disabled on internal vetra://settings tab"
    );

    let exited_cleanly = session.close_gracefully(gpui_hwnd, Duration::from_secs(8));
    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        exited_cleanly,
        "vetra hung or failed on clean WM_CLOSE exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("reload ignore cache smoke test", &stdout, &stderr);
}
