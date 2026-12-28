#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn downloads_file_persists_history_and_opens_downloads_page_in_cef() {
    use crate::common::{
        LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs,
        find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, lock_live_smoke, pump_window_paint,
        read_window_title,
    };
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    let _live_guard = lock_live_smoke();
    let payload = b"vetra-download-smoke-payload-42";
    let server = LocalHttpServer::start_with_request(move |target, _req| {
        if target == "/download/smoke-report.txt" {
            (
                "200 OK",
                "application/octet-stream",
                vec![(
                    "Content-Disposition",
                    "attachment; filename=\"smoke-report.txt\"".to_string(),
                )],
                payload.to_vec(),
            )
        } else {
            (
                "200 OK",
                "text/html; charset=utf-8",
                Vec::new(),
                b"<!doctype html><title>Download Host</title><p>Ready</p>".to_vec(),
            )
        }
    });

    let work_dir = SmokeWorkDir::new("downloads-cef");
    let downloads_dir = work_dir.root().join("downloads");
    std::fs::create_dir_all(&downloads_dir).expect("create test downloads dir");
    let downloads_dir_str = downloads_dir.to_string_lossy().into_owned();
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nrestore_previous_tabs = true\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn_with(
        &work_dir,
        "cef",
        "",
        &[],
        &[("VETRA_TEST_AUTO_SAVE_DIR", downloads_dir_str.as_str())],
    );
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
            let child = find_cef_widget_child_hwnd(parent);
            if !child.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = child;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !gpui_hwnd.is_null() && !cef_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    // 1. Trigger a real CEF attachment download from our local HTTP server.
    let download_url = server.url("/download/smoke-report.txt");
    work_dir.write_profile(
        "init.js",
        format!(
            "vetra.tabs.navigate({download_url:?});\nvetra.log(\"smoke-download-triggered\");\n"
        ),
    );
    assert!(
        session.wait_for_log("smoke-download-triggered", Duration::from_secs(4)),
        "expected init.js to trigger download navigation"
    );

    let downloaded_file = downloads_dir.join("smoke-report.txt");
    let file_deadline = Instant::now() + Duration::from_secs(10);
    let mut downloaded_bytes = Vec::new();
    while Instant::now() < file_deadline {
        pump_window_paint(gpui_hwnd);
        if let Ok(bytes) = std::fs::read(&downloaded_file)
            && bytes == payload
        {
            downloaded_bytes = bytes;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 2. Wait for downloads.cfg to persist the completed download record.
    let cfg_deadline = Instant::now() + Duration::from_secs(5);
    let mut downloads_cfg = String::new();
    while Instant::now() < cfg_deadline {
        pump_window_paint(gpui_hwnd);
        let raw = work_dir.read_profile("downloads.cfg");
        if raw.contains("smoke-report.txt") && raw.contains("completed") {
            downloads_cfg = raw;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // 3. Open `vetra://downloads` and verify CEF child HWND hides and title updates.
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://downloads\");\nvetra.log(\"smoke-opened-downloads-page\");\n",
    );
    assert!(
        session.wait_for_log("smoke-opened-downloads-page", Duration::from_secs(4)),
        "expected init.js to open vetra://downloads"
    );

    let page_deadline = Instant::now() + Duration::from_secs(4);
    let mut downloads_page_ready = false;
    while Instant::now() < page_deadline {
        pump_window_paint(gpui_hwnd);
        let title = read_window_title(gpui_hwnd);
        let cef_hidden = unsafe { IsWindowVisible(cef_hwnd) == 0 };
        if title.contains("Downloads") && cef_hidden {
            downloads_page_ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let (stdout, stderr) = session.finish_and_read_logs();

    assert_eq!(
        downloaded_bytes, payload,
        "expected CEF to save smoke-report.txt with exact payload\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        downloads_cfg.contains("smoke-report.txt") && downloads_cfg.contains("completed"),
        "expected downloads.cfg to persist completed smoke-report.txt, got:\n{downloads_cfg}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        downloads_page_ready,
        "expected vetra://downloads tab to show Downloads title and hide CEF child HWND\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("downloads smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn downloads_pause_resume_cancel_retry_and_interrupted_resume_in_cef() {
    use crate::common::{
        SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_all_gpui_window_hwnds,
        find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, is_closing_or_removed_gpui_hwnd,
        lock_live_smoke, post_left_click, pump_window_paint,
    };
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindowVisible};

    let _live_guard = lock_live_smoke();

    fn deterministic_bytes(seed: u8, len: usize) -> Vec<u8> {
        (0..len)
            .map(|i| seed.wrapping_add((i.wrapping_mul(31) ^ (i >> 5)) as u8))
            .collect()
    }

    fn parse_range_start(req: &str) -> Option<usize> {
        for line in req.lines() {
            if let Some((name, val)) = line.split_once(':')
                && name.trim().eq_ignore_ascii_case("range")
                && let Some(spec) = val.trim().strip_prefix("bytes=")
                && let Some((start_str, _)) = spec.split_once('-')
                && let Ok(start) = start_str.trim().parse::<usize>()
            {
                return Some(start);
            }
        }
        None
    }

    let slow_payload = Arc::new(deterministic_bytes(0x11, 512 * 1024));
    let cancel_payload = Arc::new(deterministic_bytes(0x42, 128 * 1024));
    let interrupt_payload = Arc::new(deterministic_bytes(0x7A, 256 * 1024));

    let slow_release = Arc::new(AtomicBool::new(false));
    let cancel_attempts = Arc::new(AtomicUsize::new(0));
    let interrupt_attempts = Arc::new(AtomicUsize::new(0));
    let interrupt_allow_resume = Arc::new(AtomicBool::new(false));
    let interrupt_saw_range = Arc::new(AtomicBool::new(false));
    let server_stop = Arc::new(AtomicBool::new(false));

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind streaming download server");
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let port = listener.local_addr().expect("local_addr").port();

    let server_thread = {
        let stop = server_stop.clone();
        let slow_payload = slow_payload.clone();
        let cancel_payload = cancel_payload.clone();
        let interrupt_payload = interrupt_payload.clone();
        let slow_release = slow_release.clone();
        let cancel_attempts = cancel_attempts.clone();
        let interrupt_attempts = interrupt_attempts.clone();
        let interrupt_allow_resume = interrupt_allow_resume.clone();
        let interrupt_saw_range = interrupt_saw_range.clone();

        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let stop = stop.clone();
                        let slow_payload = slow_payload.clone();
                        let cancel_payload = cancel_payload.clone();
                        let interrupt_payload = interrupt_payload.clone();
                        let slow_release = slow_release.clone();
                        let cancel_attempts = cancel_attempts.clone();
                        let interrupt_attempts = interrupt_attempts.clone();
                        let interrupt_allow_resume = interrupt_allow_resume.clone();
                        let interrupt_saw_range = interrupt_saw_range.clone();

                        std::thread::spawn(move || {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(1000)));
                            let mut buf = [0u8; 4096];
                            let n = stream.read(&mut buf).unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            let req = String::from_utf8_lossy(&buf[..n]);
                            let target = req
                                .lines()
                                .next()
                                .and_then(|l| l.split_whitespace().nth(1))
                                .unwrap_or("/");
                            let range_start = parse_range_start(&req);

                            match target {
                                "/slow-resume.bin" => {
                                    let total = slow_payload.len();
                                    let start = range_start.unwrap_or(0).min(total);
                                    let remaining = total - start;
                                    let header = if start > 0 {
                                        format!(
                                            "HTTP/1.1 206 Partial Content\r\n\
                                             Content-Type: application/octet-stream\r\n\
                                             Content-Disposition: attachment; filename=\"slow-resume.bin\"\r\n\
                                             Accept-Ranges: bytes\r\n\
                                             ETag: \"slow-resume-v1\"\r\n\
                                             Last-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\n\
                                             Content-Range: bytes {start}-{}/{total}\r\n\
                                             Content-Length: {remaining}\r\n\
                                             Connection: close\r\n\r\n",
                                            total - 1
                                        )
                                    } else {
                                        format!(
                                            "HTTP/1.1 200 OK\r\n\
                                             Content-Type: application/octet-stream\r\n\
                                             Content-Disposition: attachment; filename=\"slow-resume.bin\"\r\n\
                                             Accept-Ranges: bytes\r\n\
                                             ETag: \"slow-resume-v1\"\r\n\
                                             Last-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\n\
                                             Content-Length: {total}\r\n\
                                             Connection: close\r\n\r\n"
                                        )
                                    };
                                    if stream.write_all(header.as_bytes()).is_err() {
                                        return;
                                    }
                                    let mut pos = start;
                                    // Send first 64 KiB immediately so progress/popup appears fast.
                                    let initial_end = (pos + 64 * 1024).min(total);
                                    if stream.write_all(&slow_payload[pos..initial_end]).is_err() {
                                        return;
                                    }
                                    let _ = stream.flush();
                                    pos = initial_end;

                                    while pos < total && !stop.load(Ordering::Relaxed) {
                                        if slow_release.load(Ordering::Acquire) {
                                            let _ = stream.write_all(&slow_payload[pos..]);
                                            let _ = stream.flush();
                                            break;
                                        }
                                        let next = (pos + 4096).min(total);
                                        if stream.write_all(&slow_payload[pos..next]).is_err() {
                                            break;
                                        }
                                        let _ = stream.flush();
                                        pos = next;
                                        std::thread::sleep(Duration::from_millis(80));
                                    }
                                }
                                "/cancel-retry.bin" => {
                                    let attempt =
                                        cancel_attempts.fetch_add(1, Ordering::AcqRel) + 1;
                                    let total = cancel_payload.len();
                                    let header = format!(
                                        "HTTP/1.1 200 OK\r\n\
                                         Content-Type: application/octet-stream\r\n\
                                         Content-Disposition: attachment; filename=\"cancel-retry.bin\"\r\n\
                                         Content-Length: {total}\r\n\
                                         Connection: close\r\n\r\n"
                                    );
                                    if stream.write_all(header.as_bytes()).is_err() {
                                        return;
                                    }
                                    if attempt == 1 {
                                        // Trickle slowly so the test has time to click Cancel.
                                        let initial = 16 * 1024;
                                        if stream.write_all(&cancel_payload[..initial]).is_err() {
                                            return;
                                        }
                                        let _ = stream.flush();
                                        let mut pos = initial;
                                        while pos < total && !stop.load(Ordering::Relaxed) {
                                            let next = (pos + 1024).min(total);
                                            if stream.write_all(&cancel_payload[pos..next]).is_err()
                                            {
                                                break;
                                            }
                                            let _ = stream.flush();
                                            pos = next;
                                            std::thread::sleep(Duration::from_millis(120));
                                        }
                                    } else {
                                        let _ = stream.write_all(&cancel_payload);
                                        let _ = stream.flush();
                                    }
                                }
                                "/interrupt-resume.bin" => {
                                    let attempt =
                                        interrupt_attempts.fetch_add(1, Ordering::AcqRel) + 1;
                                    let total = interrupt_payload.len();
                                    if !interrupt_allow_resume.load(Ordering::Acquire) {
                                        if attempt == 1 {
                                            // Send 64 KiB of a 256 KiB file, then forcibly cut TCP!
                                            let header = format!(
                                                "HTTP/1.1 200 OK\r\n\
                                                 Content-Type: application/octet-stream\r\n\
                                                 Content-Disposition: attachment; filename=\"interrupt-resume.bin\"\r\n\
                                                 Accept-Ranges: bytes\r\n\
                                                 ETag: \"interrupt-resume-v1\"\r\n\
                                                 Last-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\n\
                                                 Content-Length: {total}\r\n\
                                                 Connection: close\r\n\r\n"
                                            );
                                            let _ = stream.write_all(header.as_bytes());
                                            let _ =
                                                stream.write_all(&interrupt_payload[..64 * 1024]);
                                            let _ = stream.flush();
                                            std::thread::sleep(Duration::from_millis(60));
                                        }
                                        // Drop TCP on any Chromium auto-retry while "network is down"
                                        // so the download genuinely reaches DownloadState::Interrupted.
                                        let _ = stream.shutdown(Shutdown::Both);
                                    } else if let Some(start) =
                                        range_start.filter(|&s| s > 0 && s < total)
                                    {
                                        interrupt_saw_range.store(true, Ordering::Release);
                                        let remaining = total - start;
                                        let header = format!(
                                            "HTTP/1.1 206 Partial Content\r\n\
                                             Content-Type: application/octet-stream\r\n\
                                             Content-Disposition: attachment; filename=\"interrupt-resume.bin\"\r\n\
                                             Accept-Ranges: bytes\r\n\
                                             ETag: \"interrupt-resume-v1\"\r\n\
                                             Last-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\n\
                                             Content-Range: bytes {start}-{}/{total}\r\n\
                                             Content-Length: {remaining}\r\n\
                                             Connection: close\r\n\r\n",
                                            total - 1
                                        );
                                        let _ = stream.write_all(header.as_bytes());
                                        let _ = stream.write_all(&interrupt_payload[start..]);
                                        let _ = stream.flush();
                                    } else {
                                        let header = format!(
                                            "HTTP/1.1 200 OK\r\n\
                                             Content-Type: application/octet-stream\r\n\
                                             Content-Disposition: attachment; filename=\"interrupt-resume.bin\"\r\n\
                                             Accept-Ranges: bytes\r\n\
                                             ETag: \"interrupt-resume-v1\"\r\n\
                                             Last-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\n\
                                             Content-Length: {total}\r\n\
                                             Connection: close\r\n\r\n"
                                        );
                                        let _ = stream.write_all(header.as_bytes());
                                        let _ = stream.write_all(&interrupt_payload);
                                        let _ = stream.flush();
                                    }
                                }
                                _ => {
                                    let body = b"<!doctype html><title>Stream Host</title>";
                                    let header = format!(
                                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                        body.len()
                                    );
                                    let _ = stream.write_all(header.as_bytes());
                                    let _ = stream.write_all(body);
                                    let _ = stream.flush();
                                }
                            }
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        })
    };

    let url_for = |path: &str| format!("http://127.0.0.1:{port}{path}");

    let work_dir = SmokeWorkDir::new("downloads-controls-cef");
    let downloads_dir = work_dir.root().join("downloads");
    std::fs::create_dir_all(&downloads_dir).expect("create test downloads dir");
    let downloads_dir_str = downloads_dir.to_string_lossy().into_owned();
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nrestore_previous_tabs = true\n",
    );
    work_dir.seed_blank_session();

    let mut session = VetraSession::spawn_with(
        &work_dir,
        "cef",
        "",
        &[],
        &[("VETRA_TEST_AUTO_SAVE_DIR", downloads_dir_str.as_str())],
    );
    let pid = session.pid();

    let ready_deadline = Instant::now() + Duration::from_secs(12);
    let mut gpui_hwnd: HWND = std::ptr::null_mut();
    let mut cef_hwnd: HWND = std::ptr::null_mut();
    while Instant::now() < ready_deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        if session.stdout().contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            let child = find_cef_widget_child_hwnd(parent);
            if !child.is_null() {
                gpui_hwnd = parent;
                cef_hwnd = child;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !gpui_hwnd.is_null() && !cef_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    let find_downloads_popup = |session: &mut VetraSession, timeout: Duration| -> HWND {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            assert!(
                session.is_running(),
                "vetra exited while waiting for downloads popup"
            );
            pump_window_paint(gpui_hwnd);
            if let Some(hwnd) = find_all_gpui_window_hwnds(pid).into_iter().find(|&h| {
                h != gpui_hwnd
                    && !is_closing_or_removed_gpui_hwnd(h)
                    && unsafe { IsWindowVisible(h) != 0 }
            }) {
                return hwnd;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        std::ptr::null_mut()
    };

    let click_popup_logical = |popup_hwnd: HWND, logical_x: f32, logical_y: f32| {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            let _ = GetClientRect(popup_hwnd, &mut rect);
        }
        let width_px = (rect.right - rect.left).max(1) as f32;
        let scale = width_px / 368.0;
        let x_px = (logical_x * scale).round() as i32;
        let y_px = (logical_y * scale).round() as i32;
        pump_window_paint(popup_hwnd);
        post_left_click(popup_hwnd, x_px, y_px);
        pump_window_paint(popup_hwnd);
        pump_window_paint(gpui_hwnd);
    };

    let wait_stdout_contains = |session: &mut VetraSession, needle: &str, timeout: Duration| {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            pump_window_paint(gpui_hwnd);
            if session.stdout().contains(needle) {
                return true;
            }
            if !session.is_running() {
                return session.stdout().contains(needle);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        session.stdout().contains(needle)
    };

    let wait_download_state =
        |session: &mut VetraSession, filename: Option<&str>, state: &str, timeout: Duration| {
            let matches = |out: &str| {
                out.lines().any(|line| {
                    line.contains("CEF download updated")
                        && filename.is_none_or(|f| line.contains(f))
                        && line.contains(state)
                })
            };
            let deadline = Instant::now() + timeout;
            while Instant::now() < deadline {
                pump_window_paint(gpui_hwnd);
                let out = session.stdout();
                if matches(&out) {
                    return true;
                }
                if !session.is_running() {
                    return matches(&session.stdout());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            matches(&session.stdout())
        };

    let wait_downloads_cfg = |filename: &str, state_key: &str, timeout: Duration| -> bool {
        let needle_file = format!("filename = {filename}");
        let needle_state = format!("state = {state_key}");
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            pump_window_paint(gpui_hwnd);
            let raw = work_dir.read_profile("downloads.cfg");
            if raw
                .split("[download]")
                .any(|block| block.contains(&needle_file) && block.contains(&needle_state))
            {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    };

    let wait_file_equals = |path: &std::path::Path, expected: &[u8], timeout: Duration| -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            pump_window_paint(gpui_hwnd);
            if let Ok(bytes) = std::fs::read(path)
                && bytes == expected
            {
                return true;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        false
    };

    // Logical button centers for row 0 in DownloadsPopupView (368px wide):
    // primary action (Pause / Resume / Retry) is 2nd from right (x=310),
    // secondary action (Cancel / Remove) is rightmost (x=338), row center y=81.
    const ROW0_PRIMARY_X: f32 = 310.0;
    const ROW0_SECONDARY_X: f32 = 338.0;
    const ROW0_Y: f32 = 81.0;

    // -------------------------------------------------------------------------
    // 1. Pause -> Resume a slow streaming download
    // -------------------------------------------------------------------------
    let slow_url = url_for("/slow-resume.bin");
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate({slow_url:?});\nvetra.log(\"smoke-dl-slow\");\n"),
    );
    assert!(
        wait_stdout_contains(&mut session, "smoke-dl-slow", Duration::from_secs(4)),
        "expected init.js to trigger slow-resume.bin"
    );
    assert!(
        wait_download_state(
            &mut session,
            Some("slow-resume.bin"),
            "InProgress",
            Duration::from_secs(6),
        ),
        "expected CEF to start slow-resume.bin download"
    );

    let popup_hwnd = find_downloads_popup(&mut session, Duration::from_secs(5));
    assert!(
        !popup_hwnd.is_null(),
        "expected downloads popup window to open automatically on new download"
    );
    std::thread::sleep(Duration::from_millis(120));

    // Click Pause on row 0.
    click_popup_logical(popup_hwnd, ROW0_PRIMARY_X, ROW0_Y);
    assert!(
        wait_download_state(
            &mut session,
            Some("slow-resume.bin"),
            "Paused",
            Duration::from_secs(6),
        ),
        "expected clicking Pause to transition slow-resume.bin to Paused\nSTDOUT:\n{}",
        session.stdout()
    );

    // Release server throttle and click Resume on row 0.
    slow_release.store(true, Ordering::Release);
    std::thread::sleep(Duration::from_millis(100));
    click_popup_logical(popup_hwnd, ROW0_PRIMARY_X, ROW0_Y);
    assert!(
        wait_file_equals(
            &downloads_dir.join("slow-resume.bin"),
            &slow_payload,
            Duration::from_secs(10),
        ),
        "expected resumed slow-resume.bin to complete with exact 512 KiB payload\nSTDOUT:\n{}",
        session.stdout()
    );

    // -------------------------------------------------------------------------
    // 2. Cancel -> Retry a download
    // -------------------------------------------------------------------------
    let cancel_url = url_for("/cancel-retry.bin");
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate({cancel_url:?});\nvetra.log(\"smoke-dl-cancel\");\n"),
    );
    assert!(
        wait_stdout_contains(&mut session, "smoke-dl-cancel", Duration::from_secs(4)),
        "expected init.js to trigger cancel-retry.bin"
    );
    assert!(
        wait_download_state(
            &mut session,
            Some("cancel-retry.bin"),
            "InProgress",
            Duration::from_secs(6),
        ),
        "expected CEF to start cancel-retry.bin download"
    );
    let popup_hwnd = find_downloads_popup(&mut session, Duration::from_secs(5));
    assert!(!popup_hwnd.is_null(), "expected downloads popup visible");
    std::thread::sleep(Duration::from_millis(120));

    // Click Cancel on row 0.
    click_popup_logical(popup_hwnd, ROW0_SECONDARY_X, ROW0_Y);
    assert!(
        wait_download_state(&mut session, None, "Canceled", Duration::from_secs(6))
            && wait_downloads_cfg("cancel-retry.bin", "canceled", Duration::from_secs(4)),
        "expected clicking Cancel to transition cancel-retry.bin to Canceled\nSTDOUT:\n{}",
        session.stdout()
    );

    // Click Retry on row 0.
    std::thread::sleep(Duration::from_millis(120));
    click_popup_logical(popup_hwnd, ROW0_PRIMARY_X, ROW0_Y);
    assert!(
        wait_file_equals(
            &downloads_dir.join("cancel-retry.bin"),
            &cancel_payload,
            Duration::from_secs(10),
        ),
        "expected retried cancel-retry.bin to complete with exact 128 KiB payload\nSTDOUT:\n{}",
        session.stdout()
    );
    assert!(
        cancel_attempts.load(Ordering::Acquire) >= 2,
        "expected server to receive a 2nd request after Retry"
    );

    // -------------------------------------------------------------------------
    // 3. Interrupted (TCP drop mid-stream) -> Resume in-place (HTTP 206 Range)
    // -------------------------------------------------------------------------
    let interrupt_url = url_for("/interrupt-resume.bin");
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate({interrupt_url:?});\nvetra.log(\"smoke-dl-interrupt\");\n"),
    );
    assert!(
        wait_stdout_contains(&mut session, "smoke-dl-interrupt", Duration::from_secs(4)),
        "expected init.js to trigger interrupt-resume.bin"
    );
    assert!(
        wait_download_state(&mut session, None, "Interrupted", Duration::from_secs(8))
            && wait_downloads_cfg(
                "interrupt-resume.bin",
                "interrupted",
                Duration::from_secs(4)
            ),
        "expected mid-stream TCP drop to transition interrupt-resume.bin to Interrupted\nSTDOUT:\n{}",
        session.stdout()
    );

    let popup_hwnd = find_downloads_popup(&mut session, Duration::from_secs(5));
    assert!(!popup_hwnd.is_null(), "expected downloads popup visible");
    // "Restore network" and click Resume on row 0 (same primary button slot).
    interrupt_allow_resume.store(true, Ordering::Release);
    std::thread::sleep(Duration::from_millis(120));
    click_popup_logical(popup_hwnd, ROW0_PRIMARY_X, ROW0_Y);
    assert!(
        wait_file_equals(
            &downloads_dir.join("interrupt-resume.bin"),
            &interrupt_payload,
            Duration::from_secs(10),
        ),
        "expected resumed interrupt-resume.bin to complete with exact 256 KiB payload\nSTDOUT:\n{}",
        session.stdout()
    );

    // Wait briefly for downloads.cfg persistence of the completed resumed download.
    let cfg_deadline = Instant::now() + Duration::from_secs(4);
    let mut downloads_cfg = String::new();
    while Instant::now() < cfg_deadline {
        pump_window_paint(gpui_hwnd);
        let raw = work_dir.read_profile("downloads.cfg");
        if raw.contains("interrupt-resume.bin") && raw.contains("completed") {
            downloads_cfg = raw;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    let (stdout, stderr) = session.finish_and_read_logs();
    server_stop.store(true, Ordering::Release);
    let _ = server_thread.join();

    assert!(
        !downloads_dir.join("interrupt-resume (1).bin").exists(),
        "expected interrupted resume to continue in-place without creating a duplicate file"
    );
    assert!(
        interrupt_attempts.load(Ordering::Acquire) >= 2,
        "expected server to receive a 2nd request when resuming interrupted download"
    );
    assert!(
        interrupt_saw_range.load(Ordering::Acquire),
        "expected Chromium/CEF to send HTTP Range header to resume interrupted download from partial bytes\nSTDOUT:\n{stdout}"
    );
    assert!(
        downloads_cfg.contains("interrupt-resume.bin") && downloads_cfg.contains("completed"),
        "expected downloads.cfg to record interrupt-resume.bin as completed, got:\n{downloads_cfg}"
    );
    assert_no_fatal_logs("downloads controls smoke test", &stdout, &stderr);
}
