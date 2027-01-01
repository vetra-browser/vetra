#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    client_dims, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd,
    find_live_gpui_window_hwnd, find_secondary_gpui_window_hwnd, is_chrome_widget_win_class,
    lock_live_smoke, post_left_click, post_right_click, pump_window_paint, read_window_title,
    wait_gpui_hwnd,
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
struct HoldSubresourceServer {
    port: u16,
    held: Arc<std::sync::Mutex<Vec<std::net::TcpStream>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl HoldSubresourceServer {
    fn start() -> Self {
        use std::net::TcpListener;
        use std::sync::Mutex;
        use std::sync::atomic::AtomicBool;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind slow subresource listener");
        listener
            .set_nonblocking(true)
            .expect("set hold listener nonblocking");
        let port = listener.local_addr().expect("hold addr").port();
        let held = Arc::new(Mutex::new(Vec::new()));
        let held_bg = held.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let thread = std::thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => held_bg.lock().expect("held lock").push(stream),
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            held,
            stop,
            thread: Some(thread),
        }
    }

    fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        self.held.lock().expect("held lock").clear();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_busy_load_server(hold_port: u16) -> LocalHttpServer {
    LocalHttpServer::start(move |target| {
        if target.starts_with("/busy") {
            let html = format!(
                r#"<!doctype html><html><head><title>BusyLoad</title></head><body>
<img src="http://127.0.0.1:{hold_port}/hang.png">
<script>
let n = 0;
function churn() {{
  for (let i = 0; i < 6; i++) {{
    n++;
    document.title = "BusyLoad " + n;
    fetch("/ping?n=" + n).catch(() => {{}});
  }}
  setTimeout(churn, 0);
}}
churn();
</script></body></html>"#
            );
            ("200 OK", "text/html; charset=utf-8", html.into_bytes())
        } else {
            ("200 OK", "text/plain", b"ok".to_vec())
        }
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn paints_background_browser_window_without_waiting_for_foreground_tab_loads() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SetWindowPos};

    let _live_guard = lock_live_smoke();
    let hold = HoldSubresourceServer::start();
    let mut server = start_busy_load_server(hold.port);

    let work_dir = SmokeWorkDir::new("bg-window-paint-under-load");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\n",
    );
    let (u1, u2, u3, u4) = (
        server.url("/busy?1"),
        server.url("/busy?2"),
        server.url("/busy?3"),
        server.url("/busy?4"),
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "[window]\nwindow_x = 120\nwindow_y = 80\nwindow_width = 1280\nwindow_height = 820\nwindow_maximized = false\nwindow_z_order = 0\nactive_index = 0\ntab = 0\t{u1}\tBusy 1\ntab = 0\t{u2}\tBusy 2\ntab = 0\t{u3}\tBusy 3\ntab = 0\t{u4}\tBusy 4\n\n[window]\nwindow_x = 160\nwindow_y = 120\nwindow_width = 1100\nwindow_height = 760\nwindow_maximized = false\nwindow_minimized = true\nwindow_z_order = 2\nactive_index = 0\ntab = 0\tvetra://settings\tSettings\n\n[window]\nwindow_x = 140\nwindow_y = 100\nwindow_width = 1280\nwindow_height = 820\nwindow_maximized = true\nwindow_z_order = 1\nactive_index = 0\ntab = 0\tvetra://newtab\tNew Tab\n"
        ),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    let wait_dl = Instant::now() + Duration::from_secs(20);
    while Instant::now() < wait_dl
        && !work_dir
            .read_profile("vetra.log")
            .contains("GPUI window opened host_id=EngineHostId(3)")
    {
        assert!(
            session.is_running(),
            "vetra exited prematurely while opening 3 restored windows"
        );
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        work_dir
            .read_profile("vetra.log")
            .contains("GPUI window opened host_id=EngineHostId(3)"),
        "expected all 3 restored GPUI windows to open"
    );

    let (mut hwnd1, mut hwnd3): (HWND, HWND) = (std::ptr::null_mut(), std::ptr::null_mut());
    let find_dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < find_dl && (hwnd1.is_null() || hwnd3.is_null()) {
        for cand in find_all_gpui_window_hwnds(pid) {
            let title = read_window_title(cand);
            if title.starts_with("Busy") {
                hwnd1 = cand;
            } else if title == "New Tab • Vetra" {
                hwnd3 = cand;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        !hwnd1.is_null() && !hwnd3.is_null(),
        "expected Window 1 and Window 3 HWNDs"
    );

    let load_dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < load_dl && hold.held.lock().expect("held lock").is_empty() {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!hold.held.lock().expect("held lock").is_empty());

    let swp_ok = unsafe { SetWindowPos(hwnd3, hwnd1, -29_000, -29_000, 1640, 980, SWP_NOACTIVATE) };
    let mut painted_resized = false;
    let paint_dl = Instant::now() + Duration::from_millis(600);
    while Instant::now() < paint_dl {
        pump_window_paint(hwnd1);
        if work_dir.read_profile("vetra.log").lines().any(|line| {
            line.contains("host_id=EngineHostId(3) viewport=ViewportRect")
                && (line.contains("width: 1624")
                    || line.contains("width: 1640")
                    || line.contains("width: 16"))
        }) {
            painted_resized = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    hold.stop();
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        painted_resized,
        "expected background Window 3 to paint within 600ms (swp_ok={swp_ok})\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs(
        "background window paint under load smoke test",
        &stdout,
        &stderr,
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn find_any_cef_child_hwnd(parent_hwnd: HWND) -> HWND {
    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW};
    use windows_sys::core::BOOL;

    struct ChildSearch {
        render_hwnd: HWND,
        widget_hwnd: HWND,
    }

    unsafe extern "system" fn enum_any_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam as *mut ChildSearch) };
        let mut buf = [0u16; 64];
        let len = unsafe {
            GetClassNameW(
                hwnd,
                buf.as_mut_ptr(),
                vetra_core::num::usize_to_i32(buf.len()),
            )
        };
        if len > 0 {
            let class_name = String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)]);
            if class_name == "Chrome_RenderWidgetHostHWND" {
                ctx.render_hwnd = hwnd;
                return 0;
            }
            if is_chrome_widget_win_class(&class_name) && ctx.widget_hwnd.is_null() {
                ctx.widget_hwnd = hwnd;
            }
        }
        1
    }

    let mut ctx = ChildSearch {
        render_hwnd: std::ptr::null_mut(),
        widget_hwnd: std::ptr::null_mut(),
    };
    unsafe {
        let _ = EnumChildWindows(
            parent_hwnd,
            Some(enum_any_child),
            (&raw mut ctx).cast::<ChildSearch>() as isize,
        );
    }
    if ctx.render_hwnd.is_null() {
        ctx.widget_hwnd
    } else {
        ctx.render_hwnd
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn has_disabled_ancestor_within(mut hwnd: HWND, stop_root: HWND) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetParent;
    while !hwnd.is_null() && hwnd != stop_root {
        if unsafe { IsWindowEnabled(hwnd) } == 0 {
            return true;
        }
        hwnd = unsafe { GetParent(hwnd) };
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn post_vk_down_up(hwnd: HWND, vk: usize, scan: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
    let up =
        vetra_core::num::u32_to_isize(0xC000_0000u32 | vetra_core::num::isize_to_u32_low(scan));
    unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, vk, scan);
        let _ = PostMessageW(hwnd, WM_KEYUP, vk, up);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_newtab_reverse_focus_handoff(newtab_hwnd: HWND) -> bool {
    const VK_F6: usize = 0x75;
    const VK_9: usize = 0x39;
    const VK_A: usize = 0x41;

    let mut live_cef = std::ptr::null_mut();
    let dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < dl {
        live_cef = find_cef_widget_child_hwnd(newtab_hwnd);
        if !live_cef.is_null() {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        !live_cef.is_null(),
        "expected visible live CEF child HWND after navigating from New Tab"
    );
    assert!(
        !has_disabled_ancestor_within(live_cef, newtab_hwnd),
        "visible active CEF child HWND and its CefBrowserWindow host must be enabled after showing"
    );

    post_vk_down_up(newtab_hwnd, VK_F6, 0x0040_0001);
    std::thread::sleep(Duration::from_millis(120));
    pump_window_paint(newtab_hwnd);

    post_vk_down_up(live_cef, VK_9, 0x000A_0001);
    std::thread::sleep(Duration::from_millis(100));
    pump_window_paint(newtab_hwnd);
    assert_eq!(read_window_title(newtab_hwnd), "Typed From NewTab • Vetra");

    post_left_click(live_cef, 40, 24);
    let mut web_clicked = false;
    let click_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < click_dl {
        pump_window_paint(newtab_hwnd);
        if read_window_title(newtab_hwnd) == "WebClicked • Vetra" {
            web_clicked = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    post_vk_down_up(live_cef, VK_A, 0x001E_0001);
    post_vk_down_up(newtab_hwnd, VK_A, 0x001E_0001);
    std::thread::sleep(Duration::from_millis(120));
    pump_window_paint(newtab_hwnd);
    web_clicked
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_newtab_focus_server(
    bg_hits: Arc<AtomicUsize>,
    typed_hits: Arc<AtomicUsize>,
) -> LocalHttpServer {
    LocalHttpServer::start(move |path| {
        if path.starts_with("/typed?q=") {
            typed_hits.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Typed From NewTab</title></head><body><script>window.addEventListener('mousedown',()=>{document.title='WebClicked';});</script>ok</body></html>"
                    .to_vec(),
            )
        } else if path.starts_with("/bg") {
            bg_hits.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Bg Web Tab</title></head><body><input id='q' autofocus><script>setTimeout(()=>document.getElementById('q').focus(),15);</script></body></html>"
                    .to_vec(),
            )
        } else {
            ("404 Not Found", "text/plain", b"not found".to_vec())
        }
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn seed_multi_window_newtab_focus_profile(work_dir: &SmokeWorkDir, server: &LocalHttpServer) {
    let mut cfg = vetra_core::AppSettings {
        restore_previous_tabs: true,
        unload_background_tabs_on_startup: false,
        ..Default::default()
    };
    let custom_id = cfg
        .search_engines
        .add_custom(
            &vetra_core::SearchEngineDraft {
                name: "Local Typed".to_string(),
                keyword: "lt".to_string(),
                url_template: format!("{}=%s", server.url("/typed?q")),
            },
            vetra_core::Language::English,
        )
        .expect("add custom search engine");
    assert!(cfg.search_engines.set_default(&custom_id));
    work_dir.write_profile("settings.cfg", cfg.serialize());

    let (bg1, bg2, bg3) = (
        server.url("/bg?1"),
        server.url("/bg?2"),
        server.url("/bg?3"),
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "[window]\nwindow_x = 328\nwindow_y = 339\nwindow_width = 960\nwindow_height = 640\nwindow_maximized = false\nwindow_z_order = 1\nactive_index = 0\ntab = 0\t{bg1}\tBg 1\ntab = 0\t{bg2}\tBg 2\n\n[window]\nwindow_x = 281\nwindow_y = 98\nwindow_width = 960\nwindow_height = 640\nwindow_maximized = false\nwindow_z_order = 0\nactive_index = 1\ntab = 0\t{bg3}\tBg 3\ntab = 0\tvetra://newtab\tNew Tab\n"
        ),
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn restores_multi_window_newtab_address_focus_while_sibling_web_tabs_load() {
    const VK_7: usize = 0x37;
    const VK_RETURN: usize = 0x0D;

    let _live_guard = lock_live_smoke();
    let bg_hits = Arc::new(AtomicUsize::new(0));
    let typed_hits = Arc::new(AtomicUsize::new(0));
    let mut server = start_newtab_focus_server(bg_hits.clone(), typed_hits.clone());

    let work_dir = SmokeWorkDir::new("multi-win-newtab-focus");
    seed_multi_window_newtab_focus_profile(&work_dir, &server);

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let mut newtab_hwnd = std::ptr::null_mut();
    let ready_dl = Instant::now() + Duration::from_secs(15);
    while Instant::now() < ready_dl {
        assert!(
            session.is_running(),
            "vetra exited prematurely during multi-window startup"
        );
        for cand in find_all_gpui_window_hwnds(pid) {
            if read_window_title(cand) == "New Tab • Vetra" {
                newtab_hwnd = cand;
            }
        }
        if !newtab_hwnd.is_null() && bg_hits.load(Ordering::Acquire) >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(!newtab_hwnd.is_null() && bg_hits.load(Ordering::Acquire) >= 3);

    std::thread::sleep(Duration::from_millis(180));
    pump_window_paint(newtab_hwnd);
    let mut hidden_cef_child: HWND = std::ptr::null_mut();
    let child_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < child_dl && hidden_cef_child.is_null() {
        hidden_cef_child = find_any_cef_child_hwnd(newtab_hwnd);
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        !hidden_cef_child.is_null(),
        "expected hidden background CEF child HWND"
    );
    assert!(has_disabled_ancestor_within(hidden_cef_child, newtab_hwnd));

    post_vk_down_up(hidden_cef_child, VK_7, 0x0008_0001);
    post_vk_down_up(hidden_cef_child, VK_RETURN, 0x001C_0001);

    let mut typed_without_click = false;
    let type_dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < type_dl {
        pump_window_paint(newtab_hwnd);
        if typed_hits.load(Ordering::Acquire) >= 1
            && read_window_title(newtab_hwnd) == "Typed From NewTab • Vetra"
        {
            typed_without_click = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    let web_input_after_click =
        typed_without_click && verify_newtab_reverse_focus_handoff(newtab_hwnd);
    server.stop();
    let plain_log = work_dir.read_profile("vetra.log");
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        typed_without_click,
        "expected typing in New Tab to submit search\nSTDOUT:\n{stdout}"
    );
    assert!(
        web_input_after_click,
        "expected clicking inside web page to blur address bar"
    );
    assert!(
        plain_log.contains("field=\"address\" key=9")
            && !plain_log.contains("field=\"address\" key=a"),
        "expected key=9 in address bar and key=a after click NOT in address bar\nLOG:\n{plain_log}"
    );
    assert_no_fatal_logs(
        "multi-window newtab address focus smoke test",
        &stdout,
        &stderr,
    );
}
