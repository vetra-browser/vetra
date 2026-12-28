#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_all_gpui_window_hwnds,
    find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, is_closing_or_removed_gpui_hwnd,
    lock_live_smoke, post_left_click, pump_window_paint, read_window_title,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::io::{Read, Write};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::net::{Shutdown, TcpListener, TcpStream};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::path::{Path, PathBuf};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::Arc;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::{HWND, RECT};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindowVisible};

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_initial_cef_window(session: &mut VetraSession, timeout: Duration) -> (HWND, HWND) {
    let pid = session.pid();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely before CEF child HWND appeared"
        );
        if session.stdout().contains("GPUI window opened") {
            let parent = find_live_gpui_window_hwnd(pid);
            let child = find_cef_widget_child_hwnd(parent);
            if !child.is_null() {
                return (parent, child);
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    (std::ptr::null_mut(), std::ptr::null_mut())
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_file_bytes_equal(
    gpui_hwnd: HWND,
    path: &Path,
    expected: &[u8],
    timeout: Duration,
) -> Vec<u8> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(gpui_hwnd);
        if let Ok(bytes) = std::fs::read(path)
            && bytes == expected
        {
            return bytes;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    Vec::new()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_downloads_cfg_entry(
    gpui_hwnd: HWND,
    work_dir: &SmokeWorkDir,
    filename: &str,
    state: &str,
    timeout: Duration,
) -> String {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(gpui_hwnd);
        let raw = work_dir.read_profile("downloads.cfg");
        if raw.contains(filename) && raw.contains(state) {
            return raw;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    String::new()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_single_download_server(payload: &'static [u8]) -> LocalHttpServer {
    LocalHttpServer::start_with_request(move |target, _req| {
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
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_downloads_page_ready(gpui_hwnd: HWND, cef_hwnd: HWND, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(gpui_hwnd);
        if read_window_title(gpui_hwnd).contains("Downloads")
            && unsafe { IsWindowVisible(cef_hwnd) == 0 }
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn downloads_file_persists_history_and_opens_downloads_page_in_cef() {
    const PAYLOAD: &[u8] = b"vetra-download-smoke-payload-42";

    let _live_guard = lock_live_smoke();
    let server = start_single_download_server(PAYLOAD);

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
    let (gpui_hwnd, cef_hwnd) = wait_initial_cef_window(&mut session, Duration::from_secs(12));
    assert!(
        !gpui_hwnd.is_null() && !cef_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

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

    let downloaded_bytes = wait_file_bytes_equal(
        gpui_hwnd,
        &downloads_dir.join("smoke-report.txt"),
        PAYLOAD,
        Duration::from_secs(10),
    );
    let downloads_cfg = wait_downloads_cfg_entry(
        gpui_hwnd,
        &work_dir,
        "smoke-report.txt",
        "completed",
        Duration::from_secs(5),
    );

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://downloads\");\nvetra.log(\"smoke-opened-downloads-page\");\n",
    );
    assert!(
        session.wait_for_log("smoke-opened-downloads-page", Duration::from_secs(4)),
        "expected init.js to open vetra://downloads"
    );
    let downloads_page_ready =
        wait_downloads_page_ready(gpui_hwnd, cef_hwnd, Duration::from_secs(4));

    let (stdout, stderr) = session.finish_and_read_logs();
    assert_eq!(
        downloaded_bytes, PAYLOAD,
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
fn deterministic_bytes(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| {
            seed.wrapping_add(u8::try_from((i.wrapping_mul(31) ^ (i >> 5)) & 0xFF).unwrap_or(0))
        })
        .collect()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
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

#[cfg(all(feature = "cef", target_os = "windows"))]
#[derive(Clone)]
struct StreamServerState {
    slow_payload: Arc<Vec<u8>>,
    cancel_payload: Arc<Vec<u8>>,
    interrupt_payload: Arc<Vec<u8>>,
    slow_release: Arc<AtomicBool>,
    cancel_attempts: Arc<AtomicUsize>,
    interrupt_attempts: Arc<AtomicUsize>,
    interrupt_allow_resume: Arc<AtomicBool>,
    interrupt_saw_range: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn serve_slow_resume(
    stream: &mut TcpStream,
    state: &StreamServerState,
    range_start: Option<usize>,
) {
    let total = state.slow_payload.len();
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
    let initial_end = (pos + 64 * 1024).min(total);
    if stream
        .write_all(&state.slow_payload[pos..initial_end])
        .is_err()
    {
        return;
    }
    let _ = stream.flush();
    pos = initial_end;

    while pos < total && !state.stop.load(Ordering::Relaxed) {
        if state.slow_release.load(Ordering::Acquire) {
            let _ = stream.write_all(&state.slow_payload[pos..]);
            let _ = stream.flush();
            break;
        }
        let next = (pos + 4096).min(total);
        if stream.write_all(&state.slow_payload[pos..next]).is_err() {
            break;
        }
        let _ = stream.flush();
        pos = next;
        std::thread::sleep(Duration::from_millis(80));
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn serve_cancel_retry(stream: &mut TcpStream, state: &StreamServerState) {
    let attempt = state.cancel_attempts.fetch_add(1, Ordering::AcqRel) + 1;
    let total = state.cancel_payload.len();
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
        let initial = 16 * 1024;
        if stream.write_all(&state.cancel_payload[..initial]).is_err() {
            return;
        }
        let _ = stream.flush();
        let mut pos = initial;
        while pos < total && !state.stop.load(Ordering::Relaxed) {
            let next = (pos + 1024).min(total);
            if stream.write_all(&state.cancel_payload[pos..next]).is_err() {
                break;
            }
            let _ = stream.flush();
            pos = next;
            std::thread::sleep(Duration::from_millis(120));
        }
    } else {
        let _ = stream.write_all(&state.cancel_payload);
        let _ = stream.flush();
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn serve_interrupt_resume(
    stream: &mut TcpStream,
    state: &StreamServerState,
    range_start: Option<usize>,
) {
    let attempt = state.interrupt_attempts.fetch_add(1, Ordering::AcqRel) + 1;
    let total = state.interrupt_payload.len();
    if !state.interrupt_allow_resume.load(Ordering::Acquire) {
        if attempt == 1 {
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
            let _ = stream.write_all(&state.interrupt_payload[..64 * 1024]);
            let _ = stream.flush();
            std::thread::sleep(Duration::from_millis(60));
        }
        let _ = stream.shutdown(Shutdown::Both);
    } else if let Some(start) = range_start.filter(|&s| s > 0 && s < total) {
        state.interrupt_saw_range.store(true, Ordering::Release);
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
        let _ = stream.write_all(&state.interrupt_payload[start..]);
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
        let _ = stream.write_all(&state.interrupt_payload);
        let _ = stream.flush();
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn handle_stream_connection(mut stream: TcpStream, state: &StreamServerState) {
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
        "/slow-resume.bin" => serve_slow_resume(&mut stream, state, range_start),
        "/cancel-retry.bin" => serve_cancel_retry(&mut stream, state),
        "/interrupt-resume.bin" => serve_interrupt_resume(&mut stream, state, range_start),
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
}

#[cfg(all(feature = "cef", target_os = "windows"))]
struct StreamingDownloadServer {
    port: u16,
    state: StreamServerState,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl StreamingDownloadServer {
    fn start() -> Self {
        let state = StreamServerState {
            slow_payload: Arc::new(deterministic_bytes(0x11, 512 * 1024)),
            cancel_payload: Arc::new(deterministic_bytes(0x42, 128 * 1024)),
            interrupt_payload: Arc::new(deterministic_bytes(0x7A, 256 * 1024)),
            slow_release: Arc::new(AtomicBool::new(false)),
            cancel_attempts: Arc::new(AtomicUsize::new(0)),
            interrupt_attempts: Arc::new(AtomicUsize::new(0)),
            interrupt_allow_resume: Arc::new(AtomicBool::new(false)),
            interrupt_saw_range: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(AtomicBool::new(false)),
        };

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind streaming download server");
        listener
            .set_nonblocking(true)
            .expect("set listener nonblocking");
        let port = listener.local_addr().expect("local_addr").port();
        let bg_state = state.clone();

        let thread = std::thread::spawn(move || {
            while !bg_state.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let conn_state = bg_state.clone();
                        std::thread::spawn(move || handle_stream_connection(stream, &conn_state));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            port,
            state,
            thread: Some(thread),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn stop(mut self) {
        self.state.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
struct DownloadControlsHarness<'a> {
    work_dir: &'a SmokeWorkDir,
    downloads_dir: PathBuf,
    session: VetraSession,
    pid: u32,
    gpui_hwnd: HWND,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl DownloadControlsHarness<'_> {
    // Logical button centers for row 0 in DownloadsPopupView (368px wide):
    // primary action (Pause / Resume / Retry) is 2nd from right (x=310),
    // secondary action (Cancel / Remove) is rightmost (x=338), row center y=81.
    const ROW0_PRIMARY_X: f32 = 310.0;
    const ROW0_SECONDARY_X: f32 = 338.0;
    const ROW0_Y: f32 = 81.0;

    fn find_downloads_popup(&mut self, timeout: Duration) -> HWND {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            assert!(
                self.session.is_running(),
                "vetra exited while waiting for downloads popup"
            );
            pump_window_paint(self.gpui_hwnd);
            if let Some(hwnd) = find_all_gpui_window_hwnds(self.pid).into_iter().find(|&h| {
                h != self.gpui_hwnd
                    && !is_closing_or_removed_gpui_hwnd(h)
                    && unsafe { IsWindowVisible(h) != 0 }
            }) {
                return hwnd;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        std::ptr::null_mut()
    }

    fn click_popup_logical(&self, popup_hwnd: HWND, logical_x: f32, logical_y: f32) {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            let _ = GetClientRect(popup_hwnd, &raw mut rect);
        }
        let width_px = vetra_core::num::i32_to_f32((rect.right - rect.left).max(1));
        let scale = width_px / 368.0;
        let x_px = vetra_core::num::f32_to_i32((logical_x * scale).round());
        let y_px = vetra_core::num::f32_to_i32((logical_y * scale).round());
        pump_window_paint(popup_hwnd);
        post_left_click(popup_hwnd, x_px, y_px);
        pump_window_paint(popup_hwnd);
        pump_window_paint(self.gpui_hwnd);
    }

    fn trigger_download(&mut self, url: &str, marker: &str) {
        self.work_dir.write_profile(
            "init.js",
            format!("vetra.tabs.navigate({url:?});\nvetra.log({marker:?});\n"),
        );
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut matched = false;
        while Instant::now() < deadline {
            pump_window_paint(self.gpui_hwnd);
            if self.session.stdout().contains(marker) {
                matched = true;
                break;
            }
            if !self.session.is_running() {
                matched = self.session.stdout().contains(marker);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(matched, "expected init.js to trigger {marker}");
    }

    fn wait_download_state(
        &mut self,
        filename: Option<&str>,
        state: &str,
        timeout: Duration,
    ) -> bool {
        let matches = |out: &str| {
            out.lines().any(|line| {
                line.contains("CEF download updated")
                    && filename.is_none_or(|f| line.contains(f))
                    && line.contains(state)
            })
        };
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            pump_window_paint(self.gpui_hwnd);
            if matches(&self.session.stdout()) {
                return true;
            }
            if !self.session.is_running() {
                return matches(&self.session.stdout());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        matches(&self.session.stdout())
    }

    fn wait_downloads_cfg_state(&self, filename: &str, state_key: &str, timeout: Duration) -> bool {
        let needle_file = format!("filename = {filename}");
        let needle_state = format!("state = {state_key}");
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            pump_window_paint(self.gpui_hwnd);
            let raw = self.work_dir.read_profile("downloads.cfg");
            if raw
                .split("[download]")
                .any(|block| block.contains(&needle_file) && block.contains(&needle_state))
            {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn verify_pause_and_resume(&mut self, srv: &StreamingDownloadServer) {
        self.trigger_download(&srv.url("/slow-resume.bin"), "smoke-dl-slow");
        assert!(
            self.wait_download_state(
                Some("slow-resume.bin"),
                "InProgress",
                Duration::from_secs(6)
            ),
            "expected CEF to start slow-resume.bin download"
        );

        let popup_hwnd = self.find_downloads_popup(Duration::from_secs(5));
        assert!(
            !popup_hwnd.is_null(),
            "expected downloads popup window to open automatically on new download"
        );
        std::thread::sleep(Duration::from_millis(120));

        self.click_popup_logical(popup_hwnd, Self::ROW0_PRIMARY_X, Self::ROW0_Y);
        assert!(
            self.wait_download_state(Some("slow-resume.bin"), "Paused", Duration::from_secs(6)),
            "expected clicking Pause to transition slow-resume.bin to Paused\nSTDOUT:\n{}",
            self.session.stdout()
        );

        srv.state.slow_release.store(true, Ordering::Release);
        std::thread::sleep(Duration::from_millis(100));
        self.click_popup_logical(popup_hwnd, Self::ROW0_PRIMARY_X, Self::ROW0_Y);
        let bytes = wait_file_bytes_equal(
            self.gpui_hwnd,
            &self.downloads_dir.join("slow-resume.bin"),
            &srv.state.slow_payload,
            Duration::from_secs(10),
        );
        assert!(
            !bytes.is_empty(),
            "expected resumed slow-resume.bin to complete with exact 512 KiB payload\nSTDOUT:\n{}",
            self.session.stdout()
        );
    }

    fn verify_cancel_and_retry(&mut self, srv: &StreamingDownloadServer) {
        self.trigger_download(&srv.url("/cancel-retry.bin"), "smoke-dl-cancel");
        assert!(
            self.wait_download_state(
                Some("cancel-retry.bin"),
                "InProgress",
                Duration::from_secs(6)
            ),
            "expected CEF to start cancel-retry.bin download"
        );
        let popup_hwnd = self.find_downloads_popup(Duration::from_secs(5));
        assert!(!popup_hwnd.is_null(), "expected downloads popup visible");
        std::thread::sleep(Duration::from_millis(120));

        self.click_popup_logical(popup_hwnd, Self::ROW0_SECONDARY_X, Self::ROW0_Y);
        assert!(
            self.wait_download_state(None, "Canceled", Duration::from_secs(6))
                && self.wait_downloads_cfg_state(
                    "cancel-retry.bin",
                    "canceled",
                    Duration::from_secs(4)
                ),
            "expected clicking Cancel to transition cancel-retry.bin to Canceled\nSTDOUT:\n{}",
            self.session.stdout()
        );

        std::thread::sleep(Duration::from_millis(120));
        self.click_popup_logical(popup_hwnd, Self::ROW0_PRIMARY_X, Self::ROW0_Y);
        let bytes = wait_file_bytes_equal(
            self.gpui_hwnd,
            &self.downloads_dir.join("cancel-retry.bin"),
            &srv.state.cancel_payload,
            Duration::from_secs(10),
        );
        assert!(
            !bytes.is_empty(),
            "expected retried cancel-retry.bin to complete with exact 128 KiB payload\nSTDOUT:\n{}",
            self.session.stdout()
        );
        assert!(
            srv.state.cancel_attempts.load(Ordering::Acquire) >= 2,
            "expected server to receive a 2nd request after Retry"
        );
    }

    fn verify_interrupted_range_resume(&mut self, srv: &StreamingDownloadServer) -> String {
        self.trigger_download(&srv.url("/interrupt-resume.bin"), "smoke-dl-interrupt");
        assert!(
            self.wait_download_state(None, "Interrupted", Duration::from_secs(8))
                && self.wait_downloads_cfg_state(
                    "interrupt-resume.bin",
                    "interrupted",
                    Duration::from_secs(4)
                ),
            "expected mid-stream TCP drop to transition interrupt-resume.bin to Interrupted\nSTDOUT:\n{}",
            self.session.stdout()
        );

        let popup_hwnd = self.find_downloads_popup(Duration::from_secs(5));
        assert!(!popup_hwnd.is_null(), "expected downloads popup visible");
        srv.state
            .interrupt_allow_resume
            .store(true, Ordering::Release);
        std::thread::sleep(Duration::from_millis(120));
        self.click_popup_logical(popup_hwnd, Self::ROW0_PRIMARY_X, Self::ROW0_Y);
        let bytes = wait_file_bytes_equal(
            self.gpui_hwnd,
            &self.downloads_dir.join("interrupt-resume.bin"),
            &srv.state.interrupt_payload,
            Duration::from_secs(10),
        );
        assert!(
            !bytes.is_empty(),
            "expected resumed interrupt-resume.bin to complete with exact 256 KiB payload\nSTDOUT:\n{}",
            self.session.stdout()
        );

        wait_downloads_cfg_entry(
            self.gpui_hwnd,
            self.work_dir,
            "interrupt-resume.bin",
            "completed",
            Duration::from_secs(4),
        )
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn downloads_pause_resume_cancel_retry_and_interrupted_resume_in_cef() {
    let _live_guard = lock_live_smoke();
    let srv = StreamingDownloadServer::start();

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
    let (gpui_hwnd, cef_hwnd) = wait_initial_cef_window(&mut session, Duration::from_secs(12));
    assert!(
        !gpui_hwnd.is_null() && !cef_hwnd.is_null(),
        "expected initial GPUI window and live CEF child HWND"
    );

    let mut harness = DownloadControlsHarness {
        work_dir: &work_dir,
        downloads_dir: downloads_dir.clone(),
        session,
        pid,
        gpui_hwnd,
    };

    harness.verify_pause_and_resume(&srv);
    harness.verify_cancel_and_retry(&srv);
    let downloads_cfg = harness.verify_interrupted_range_resume(&srv);

    let interrupt_attempts = srv.state.interrupt_attempts.load(Ordering::Acquire);
    let interrupt_saw_range = srv.state.interrupt_saw_range.load(Ordering::Acquire);
    let (stdout, stderr) = harness.session.finish_and_read_logs();
    srv.stop();

    assert!(
        !downloads_dir.join("interrupt-resume (1).bin").exists(),
        "expected interrupted resume to continue in-place without creating a duplicate file"
    );
    assert!(
        interrupt_attempts >= 2,
        "expected server to receive a 2nd request when resuming interrupted download"
    );
    assert!(
        interrupt_saw_range,
        "expected Chromium/CEF to send HTTP Range header to resume interrupted download from partial bytes\nSTDOUT:\n{stdout}"
    );
    assert!(
        downloads_cfg.contains("interrupt-resume.bin") && downloads_cfg.contains("completed"),
        "expected downloads.cfg to record interrupt-resume.bin as completed, got:\n{downloads_cfg}"
    );
    assert_no_fatal_logs("downloads controls smoke test", &stdout, &stderr);
}
