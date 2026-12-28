#![allow(
    dead_code,
    reason = "shared smoke-test helpers used selectively across integration test modules"
)]

use std::fs::File;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static WORK_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

/// Serializes tests that spawn a live `vetra.exe` window + Chromium/DXGI instance so plain
/// `cargo test --workspace` (default multi-threaded harness) never stampedes 12x `libcef.dll`
/// processes or races fullscreen DXGI output duplication and Win32 window/focus state, while
/// keeping unit tests and static PE resource checks parallel.
static LIVE_SMOKE_LOCK: StdMutex<()> = StdMutex::new(());

pub fn lock_live_smoke() -> MutexGuard<'static, ()> {
    LIVE_SMOKE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn unique_work_dir(label: &str) -> PathBuf {
    let seq = WORK_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("vetra-smoke-{label}-{pid}-{seq}-{nonce}"));
    std::fs::create_dir_all(&dir).expect("create temp smoke dir");
    dir
}

pub struct SmokeWorkDir {
    root: PathBuf,
    profile_dir: PathBuf,
    popups_dir: PathBuf,
}

impl SmokeWorkDir {
    pub fn new(label: &str) -> Self {
        let root = unique_work_dir(label);
        let profile_dir = root.join("profile");
        let popups_dir = root.join("popups");
        std::fs::create_dir_all(&profile_dir).expect("create temp profile dir");
        std::fs::create_dir_all(&popups_dir).expect("create temp popups dir");
        Self {
            root,
            profile_dir,
            popups_dir,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn profile_dir(&self) -> &Path {
        &self.profile_dir
    }

    pub fn popups_dir(&self) -> &Path {
        &self.popups_dir
    }

    pub fn write_profile(&self, filename: &str, content: impl AsRef<[u8]>) {
        std::fs::write(self.profile_dir.join(filename), content)
            .unwrap_or_else(|e| panic!("write profile/{filename}: {e}"));
    }

    pub fn read_profile(&self, filename: &str) -> String {
        std::fs::read_to_string(self.profile_dir.join(filename)).unwrap_or_default()
    }

    pub fn seed_blank_session(&self) {
        self.write_profile(
            "session.cfg",
            "active_index = 0\ntab = 0\tabout:blank\tBlank\n",
        );
    }
}

impl Drop for SmokeWorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub struct VetraSession {
    child: Child,
    pid: u32,
    stdout_path: PathBuf,
    stderr_path: PathBuf,
    finished: bool,
}

pub fn vetra_exe_path() -> PathBuf {
    let direct = PathBuf::from(env!("CARGO_BIN_EXE_vetra-direct"));
    #[cfg(target_os = "windows")]
    {
        let bootstrap = direct.with_file_name("vetra.exe");
        if bootstrap.is_file() {
            return bootstrap;
        }
    }
    direct
}

impl VetraSession {
    pub fn spawn(work_dir: &SmokeWorkDir, engine: &str) -> Self {
        Self::spawn_with(work_dir, engine, "", &[], &[])
    }

    pub fn spawn_with(
        work_dir: &SmokeWorkDir,
        engine: &str,
        log_suffix: &str,
        args: &[&str],
        extra_envs: &[(&str, &str)],
    ) -> Self {
        let bin = vetra_exe_path();
        let stdout_path = work_dir.root().join(format!("stdout{log_suffix}.log"));
        let stderr_path = work_dir.root().join(format!("stderr{log_suffix}.log"));
        let stdout_file = File::create(&stdout_path).expect("create stdout log");
        let stderr_file = File::create(&stderr_path).expect("create stderr log");

        let mut cmd = Command::new(bin);
        cmd.current_dir(work_dir.root())
            .args(args)
            .env("VETRA_ENGINE", engine)
            .env("VETRA_TEST_BACKGROUND", "1")
            .env("VETRA_TEST_POPUP_DIR", work_dir.popups_dir())
            .env("VETRA_LOG", "debug")
            .env("VETRA_PROFILE_DIR", work_dir.profile_dir())
            .stdout(Stdio::from(stdout_file))
            .stderr(Stdio::from(stderr_file));
        for &(k, v) in extra_envs {
            cmd.env(k, v);
        }

        let child = cmd.spawn().expect("spawn vetra binary");
        let pid = child.id();
        Self {
            child,
            pid,
            stdout_path,
            stderr_path,
            finished: false,
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn try_wait(&mut self) -> Option<ExitStatus> {
        if self.finished {
            return None;
        }
        let status = self.child.try_wait().expect("poll child");
        if status.is_some() {
            self.finished = true;
        }
        status
    }

    pub fn is_running(&mut self) -> bool {
        !self.finished && self.try_wait().is_none()
    }

    pub fn stdout(&self) -> String {
        std::fs::read_to_string(&self.stdout_path).unwrap_or_default()
    }

    pub fn stderr(&self) -> String {
        std::fs::read_to_string(&self.stderr_path).unwrap_or_default()
    }

    pub fn wait_for_log(&mut self, needle: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if !self.is_running() {
                return self.stdout().contains(needle);
            }
            if self.stdout().contains(needle) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        self.stdout().contains(needle)
    }

    #[cfg(target_os = "windows")]
    pub fn close_gracefully(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        timeout: Duration,
    ) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

        if !hwnd.is_null() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        let deadline = Instant::now() + timeout;
        let mut clean = false;
        while Instant::now() < deadline {
            if let Some(status) = self.try_wait() {
                clean = status.success();
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        if !clean {
            self.force_kill();
        }
        clean
    }

    pub fn wait_for_exit(&mut self, timeout: Duration) -> Option<ExitStatus> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(status) = self.try_wait() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    pub fn force_kill(&mut self) {
        if self.finished {
            return;
        }
        #[cfg(target_os = "windows")]
        {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &self.pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.finished = true;
    }

    pub fn finish_and_read_logs(mut self) -> (String, String) {
        self.force_kill();
        (self.stdout(), self.stderr())
    }
}

impl Drop for VetraSession {
    fn drop(&mut self) {
        self.force_kill();
    }
}

pub fn assert_no_fatal_logs(context: &str, stdout: &str, stderr: &str) {
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stdout.contains("window not found")
            && !stderr.contains("window not found")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/window-not-found/panic/FATAL during {context}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

pub struct LocalHttpServer {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LocalHttpServer {
    pub fn start<F>(handler: F) -> Self
    where
        F: Fn(&str) -> (&'static str, &'static str, Vec<u8>) + Send + 'static,
    {
        Self::start_with_request(move |target, _raw_request| {
            let (status, content_type, body) = handler(target);
            (status, content_type, Vec::new(), body)
        })
    }

    pub fn start_with_request<F>(handler: F) -> Self
    where
        F: Fn(
                &str,
                &str,
            ) -> (
                &'static str,
                &'static str,
                Vec<(&'static str, String)>,
                Vec<u8>,
            ) + Send
            + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local smoke HTTP server");
        listener
            .set_nonblocking(true)
            .expect("set listener nonblocking");
        let port = listener.local_addr().expect("local_addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_for_server = stop.clone();

        let thread = std::thread::spawn(move || {
            while !stop_for_server.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let target = req
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or("/");

                        let (status, content_type, extra_headers, body) = handler(target, &req);
                        let mut header = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n",
                            body.len()
                        );
                        for (name, value) in extra_headers {
                            use std::fmt::Write as _;
                            let _ = write!(header, "{name}: {value}\r\n");
                        }
                        header.push_str("Connection: close\r\n\r\n");
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&body);
                        let _ = stream.flush();
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            port,
            stop,
            thread: Some(thread),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LocalHttpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(target_os = "windows")]
pub fn find_live_gpui_window_hwnd(target_pid: u32) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId,
    };
    use windows_sys::core::BOOL;

    struct SearchCtx {
        target_pid: u32,
        found_hwnd: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam as *mut SearchCtx) };
        let mut win_pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &raw mut win_pid) };
        if win_pid == ctx.target_pid {
            let mut buf = [0u16; 64];
            let len = unsafe {
                GetClassNameW(
                    hwnd,
                    buf.as_mut_ptr(),
                    vetra_core::num::usize_to_i32(buf.len()),
                )
            };
            if len > 0 {
                let class_name =
                    String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)]);
                if class_name == "Zed::Window" {
                    ctx.found_hwnd = hwnd;
                    return 0;
                }
            }
        }
        1
    }

    let mut ctx = SearchCtx {
        target_pid,
        found_hwnd: std::ptr::null_mut(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), &raw mut ctx as isize);
    }
    assert!(
        !ctx.found_hwnd.is_null(),
        "could not locate live GPUI Zed::Window HWND for pid {target_pid}"
    );
    ctx.found_hwnd
}

#[cfg(all(target_os = "windows", feature = "cef"))]
pub fn is_closing_or_removed_gpui_hwnd(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;

    const CLICKTHROUGH_PROP: &[u16] = &[
        b'V' as u16,
        b'e' as u16,
        b't' as u16,
        b'r' as u16,
        b'a' as u16,
        b'C' as u16,
        b'l' as u16,
        b'k' as u16,
        b'T' as u16,
        b'h' as u16,
        b'r' as u16,
        b'u' as u16,
        b'P' as u16,
        b'r' as u16,
        b'o' as u16,
        b'c' as u16,
        0,
    ];
    const REMOVED_PROP: &[u16] = &[
        b'V' as u16,
        b'e' as u16,
        b't' as u16,
        b'r' as u16,
        b'a' as u16,
        b'R' as u16,
        b'm' as u16,
        b'W' as u16,
        b'n' as u16,
        b'd' as u16,
        b'P' as u16,
        b'r' as u16,
        b'o' as u16,
        b'c' as u16,
        0,
    ];

    hwnd.is_null()
        || unsafe {
            !GetPropW(hwnd, CLICKTHROUGH_PROP.as_ptr()).is_null()
                || !GetPropW(hwnd, REMOVED_PROP.as_ptr()).is_null()
        }
}

#[cfg(all(target_os = "windows", feature = "cef"))]
pub fn find_all_gpui_window_hwnds(target_pid: u32) -> Vec<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId,
    };
    use windows_sys::core::BOOL;

    struct SearchCtx {
        target_pid: u32,
        found: Vec<HWND>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam as *mut SearchCtx) };
        let mut win_pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &raw mut win_pid) };
        if win_pid == ctx.target_pid {
            let mut buf = [0u16; 64];
            let len = unsafe {
                GetClassNameW(
                    hwnd,
                    buf.as_mut_ptr(),
                    vetra_core::num::usize_to_i32(buf.len()),
                )
            };
            if len > 0 {
                let class_name =
                    String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)]);
                if class_name == "Zed::Window" && !is_closing_or_removed_gpui_hwnd(hwnd) {
                    ctx.found.push(hwnd);
                }
            }
        }
        1
    }

    let mut ctx = SearchCtx {
        target_pid,
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), &raw mut ctx as isize);
    }
    ctx.found
}

#[cfg(all(target_os = "windows", feature = "cef"))]
pub fn find_secondary_gpui_window_hwnd(
    target_pid: u32,
    primary_hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    find_all_gpui_window_hwnds(target_pid)
        .into_iter()
        .find(|&hwnd| hwnd != primary_hwnd)
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(all(feature = "cef", target_os = "windows"))]
pub fn is_chrome_widget_win_class(class_name: &str) -> bool {
    class_name
        .strip_prefix("Chrome_WidgetWin_")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(all(feature = "cef", target_os = "windows"))]
pub fn find_cef_widget_child_hwnd(
    parent_hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetClassNameW, IsWindowVisible,
    };
    use windows_sys::core::BOOL;

    struct ChildSearch {
        render_hwnd: HWND,
        widget_hwnd: HWND,
    }

    unsafe extern "system" fn enum_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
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
        let _ = EnumChildWindows(parent_hwnd, Some(enum_child), &raw mut ctx as isize);
    }
    if ctx.render_hwnd.is_null() {
        ctx.widget_hwnd
    } else {
        ctx.render_hwnd
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
pub fn describe_child_hwnds(parent_hwnd: windows_sys::Win32::Foundation::HWND) -> String {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GWL_STYLE, GetClassNameW, GetParent, GetWindowLongPtrW, IsWindowVisible,
        WS_VISIBLE,
    };
    use windows_sys::core::BOOL;

    unsafe extern "system" fn dump_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lparam as *mut Vec<String>) };
        let mut buf = [0u16; 64];
        let len = unsafe {
            GetClassNameW(
                hwnd,
                buf.as_mut_ptr(),
                vetra_core::num::usize_to_i32(buf.len()),
            )
        };
        let cls = if len > 0 {
            String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(len)])
        } else {
            "?".to_string()
        };
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        let self_vis = (style & vetra_core::num::u32_to_isize(WS_VISIBLE)) != 0;
        let win_vis = unsafe { IsWindowVisible(hwnd) } != 0;
        let parent = unsafe { GetParent(hwnd) };
        let (cw, ch) = client_dims(hwnd);
        out.push(format!(
            "{hwnd:?}(cls={cls},parent={parent:?},self_vis={self_vis},win_vis={win_vis},dims={cw}x{ch})"
        ));
        1
    }

    let mut children: Vec<String> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(parent_hwnd, Some(dump_child), &raw mut children as isize);
    }
    children.join(", ")
}

#[cfg(target_os = "windows")]
pub fn read_window_title(hwnd: windows_sys::Win32::Foundation::HWND) -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW};

    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; vetra_core::num::i32_to_usize(len) + 1];
    let copied = unsafe {
        GetWindowTextW(
            hwnd,
            buf.as_mut_ptr(),
            vetra_core::num::usize_to_i32(buf.len()),
        )
    };
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..vetra_core::num::i32_to_usize(copied)])
}

#[cfg(target_os = "windows")]
pub fn assert_live_gpui_window_has_icon_and_title(target_pid: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW};

    let hwnd = find_live_gpui_window_hwnd(target_pid);
    let (hicon_large, hicon_small) = unsafe {
        (
            GetClassLongPtrW(hwnd, GCLP_HICON),
            GetClassLongPtrW(hwnd, GCLP_HICONSM),
        )
    };
    assert!(
        hicon_large != 0 && hicon_small != 0,
        "expected non-zero GCLP_HICON ({hicon_large}) and GCLP_HICONSM ({hicon_small}) on GPUI window"
    );

    let title = read_window_title(hwnd);
    assert!(
        title == "Vetra" || title.ends_with(" • Vetra"),
        "expected live GPUI window title to be 'Vetra' or end with ' • Vetra', got {title:?}"
    );
}

#[cfg(target_os = "windows")]
pub fn pack_lparam(x: i32, y: i32) -> isize {
    ((y as isize) << 16) | ((x as isize) & 0xFFFF)
}

#[cfg(target_os = "windows")]
pub fn client_dims(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        let _ = GetClientRect(hwnd, &raw mut rc);
    }
    ((rc.right - rc.left).max(0), (rc.bottom - rc.top).max(0))
}

#[cfg(target_os = "windows")]
pub fn window_rect(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> windows_sys::Win32::Foundation::RECT {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        assert!(
            GetWindowRect(hwnd, &raw mut rc) != 0,
            "GetWindowRect failed"
        );
    }
    rc
}

#[cfg(target_os = "windows")]
pub fn pump_window_paint(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_PAINT};

    unsafe {
        let _ = InvalidateRect(hwnd, std::ptr::null(), 0);
        let _ = SendMessageW(hwnd, WM_PAINT, 0, 0);
    }
}

#[cfg(target_os = "windows")]
pub fn post_left_click(hwnd: windows_sys::Win32::Foundation::HWND, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP};

    const MK_LBUTTON_WPARAM: usize = 0x0001;
    let lparam = pack_lparam(x, y);
    unsafe {
        let _ = PostMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON_WPARAM, lparam);
        let _ = PostMessageW(hwnd, WM_LBUTTONUP, 0, lparam);
    }
}

#[cfg(target_os = "windows")]
pub fn post_middle_click(hwnd: windows_sys::Win32::Foundation::HWND, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MBUTTONDOWN, WM_MBUTTONUP};

    const MK_MBUTTON_WPARAM: usize = 0x0010;
    let lparam = pack_lparam(x, y);
    unsafe {
        let _ = PostMessageW(hwnd, WM_MBUTTONDOWN, MK_MBUTTON_WPARAM, lparam);
        let _ = PostMessageW(hwnd, WM_MBUTTONUP, 0, lparam);
    }
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone)]
pub struct PopupMenuItemSnapshot {
    pub id: String,
    pub label: String,
    pub subtitle: String,
    pub disabled: bool,
    pub center_x_px: i32,
    pub center_y_px: i32,
    pub width_px: i32,
    pub height_px: i32,
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone)]
pub struct PopupMenuSnapshot {
    pub client_w_px: i32,
    pub client_h_px: i32,
    pub scale_factor: f32,
    pub one_line_items: usize,
    pub two_line_items: usize,
    pub dividers: usize,
    pub items: Vec<PopupMenuItemSnapshot>,
}

#[cfg(target_os = "windows")]
impl PopupMenuSnapshot {
    pub fn find_item(&self, id_or_label: &str) -> Option<&PopupMenuItemSnapshot> {
        self.items
            .iter()
            .find(|item| item.id == id_or_label || item.label == id_or_label)
    }
}

#[cfg(target_os = "windows")]
fn parse_popup_menu_snapshot(raw: &str) -> Option<PopupMenuSnapshot> {
    let mut client_width = None;
    let mut client_height = None;
    let mut scale_factor = None;
    let mut one_line_items = 0usize;
    let mut two_line_items = 0usize;
    let mut dividers = 0usize;
    let mut items = Vec::new();

    for line in raw.lines() {
        let mut parts = line.split('\t');
        match parts.next()? {
            "size" => {
                client_width = parts.next()?.parse().ok();
                client_height = parts.next()?.parse().ok();
                scale_factor = parts.next()?.parse().ok();
                one_line_items = parts.next()?.parse().ok()?;
                two_line_items = parts.next()?.parse().ok()?;
                dividers = parts.next()?.parse().ok()?;
            }
            "item" => {
                let id = parts.next()?.to_string();
                let label = parts.next()?.to_string();
                let subtitle = parts.next()?.to_string();
                let disabled = parts.next()? != "0";
                let center_horiz_px = parts.next()?.parse().ok()?;
                let center_vert_px = parts.next()?.parse().ok()?;
                let width_px = parts.next()?.parse().ok()?;
                let height_px = parts.next()?.parse().ok()?;
                items.push(PopupMenuItemSnapshot {
                    id,
                    label,
                    subtitle,
                    disabled,
                    center_x_px: center_horiz_px,
                    center_y_px: center_vert_px,
                    width_px,
                    height_px,
                });
            }
            _ => {}
        }
    }

    if items.is_empty() {
        return None;
    }
    Some(PopupMenuSnapshot {
        client_w_px: client_width?,
        client_h_px: client_height?,
        scale_factor: scale_factor?,
        one_line_items,
        two_line_items,
        dividers,
        items,
    })
}

/// Forces a fresh `WM_PAINT` on an open `PopupShell` `HWND` and reads its live rendered
/// `MenuItem` layout snapshot (eliminating hardcoded Y coordinates and item counts in smoke tests).
#[cfg(target_os = "windows")]
pub fn read_popup_menu_snapshot(
    work_dir: &SmokeWorkDir,
    menu_hwnd: windows_sys::Win32::Foundation::HWND,
) -> PopupMenuSnapshot {
    let hwnd_usize = menu_hwnd as usize;
    let snapshot_path = work_dir
        .popups_dir()
        .join(format!("popup_{hwnd_usize}.tsv"));

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        pump_window_paint(menu_hwnd);
        let (cw, ch) = client_dims(menu_hwnd);
        if let Ok(raw) = std::fs::read_to_string(&snapshot_path)
            && let Some(snapshot) = parse_popup_menu_snapshot(&raw)
            && ((cw <= 0 || ch <= 0) || (snapshot.client_w_px == cw && snapshot.client_h_px == ch))
        {
            return snapshot;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "timed out waiting for PopupShell snapshot at {} for menu HWND {menu_hwnd:?}",
        snapshot_path.display()
    );
}

/// Looks up a `MenuItem` in `menu_hwnd` by semantic `ElementId` or visible label, verifies it is
/// enabled, and posts a left-click to its exact rendered hitbox center.
#[cfg(target_os = "windows")]
pub fn click_popup_menu_item(
    work_dir: &SmokeWorkDir,
    menu_hwnd: windows_sys::Win32::Foundation::HWND,
    id_or_label: &str,
) -> PopupMenuItemSnapshot {
    let snapshot = read_popup_menu_snapshot(work_dir, menu_hwnd);
    let item = snapshot
        .find_item(id_or_label)
        .unwrap_or_else(|| {
            panic!(
                "popup menu item {id_or_label:?} not found in {menu_hwnd:?}; rendered items: {:?}",
                snapshot.items
            )
        })
        .clone();
    assert!(
        !item.disabled,
        "popup menu item {id_or_label:?} is disabled in {menu_hwnd:?}: {item:?}"
    );
    post_left_click(menu_hwnd, item.center_x_px, item.center_y_px);
    item
}

#[cfg(target_os = "windows")]
pub fn post_right_click(hwnd: windows_sys::Win32::Foundation::HWND, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_RBUTTONDOWN, WM_RBUTTONUP};

    const MK_RBUTTON_WPARAM: usize = 0x0002;
    let lparam = pack_lparam(x, y);
    unsafe {
        let _ = PostMessageW(hwnd, WM_RBUTTONDOWN, MK_RBUTTON_WPARAM, lparam);
        let _ = PostMessageW(hwnd, WM_RBUTTONUP, 0, lparam);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
pub fn focus_and_press_cef_key(pid: u32, vk: usize, scan_lparam: usize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_NULL,
    };

    const MK_LBUTTON_WPARAM: usize = 0x0001;
    const FOCUS_CLICK_LPARAM: isize = (4 << 16) | 4;

    unsafe {
        let click_hwnd = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
        if click_hwnd.is_null() {
            return false;
        }
        let _ = PostMessageW(
            click_hwnd,
            WM_LBUTTONDOWN,
            MK_LBUTTON_WPARAM,
            FOCUS_CLICK_LPARAM,
        );
        let _ = PostMessageW(click_hwnd, WM_LBUTTONUP, 0, FOCUS_CLICK_LPARAM);
        let mut sync_res = 0usize;
        let _ = SendMessageTimeoutW(
            click_hwnd,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG,
            2000,
            &raw mut sync_res,
        );
        std::thread::sleep(Duration::from_millis(120));
        let key_hwnd = find_cef_widget_child_hwnd(find_live_gpui_window_hwnd(pid));
        if key_hwnd.is_null() {
            return false;
        }
        PostMessageW(key_hwnd, WM_KEYDOWN, vk, scan_lparam.cast_signed()) != 0
            && PostMessageW(
                key_hwnd,
                WM_KEYUP,
                vk,
                vetra_core::num::u32_to_isize(
                    0xC000_0000u32 | vetra_core::num::usize_to_u32(scan_lparam),
                ),
            ) != 0
    }
}

pub fn run_smoke_ext(
    engine: &str,
    max_wait: Duration,
    ready_markers: &[&str],
    check_window_icon: bool,
) -> (bool, String, String) {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new(engine);
    let mut session = VetraSession::spawn(&work_dir, engine);
    let pid = session.pid();
    let deadline = Instant::now() + max_wait;
    let mut exited_early = false;
    let mut icon_checked = !check_window_icon;
    let mut ready_at: Option<Instant> = None;
    let settle_hold = Duration::from_millis(500);

    while Instant::now() < deadline {
        if !session.is_running() {
            exited_early = true;
            break;
        }
        let log = session.stdout();
        if !icon_checked && log.contains("GPUI window opened") {
            #[cfg(target_os = "windows")]
            assert_live_gpui_window_has_icon_and_title(pid);
            icon_checked = true;
        }
        if icon_checked && ready_markers.iter().all(|m| log.contains(m)) {
            let since = *ready_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= settle_hold {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let (stdout, stderr) = session.finish_and_read_logs();

    if check_window_icon && !exited_early {
        assert!(
            icon_checked,
            "GPUI window did not open in time to verify live window icon\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
        );
    }

    (!exited_early, stdout, stderr)
}

#[cfg(target_os = "windows")]
pub fn post_vk_key(hwnd: windows_sys::Win32::Foundation::HWND, vk: u16) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MAPVK_VK_TO_VSC, MapVirtualKeyW, VK_DOWN, VK_LEFT, VK_RIGHT, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};

    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) };
    let ext = if matches!(vk, VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN) {
        0x0100_0000u32
    } else {
        0
    };
    let down_lparam = vetra_core::num::u32_to_isize(1u32 | (scan << 16) | ext);
    let up_lparam = vetra_core::num::u32_to_isize(0xC000_0001u32 | (scan << 16) | ext);
    unsafe {
        let _ = PostMessageW(hwnd, WM_KEYDOWN, vk as usize, down_lparam);
        let _ = PostMessageW(hwnd, WM_KEYUP, vk as usize, up_lparam);
    }
}

#[cfg(target_os = "windows")]
pub fn switch_window_to_english_keyboard_layout(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_INPUTLANGCHANGEREQUEST};

    const US_ENGLISH_HKL: isize = 0x0409_0409;
    const LANG_ENGLISH_PRIMARY: usize = 0x09;

    unsafe {
        let mut hkl = US_ENGLISH_HKL;
        let count = GetKeyboardLayoutList(0, std::ptr::null_mut());
        if count > 0 {
            let mut list = vec![std::ptr::null_mut(); vetra_core::num::i32_to_usize(count)];
            let got = GetKeyboardLayoutList(count, list.as_mut_ptr());
            if got > 0 {
                let layouts = &list[..vetra_core::num::i32_to_usize(got)];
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
pub fn post_paint(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_PAINT};
    unsafe {
        let _ = PostMessageW(hwnd, WM_PAINT, 0, 0);
    }
}

#[cfg(target_os = "windows")]
pub fn post_close(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    unsafe {
        let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[cfg(target_os = "windows")]
pub fn post_ascii_text(hwnd: windows_sys::Win32::Foundation::HWND, text: &str) {
    for ch in text.bytes() {
        let vk = u16::from(ch.to_ascii_uppercase());
        post_vk_key(hwnd, vk);
    }
}

#[cfg(target_os = "windows")]
pub fn child_window_rect_in_parent(
    parent: windows_sys::Win32::Foundation::HWND,
    child: windows_sys::Win32::Foundation::HWND,
) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        if GetWindowRect(child, &raw mut rc) == 0 {
            return None;
        }
        let mut pt = POINT {
            x: rc.left,
            y: rc.top,
        };
        if ScreenToClient(parent, &raw mut pt) == 0 {
            return None;
        }
        Some((pt.x, pt.y, rc.right - rc.left, rc.bottom - rc.top))
    }
}
