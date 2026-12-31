#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::*;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::HWND;

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_bookmark_popup(
    pid: u32,
    main_hwnd: HWND,
    want_open: bool,
    timeout: Duration,
) -> Option<HWND> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(main_hwnd);
        let popup = find_secondary_gpui_window_hwnd(pid, main_hwnd);
        if want_open && !popup.is_null() {
            pump_window_paint(popup);
            return Some(popup);
        }
        if !want_open && popup.is_null() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let popup = find_secondary_gpui_window_hwnd(pid, main_hwnd);
    (!popup.is_null()).then_some(popup)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn send_wm_activate(target: HWND, active: bool, other: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageW, WA_ACTIVE, WA_INACTIVE, WM_ACTIVATE,
    };
    let wparam = if active {
        usize::try_from(WA_ACTIVE).unwrap_or(1)
    } else {
        usize::try_from(WA_INACTIVE).unwrap_or(0)
    };
    unsafe {
        let _ = SendMessageW(target, WM_ACTIVATE, wparam, other as isize);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_bookmarks_file_contains(
    work_dir: &SmokeWorkDir,
    needle: &str,
    timeout: Duration,
) -> Option<String> {
    let path = work_dir.profile_dir().join("bookmarks.cfg");
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(raw) = std::fs::read_to_string(&path)
            && raw.contains(needle)
        {
            return Some(raw);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    std::fs::read_to_string(&path).ok()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_window_title_contains(hwnd: HWND, needle: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(hwnd);
        if read_window_title(hwnd).contains(needle) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_bookmark_popup_and_handoff_activation(
    pid: u32,
    main_hwnd: HWND,
    trigger_vk: u16,
    label: &str,
) -> HWND {
    post_vk_key(main_hwnd, trigger_vk);
    let popup_hwnd = wait_bookmark_popup(pid, main_hwnd, true, Duration::from_secs(4))
        .unwrap_or_else(|| panic!("expected bookmark popup to open ({label})"));
    std::thread::sleep(Duration::from_millis(50));
    send_wm_activate(popup_hwnd, true, main_hwnd);
    send_wm_activate(main_hwnd, false, popup_hwnd);
    pump_window_paint(main_hwnd);
    pump_window_paint(popup_hwnd);
    popup_hwnd
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn bookmark_popup_survives_focus_handoff_saves_edits_and_dismisses_in_stub() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F8, VK_F9, VK_RETURN};

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("bookmark-popup-stub");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nrestore_previous_tabs = true\nshortcut.bookmark_page = Ctrl+D | F8\nshortcut.open_bookmarks = Ctrl+Shift+O | F9\n",
    );
    work_dir.write_profile(
        "session.cfg",
        "active_index = 0\ntab = 0\thttps://example.com/article\tExample Article\n",
    );

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "expected GPUI window to open on stub engine"
    );
    let main_hwnd = find_live_gpui_window_hwnd(pid);
    switch_window_to_english_keyboard_layout(main_hwnd);
    pump_window_paint(main_hwnd);

    // 1. Open bookmark popup via shortcut and simulate the real Win32 activation handoff
    //    (popup activates, main window deactivates). The popup must stay open — not self-dismiss.
    let popup_hwnd = open_bookmark_popup_and_handoff_activation(pid, main_hwnd, VK_F8, "initial");
    for _ in 0..8 {
        pump_window_paint(main_hwnd);
        pump_window_paint(popup_hwnd);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !find_secondary_gpui_window_hwnd(pid, main_hwnd).is_null(),
        "expected bookmark popup to survive owner deactivation when popup holds activation\nSTDOUT:\n{}",
        session.stdout()
    );

    // 2. Pressing Escape must dismiss without creating bookmarks.cfg (explicit creation).
    post_vk_key(popup_hwnd, VK_ESCAPE);
    assert!(
        wait_bookmark_popup(pid, main_hwnd, false, Duration::from_secs(3)).is_none(),
        "expected Escape to close bookmark popup"
    );
    assert!(
        !work_dir.profile_dir().join("bookmarks.cfg").exists(),
        "Escape must cancel without saving a new bookmark"
    );

    // 3. Reopen, hand off activation, press Enter -> saves bookmark to bookmarks.cfg.
    let popup_hwnd = open_bookmark_popup_and_handoff_activation(pid, main_hwnd, VK_F8, "save");
    post_vk_key(popup_hwnd, VK_RETURN);
    assert!(
        wait_bookmark_popup(pid, main_hwnd, false, Duration::from_secs(3)).is_none(),
        "expected Enter to save and close bookmark popup"
    );
    let saved = wait_bookmarks_file_contains(
        &work_dir,
        "https://example.com/article",
        Duration::from_secs(4),
    );
    assert!(
        saved.as_deref().is_some_and(
            |s| s.contains("https://example.com/article") && s.contains("Example Article")
        ),
        "expected bookmarks.cfg to persist the created bookmark, got {saved:?}"
    );

    // 4. Reopen in edit mode, replace auto-selected title, press Enter -> updates bookmarks.cfg
    //    in place (no duplicate bookmark).
    let popup_hwnd = open_bookmark_popup_and_handoff_activation(pid, main_hwnd, VK_F8, "edit");
    switch_window_to_english_keyboard_layout(popup_hwnd);
    post_ascii_text(popup_hwnd, "renamed article");
    std::thread::sleep(Duration::from_millis(30));
    post_vk_key(popup_hwnd, VK_RETURN);
    assert!(
        wait_bookmark_popup(pid, main_hwnd, false, Duration::from_secs(3)).is_none(),
        "expected Enter to save edited bookmark and close popup"
    );
    let updated =
        wait_bookmarks_file_contains(&work_dir, "renamed article", Duration::from_secs(4));
    assert!(
        updated
            .as_deref()
            .is_some_and(|s| s.contains("renamed article") && !s.contains("B\t2\t")),
        "expected bookmarks.cfg to update existing bookmark in place, got {updated:?}"
    );

    // 5. Reopen and deactivate the popup (simulating click outside / Alt-Tab) -> must auto-dismiss.
    let popup_hwnd =
        open_bookmark_popup_and_handoff_activation(pid, main_hwnd, VK_F8, "deactivate");
    send_wm_activate(popup_hwnd, false, std::ptr::null_mut());
    assert!(
        wait_bookmark_popup(pid, main_hwnd, false, Duration::from_secs(3)).is_none(),
        "expected deactivating bookmark popup to dismiss it"
    );

    // 6. Open vetra://bookmarks via shortcut.
    post_vk_key(main_hwnd, VK_F9);
    let opened_page = wait_window_title_contains(main_hwnd, "Bookmarks", Duration::from_secs(4));
    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        opened_page,
        "expected F9 to open vetra://bookmarks, title={:?}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        read_window_title(main_hwnd)
    );
    assert_no_fatal_logs("bookmark popup smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn opening_bookmark_popup_does_not_reveal_auto_hidden_tab_bar() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F8};

    let _live_guard = lock_live_smoke();
    let server = LocalHttpServer::start(|_| {
        (
            "200 OK",
            "text/html; charset=utf-8",
            b"<html><head><title>AutoHide</title></head><body>ok</body></html>".to_vec(),
        )
    });
    let url = server.url("/page");

    let work_dir = SmokeWorkDir::new("bookmark-popup-autohide");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nauto_hide_tabs = true\nrestore_previous_tabs = true\nshortcut.bookmark_page = Ctrl+D | F8\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{url}\tAutoHide\n"),
    );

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
    std::thread::sleep(Duration::from_millis(250));
    let collapsed_offset = window_rect(cef_hwnd).top - window_rect(gpui_hwnd).top;

    // Open bookmark popup via F8 while tab-bar is auto-hidden and unhovered.
    let popup_hwnd = open_bookmark_popup_and_handoff_activation(pid, gpui_hwnd, VK_F8, "autohide");
    for _ in 0..8 {
        pump_window_paint(gpui_hwnd);
        pump_window_paint(popup_hwnd);
        std::thread::sleep(Duration::from_millis(25));
    }
    let during_popup_offset = window_rect(cef_hwnd).top - window_rect(gpui_hwnd).top;

    post_vk_key(popup_hwnd, VK_ESCAPE);
    let _ = wait_bookmark_popup(pid, gpui_hwnd, false, Duration::from_secs(3));

    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        (during_popup_offset - collapsed_offset).abs() <= 2,
        "opening bookmark popup must not reveal auto-hidden tab bar (collapsed_offset={collapsed_offset}, during_popup_offset={during_popup_offset})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("bookmark popup autohide smoke test", &stdout, &stderr);
}
