#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_live_gpui_window_hwnd,
    lock_live_smoke,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::{Arc, Mutex};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn geolocation_triggers_cef_permission_prompt_and_honors_saved_block_rule() {
    let _live_guard = lock_live_smoke();

    let geo_results = Arc::new(Mutex::new(Vec::<String>::new()));
    let geo_results_server = geo_results.clone();

    let mut server = LocalHttpServer::start(move |path| {
        if let Some(query) = path.strip_prefix("/geo-result?") {
            geo_results_server
                .lock()
                .expect("geo results lock")
                .push(query.to_string());
            return ("200 OK", "text/plain", b"ok".to_vec());
        }
        match path {
            "/geo" => (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>Geo Demo</title></head><body>
<script>
navigator.geolocation.getCurrentPosition(
  (pos) => fetch("/geo-result?ok=" + pos.coords.latitude),
  (err) => fetch("/geo-result?err=" + err.code)
);
</script>
</body></html>"#
                    .to_vec(),
            ),
            _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
        }
    });

    // 1. Fresh profile (no saved rule): Chromium must fire CEF PermissionHandler prompt.
    let work_dir = SmokeWorkDir::new("permissions_prompt");
    let geo_url = server.url("/geo");
    let origin = geo_url.trim_end_matches("/geo").to_string();

    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely or did not open GPUI window"
    );
    std::thread::sleep(Duration::from_millis(500));
    let hwnd = find_live_gpui_window_hwnd(session.pid());
    assert!(!hwnd.is_null(), "expected main GPUI window HWND");

    work_dir.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.navigate("{geo_url}");
vetra.log("smoke-geo-prompt-nav");
"#
        ),
    );

    let mut prompt_seen = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely while waiting for geolocation permission prompt"
        );
        let log = session.stdout();
        if log.contains("CEF requested site permission prompt") {
            prompt_seen = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let closed_cleanly = session.close_gracefully(hwnd, Duration::from_secs(10));
    let stdout_prompt = session.stdout();
    let stderr_prompt = session.stderr();
    assert!(
        closed_cleanly,
        "vetra did not exit cleanly after geolocation prompt.\n--- stdout ---\n{stdout_prompt}\n--- stderr ---\n{stderr_prompt}"
    );
    assert!(
        prompt_seen,
        "Expected CEF PermissionHandler to emit geolocation permission prompt.\n--- stdout ---\n{stdout_prompt}\n--- stderr ---\n{stderr_prompt}",
    );
    assert_no_fatal_logs(
        "geolocation permission prompt",
        &stdout_prompt,
        &stderr_prompt,
    );

    // 2. Profile with saved `block` rule in permissions.cfg: page must receive PERMISSION_DENIED (err=1)
    // immediately without hanging on a prompt.
    geo_results.lock().expect("geo results lock").clear();
    let work_dir_blocked = SmokeWorkDir::new("permissions_blocked");
    work_dir_blocked.write_profile(
        "permissions.cfg",
        format!("# Vetra site permissions\nsite\t{origin}\tgeolocation\tblock\n"),
    );

    let mut session_blocked = VetraSession::spawn(&work_dir_blocked, "cef");
    assert!(
        session_blocked.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely on blocked-permission launch"
    );
    std::thread::sleep(Duration::from_millis(500));

    work_dir_blocked.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.navigate("{geo_url}");
vetra.log("smoke-geo-blocked-nav");
"#
        ),
    );

    let mut denied_seen = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(
            session_blocked.is_running(),
            "vetra exited prematurely while verifying blocked geolocation rule"
        );
        if geo_results
            .lock()
            .expect("geo results lock")
            .iter()
            .any(|r| r == "err=1")
        {
            denied_seen = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let hwnd_blocked = find_live_gpui_window_hwnd(session_blocked.pid());
    assert!(
        session_blocked.close_gracefully(hwnd_blocked, Duration::from_secs(10)),
        "vetra did not exit cleanly after blocked geolocation check"
    );
    let stdout_blocked = session_blocked.stdout();
    let stderr_blocked = session_blocked.stderr();
    server.stop();

    assert!(
        denied_seen,
        "Expected saved geolocation block rule to reject getCurrentPosition with PERMISSION_DENIED (err=1), got {:?}.\n--- stdout ---\n{stdout_blocked}\n--- stderr ---\n{stderr_blocked}",
        geo_results.lock().expect("geo results lock"),
    );
    assert_no_fatal_logs("geolocation blocked rule", &stdout_blocked, &stderr_blocked);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn popup_without_gesture_is_blocked_by_default_and_allowed_by_site_rule() {
    let _live_guard = lock_live_smoke();

    let popup_hits = Arc::new(Mutex::new(0usize));
    let popup_hits_server = popup_hits.clone();

    let mut server = LocalHttpServer::start(move |path| match path {
        "/popup-source-sized" => (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html><html><head><title>Popup Source Sized</title></head><body>
<script>
setTimeout(() => { window.open("/popup-target", "_blank", "width=420,height=340"); }, 60);
</script>
</body></html>"#
                .to_vec(),
        ),
        "/popup-source" => (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html><html><head><title>Popup Source</title></head><body>
<script>
setTimeout(() => { window.open("/popup-target", "_blank"); }, 60);
</script>
</body></html>"#
                .to_vec(),
        ),
        "/popup-target" => {
            *popup_hits_server.lock().expect("popup hits lock") += 1;
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Popup Target</title></head><body>opened</body></html>".to_vec(),
            )
        }
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    });

    let source_url = server.url("/popup-source");
    let sized_source_url = server.url("/popup-source-sized");
    let origin = source_url.trim_end_matches("/popup-source").to_string();

    // 1. Default profile: non-gesture window.open with popup features must be blocked and
    // recorded by UI with its PopupWindowSpec dimensions intact.
    let work_dir_default = SmokeWorkDir::new("popup_blocked_default");
    let mut session_default = VetraSession::spawn(&work_dir_default, "cef");
    assert!(
        session_default.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely on popup-block launch"
    );
    std::thread::sleep(Duration::from_millis(500));
    let hwnd_default = find_live_gpui_window_hwnd(session_default.pid());
    assert!(!hwnd_default.is_null(), "expected main GPUI window HWND");

    work_dir_default.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.navigate("{sized_source_url}");
vetra.log("smoke-popup-default-nav");
"#
        ),
    );

    let mut blocked_recorded = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(
            session_default.is_running(),
            "vetra exited prematurely while waiting for blocked popup notification"
        );
        if session_default
            .stdout()
            .contains("UI recorded blocked popup for tab")
        {
            blocked_recorded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let closed_default = session_default.close_gracefully(hwnd_default, Duration::from_secs(10));
    let stdout_default = session_default.stdout();
    let stderr_default = session_default.stderr();
    assert!(
        closed_default,
        "vetra did not exit cleanly after popup-block check.\n--- stdout ---\n{stdout_default}\n--- stderr ---\n{stderr_default}"
    );
    assert!(
        blocked_recorded,
        "Expected UI to record blocked non-gesture popup.\n--- stdout ---\n{stdout_default}\n--- stderr ---\n{stderr_default}"
    );
    assert!(
        stdout_default.contains("width: Some(420), height: Some(340)"),
        "Expected blocked popup record to preserve requested popup window dimensions.\n--- stdout ---\n{stdout_default}\n--- stderr ---\n{stderr_default}"
    );
    assert_eq!(
        *popup_hits.lock().expect("popup hits lock"),
        0,
        "Blocked popup must not navigate to /popup-target"
    );
    assert_no_fatal_logs("popup blocked default", &stdout_default, &stderr_default);

    // 2. Profile with saved `popups allow` rule: non-gesture window.open must succeed.
    *popup_hits.lock().expect("popup hits lock") = 0;
    let work_dir_allowed = SmokeWorkDir::new("popup_allowed_site");
    work_dir_allowed.write_profile(
        "permissions.cfg",
        format!("# Vetra site permissions\nsite\t{origin}\tpopups\tallow\n"),
    );

    let mut session_allowed = VetraSession::spawn(&work_dir_allowed, "cef");
    assert!(
        session_allowed.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely on popup-allow launch"
    );
    std::thread::sleep(Duration::from_millis(500));
    let hwnd_allowed = find_live_gpui_window_hwnd(session_allowed.pid());
    assert!(!hwnd_allowed.is_null(), "expected main GPUI window HWND");

    work_dir_allowed.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.navigate("{source_url}");
vetra.log("smoke-popup-allow-nav");
"#
        ),
    );

    let mut target_opened = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(
            session_allowed.is_running(),
            "vetra exited prematurely while waiting for allowed popup to load"
        );
        if *popup_hits.lock().expect("popup hits lock") > 0 {
            target_opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let closed_allowed = session_allowed.close_gracefully(hwnd_allowed, Duration::from_secs(10));
    let stdout_allowed = session_allowed.stdout();
    let stderr_allowed = session_allowed.stderr();
    server.stop();

    assert!(
        closed_allowed,
        "vetra did not exit cleanly after popup-allow check.\n--- stdout ---\n{stdout_allowed}\n--- stderr ---\n{stderr_allowed}"
    );
    assert!(
        target_opened,
        "Expected saved popups=allow site rule to let non-gesture window.open load /popup-target.\n--- stdout ---\n{stdout_allowed}\n--- stderr ---\n{stderr_allowed}"
    );
    assert_no_fatal_logs("popup allowed site", &stdout_allowed, &stderr_allowed);
}
