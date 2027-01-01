use crate::common::{SmokeWorkDir, VetraSession, assert_no_fatal_logs, lock_live_smoke};
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, pump_window_paint, read_window_title,
    window_rect,
};

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn starts_with_tab_bar_hidden_when_auto_hide_enabled_in_settings() {
    fn cef_top_offset(
        gpui_hwnd: windows_sys::Win32::Foundation::HWND,
        cef_hwnd: windows_sys::Win32::Foundation::HWND,
    ) -> i32 {
        let parent_rc = window_rect(gpui_hwnd);
        let child_rc = window_rect(cef_hwnd);
        child_rc.top - parent_rc.top
    }

    let _live_guard = lock_live_smoke();

    let work_dir = SmokeWorkDir::new("autohide");
    work_dir.write_profile("settings.cfg", "auto_hide_tabs = true\n");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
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
            let candidate = find_cef_widget_child_hwnd(parent);
            if !candidate.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(
        !cef_hwnd.is_null(),
        "expected visible CEF child HWND inside GPUI host window"
    );
    std::thread::sleep(Duration::from_millis(300));
    let collapsed_offset = cef_top_offset(gpui_hwnd, cef_hwnd);

    // Reveal tab-bar via init.js hot-reload and verify CEF viewport shifts down by tab-bar height.
    work_dir.write_profile(
        "init.js",
        r#"
vetra.ui.setPanelVisible("tab-bar", true);
vetra.log("smoke-autohide-expanded");
"#,
    );

    let expanded_logged = session.wait_for_log("smoke-autohide-expanded", Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(250));
    let expanded_offset = cef_top_offset(gpui_hwnd, cef_hwnd);

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        expanded_logged,
        "expected init.js reveal log\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        expanded_offset >= collapsed_offset + 28,
        "expected startup auto_hide_tabs=true to hide tab-bar (collapsed_offset={collapsed_offset}, expanded_offset={expanded_offset})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("auto-hide smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_internal_tab_state(
    session: &VetraSession,
    gpui_hwnd: windows_sys::Win32::Foundation::HWND,
    marker: Option<&str>,
    want_cef_visible: bool,
    expected_title: &str,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let marker_ok = marker.is_none_or(|m| session.stdout().contains(m));
        let cef_visible = !find_cef_widget_child_hwnd(gpui_hwnd).is_null();
        if marker_ok
            && cef_visible == want_cef_visible
            && read_window_title(gpui_hwnd) == expected_title
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn opens_settings_and_about_as_tabs_and_hides_cef_child_hwnd() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("internal-tabs");
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "cef");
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
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        !gpui_hwnd.is_null(),
        "expected initial visible CEF child HWND"
    );
    let initial_settings =
        std::fs::read_to_string(work_dir.profile_dir().join("settings.cfg")).ok();
    assert!(
        initial_settings
            .as_deref()
            .is_some_and(|raw| raw.contains("language = en")),
        "expected profile/settings.cfg with 'language = en', got {initial_settings:?}"
    );

    for (js, marker, title) in [
        (
            "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-internal-settings\");\n",
            "smoke-internal-settings",
            "Settings \u{2014} General • Vetra",
        ),
        (
            "vetra.tabs.open(\"vetra://about\");\nvetra.log(\"smoke-internal-about\");\n",
            "smoke-internal-about",
            "About • Vetra",
        ),
        (
            "vetra.tabs.open(\"vetra://credits\");\nvetra.log(\"smoke-internal-credits\");\n",
            "smoke-internal-credits",
            "Licenses • Vetra",
        ),
    ] {
        work_dir.write_profile("init.js", js);
        assert!(
            wait_internal_tab_state(&session, gpui_hwnd, Some(marker), false, title),
            "expected internal tab {marker} to hide CEF HWND and set title to {title:?}"
        );
    }

    work_dir.write_profile("settings.cfg", "language = ru\nauto_hide_tabs = false\n");
    assert!(
        wait_internal_tab_state(&session, gpui_hwnd, None, false, "Лицензии • Vetra"),
        "expected language = ru to retitle active Credits tab"
    );

    for (js, marker, want_cef, title) in [
        (
            "vetra.tabs.activate(2);\nvetra.log(\"smoke-internal-about-ru\");\n",
            "smoke-internal-about-ru",
            false,
            "О программе • Vetra",
        ),
        (
            "vetra.tabs.activate(1);\nvetra.log(\"smoke-internal-settings-ru\");\n",
            "smoke-internal-settings-ru",
            false,
            "Настройки \u{2014} Общие • Vetra",
        ),
        (
            "vetra.tabs.open(\"chrome://credits\");\nvetra.log(\"smoke-internal-chrome-credits\");\n",
            "smoke-internal-chrome-credits",
            true,
            "Credits • Vetra",
        ),
    ] {
        work_dir.write_profile("init.js", js);
        assert!(
            wait_internal_tab_state(&session, gpui_hwnd, Some(marker), want_cef, title),
            "expected {marker} to reach title {title:?} (want_cef={want_cef})"
        );
    }

    let (stdout, stderr) = session.finish_and_read_logs();
    assert_no_fatal_logs("internal tabs smoke test", &stdout, &stderr);
}

#[test]
fn tab_bar_shrinks_scrolls_and_renders_width_sliders_with_many_tabs() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("tab-overflow");
    let mut session = VetraSession::spawn(&work_dir, "stub");

    // Freshly relinked 80+ MB debug `vetra.exe` can spend ~10.5s in cold Windows Defender PE scan
    // before `main()` starts (~0.4s after `main()` to open the GPUI window).
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(20)),
        "expected GPUI window to open"
    );

    let seeded_settings = work_dir.read_profile("settings.cfg");
    assert!(
        seeded_settings.contains("tab_min_width = 80")
            && seeded_settings.contains("tab_max_width = 240"),
        "expected seeded settings.cfg to contain default tab min/max widths, got:\n{seeded_settings}"
    );

    // Open 24 tabs + `vetra://settings`, jump to tab 0, jump back to settings, and close a tab
    // to exercise shrinking, overflow scroll buttons, auto-reveal scroll, and settings sliders.
    work_dir.write_profile(
        "init.js",
        r#"
for (let i = 0; i < 22; i++) {
    vetra.tabs.open("https://example.com/page-" + i);
}
vetra.tabs.open("vetra://settings");
vetra.tabs.activate(0);
vetra.tabs.activate(23);
vetra.log("smoke-overflow-tabs-ready");
"#,
    );
    assert!(
        session.wait_for_log("smoke-overflow-tabs-ready", Duration::from_secs(5)),
        "expected init.js overflow burst to complete"
    );

    // Hot-reload `settings.cfg` into `tab_min_width = auto`..160px mode and widen `.tab` padding in
    // `theme.css` while 24 tabs and `vetra://settings` are mounted to verify live adaptive floor
    // clamping + `Авто` slider readout without panics or borrow conflicts.
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nanimations = true\nauto_hide_tabs = false\nrestore_previous_tabs = true\ntab_min_width = auto\ntab_max_width = 160\n",
    );
    let seeded_theme = work_dir.read_profile("theme.css");
    assert!(
        seeded_theme.starts_with("/* Vetra user theme overrides"),
        "expected overrides-only user theme template on startup"
    );
    work_dir.write_profile(
        "theme.css",
        ".tab {\n    padding: 5px 16px 5px 16px;\n    gap: 8px;\n}\n",
    );

    let reloaded = session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4));
    let theme_reloaded = session.wait_for_log("Hot-reloaded theme.css", Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(250));
    assert!(
        session.is_running(),
        "vetra exited unexpectedly after compact tab width settle"
    );

    // Close 19 tabs so the strip exits overflow and animates scroll buttons smoothly back to 0px.
    work_dir.write_profile(
        "init.js",
        r#"
for (let i = 0; i < 19; i++) {
    vetra.tabs.closeActive();
}
vetra.log("smoke-overflow-collapsed-back");
"#,
    );

    let collapsed_back =
        session.wait_for_log("smoke-overflow-collapsed-back", Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(240));
    assert!(
        session.is_running(),
        "vetra exited unexpectedly after scroll-button exit animation"
    );

    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        reloaded && theme_reloaded && collapsed_back,
        "expected settings.cfg + theme.css hot-reload and overflow exit (settings={reloaded}, theme={theme_reloaded}, collapsed={collapsed_back})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("tab overflow smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn reopen_closed_tab_shortcut_restores_closed_tab_in_stub() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F9;
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("reopen-closed-stub");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nshortcut.reopen_closed_tab = Ctrl+Shift+T | F9\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "expected GPUI window to open on stub engine"
    );
    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    pump_window_paint(gpui_hwnd);

    // 1. Open `vetra://about`, confirm title updates to "About • Vetra".
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://about\");\nvetra.log(\"smoke-opened-about\");\n",
    );
    assert!(session.wait_for_log("smoke-opened-about", Duration::from_secs(4)));
    let opened_deadline = Instant::now() + Duration::from_secs(4);
    let mut saw_about = false;
    while Instant::now() < opened_deadline {
        pump_window_paint(gpui_hwnd);
        if read_window_title(gpui_hwnd).contains("About") {
            saw_about = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    // 2. Close the active `vetra://about` tab.
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.closeActive();\nvetra.log(\"smoke-closed-about\");\n",
    );
    assert!(session.wait_for_log("smoke-closed-about", Duration::from_secs(4)));
    let closed_deadline = Instant::now() + Duration::from_secs(4);
    let mut closed_about = false;
    while Instant::now() < closed_deadline {
        pump_window_paint(gpui_hwnd);
        if !read_window_title(gpui_hwnd).contains("About") {
            closed_about = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    // 3. Press F9 (bound to `reopen_closed_tab`) and verify `vetra://about` is restored.
    unsafe {
        let _ = PostMessageW(gpui_hwnd, WM_KEYDOWN, VK_F9 as usize, 0x0043_0001);
        let _ = PostMessageW(
            gpui_hwnd,
            WM_KEYUP,
            VK_F9 as usize,
            vetra_core::num::u32_to_isize(0xC043_0001u32),
        );
    }
    let reopen_deadline = Instant::now() + Duration::from_secs(4);
    let mut reopened_about = false;
    while Instant::now() < reopen_deadline {
        pump_window_paint(gpui_hwnd);
        if read_window_title(gpui_hwnd).contains("About") {
            reopened_about = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        saw_about && closed_about && reopened_about,
        "expected reopen_closed_tab shortcut to restore vetra://about (saw={saw_about}, closed={closed_about}, reopened={reopened_about})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("reopen closed tab smoke test", &stdout, &stderr);
}
