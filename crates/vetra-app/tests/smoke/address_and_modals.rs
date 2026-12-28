use crate::common::*;

#[cfg(target_os = "windows")]
fn post_vk_key(hwnd: windows_sys::Win32::Foundation::HWND, vk: u16) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MAPVK_VK_TO_VSC, MapVirtualKeyW, VK_DOWN, VK_LEFT, VK_RIGHT, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};

    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) };
    let ext = if matches!(vk, VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN) {
        0x0100_0000u32
    } else {
        0
    };
    let down_lparam = (1u32 | (scan << 16) | ext) as isize;
    let up_lparam = (0xC000_0001u32 | (scan << 16) | ext) as isize;
    unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, vk as usize, down_lparam);
        let _ = PostMessageW(hwnd, WM_KEYUP, vk as usize, up_lparam);
    }
}

#[cfg(target_os = "windows")]
fn switch_window_to_english_keyboard_layout(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_INPUTLANGCHANGEREQUEST};

    const US_ENGLISH_HKL: isize = 0x0409_0409;
    const LANG_ENGLISH_PRIMARY: usize = 0x09;

    unsafe {
        let mut hkl = US_ENGLISH_HKL;
        let count = GetKeyboardLayoutList(0, std::ptr::null_mut());
        if count > 0 {
            let mut list = vec![std::ptr::null_mut(); count as usize];
            let got = GetKeyboardLayoutList(count, list.as_mut_ptr());
            if got > 0 {
                let layouts = &list[..got as usize];
                if let Some(&exact) = layouts.iter().find(|&&l| (l as isize) == US_ENGLISH_HKL) {
                    hkl = exact as isize;
                } else if let Some(&english) = layouts
                    .iter()
                    .find(|&&l| ((l as usize) & 0x3FF) == LANG_ENGLISH_PRIMARY)
                {
                    hkl = english as isize;
                }
            }
        }
        let _ = SendMessageW(hwnd, WM_INPUTLANGCHANGEREQUEST, 0, hkl);
    }
}

#[cfg(target_os = "windows")]
fn post_ascii_text(hwnd: windows_sys::Win32::Foundation::HWND, text: &str) {
    for ch in text.bytes() {
        let vk = ch.to_ascii_uppercase() as u16;
        post_vk_key(hwnd, vk);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn address_suggestions_autocomplete_keyboard_nav_and_click_in_stub() {
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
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

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(1_700_000_000_000);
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

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "expected GPUI window to open on stub engine"
    );
    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    switch_window_to_english_keyboard_layout(gpui_hwnd);
    pump_window_paint(gpui_hwnd);

    let wait_popup = |want_open: bool, timeout: Duration| {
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
    };

    // 1. Focus address bar and type "alpha" -> suggestions popup opens.
    post_vk_key(gpui_hwnd, VK_F6);
    std::thread::sleep(Duration::from_millis(40));
    post_ascii_text(gpui_hwnd, "alpha");
    let popup_open_1 = wait_popup(true, Duration::from_secs(4));
    assert!(
        popup_open_1.is_some(),
        "expected address suggestions popup to open after typing 'alpha'\nSTDOUT:\n{}",
        session.stdout()
    );

    // 2. Keyboard navigation: Down -> Down -> Up -> Escape closes the popup.
    post_vk_key(gpui_hwnd, VK_DOWN);
    std::thread::sleep(Duration::from_millis(25));
    post_vk_key(gpui_hwnd, VK_DOWN);
    std::thread::sleep(Duration::from_millis(25));
    post_vk_key(gpui_hwnd, VK_UP);
    std::thread::sleep(Duration::from_millis(25));
    post_vk_key(gpui_hwnd, VK_ESCAPE);
    let popup_after_escape = wait_popup(false, Duration::from_secs(3));
    assert!(
        popup_after_escape.is_none(),
        "expected Escape to dismiss address suggestions popup"
    );

    // 3. Re-trigger suggestions: inline autocomplete already highlights row 0 ("Alpha Docs"),
    //    so a single Down moves selection to row 1 ("Alpha News") and Enter navigates there.
    post_vk_key(gpui_hwnd, VK_BACK);
    std::thread::sleep(Duration::from_millis(25));
    post_ascii_text(gpui_hwnd, "a");
    assert!(
        wait_popup(true, Duration::from_secs(4)).is_some(),
        "expected address suggestions popup to reopen on edit"
    );
    post_vk_key(gpui_hwnd, VK_DOWN);
    std::thread::sleep(Duration::from_millis(25));
    post_vk_key(gpui_hwnd, VK_RETURN);

    let nav1_deadline = Instant::now() + Duration::from_secs(4);
    let mut navigated_news = false;
    while Instant::now() < nav1_deadline {
        pump_window_paint(gpui_hwnd);
        if read_window_title(gpui_hwnd).contains("alpha.example.test/news") {
            navigated_news = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(
        navigated_news,
        "expected Down+Down+Enter to navigate to second suggestion (alpha.example.test/news), title={:?}",
        read_window_title(gpui_hwnd)
    );

    // 4. Focus address bar again, type "alpha", and click row 1 ("Alpha Docs" — now second because
    //    navigating to "Alpha News" in step 3 made "Alpha News" the most recent history visit).
    post_vk_key(gpui_hwnd, VK_F6);
    std::thread::sleep(Duration::from_millis(60));
    post_ascii_text(gpui_hwnd, "alpha");
    let popup_for_click = wait_popup(true, Duration::from_secs(4))
        .expect("expected address suggestions popup to open for click test");
    // Wait until the popup finishes laying out both suggestion rows.
    let layout_deadline = Instant::now() + Duration::from_secs(2);
    let mut pw = 0;
    let mut ph = 0;
    while Instant::now() < layout_deadline {
        pump_window_paint(gpui_hwnd);
        pump_window_paint(popup_for_click);
        let (w, h) = client_dims(popup_for_click);
        pw = w;
        ph = h;
        if (70..400).contains(&ph) {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let click_x = (pw / 2).max(12);
    // Two rows stacked in popup -> bottom quarter hits row 1 ("Alpha Docs").
    let click_y = ((ph * 3) / 4).max(12);
    post_left_click(popup_for_click, click_x, click_y);

    let nav2_deadline = Instant::now() + Duration::from_secs(4);
    let mut navigated_docs = false;
    while Instant::now() < nav2_deadline {
        pump_window_paint(gpui_hwnd);
        if read_window_title(gpui_hwnd).contains("alpha.example.test/docs") {
            navigated_docs = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }

    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        navigated_docs,
        "expected clicking first suggestion row to navigate to alpha.example.test/docs (popup={}x{}, click={},{}), STDOUT:\n{stdout}\nSTDERR:\n{stderr}",
        pw, ph, click_x, click_y
    );
    assert_no_fatal_logs("address suggestions smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn multi_window_close_confirm_modal_closes_one_or_exits_all_in_stub() {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F9, VK_RETURN, VK_RIGHT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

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

    let wait_window_count = |expected: usize, timeout: Duration| {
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
    };

    // 1. Open Window 2 via F9 (retry once if root focus settles after first paint).
    let open_win2_deadline = Instant::now() + Duration::from_secs(4);
    let mut last_send = Instant::now() - Duration::from_secs(1);
    let two_wins = loop {
        let wins = find_all_gpui_window_hwnds(pid);
        for &h in &wins {
            pump_window_paint(h);
        }
        if wins.len() == 2 || Instant::now() >= open_win2_deadline {
            break wins;
        }
        if last_send.elapsed() >= Duration::from_millis(400) {
            post_vk_key(hwnd1, VK_F9);
            last_send = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    assert_eq!(
        two_wins.len(),
        2,
        "expected F9 to open a second browser window\nSTDOUT:\n{}",
        session.stdout()
    );
    let hwnd2 = two_wins
        .iter()
        .copied()
        .find(|&h| h != hwnd1)
        .expect("distinct Window 2 HWND");

    // 2. Request close on Window 1 -> multi-window close-confirm modal opens (3 HWNDs).
    unsafe {
        let _ = PostMessageW(hwnd1, WM_CLOSE, 0, 0);
    }
    let with_modal_1 = wait_window_count(3, Duration::from_secs(4));
    assert_eq!(
        with_modal_1.len(),
        3,
        "expected closing Window 1 while Window 2 is open to show the close-confirm modal"
    );
    let modal_1 = with_modal_1
        .iter()
        .copied()
        .find(|&h| h != hwnd1 && h != hwnd2)
        .expect("modal HWND");

    // 3. Escape cancels the modal and keeps both browser windows open.
    post_vk_key(modal_1, VK_ESCAPE);
    let after_cancel = wait_window_count(2, Duration::from_secs(4));
    assert_eq!(
        after_cancel.len(),
        2,
        "expected Escape on close-confirm modal to dismiss it and keep both windows open"
    );

    // 4. Request close on Window 1 again -> Enter triggers default focus ("Close window"):
    //    Window 1 closes while Window 2 remains open.
    unsafe {
        let _ = PostMessageW(hwnd1, WM_CLOSE, 0, 0);
    }
    let with_modal_2 = wait_window_count(3, Duration::from_secs(4));
    assert_eq!(
        with_modal_2.len(),
        3,
        "expected close-confirm modal to reopen"
    );
    let modal_2 = with_modal_2
        .iter()
        .copied()
        .find(|&h| h != hwnd1 && h != hwnd2)
        .expect("modal HWND 2");
    post_vk_key(modal_2, VK_RETURN);

    let after_close_one = wait_window_count(1, Duration::from_secs(4));
    assert_eq!(
        after_close_one,
        vec![hwnd2],
        "expected Enter ('Close window') to close Window 1 and leave Window 2 open"
    );

    // 5. Open Window 3 via F9 on Window 2, then close Window 2 -> Right + Enter ("Exit browser")
    //    exits the entire process cleanly.
    post_vk_key(hwnd2, VK_F9);
    let two_wins_again = wait_window_count(2, Duration::from_secs(4));
    assert_eq!(two_wins_again.len(), 2, "expected Window 3 to open");
    let hwnd3 = two_wins_again
        .iter()
        .copied()
        .find(|&h| h != hwnd2)
        .expect("distinct Window 3 HWND");

    unsafe {
        let _ = PostMessageW(hwnd2, WM_CLOSE, 0, 0);
    }
    let with_modal_3 = wait_window_count(3, Duration::from_secs(4));
    assert_eq!(
        with_modal_3.len(),
        3,
        "expected close-confirm modal for Exit"
    );
    let modal_3 = with_modal_3
        .iter()
        .copied()
        .find(|&h| h != hwnd2 && h != hwnd3)
        .expect("modal HWND 3");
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
