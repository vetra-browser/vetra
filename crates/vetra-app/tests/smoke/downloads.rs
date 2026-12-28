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
