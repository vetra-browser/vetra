#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    find_all_gpui_window_hwnds, find_cef_widget_child_hwnd, find_live_gpui_window_hwnd,
    focus_and_press_cef_key, lock_live_smoke, post_vk_key, pump_window_paint,
    switch_window_to_english_keyboard_layout,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::HWND;

#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_BACK: usize = 0x08;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_ESCAPE: usize = 0x1B;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_F3: usize = 0x72;
#[cfg(all(feature = "cef", target_os = "windows"))]
const VK_F7: usize = 0x76;

#[cfg(all(feature = "cef", target_os = "windows"))]
fn post_gpui_key(hwnd: HWND, vk: usize, scan_lparam: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
    let up_lparam = vetra_core::num::u32_to_isize(
        0xC000_0000u32 | vetra_core::num::isize_to_u32_low(scan_lparam),
    );
    unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, vk, scan_lparam);
        let _ = PostMessageW(hwnd, WM_KEYUP, vk, up_lparam);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn post_vk_sequence(hwnd: HWND, vks: &[u16]) {
    for &vk in vks {
        post_vk_key(hwnd, vk);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn post_ascii_vks(hwnd: HWND, keys: &[u8]) {
    for &b in keys {
        post_vk_key(hwnd, u16::from(b));
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn clear_chars(hwnd: HWND, count: usize) {
    for _ in 0..count {
        post_gpui_key(hwnd, VK_BACK, 0x000E_0001);
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn switch_window_to_russian_keyboard_layout(hwnd: HWND) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_INPUTLANGCHANGEREQUEST};

    const LANG_RUSSIAN_PRIMARY: usize = 0x19;
    unsafe {
        let count = GetKeyboardLayoutList(0, std::ptr::null_mut());
        if count <= 0 {
            return false;
        }
        let mut list = vec![std::ptr::null_mut(); vetra_core::num::i32_to_usize(count)];
        let got = GetKeyboardLayoutList(count, list.as_mut_ptr());
        if got <= 0 {
            return false;
        }
        let layouts = &list[..vetra_core::num::i32_to_usize(got)];
        let Some(&ru_hkl) = layouts
            .iter()
            .find(|&&l| ((l as usize) & 0x3FF) == LANG_RUSSIAN_PRIMARY)
        else {
            return false;
        };
        let _ = SendMessageW(hwnd, WM_INPUTLANGCHANGEREQUEST, 0, ru_hkl as isize);
        true
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn read_find_bar_meta(work_dir: &SmokeWorkDir, hwnd: HWND) -> Option<(String, String)> {
    pump_window_paint(hwnd);
    let path = work_dir
        .popups_dir()
        .join(format!("popup_{}.tsv", hwnd as usize));
    let raw = std::fs::read_to_string(path).ok()?;
    let mut query = None;
    let mut counter = None;
    for line in raw.lines() {
        let mut parts = line.split('\t');
        if parts.next() == Some("meta") {
            match parts.next() {
                Some("query") => query = Some(parts.next().unwrap_or("").to_string()),
                Some("counter") => counter = Some(parts.next().unwrap_or("").to_string()),
                _ => {}
            }
        }
    }
    Some((query?, counter?))
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_find_bar_counter(
    work_dir: &SmokeWorkDir,
    hwnd: HWND,
    expected_counter: &str,
    timeout: Duration,
) -> (bool, Option<(String, String)>) {
    let deadline = Instant::now() + timeout;
    let mut last = None;
    while Instant::now() < deadline {
        if let Some((q, c)) = read_find_bar_meta(work_dir, hwnd) {
            let matched = c == expected_counter;
            last = Some((q, c));
            if matched {
                return (true, last);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    (false, last)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_find_bar_via_cef_key(
    session: &mut VetraSession,
    pid: u32,
    main_hwnd: HWND,
    vk: usize,
    scan_lparam: usize,
    timeout: Duration,
) -> Option<HWND> {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    assert!(
        focus_and_press_cef_key(pid, vk, scan_lparam),
        "failed to send find shortcut to CEF widget"
    );
    let mut last_attempt = Instant::now();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !session.is_running() {
            return None;
        }
        if let Some(hwnd) = find_all_gpui_window_hwnds(pid)
            .into_iter()
            .find(|&h| h != main_hwnd && unsafe { IsWindowVisible(h) != 0 })
        {
            std::thread::sleep(Duration::from_millis(30));
            pump_window_paint(hwnd);
            return Some(hwnd);
        }
        if last_attempt.elapsed() >= Duration::from_millis(650) {
            let _ = focus_and_press_cef_key(pid, vk, scan_lparam);
            last_attempt = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    None
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn assert_find_ascii_and_stepping(
    work_dir: &SmokeWorkDir,
    session: &VetraSession,
    find_hwnd: HWND,
) {
    switch_window_to_english_keyboard_layout(find_hwnd);
    std::thread::sleep(Duration::from_millis(40));

    // Short (<4 char) query: verify the 400ms Chromium delay flush activates match #1 (not #2).
    post_ascii_vks(find_hwnd, b"AL");
    let (ok_short, last_short) =
        wait_for_find_bar_counter(work_dir, find_hwnd, "1/3", Duration::from_secs(5));
    assert!(
        ok_short,
        "expected counter 1/3 for short query 'al', got {last_short:?}\nSTDOUT:\n{}",
        session.stdout()
    );

    // Continue typing into "alpha" without clearing — counter must stay visible and settle on 1/3.
    post_ascii_vks(find_hwnd, b"PHA");
    let (ok, last) = wait_for_find_bar_counter(work_dir, find_hwnd, "1/3", Duration::from_secs(5));
    assert!(
        ok,
        "expected counter 1/3 for 'alpha', got {last:?}\nSTDOUT:\n{}",
        session.stdout()
    );

    click_popup_menu_item(work_dir, find_hwnd, "find-bar-next");
    let (ok, last) = wait_for_find_bar_counter(work_dir, find_hwnd, "2/3", Duration::from_secs(4));
    assert!(ok, "expected counter 2/3 after Next click, got {last:?}");

    post_gpui_key(find_hwnd, VK_F3, 0x003D_0001);
    let (ok, last) = wait_for_find_bar_counter(work_dir, find_hwnd, "3/3", Duration::from_secs(4));
    assert!(ok, "expected counter 3/3 after F3, got {last:?}");

    click_popup_menu_item(work_dir, find_hwnd, "find-bar-prev");
    let (ok, last) = wait_for_find_bar_counter(work_dir, find_hwnd, "2/3", Duration::from_secs(4));
    assert!(ok, "expected counter 2/3 after Prev click, got {last:?}");

    clear_chars(find_hwnd, 5);
    post_ascii_vks(find_hwnd, b"ZZZZ");
    let (ok_zero, last_zero) =
        wait_for_find_bar_counter(work_dir, find_hwnd, "0/0", Duration::from_secs(5));
    assert!(
        ok_zero,
        "expected 0/0 for non-matching query, got {last_zero:?}"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn assert_find_ye_yo(work_dir: &SmokeWorkDir, session: &VetraSession, find_hwnd: HWND) {
    if !switch_window_to_russian_keyboard_layout(find_hwnd) {
        return;
    }
    std::thread::sleep(Duration::from_millis(40));
    clear_chars(find_hwnd, 4);
    // Russian ЙЦУКЕН: T='е', K='л', R='к', F='а' -> "елка"
    post_ascii_vks(find_hwnd, b"TKRF");
    let (ok_e, last_e) =
        wait_for_find_bar_counter(work_dir, find_hwnd, "1/2", Duration::from_secs(5));
    assert!(
        ok_e,
        "expected 'елка' to match both 'Ёлка' and 'елка' (1/2), got {last_e:?}\nSTDOUT:\n{}",
        session.stdout()
    );

    clear_chars(find_hwnd, 4);
    // Russian ЙЦУКЕН: VK_OEM_3 (0xC0)='ё', K='л', R='к', F='а' -> "ёлка"
    post_vk_sequence(
        find_hwnd,
        &[0xC0, u16::from(b'K'), u16::from(b'R'), u16::from(b'F')],
    );
    let (ok_yo, last_yo) =
        wait_for_find_bar_counter(work_dir, find_hwnd, "1/2", Duration::from_secs(5));
    assert!(
        ok_yo,
        "expected 'ёлка' to match both 'Ёлка' and 'елка' (1/2), got {last_yo:?}\nSTDOUT:\n{}",
        session.stdout()
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn assert_find_offscreen_scroll_and_escape(
    work_dir: &SmokeWorkDir,
    session: &VetraSession,
    pid: u32,
    main_hwnd: HWND,
    find_hwnd: HWND,
    scrolled_y: &std::sync::atomic::AtomicI32,
) {
    switch_window_to_english_keyboard_layout(find_hwnd);
    std::thread::sleep(Duration::from_millis(40));
    clear_chars(find_hwnd, 4);
    post_ascii_vks(find_hwnd, b"FARBELOW");
    let (ok_far, last_far) =
        wait_for_find_bar_counter(work_dir, find_hwnd, "1/1", Duration::from_secs(5));
    assert!(ok_far, "expected 'farbelow' to match 1/1, got {last_far:?}");
    let scroll_deadline = Instant::now() + Duration::from_secs(2);
    let mut final_scroll_y = 0;
    while Instant::now() < scroll_deadline {
        final_scroll_y = scrolled_y.load(std::sync::atomic::Ordering::Relaxed);
        if final_scroll_y > 1000 {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        final_scroll_y > 1000,
        "expected CEF find to scroll viewport to off-screen match (got scrollY={final_scroll_y})\nSTDOUT:\n{}",
        session.stdout()
    );

    post_gpui_key(find_hwnd, VK_ESCAPE, 0x0001_0001);
    let close_deadline = Instant::now() + Duration::from_secs(4);
    let mut closed = false;
    while Instant::now() < close_deadline {
        let open_popups: Vec<HWND> = find_all_gpui_window_hwnds(pid)
            .into_iter()
            .filter(|&h| h != main_hwnd)
            .collect();
        if open_popups.is_empty() {
            closed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(closed, "expected find bar popup to close on Escape");
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn find_in_page_searches_steps_matches_ye_yo_and_closes_on_escape() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("find_in_page");
    let scrolled_y = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let scrolled_cb = scrolled_y.clone();
    let mut server = LocalHttpServer::start(move |target| {
        if let Some(rest) = target.strip_prefix("/scrolled?y=") {
            if let Ok(val) = rest.parse::<i32>() {
                scrolled_cb.store(val, std::sync::atomic::Ordering::Relaxed);
            }
            return ("200 OK", "text/plain", b"ok".to_vec());
        }
        (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html><html><head><meta charset="utf-8"><title>Find Test</title></head>
<body>
<p>Vetra alpha beta alpha gamma alpha</p>
<p>&#x0401;&#x043B;&#x043A;&#x0430; &#x0438; &#x0435;&#x043B;&#x043A;&#x0430;, &#x0437;&#x0435;&#x043B;&#x0451;&#x043D;&#x044B;&#x0439; &#x0438; &#x0437;&#x0435;&#x043B;&#x0435;&#x043D;&#x044B;&#x0439;</p>
<div style="height: 2600px"></div>
<p>farbelow</p>
<script>
window.addEventListener("scroll", () => {
  fetch("/scrolled?y=" + Math.round(window.scrollY));
});
</script>
</body></html>"#
                .to_vec(),
        )
    });
    let page_url = server.url("/find");
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{page_url}\tFind Test\n"),
    );
    work_dir.write_profile(
        "settings.cfg",
        "restore_previous_tabs = true\nanimations = false\nshortcut.find_in_page = Ctrl+F | F7\n",
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(20)),
        "expected GPUI window opened\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );
    assert!(
        session.wait_for_log("TabId(1) loading=false", Duration::from_secs(20)),
        "expected page load completion\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );

    let main_hwnd = find_live_gpui_window_hwnd(pid);
    let cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(!cef_hwnd.is_null(), "expected live CEF child widget HWND");
    std::thread::sleep(Duration::from_millis(120));

    let find_hwnd = open_find_bar_via_cef_key(
        &mut session,
        pid,
        main_hwnd,
        VK_F7,
        0x0041_0001,
        Duration::from_secs(6),
    )
    .unwrap_or_else(|| {
        panic!(
            "expected find bar popup HWND to open\nSTDOUT:\n{}\nSTDERR:\n{}",
            session.stdout(),
            session.stderr()
        )
    });

    assert_find_ascii_and_stepping(&work_dir, &session, find_hwnd);
    assert_find_ye_yo(&work_dir, &session, find_hwnd);
    assert_find_offscreen_scroll_and_escape(
        &work_dir,
        &session,
        pid,
        main_hwnd,
        find_hwnd,
        &scrolled_y,
    );

    let (stdout, stderr) = session.finish_and_read_logs();
    server.stop();
    assert_no_fatal_logs("find_in_page", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_scroll_behavior(
    calls: &std::sync::Mutex<Vec<String>>,
    start_idx: usize,
    timeout: Duration,
) -> Option<String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(behavior) = calls
            .lock()
            .expect("scroll calls lock")
            .get(start_idx)
            .cloned()
        {
            return Some(behavior);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_scroll_y_above(
    scrolled_y: &std::sync::atomic::AtomicI32,
    threshold: i32,
    timeout: Duration,
) -> i32 {
    let deadline = Instant::now() + timeout;
    let mut current = 0;
    while Instant::now() < deadline {
        current = scrolled_y.load(std::sync::atomic::Ordering::Relaxed);
        if current > threshold {
            return current;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    current
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_hybrid_scroll_server(
    scrolled_y: &std::sync::Arc<std::sync::atomic::AtomicI32>,
    scroll_calls: &std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) -> LocalHttpServer {
    let scrolled_cb = scrolled_y.clone();
    let calls_cb = scroll_calls.clone();
    LocalHttpServer::start(move |target| {
        if let Some(rest) = target.strip_prefix("/scrolled?y=") {
            if let Ok(val) = rest.parse::<i32>() {
                scrolled_cb.store(val, std::sync::atomic::Ordering::Relaxed);
            }
            return ("200 OK", "text/plain", b"ok".to_vec());
        }
        if let Some(rest) = target.strip_prefix("/scroll_call?b=") {
            let behavior = rest.split('&').next().unwrap_or("").to_string();
            calls_cb.lock().expect("scroll calls lock").push(behavior);
            return ("200 OK", "text/plain", b"ok".to_vec());
        }
        (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html><html><head><meta charset="utf-8"><title>Hybrid Scroll</title></head>
<body>
<p>intro heading</p>
<div style="height: 900px"></div>
<p>xyzq first match</p>
<div style="height: 580px"></div>
<p>xyzq nearby match</p>
<div style="height: 2600px"></div>
<p>xyzq distant match</p>
<div style="height: 900px"></div>
<script>
const origScrollBy = window.scrollBy.bind(window);
window.scrollBy = (opts, ...rest) => {
  if (opts && typeof opts === "object") {
    fetch("/scroll_call?b=" + encodeURIComponent(opts.behavior || "") + "&dy=" + Math.round(opts.top || 0));
  }
  return origScrollBy(opts, ...rest);
};
window.addEventListener("scroll", () => {
  fetch("/scrolled?y=" + Math.round(window.scrollY));
});
</script>
</body></html>"#
                .to_vec(),
        )
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn find_in_page_hybrid_smooth_scroll_steps_smoothly_near_and_instantly_far() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("find_hybrid_smooth_scroll");
    let scrolled_y = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let scroll_calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let mut server = start_hybrid_scroll_server(&scrolled_y, &scroll_calls);
    let page_url = server.url("/hybrid");
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{page_url}\tHybrid Scroll\n"),
    );
    work_dir.write_profile(
        "settings.cfg",
        "restore_previous_tabs = true\nanimations = true\nshortcut.find_in_page = Ctrl+F | F7\n",
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    assert!(session.wait_for_log("GPUI window opened", Duration::from_secs(20)));
    assert!(session.wait_for_log("TabId(1) loading=false", Duration::from_secs(20)));

    let main_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!find_cef_widget_child_hwnd(main_hwnd).is_null());
    std::thread::sleep(Duration::from_millis(120));

    let find_hwnd = open_find_bar_via_cef_key(
        &mut session,
        pid,
        main_hwnd,
        VK_F7,
        0x0041_0001,
        Duration::from_secs(6),
    )
    .expect("expected find bar popup HWND to open");

    switch_window_to_english_keyboard_layout(find_hwnd);
    std::thread::sleep(Duration::from_millis(40));

    // Typing a new query scrolls instantly even when animations are enabled.
    post_ascii_vks(find_hwnd, b"XYZQ");
    let (ok1, last1) =
        wait_for_find_bar_counter(&work_dir, find_hwnd, "1/3", Duration::from_secs(5));
    assert!(ok1, "expected 1/3 for 'xyzq', got {last1:?}");
    let first_behavior = wait_for_scroll_behavior(&scroll_calls, 0, Duration::from_secs(3));
    assert_eq!(first_behavior.as_deref(), Some("instant"));
    assert!(wait_for_scroll_y_above(&scrolled_y, 300, Duration::from_secs(3)) > 300);

    // Stepping to a nearby match (<= 1.5 viewports) uses smooth scroll.
    std::thread::sleep(Duration::from_millis(160));
    let idx_before_near = scroll_calls.lock().expect("scroll calls lock").len();
    post_gpui_key(find_hwnd, VK_F3, 0x003D_0001);
    let (ok2, last2) =
        wait_for_find_bar_counter(&work_dir, find_hwnd, "2/3", Duration::from_secs(4));
    assert!(ok2, "expected 2/3 after F3, got {last2:?}");
    let near_behavior =
        wait_for_scroll_behavior(&scroll_calls, idx_before_near, Duration::from_secs(3));
    assert_eq!(near_behavior.as_deref(), Some("smooth"));
    assert!(wait_for_scroll_y_above(&scrolled_y, 900, Duration::from_secs(3)) > 900);

    // Stepping to a distant match (> 1.5 viewports) snaps instantly.
    std::thread::sleep(Duration::from_millis(450));
    let idx_before_far = scroll_calls.lock().expect("scroll calls lock").len();
    post_gpui_key(find_hwnd, VK_F3, 0x003D_0001);
    let (ok3, last3) =
        wait_for_find_bar_counter(&work_dir, find_hwnd, "3/3", Duration::from_secs(4));
    assert!(ok3, "expected 3/3 after second F3, got {last3:?}");
    let far_behavior =
        wait_for_scroll_behavior(&scroll_calls, idx_before_far, Duration::from_secs(3));
    assert_eq!(far_behavior.as_deref(), Some("instant"));
    assert!(wait_for_scroll_y_above(&scrolled_y, 3200, Duration::from_secs(3)) > 3200);

    let (stdout, stderr) = session.finish_and_read_logs();
    server.stop();
    assert_no_fatal_logs("find_hybrid_smooth_scroll", &stdout, &stderr);
}

#[cfg(target_os = "windows")]
#[test]
fn find_bar_respects_center_position_and_toggle_on_repeat_shortcut() {
    use crate::common::{
        SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_all_gpui_window_hwnds,
        find_live_gpui_window_hwnd, lock_live_smoke, pump_window_paint,
    };
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsWindowVisible, PostMessageW, WM_KEYDOWN, WM_KEYUP,
    };

    const VK_F7_LOCAL: usize = 0x76;
    const F7_LPARAM: isize = 0x0041_0001;
    const F7_UP_LPARAM: isize = 0x0041_0001 | (-0x4000_0000_isize);

    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("find_bar_settings");
    work_dir.write_profile(
        "session.cfg",
        "active_index = 0\ntab = 0\thttps://example.com/\tExample\n",
    );
    work_dir.write_profile(
        "settings.cfg",
        "restore_previous_tabs = true\nanimations = false\nfind_bar_position = top_center\nfind_in_page_toggle_on_shortcut = true\nshortcut.find_in_page = Ctrl+F | F7\n",
    );

    let mut session = VetraSession::spawn(&work_dir, "stub");
    let pid = session.pid();
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(15)),
        "expected GPUI window opened\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );

    let main_hwnd = find_live_gpui_window_hwnd(pid);
    pump_window_paint(main_hwnd);
    std::thread::sleep(Duration::from_millis(80));

    let post_f7 = |hwnd| unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, VK_F7_LOCAL, F7_LPARAM);
        let _ = PostMessageW(hwnd, WM_KEYUP, VK_F7_LOCAL, F7_UP_LPARAM);
    };

    post_f7(main_hwnd);
    let open_deadline = Instant::now() + Duration::from_secs(5);
    let mut find_hwnd = std::ptr::null_mut();
    while Instant::now() < open_deadline {
        if let Some(h) = find_all_gpui_window_hwnds(pid)
            .into_iter()
            .find(|&h| h != main_hwnd && unsafe { IsWindowVisible(h) != 0 })
        {
            find_hwnd = h;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        !find_hwnd.is_null(),
        "expected find bar popup HWND to open in stub mode\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );

    let mut main_rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut find_rect = main_rect;
    unsafe {
        let _ = GetWindowRect(main_hwnd, &raw mut main_rect);
        let _ = GetWindowRect(find_hwnd, &raw mut find_rect);
    }
    let main_center_x = i32::midpoint(main_rect.left, main_rect.right);
    let find_center_x = i32::midpoint(find_rect.left, find_rect.right);
    assert!(
        (main_center_x - find_center_x).abs() <= 24,
        "expected top_center find bar to center horizontally (main_center_x={main_center_x}, find_center_x={find_center_x}, main_x=({}, {}), find_x=({}, {}))",
        main_rect.left,
        main_rect.right,
        find_rect.left,
        find_rect.right,
    );

    // Pressing the find shortcut again while toggle_on_shortcut is enabled closes the find bar.
    post_f7(find_hwnd);
    let close_deadline = Instant::now() + Duration::from_secs(5);
    let mut closed = false;
    while Instant::now() < close_deadline {
        let still_visible = find_all_gpui_window_hwnds(pid)
            .into_iter()
            .any(|h| h == find_hwnd && unsafe { IsWindowVisible(h) != 0 });
        if !still_visible {
            closed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        closed,
        "expected repeat find shortcut to close find bar when toggle setting is enabled\nSTDOUT:\n{}\nSTDERR:\n{}",
        session.stdout(),
        session.stderr(),
    );

    let (stdout, stderr) = session.finish_and_read_logs();
    assert_no_fatal_logs("find_bar_settings", &stdout, &stderr);
}
