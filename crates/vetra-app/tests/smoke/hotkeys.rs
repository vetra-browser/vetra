#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_cef_widget_child_hwnd,
    find_live_gpui_window_hwnd, focus_and_press_cef_key, lock_live_smoke,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_render_widget_hwnd(
    session: &mut VetraSession,
    marker: Option<&str>,
    timeout: Duration,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;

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
                let mut cls = [0u16; 64];
                let len = unsafe { GetClassNameW(candidate, cls.as_mut_ptr(), cls.len() as i32) };
                let class_name = String::from_utf16_lossy(&cls[..len.max(0) as usize]);
                if class_name == "Chrome_RenderWidgetHostHWND" {
                    return candidate;
                }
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
    let cef_hwnd = wait_for_render_widget_hwnd(&mut session, None, Duration::from_secs(12));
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
    let cef_hwnd = wait_for_render_widget_hwnd(&mut session, None, Duration::from_secs(12));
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
