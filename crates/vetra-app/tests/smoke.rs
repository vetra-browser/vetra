use std::fs::File;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn run_smoke(engine: &str, hold_for: Duration) -> (bool, String, String) {
    let bin = env!("CARGO_BIN_EXE_vetra");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let work_dir = std::env::temp_dir().join(format!("vetra-smoke-{engine}-{nonce}"));
    std::fs::create_dir_all(&work_dir).expect("create temp smoke dir");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut cmd = Command::new(bin);
    cmd.current_dir(&work_dir)
        .env("VETRA_ENGINE", engine)
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file));

    let mut child = cmd.spawn().expect("spawn vetra binary");
    let pid = child.id();
    let deadline = Instant::now() + hold_for;
    let mut exited_early = false;

    while Instant::now() < deadline {
        if let Some(_status) = child.try_wait().expect("poll child status") {
            exited_early = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    if !exited_early {
        #[cfg(target_os = "windows")]
        {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = child.kill();
    }
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    (!exited_early, stdout, stderr)
}

#[test]
fn launches_with_stub_engine_without_panics() {
    let (stayed_alive, stdout, stderr) = run_smoke("stub", Duration::from_secs(2));
    assert!(
        stayed_alive,
        "vetra (stub) exited prematurely!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("GPUI window opened"),
        "expected GPUI window to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell") && !stderr.contains("panicked"),
        "unexpected panic or RefCell error\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(feature = "cef")]
#[test]
fn launches_with_cef_engine_without_panics_or_extension_errors() {
    let (stayed_alive, stdout, stderr) = run_smoke("cef", Duration::from_secs(4));
    assert!(
        stayed_alive,
        "vetra (cef) crashed or exited prematurely!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("CEF initialized"),
        "expected CEF to initialize\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("GPUI window opened"),
        "expected GPUI window to open\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Ensuring initial tab loaded"),
        "expected initial tab load\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell") && !stderr.contains("panicked") && !stderr.contains("FATAL"),
        "unexpected panic/RefCell/FATAL\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stderr.contains("external_registry_loader"),
        "CEF should not load host Chrome extensions from registry\nSTDERR:\n{stderr}"
    );
}

#[cfg(feature = "cef")]
#[test]
fn closes_tab_with_cef_engine_without_crash_or_hang() {
    let bin = env!("CARGO_BIN_EXE_vetra");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let work_dir = std::env::temp_dir().join(format!("vetra-smoke-close-{nonce}"));
    std::fs::create_dir_all(&work_dir).expect("create temp smoke dir");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    // Wait for GPUI window + initial CEF tab to come up, then trigger hot-reload of init.js
    // that closes the already-loaded active CEF tab and opens a new one.
    let ready_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < ready_deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(800));
    let script_path = work_dir.join("profile").join("init.js");
    std::fs::write(
        &script_path,
        r#"
vetra.tabs.closeActive();
vetra.tabs.open("https://example.com");
vetra.log("smoke-close-ok");
"#,
    )
    .expect("write hot-reload init.js");

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut exited_early = false;
    while Instant::now() < deadline {
        if child.try_wait().expect("poll child").is_some() {
            exited_early = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    if !exited_early {
        #[cfg(target_os = "windows")]
        {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = child.kill();
    }
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        !exited_early,
        "vetra (cef) crashed or closed the main window when closing a tab!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Hot-reloaded init.js"),
        "expected init.js hot-reload to fire\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Discarding tab: closing CEF browser host"),
        "expected real CEF browser close to execute\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("smoke-close-ok"),
        "expected closeActiveTab script to finish\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during tab close\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}

#[cfg(feature = "cef")]
#[test]
fn full_tab_lifecycle_and_clean_exit_with_cef() {
    let bin = env!("CARGO_BIN_EXE_vetra");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let work_dir = std::env::temp_dir().join(format!("vetra-smoke-lifecycle-{nonce}"));
    std::fs::create_dir_all(&work_dir).expect("create temp smoke dir");

    let stdout_path = work_dir.join("stdout.log");
    let stderr_path = work_dir.join("stderr.log");
    let stdout_file = File::create(&stdout_path).expect("create stdout.log");
    let stderr_file = File::create(&stderr_path).expect("create stderr.log");

    let mut child = Command::new(bin)
        .current_dir(&work_dir)
        .env("VETRA_ENGINE", "cef")
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn vetra binary");
    let pid = child.id();

    let ready_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < ready_deadline {
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("GPUI window opened") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(800));

    // Exercise open -> switch -> navigate -> freeze inactive -> close all tabs (incl. last tab).
    let script_path = work_dir.join("profile").join("init.js");
    std::fs::write(
        &script_path,
        r#"
vetra.tabs.open("https://example.org");
vetra.tabs.activate(0);
vetra.tabs.navigate("https://example.com/#smoke");
vetra.tabs.discardInactive();
vetra.tabs.closeActive();
vetra.tabs.closeActive();
vetra.tabs.closeActive();
vetra.log("smoke-lifecycle-ok");
"#,
    )
    .expect("write lifecycle init.js");

    let lifecycle_deadline = Instant::now() + Duration::from_secs(4);
    let mut exited_early = false;
    while Instant::now() < lifecycle_deadline {
        if child.try_wait().expect("poll child").is_some() {
            exited_early = true;
            break;
        }
        let log = std::fs::read_to_string(&stdout_path).unwrap_or_default();
        if log.contains("smoke-lifecycle-ok") {
            std::thread::sleep(Duration::from_millis(600));
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(
        !exited_early && child.try_wait().expect("poll child").is_none(),
        "vetra crashed or exited unexpectedly during tab lifecycle!\nSTDOUT:\n{}\nSTDERR:\n{}",
        std::fs::read_to_string(&stdout_path).unwrap_or_default(),
        std::fs::read_to_string(&stderr_path).unwrap_or_default()
    );

    // Now request a graceful window close (WM_CLOSE) and verify vetra exits cleanly without hanging.
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("(Get-Process -Id {pid} -ErrorAction SilentlyContinue).CloseMainWindow() | Out-Null"),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    let exit_deadline = Instant::now() + Duration::from_secs(6);
    let mut exited_cleanly = false;
    while Instant::now() < exit_deadline {
        if child.try_wait().expect("poll exit").is_some() {
            exited_cleanly = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    if !exited_cleanly {
        #[cfg(target_os = "windows")]
        {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = child.kill();
    }
    let _ = child.wait();

    let stdout = std::fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work_dir);

    assert!(
        stdout.contains("smoke-lifecycle-ok"),
        "expected full lifecycle script to complete\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        stdout.contains("Discarding tab: closing CEF browser host"),
        "expected real CEF browser close during lifecycle\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        exited_cleanly,
        "vetra hung on graceful window close (WM_CLOSE)!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        !stdout.contains("RefCell")
            && !stderr.contains("RefCell")
            && !stderr.contains("panicked")
            && !stderr.contains("FATAL"),
        "unexpected RefCell/panic/FATAL during lifecycle or exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}
