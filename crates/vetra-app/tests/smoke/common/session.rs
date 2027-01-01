use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static WORK_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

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
