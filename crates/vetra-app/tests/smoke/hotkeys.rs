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

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn tab_movement_and_new_window_shortcuts_intercept_in_cef() {
    use crate::common::describe_child_hwnds;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowTextLengthW, GetWindowTextW, IsWindow, PostMessageW, WM_KEYDOWN, WM_KEYUP,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_PAINT,
    };

    fn strip_ansi(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        let mut chars = raw.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\x1b' && chars.peek() == Some(&'[') {
                let _ = chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(ch);
            }
        }
        out
    }

    fn read_window_title(hwnd: windows_sys::Win32::Foundation::HWND) -> String {
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..copied.max(0) as usize])
        }
    }

    let _live_guard = lock_live_smoke();
    let server = LocalHttpServer::start(|path| match path {
        "/move" => (
            "200 OK",
            "text/html; charset=utf-8",
            b"<!doctype html><title>Move Probe</title><h1>Move Probe</h1>".to_vec(),
        ),
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    });
    let move_url = server.url("/move");

    let work_dir = SmokeWorkDir::new("tab-move-shortcuts");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\n\
         restore_previous_tabs = true\n\
         shortcut.move_tab_right = F7\n\
         shortcut.move_tab_to_end = F8\n\
         shortcut.move_tab_left = F9\n\
         shortcut.move_tab_to_beginning = F10\n\
         shortcut.move_tab_to_new_window = F12\n\
         shortcut.close_tab = F4\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "active_index = 0\n\
             tab = 0\t{move_url}\tMove Probe\n\
             tab = 1\tvetra://about\tAbout\n\
             tab = 1\tvetra://credits\tLicenses\n"
        ),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let cef_hwnd = wait_for_render_widget_hwnd(&mut session, None, Duration::from_secs(20));
    assert!(
        !cef_hwnd.is_null(),
        "expected visible Chrome_RenderWidgetHostHWND for active TabId(1)\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );
    let win1_hwnd = find_live_gpui_window_hwnd(pid);
    let title_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < title_deadline && read_window_title(win1_hwnd) != "Move Probe • Vetra"
    {
        pump_window_paint(win1_hwnd);
        std::thread::sleep(Duration::from_millis(40));
    }
    std::thread::sleep(Duration::from_millis(150));

    const VK_F4: usize = 0x73;
    const VK_F7: usize = 0x76;
    const VK_F8: usize = 0x77;
    const VK_F9: usize = 0x78;
    const VK_F10: usize = 0x79;
    const VK_F12: usize = 0x7B;

    let press_and_wait_move = |session: &mut VetraSession,
                               vk: usize,
                               scan: usize,
                               shortcut_tag: &str,
                               expected_log: &str,
                               step_name: &str| {
        std::thread::sleep(Duration::from_millis(80));
        let _ = focus_and_press_cef_key(pid, vk, scan);
        let mut last_try = Instant::now();
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if !session.is_running() {
                break;
            }
            let clean = strip_ansi(&session.stdout());
            if clean.contains(expected_log) {
                return;
            }
            if !clean.contains(shortcut_tag) && last_try.elapsed() >= Duration::from_millis(750) {
                pump_window_paint(win1_hwnd);
                let _ = focus_and_press_cef_key(pid, vk, scan);
                last_try = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!(
            "timed out waiting for {step_name} ({expected_log}); children={}\nSTDOUT:\n{}\nSTDERR:\n{}",
            describe_child_hwnds(win1_hwnd),
            session.stdout(),
            session.stderr()
        );
    };

    // 1. Move right (0 -> 1), move to end (1 -> 2), move left (2 -> 1), move to beginning (1 -> 0).
    press_and_wait_move(
        &mut session,
        VK_F7,
        0x0041_0001,
        "shortcut=f7",
        "Moved tab within window tab_id=TabId(1) from_index=0 to_index=1",
        "MoveTabRight",
    );
    press_and_wait_move(
        &mut session,
        VK_F8,
        0x0042_0001,
        "shortcut=f8",
        "Moved tab within window tab_id=TabId(1) from_index=1 to_index=2",
        "MoveTabToEnd",
    );
    press_and_wait_move(
        &mut session,
        VK_F9,
        0x0043_0001,
        "shortcut=f9",
        "Moved tab within window tab_id=TabId(1) from_index=2 to_index=1",
        "MoveTabLeft",
    );
    press_and_wait_move(
        &mut session,
        VK_F10,
        0x0044_0001,
        "shortcut=f10",
        "Moved tab within window tab_id=TabId(1) from_index=1 to_index=0",
        "MoveTabToBeginning",
    );

    // 2. Move active live CEF tab to a new window via F12.
    std::thread::sleep(Duration::from_millis(80));
    let _ = focus_and_press_cef_key(pid, VK_F12, 0x0058_0001);
    let mut last_f12 = Instant::now();
    let mut win2_hwnd = std::ptr::null_mut();
    let detach_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < detach_deadline {
        unsafe {
            let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
        }
        for cand in find_all_gpui_window_hwnds(pid) {
            if cand == win1_hwnd {
                continue;
            }
            let (cw, ch) = client_dims(cand);
            if cw >= 700 && ch >= 500 {
                unsafe {
                    let _ = PostMessageW(cand, WM_PAINT, 0, 0);
                }
                if !find_cef_widget_child_hwnd(cand).is_null()
                    && read_window_title(cand) == "Move Probe • Vetra"
                {
                    win2_hwnd = cand;
                    break;
                }
            }
        }
        if !win2_hwnd.is_null() && read_window_title(win1_hwnd) == "About • Vetra" {
            break;
        }
        if last_f12.elapsed() >= Duration::from_millis(850)
            && !strip_ansi(&session.stdout()).contains("shortcut=f12")
        {
            let _ = focus_and_press_cef_key(pid, VK_F12, 0x0058_0001);
            last_f12 = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !win2_hwnd.is_null()
            && !find_cef_widget_child_hwnd(win2_hwnd).is_null()
            && find_cef_widget_child_hwnd(win1_hwnd).is_null()
            && read_window_title(win1_hwnd) == "About • Vetra",
        "expected MoveTabToNewWindow shortcut (F12) to detach live CEF tab into Window 2!\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr()
    );

    // 3. Close single-tab Window 2 via `shortcut.close_tab = F4` inside its CEF child HWND,
    //    then close remaining single Window 1 cleanly via WM_CLOSE.
    let mut win2_closed = false;
    let close2_deadline = Instant::now() + Duration::from_secs(6);
    let mut last_f4 = Instant::now() - Duration::from_secs(1);
    while Instant::now() < close2_deadline {
        if unsafe { IsWindow(win2_hwnd) } == 0 {
            win2_closed = true;
            break;
        }
        if last_f4.elapsed() >= Duration::from_millis(750) {
            let child2 = find_cef_widget_child_hwnd(win2_hwnd);
            if !child2.is_null() {
                unsafe {
                    let _ = PostMessageW(child2, WM_LBUTTONDOWN, 0x0001, (4 << 16) | 4);
                    let _ = PostMessageW(child2, WM_LBUTTONUP, 0, (4 << 16) | 4);
                    std::thread::sleep(Duration::from_millis(80));
                    let _ = PostMessageW(child2, WM_KEYDOWN, VK_F4, 0x003E_0001);
                    let _ = PostMessageW(child2, WM_KEYUP, VK_F4, 0xC03E_0001u32 as isize);
                }
            }
            last_f4 = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        win2_closed,
        "expected Window 2 to close cleanly after closing its sole tab via F4"
    );

    let exited_cleanly = session.close_gracefully(win1_hwnd, Duration::from_secs(8));
    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        exited_cleanly,
        "vetra hung or failed on clean WM_CLOSE exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("tab movement shortcuts smoke test", &stdout, &stderr);
}
