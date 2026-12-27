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

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn page_zoom_shortcuts_remember_per_site_isolate_origins_and_reset_clears_site_override() {
    let _live_guard = lock_live_smoke();

    let make_zoom_page = |tag: &'static str| -> Vec<u8> {
        format!(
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
        .into_bytes()
    };

    let dpr_a = Arc::new(Mutex::new(Vec::<f64>::new()));
    let dpr_a_srv = dpr_a.clone();
    let page_a = make_zoom_page("A");
    let mut server_a = LocalHttpServer::start(move |path| {
        if let Some(val) = path.strip_prefix("/zoom-dpr?dpr=") {
            if let Ok(parsed) = val.parse::<f64>() {
                dpr_a_srv.lock().expect("dpr_a lock").push(parsed);
            }
            return ("200 OK", "text/plain", b"ok".to_vec());
        }
        match path {
            "/zoom" => ("200 OK", "text/html; charset=utf-8", page_a.clone()),
            _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
        }
    });

    let dpr_b = Arc::new(Mutex::new(Vec::<f64>::new()));
    let dpr_b_srv = dpr_b.clone();
    let page_b = make_zoom_page("B");
    let mut server_b = LocalHttpServer::start(move |path| {
        if let Some(val) = path.strip_prefix("/zoom-dpr?dpr=") {
            if let Ok(parsed) = val.parse::<f64>() {
                dpr_b_srv.lock().expect("dpr_b lock").push(parsed);
            }
            return ("200 OK", "text/plain", b"ok".to_vec());
        }
        match path {
            "/zoom" => ("200 OK", "text/html; charset=utf-8", page_b.clone()),
            _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
        }
    });

    let url_a = server_a.url("/zoom");
    let origin_a = url_a.trim_end_matches("/zoom").to_string();
    let url_b = server_b.url("/zoom");

    let work_dir = SmokeWorkDir::new("page_zoom_cef");
    // Customize zoom shortcuts to single function keys so PostMessageW exercises the full
    // CEF -> ShortcutAction::{ZoomIn, ZoomOut, ResetZoom} -> SitePermissions -> SetZoomLevel pipeline
    // without touching global desktop Ctrl modifier state.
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

    let wait_latest_dpr =
        |slot: &Arc<Mutex<Vec<f64>>>, session: &mut VetraSession, pred: &dyn Fn(f64) -> bool| {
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
        };

    // Wait for initial 100% load on Origin A and live CEF child HWND.
    let base_dpr = wait_latest_dpr(&dpr_a, &mut session, &|v| v > 0.5)
        .expect("expected initial devicePixelRatio report from Origin A");
    let deadline_hwnd = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline_hwnd {
        let gpui_hwnd = find_live_gpui_window_hwnd(pid);
        if !find_cef_widget_child_hwnd(gpui_hwnd).is_null() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    const VK_F7: usize = 0x76;
    const VK_F8: usize = 0x77;
    const VK_F9: usize = 0x78;

    let press_until_ratio = |vk: usize,
                             scan: usize,
                             target_ratio: f64,
                             slot: &Arc<Mutex<Vec<f64>>>,
                             session: &mut VetraSession| {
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
    };

    // 1. Zoom in on Origin A: 100% -> 110%, then 110% -> 125%.
    press_until_ratio(VK_F7, 0x0041_0001, 1.10, &dpr_a, &mut session);
    press_until_ratio(VK_F7, 0x0041_0001, 1.25, &dpr_a, &mut session);

    // Wait briefly for background permissions.cfg write and verify site_zoom 125 is persisted.
    let persist_deadline = Instant::now() + Duration::from_secs(4);
    let expected_rule_125 = format!("site_zoom\t{origin_a}\t125");
    while Instant::now() < persist_deadline {
        if work_dir
            .read_profile("permissions.cfg")
            .contains(&expected_rule_125)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        work_dir
            .read_profile("permissions.cfg")
            .contains(&expected_rule_125),
        "expected permissions.cfg to persist {expected_rule_125:?}, got:\n{}",
        work_dir.read_profile("permissions.cfg")
    );

    // 2. Zoom out once on Origin A: 125% -> 110%.
    press_until_ratio(VK_F8, 0x0042_0001, 1.10, &dpr_a, &mut session);

    // 3. Navigate to Origin B (different localhost port) -> must render at default 100%, not 110%!
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{url_b}\");\nvetra.log(\"smoke-zoom-nav-b\");\n"),
    );
    let b_dpr = wait_latest_dpr(&dpr_b, &mut session, &|v| {
        ((v / base_dpr) - 1.00).abs() <= 0.03
    });
    assert!(
        b_dpr.is_some(),
        "Origin B should render at default 100% zoom (base_dpr={base_dpr:.4}, samples={:?})",
        dpr_b.lock().expect("dpr_b lock")
    );

    // 4. Navigate back to Origin A -> must automatically restore remembered 110% zoom!
    dpr_a.lock().expect("dpr_a lock").clear();
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{url_a}\");\nvetra.log(\"smoke-zoom-nav-a-again\");\n"),
    );
    let restored_a = wait_latest_dpr(&dpr_a, &mut session, &|v| {
        ((v / base_dpr) - 1.10).abs() <= 0.03
    });
    assert!(
        restored_a.is_some(),
        "Origin A should restore saved 110% zoom after navigating back, samples={:?}",
        dpr_a.lock().expect("dpr_a lock")
    );

    // 5. Press Reset Zoom (F9 / Ctrl+0) on Origin A -> resets live zoom to 100% AND removes
    //    the custom site_zoom entry from permissions.cfg!
    press_until_ratio(VK_F9, 0x0043_0001, 1.00, &dpr_a, &mut session);
    let clear_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < clear_deadline {
        if !work_dir
            .read_profile("permissions.cfg")
            .contains(&format!("site_zoom\t{origin_a}\t"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !work_dir
            .read_profile("permissions.cfg")
            .contains(&format!("site_zoom\t{origin_a}\t")),
        "expected reset_zoom (Ctrl+0) to remove custom site_zoom rule from permissions.cfg, got:\n{}",
        work_dir.read_profile("permissions.cfg")
    );

    let gpui_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(
        session.close_gracefully(gpui_hwnd, Duration::from_secs(10)),
        "vetra did not exit cleanly after zoom shortcut & reset smoke check"
    );
    let stdout_1 = session.stdout();
    let stderr_1 = session.stderr();
    assert_no_fatal_logs("page zoom shortcuts & reset", &stdout_1, &stderr_1);

    // 6. Verify cross-restart persistence of both `default_zoom` and `site_zoom` from permissions.cfg:
    //    Origin A overridden to 150%, global default_zoom set to 125% (applied to Origin B).
    dpr_a.lock().expect("dpr_a lock").clear();
    dpr_b.lock().expect("dpr_b lock").clear();
    let work_dir_restart = SmokeWorkDir::new("page_zoom_restart");
    work_dir_restart.write_profile(
        "permissions.cfg",
        format!("# Vetra site permissions\ndefault_zoom\t125\nsite_zoom\t{origin_a}\t150\n"),
    );
    work_dir_restart.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{url_a}\tZoom A\n"),
    );

    let mut session_restart = VetraSession::spawn(&work_dir_restart, "cef");
    let restart_a = wait_latest_dpr(&dpr_a, &mut session_restart, &|v| {
        ((v / base_dpr) - 1.50).abs() <= 0.03
    });
    assert!(
        restart_a.is_some(),
        "Expected Origin A to launch at persisted site_zoom 150%, samples={:?}\nSTDOUT:\n{}",
        dpr_a.lock().expect("dpr_a lock"),
        session_restart.stdout()
    );

    work_dir_restart.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{url_b}\");\nvetra.log(\"smoke-zoom-restart-b\");\n"),
    );
    let restart_b = wait_latest_dpr(&dpr_b, &mut session_restart, &|v| {
        ((v / base_dpr) - 1.25).abs() <= 0.03
    });
    assert!(
        restart_b.is_some(),
        "Expected Origin B to inherit persisted default_zoom 125%, samples={:?}\nSTDOUT:\n{}",
        dpr_b.lock().expect("dpr_b lock"),
        session_restart.stdout()
    );

    let hwnd_restart = find_live_gpui_window_hwnd(session_restart.pid());
    assert!(
        session_restart.close_gracefully(hwnd_restart, Duration::from_secs(10)),
        "vetra did not exit cleanly after cross-restart zoom check"
    );
    let stdout_2 = session_restart.stdout();
    let stderr_2 = session_restart.stderr();
    server_a.stop();
    server_b.stop();
    assert_no_fatal_logs("page zoom cross-restart", &stdout_2, &stderr_2);
}
