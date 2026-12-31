#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::*;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::HWND;

#[cfg(all(feature = "cef", target_os = "windows"))]
fn seed_alpha_history(work_dir: &SmokeWorkDir) {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1_700_000_000_000, |d| {
            vetra_core::num::u128_to_i64(d.as_millis())
        });
    let mut history = vetra_core::BrowsingHistory::new();
    history.record_visit(
        "https://alpha.example.test/news",
        "Alpha News",
        now_ms - 5_000,
        vetra_core::HistoryRetention::default(),
    );
    history.record_visit(
        "https://alpha.example.test/docs",
        "Alpha Docs",
        now_ms - 1_000,
        vetra_core::HistoryRetention::default(),
    );
    history
        .save_to_file(&work_dir.profile_dir().join("history.cfg"))
        .expect("seed history.cfg");
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_address_popup(
    pid: u32,
    gpui_hwnd: HWND,
    want_open: bool,
    timeout: Duration,
) -> Option<HWND> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(gpui_hwnd);
        let popup = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if want_open && !popup.is_null() {
            pump_window_paint(popup);
            return Some(popup);
        }
        if !want_open && popup.is_null() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let popup = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
    (!popup.is_null()).then_some(popup)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_title_contains(gpui_hwnd: HWND, needle: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(gpui_hwnd);
        if read_window_title(gpui_hwnd).contains(needle) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_popup_row_layout(gpui_hwnd: HWND, popup: HWND) -> (i32, i32) {
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut pw = 0;
    let mut ph = 0;
    while Instant::now() < deadline {
        pump_window_paint(gpui_hwnd);
        pump_window_paint(popup);
        let (w, h) = client_dims(popup);
        pw = w;
        ph = h;
        if (70..400).contains(&ph) {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    (pw, ph)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn address_suggestions_autocomplete_keyboard_nav_and_click_in_stub() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DOWN, VK_ESCAPE, VK_F6, VK_RETURN, VK_UP,
    };

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("address-suggestions-stub");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nrestore_previous_tabs = false\naddress_bar_search_suggestions = false\nshortcut.focus_address_bar = Ctrl+L | F6\n",
    );
    work_dir.seed_blank_session();
    seed_alpha_history(&work_dir);

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "expected GPUI window to open on stub engine"
    );
    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    switch_window_to_english_keyboard_layout(gpui_hwnd);
    pump_window_paint(gpui_hwnd);

    // 1. Focus address bar and type "alpha" -> suggestions popup opens.
    post_vk_key(gpui_hwnd, VK_F6);
    std::thread::sleep(Duration::from_millis(40));
    post_ascii_text(gpui_hwnd, "alpha");
    assert!(
        wait_address_popup(pid, gpui_hwnd, true, Duration::from_secs(4)).is_some(),
        "expected address suggestions popup to open after typing 'alpha'\nSTDOUT:\n{}",
        session.stdout()
    );

    // 2. Keyboard navigation: Down -> Down -> Up -> Escape closes the popup.
    for vk in [VK_DOWN, VK_DOWN, VK_UP, VK_ESCAPE] {
        post_vk_key(gpui_hwnd, vk);
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        wait_address_popup(pid, gpui_hwnd, false, Duration::from_secs(3)).is_none(),
        "expected Escape to dismiss address suggestions popup"
    );

    // 3. Re-trigger suggestions: inline autocomplete already highlights row 0 ("Alpha Docs"),
    //    so a single Down moves selection to row 1 ("Alpha News") and Enter navigates there.
    post_vk_key(gpui_hwnd, VK_BACK);
    std::thread::sleep(Duration::from_millis(25));
    post_ascii_text(gpui_hwnd, "a");
    assert!(
        wait_address_popup(pid, gpui_hwnd, true, Duration::from_secs(4)).is_some(),
        "expected address suggestions popup to reopen on edit"
    );
    post_vk_key(gpui_hwnd, VK_DOWN);
    std::thread::sleep(Duration::from_millis(25));
    post_vk_key(gpui_hwnd, VK_RETURN);
    assert!(
        wait_title_contains(gpui_hwnd, "alpha.example.test/news", Duration::from_secs(4)),
        "expected Down+Down+Enter to navigate to second suggestion (alpha.example.test/news), title={:?}",
        read_window_title(gpui_hwnd)
    );

    // 4. Focus address bar again, type "alpha", and click row 1 ("Alpha Docs" — now second because
    //    navigating to "Alpha News" in step 3 made "Alpha News" the most recent history visit).
    post_vk_key(gpui_hwnd, VK_F6);
    std::thread::sleep(Duration::from_millis(60));
    post_ascii_text(gpui_hwnd, "alpha");
    let popup_for_click = wait_address_popup(pid, gpui_hwnd, true, Duration::from_secs(4))
        .expect("expected address suggestions popup to open for click test");
    let (pw, ph) = wait_popup_row_layout(gpui_hwnd, popup_for_click);
    let click_x = (pw / 2).max(12);
    // Two rows stacked in popup -> bottom quarter hits row 1 ("Alpha Docs").
    let click_y = ((ph * 3) / 4).max(12);
    post_left_click(popup_for_click, click_x, click_y);

    let navigated_docs =
        wait_title_contains(gpui_hwnd, "alpha.example.test/docs", Duration::from_secs(4));
    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        navigated_docs,
        "expected clicking first suggestion row to navigate to alpha.example.test/docs (popup={pw}x{ph}, click={click_x},{click_y}), STDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("address suggestions smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_gpui_window_count(pid: u32, expected: usize, timeout: Duration) -> Vec<HWND> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let wins = find_all_gpui_window_hwnds(pid);
        for &h in &wins {
            pump_window_paint(h);
        }
        if wins.len() == expected {
            return wins;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    find_all_gpui_window_hwnds(pid)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_second_window_via_f9(pid: u32, hwnd1: HWND) -> Vec<HWND> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F9;

    let deadline = Instant::now() + Duration::from_secs(4);
    let mut last_send = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    loop {
        let wins = find_all_gpui_window_hwnds(pid);
        for &h in &wins {
            pump_window_paint(h);
        }
        if wins.len() == 2 || Instant::now() >= deadline {
            return wins;
        }
        if last_send.elapsed() >= Duration::from_millis(400) {
            post_vk_key(hwnd1, VK_F9);
            last_send = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn request_close_and_wait_modal(pid: u32, target: HWND, other: HWND, msg: &str) -> HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    crate::common::post_close(target);
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        let wins = find_all_gpui_window_hwnds(pid);
        for &h in &wins {
            pump_window_paint(h);
        }
        if wins.len() == 3
            && let Some(modal) = wins
                .into_iter()
                .find(|&h| h != target && h != other && unsafe { IsWindowVisible(h) != 0 })
        {
            // Let `spawn_modal_confirm_present` finish attaching `close_confirm.window` and
            // initial focus on the UI thread before pumping the first paint and posting keys.
            std::thread::sleep(Duration::from_millis(40));
            pump_window_paint(modal);
            return modal;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let wins = find_all_gpui_window_hwnds(pid);
    panic!(
        "{msg} (expected 3 windows with visible modal, found {})",
        wins.len()
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn multi_window_close_confirm_modal_closes_one_or_exits_all_in_stub() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_RIGHT};

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("multi-window-close-confirm-stub");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nrestore_previous_tabs = false\nshortcut.new_window = Ctrl+N | F9\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "expected Window 1 to open on stub engine"
    );
    let hwnd1 = find_live_gpui_window_hwnd(pid);
    pump_window_paint(hwnd1);

    // 1. Open Window 2 via F9 (retry once if root focus settles after first paint).
    let two_wins = open_second_window_via_f9(pid, hwnd1);
    assert_eq!(
        two_wins.len(),
        2,
        "expected F9 to open a second browser window\nSTDOUT:\n{}",
        session.stdout()
    );
    let hwnd2 = two_wins
        .into_iter()
        .find(|&h| h != hwnd1)
        .expect("distinct Window 2 HWND");

    // 2. Request close on Window 1 -> Escape cancels the modal and keeps both windows open.
    let modal_1 = request_close_and_wait_modal(
        pid,
        hwnd1,
        hwnd2,
        "expected closing Window 1 while Window 2 is open to show the close-confirm modal",
    );
    post_vk_key(modal_1, VK_ESCAPE);
    assert_eq!(
        wait_gpui_window_count(pid, 2, Duration::from_secs(4)).len(),
        2,
        "expected Escape on close-confirm modal to dismiss it and keep both windows open"
    );

    // 3. Request close on Window 1 again -> Enter triggers default focus ("Close window"):
    //    Window 1 closes while Window 2 remains open.
    let modal_2 =
        request_close_and_wait_modal(pid, hwnd1, hwnd2, "expected close-confirm modal to reopen");
    post_vk_key(modal_2, VK_RETURN);
    assert_eq!(
        wait_gpui_window_count(pid, 1, Duration::from_secs(4)),
        vec![hwnd2],
        "expected Enter ('Close window') to close Window 1 and leave Window 2 open"
    );

    // 4. Open Window 3 via F9 on Window 2, then close Window 2 -> Right + Enter ("Exit browser")
    //    exits the entire process cleanly.
    let two_wins_again = open_second_window_via_f9(pid, hwnd2);
    assert_eq!(two_wins_again.len(), 2, "expected Window 3 to open");
    let hwnd3 = two_wins_again
        .into_iter()
        .find(|&h| h != hwnd2)
        .expect("distinct Window 3 HWND");

    let modal_3 =
        request_close_and_wait_modal(pid, hwnd2, hwnd3, "expected close-confirm modal for Exit");
    post_vk_key(modal_3, VK_RIGHT);
    std::thread::sleep(Duration::from_millis(30));
    post_vk_key(modal_3, VK_RETURN);

    let exited = session.wait_for_exit(Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        exited.is_some(),
        "expected Right+Enter ('Exit browser') to close all windows and exit cleanly\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("multi-window close confirm smoke test", &stdout, &stderr);
}
