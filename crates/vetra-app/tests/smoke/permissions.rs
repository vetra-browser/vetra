#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_cef_widget_child_hwnd,
    find_live_gpui_window_hwnd, focus_and_press_cef_key, lock_live_smoke,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::{Arc, Mutex};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_geolocation_server(geo_results: Arc<Mutex<Vec<String>>>) -> LocalHttpServer {
    LocalHttpServer::start(move |path| {
        if let Some(query) = path.strip_prefix("/geo-result?") {
            geo_results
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
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_geolocation_prompt_on_fresh_profile(geo_url: &str) {
    let work_dir = SmokeWorkDir::new("permissions_prompt");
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
        format!("vetra.tabs.navigate(\"{geo_url}\");\nvetra.log(\"smoke-geo-prompt-nav\");\n"),
    );

    let mut prompt_seen = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely while waiting for geolocation permission prompt"
        );
        if session
            .stdout()
            .contains("CEF requested site permission prompt")
        {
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
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_geolocation_saved_block_rule(
    geo_url: &str,
    origin: &str,
    geo_results: &Mutex<Vec<String>>,
) {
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
        format!("vetra.tabs.navigate(\"{geo_url}\");\nvetra.log(\"smoke-geo-blocked-nav\");\n"),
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
    assert!(
        denied_seen,
        "Expected saved geolocation block rule to reject getCurrentPosition with PERMISSION_DENIED (err=1), got {:?}.\n--- stdout ---\n{stdout_blocked}\n--- stderr ---\n{stderr_blocked}",
        geo_results.lock().expect("geo results lock"),
    );
    assert_no_fatal_logs("geolocation blocked rule", &stdout_blocked, &stderr_blocked);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn geolocation_triggers_cef_permission_prompt_and_honors_saved_block_rule() {
    let _live_guard = lock_live_smoke();
    let geo_results = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut server = start_geolocation_server(geo_results.clone());

    let geo_url = server.url("/geo");
    let origin = geo_url.trim_end_matches("/geo").to_string();

    verify_geolocation_prompt_on_fresh_profile(&geo_url);
    verify_geolocation_saved_block_rule(&geo_url, &origin, &geo_results);
    server.stop();
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_popup_test_server(popup_hits: Arc<Mutex<usize>>) -> LocalHttpServer {
    LocalHttpServer::start(move |path| match path {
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
            *popup_hits.lock().expect("popup hits lock") += 1;
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Popup Target</title></head><body>opened</body></html>".to_vec(),
            )
        }
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_default_popup_blocked_with_dimensions(sized_source_url: &str, popup_hits: &Mutex<usize>) {
    let work_dir = SmokeWorkDir::new("popup_blocked_default");
    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely on popup-block launch"
    );
    std::thread::sleep(Duration::from_millis(500));
    let hwnd = find_live_gpui_window_hwnd(session.pid());
    assert!(!hwnd.is_null(), "expected main GPUI window HWND");

    work_dir.write_profile(
        "init.js",
        format!(
            "vetra.tabs.navigate(\"{sized_source_url}\");\nvetra.log(\"smoke-popup-default-nav\");\n"
        ),
    );

    let mut blocked_recorded = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely while waiting for blocked popup notification"
        );
        if session
            .stdout()
            .contains("UI recorded blocked popup for tab")
        {
            blocked_recorded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let closed = session.close_gracefully(hwnd, Duration::from_secs(10));
    let stdout = session.stdout();
    let stderr = session.stderr();
    assert!(
        closed,
        "vetra did not exit cleanly after popup-block check.\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
    assert!(
        blocked_recorded,
        "Expected UI to record blocked non-gesture popup.\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
    assert!(
        stdout.contains("width: Some(420), height: Some(340)"),
        "Expected blocked popup record to preserve requested popup window dimensions.\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
    assert_eq!(
        *popup_hits.lock().expect("popup hits lock"),
        0,
        "Blocked popup must not navigate to /popup-target"
    );
    assert_no_fatal_logs("popup blocked default", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_allowed_site_rule_opens_popup(source_url: &str, origin: &str, popup_hits: &Mutex<usize>) {
    *popup_hits.lock().expect("popup hits lock") = 0;
    let work_dir = SmokeWorkDir::new("popup_allowed_site");
    work_dir.write_profile(
        "permissions.cfg",
        format!("# Vetra site permissions\nsite\t{origin}\tpopups\tallow\n"),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely on popup-allow launch"
    );
    std::thread::sleep(Duration::from_millis(500));
    let hwnd = find_live_gpui_window_hwnd(session.pid());
    assert!(!hwnd.is_null(), "expected main GPUI window HWND");

    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{source_url}\");\nvetra.log(\"smoke-popup-allow-nav\");\n"),
    );

    let mut target_opened = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely while waiting for allowed popup to load"
        );
        if *popup_hits.lock().expect("popup hits lock") > 0 {
            target_opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let closed = session.close_gracefully(hwnd, Duration::from_secs(10));
    let stdout = session.stdout();
    let stderr = session.stderr();
    assert!(
        closed,
        "vetra did not exit cleanly after popup-allow check.\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
    assert!(
        target_opened,
        "Expected saved popups=allow site rule to let non-gesture window.open load /popup-target.\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
    assert_no_fatal_logs("popup allowed site", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn popup_without_gesture_is_blocked_by_default_and_allowed_by_site_rule() {
    let _live_guard = lock_live_smoke();
    let popup_hits = Arc::new(Mutex::new(0usize));
    let mut server = start_popup_test_server(popup_hits.clone());

    let source_url = server.url("/popup-source");
    let sized_source_url = server.url("/popup-source-sized");
    let origin = source_url.trim_end_matches("/popup-source").to_string();

    verify_default_popup_blocked_with_dimensions(&sized_source_url, &popup_hits);
    verify_allowed_site_rule_opens_popup(&source_url, &origin, &popup_hits);
    server.stop();
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_zoom_probe_server(tag: &'static str, samples: Arc<Mutex<Vec<f64>>>) -> LocalHttpServer {
    let page = format!(
        r#"<!doctype html><html><head><title>Zoom {tag}</title></head><body>
<script>
let lastReported = "";
function reportDpr() {{
  const v = window.devicePixelRatio.toFixed(4);
  if (v !== lastReported) {{
    lastReported = v;
    fetch("/zoom-dpr?dpr=" + v).catch(() => {{}});
  }}
}}
reportDpr();
window.addEventListener("resize", reportDpr);
setInterval(reportDpr, 80);
</script>
</body></html>"#
    )
    .into_bytes();

    LocalHttpServer::start(move |path| {
        if let Some(val) = path.strip_prefix("/zoom-dpr?dpr=") {
            if let Ok(parsed) = val.parse::<f64>() {
                samples.lock().expect("dpr lock").push(parsed);
            }
            return ("200 OK", "text/plain", b"ok".to_vec());
        }
        match path {
            "/zoom" => ("200 OK", "text/html; charset=utf-8", page.clone()),
            _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
        }
    })
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_latest_dpr(
    slot: &Mutex<Vec<f64>>,
    session: &mut VetraSession,
    pred: impl Fn(f64) -> bool,
) -> Option<f64> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely during zoom smoke test\nSTDOUT:\n{}\nSTDERR:\n{}",
            session.stdout(),
            session.stderr()
        );
        if let Some(&last) = slot.lock().expect("dpr lock").last()
            && pred(last)
        {
            return Some(last);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    None
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn press_zoom_until_ratio(
    session: &mut VetraSession,
    base_dpr: f64,
    vk: usize,
    scan: usize,
    target_ratio: f64,
    slot: &Mutex<Vec<f64>>,
) -> f64 {
    let pid = session.pid();
    let _ = focus_and_press_cef_key(pid, vk, scan);
    let mut last_press = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        assert!(session.is_running(), "vetra exited during zoom key press");
        if let Some(&last) = slot.lock().expect("dpr lock").last()
            && ((last / base_dpr) - target_ratio).abs() <= 0.03
        {
            return last;
        }
        if last_press.elapsed() >= Duration::from_millis(850) {
            let _ = focus_and_press_cef_key(pid, vk, scan);
            last_press = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    panic!(
        "timed out waiting for zoom ratio {target_ratio:.2} (base_dpr={base_dpr:.4}, samples={:?})\nSTDOUT:\n{}\nSTDERR:\n{}",
        slot.lock().expect("dpr lock"),
        session.stdout(),
        session.stderr(),
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_zoom_cross_restart_persistence(
    origin_a: &str,
    url_a: &str,
    url_b: &str,
    base_dpr: f64,
    dpr_a: &Mutex<Vec<f64>>,
    dpr_b: &Mutex<Vec<f64>>,
) {
    dpr_a.lock().expect("dpr_a lock").clear();
    dpr_b.lock().expect("dpr_b lock").clear();
    let work_dir = SmokeWorkDir::new("page_zoom_restart");
    work_dir.write_profile(
        "permissions.cfg",
        format!("# Vetra site permissions\ndefault_zoom\t125\nsite_zoom\t{origin_a}\t150\n"),
    );
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{url_a}\tZoom A\n"),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let restart_a = wait_latest_dpr(dpr_a, &mut session, |v| {
        ((v / base_dpr) - 1.50).abs() <= 0.03
    });
    assert!(
        restart_a.is_some(),
        "Expected Origin A to launch at persisted site_zoom 150%, samples={:?}\nSTDOUT:\n{}",
        dpr_a.lock().expect("dpr_a lock"),
        session.stdout()
    );

    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{url_b}\");\nvetra.log(\"smoke-zoom-restart-b\");\n"),
    );
    let restart_b = wait_latest_dpr(dpr_b, &mut session, |v| {
        ((v / base_dpr) - 1.25).abs() <= 0.03
    });
    assert!(
        restart_b.is_some(),
        "Expected Origin B to inherit persisted default_zoom 125%, samples={:?}\nSTDOUT:\n{}",
        dpr_b.lock().expect("dpr_b lock"),
        session.stdout()
    );

    let hwnd = find_live_gpui_window_hwnd(session.pid());
    assert!(
        session.close_gracefully(hwnd, Duration::from_secs(10)),
        "vetra did not exit cleanly after cross-restart zoom check"
    );
    let stdout = session.stdout();
    let stderr = session.stderr();
    assert_no_fatal_logs("page zoom cross-restart", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_zoom_origin_isolation_and_reset(
    work_dir: &SmokeWorkDir,
    session: &mut VetraSession,
    url_a: &str,
    url_b: &str,
    base_dpr: f64,
    dpr_a: &Mutex<Vec<f64>>,
    dpr_b: &Mutex<Vec<f64>>,
) {
    const VK_F8: usize = 0x77;
    const VK_F9: usize = 0x78;
    let origin_a = url_a.trim_end_matches("/zoom");

    // Zoom out once (125% -> 110%), verify Origin B stays at 100%, and Origin A restores 110%.
    press_zoom_until_ratio(session, base_dpr, VK_F8, 0x0042_0001, 1.10, dpr_a);
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{url_b}\");\nvetra.log(\"smoke-zoom-nav-b\");\n"),
    );
    assert!(
        wait_latest_dpr(dpr_b, session, |v| ((v / base_dpr) - 1.00).abs() <= 0.03).is_some(),
        "Origin B should render at default 100% zoom (base_dpr={base_dpr:.4}, samples={:?})",
        dpr_b.lock().expect("dpr_b lock")
    );
    dpr_a.lock().expect("dpr_a lock").clear();
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{url_a}\");\nvetra.log(\"smoke-zoom-nav-a-again\");\n"),
    );
    assert!(
        wait_latest_dpr(dpr_a, session, |v| ((v / base_dpr) - 1.10).abs() <= 0.03).is_some(),
        "Origin A should restore saved 110% zoom after navigating back, samples={:?}",
        dpr_a.lock().expect("dpr_a lock")
    );

    // Reset Zoom (F9) resets to 100% and clears custom site_zoom rule.
    press_zoom_until_ratio(session, base_dpr, VK_F9, 0x0043_0001, 1.00, dpr_a);
    let site_zoom_prefix = format!("site_zoom\t{origin_a}\t");
    let clear_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < clear_deadline
        && work_dir
            .read_profile("permissions.cfg")
            .contains(&site_zoom_prefix)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !work_dir
            .read_profile("permissions.cfg")
            .contains(&site_zoom_prefix),
        "expected reset_zoom (Ctrl+0) to remove custom site_zoom rule from permissions.cfg, got:\n{}",
        work_dir.read_profile("permissions.cfg")
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn page_zoom_shortcuts_remember_per_site_isolate_origins_and_reset_clears_site_override() {
    const VK_F7: usize = 0x76;

    let _live_guard = lock_live_smoke();
    let dpr_a = Arc::new(Mutex::new(Vec::<f64>::new()));
    let mut server_a = start_zoom_probe_server("A", dpr_a.clone());
    let dpr_b = Arc::new(Mutex::new(Vec::<f64>::new()));
    let mut server_b = start_zoom_probe_server("B", dpr_b.clone());

    let url_a = server_a.url("/zoom");
    let origin_a = url_a.trim_end_matches("/zoom").to_string();
    let url_b = server_b.url("/zoom");

    let work_dir = SmokeWorkDir::new("page_zoom_cef");
    work_dir.write_profile(
        "settings.cfg",
        "shortcut.zoom_in = F7\nshortcut.zoom_out = F8\nshortcut.reset_zoom = F9\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{url_a}\tZoom A\n"),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();
    let base_dpr = wait_latest_dpr(&dpr_a, &mut session, |v| v > 0.5)
        .expect("expected initial devicePixelRatio report from Origin A");
    let deadline_hwnd = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline_hwnd {
        let gpui_hwnd = find_live_gpui_window_hwnd(pid);
        if !find_cef_widget_child_hwnd(gpui_hwnd).is_null() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    // 1. Zoom in on Origin A: 100% -> 110% -> 125% and verify persistence.
    press_zoom_until_ratio(&mut session, base_dpr, VK_F7, 0x0041_0001, 1.10, &dpr_a);
    press_zoom_until_ratio(&mut session, base_dpr, VK_F7, 0x0041_0001, 1.25, &dpr_a);
    let expected_rule_125 = format!("site_zoom\t{origin_a}\t125");
    let persist_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < persist_deadline
        && !work_dir
            .read_profile("permissions.cfg")
            .contains(&expected_rule_125)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        work_dir
            .read_profile("permissions.cfg")
            .contains(&expected_rule_125),
        "expected permissions.cfg to persist {expected_rule_125:?}, got:\n{}",
        work_dir.read_profile("permissions.cfg")
    );

    // 2. Zoom out, verify origin isolation, and reset zoom.
    verify_zoom_origin_isolation_and_reset(
        &work_dir,
        &mut session,
        &url_a,
        &url_b,
        base_dpr,
        &dpr_a,
        &dpr_b,
    );

    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(
        session.close_gracefully(gpui_hwnd, Duration::from_secs(10)),
        "vetra did not exit cleanly after zoom shortcut & reset smoke check"
    );
    let (stdout_1, stderr_1) = (session.stdout(), session.stderr());
    assert_no_fatal_logs("page zoom shortcuts & reset", &stdout_1, &stderr_1);

    // 3. Verify cross-restart persistence of `default_zoom` and `site_zoom`.
    verify_zoom_cross_restart_persistence(&origin_a, &url_a, &url_b, base_dpr, &dpr_a, &dpr_b);
    server_a.stop();
    server_b.stop();
}
