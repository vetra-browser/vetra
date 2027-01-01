#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_and_wait_window_title,
    client_dims, find_all_gpui_window_hwnds, find_live_gpui_window_hwnd, lock_live_smoke,
    post_left_click, pump_window_paint, read_window_title, wait_gpui_hwnd,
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
#[derive(Default)]
struct SearchFavCounters {
    fav: Arc<AtomicUsize>,
    custom_fav: Arc<AtomicUsize>,
    custom_search: Arc<AtomicUsize>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl SearchFavCounters {
    fn start_server(&self) -> LocalHttpServer {
        let fav_hits = self.fav.clone();
        let custom_fav_hits = self.custom_fav.clone();
        let custom_search_hits = self.custom_search.clone();

        LocalHttpServer::start(move |path| {
            if path.starts_with("/favicons/") {
                if path == "/favicons/custom-1.ico" {
                    custom_fav_hits.fetch_add(1, Ordering::AcqRel);
                } else {
                    fav_hits.fetch_add(1, Ordering::AcqRel);
                }
                if path == "/favicons/brave.ico" {
                    return (
                        "404 Not Found",
                        "text/html; charset=utf-8",
                        b"<!DOCTYPE html><html><body>404 Not Found</body></html>".to_vec(),
                    );
                }
                return (
                    "200 OK",
                    "image/svg+xml",
                    br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="#2563eb"/></svg>"##.to_vec(),
                );
            }
            if path.starts_with("/custom-search?q=") {
                if path == "/custom-search?q=hello+world" {
                    custom_search_hits.fetch_add(1, Ordering::AcqRel);
                }
                return (
                    "200 OK",
                    "text/html; charset=utf-8",
                    b"<!DOCTYPE html><html><head><title>Custom Search Hit</title></head><body>ok</body></html>"
                        .to_vec(),
                );
            }
            (
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"not found".to_vec(),
            )
        })
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_set_ddg_default(
    work_dir: &SmokeWorkDir,
    hwnd: HWND,
    card_left: f32,
    card_right: f32,
    scale: f32,
) {
    let list_row_x = vetra_core::num::f32_to_i32(((card_left + 200.0) * scale).round());
    let ddg_row_y = vetra_core::num::f32_to_i32((340.0_f32 * scale).round());
    pump_window_paint(hwnd);
    post_left_click(hwnd, list_row_x, ddg_row_y);
    std::thread::sleep(Duration::from_millis(80));
    pump_window_paint(hwnd);

    let set_default_x = vetra_core::num::f32_to_i32(((card_right - 65.0) * scale).round());
    let set_default_y = vetra_core::num::f32_to_i32((567.0_f32 * scale).round());
    post_left_click(hwnd, set_default_x, set_default_y);

    let mut switched = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if work_dir
            .read_profile("settings.cfg")
            .contains("search_engine = duckduckgo")
        {
            switched = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        switched,
        "expected clicking Set as default for DuckDuckGo to persist search_engine = duckduckgo\nsettings.cfg:\n{}",
        work_dir.read_profile("settings.cfg")
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_delete_ddg_confirmation_modal(
    work_dir: &SmokeWorkDir,
    pid: u32,
    hwnd: HWND,
    card_left: f32,
    scale: f32,
) {
    let delete_x = vetra_core::num::f32_to_i32(((card_left + 54.0) * scale).round());
    let delete_y = vetra_core::num::f32_to_i32((788.0_f32 * scale).round());
    let cancel_x = vetra_core::num::f32_to_i32((290.0_f32 * scale).round());
    let confirm_x = vetra_core::num::f32_to_i32((368.0_f32 * scale).round());
    let footer_y = vetra_core::num::f32_to_i32((138.0_f32 * scale).round());

    let wait_modal = || {
        let dl = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < dl {
            pump_window_paint(hwnd);
            if let Some(m) = find_all_gpui_window_hwnds(pid)
                .into_iter()
                .find(|&h| h != hwnd)
            {
                return Some(m);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        None
    };

    pump_window_paint(hwnd);
    post_left_click(hwnd, delete_x, delete_y);
    let m_hwnd = wait_modal().expect("expected delete confirmation modal");
    assert!(
        work_dir
            .read_profile("settings.cfg")
            .contains("search_engine = duckduckgo")
    );

    std::thread::sleep(Duration::from_millis(120));
    pump_window_paint(m_hwnd);
    post_left_click(m_hwnd, cancel_x, footer_y);
    let mut cancelled = false;
    let dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if find_all_gpui_window_hwnds(pid).len() == 1 {
            cancelled = work_dir
                .read_profile("settings.cfg")
                .contains("search_engine = duckduckgo");
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        cancelled,
        "expected Cancel on delete modal to keep DuckDuckGo intact"
    );

    pump_window_paint(hwnd);
    post_left_click(hwnd, delete_x, delete_y);
    let confirm_modal = wait_modal().expect("expected delete confirmation modal to reopen");
    std::thread::sleep(Duration::from_millis(120));
    pump_window_paint(confirm_modal);
    post_left_click(confirm_modal, confirm_x, footer_y);
    let mut confirmed = false;
    let dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        let raw_cfg = work_dir.read_profile("settings.cfg");
        if find_all_gpui_window_hwnds(pid).len() == 1
            && raw_cfg.contains("search_engine = google")
            && !raw_cfg.contains("search_engine.item = duckduckgo |")
        {
            confirmed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        confirmed,
        "expected confirming Delete to remove DuckDuckGo and fall back to Google"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_custom_search_favicon_and_keyword(
    work_dir: &SmokeWorkDir,
    hwnd: HWND,
    custom_search_base: &str,
    counters: &SearchFavCounters,
) -> String {
    let mut cfg = vetra_core::AppSettings::parse(&work_dir.read_profile("settings.cfg"));
    let custom_url_template = format!("{custom_search_base}=%s");
    let custom_origin = format!(
        "{}/",
        vetra_core::url_origin_key(&custom_url_template).unwrap()
    );
    cfg.search_engines
        .add_custom(
            &vetra_core::SearchEngineDraft {
                name: "Local Search".to_string(),
                keyword: "loc".to_string(),
                url_template: custom_url_template,
            },
            vetra_core::Language::English,
        )
        .expect("add custom search engine");
    work_dir.write_profile("settings.cfg", cfg.serialize());

    let mut fetched_custom = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if counters.custom_fav.load(Ordering::Acquire) >= 1 {
            fetched_custom = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        fetched_custom,
        "expected standalone CEF favicon fetch for custom added search engine (custom_fav_hits={})",
        counters.custom_fav.load(Ordering::Acquire)
    );

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"loc hello world\");\nvetra.log(\"smoke-custom-kw-opened\");\n",
    );
    let mut custom_kw_navigated = false;
    let dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if counters.custom_search.load(Ordering::Acquire) >= 1
            && read_window_title(hwnd) == "Custom Search Hit • Vetra"
        {
            custom_kw_navigated = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    work_dir.write_profile("init.js", "// clean exit\n");
    assert!(
        custom_kw_navigated,
        "expected keyword search `loc hello world` to expand %s and load custom search engine in CEF (hits={})",
        counters.custom_search.load(Ordering::Acquire)
    );
    custom_origin
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn search_settings_fetches_standalone_favicons_and_switches_search_engine_in_cef() {
    let _live_guard = lock_live_smoke();
    let counters = SearchFavCounters::default();
    let mut server = counters.start_server();

    let work_dir = SmokeWorkDir::new("search-settings-favicons");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nauto_hide_tabs = false\n",
    );
    let fav_base = server.url("/favicons");

    let mut session = VetraSession::spawn_with(
        &work_dir,
        "cef",
        "1",
        &[],
        &[
            ("VETRA_LOG", "debug"),
            ("VETRA_TEST_SEARCH_FAVICON_BASE_URL", fav_base.as_str()),
        ],
    );
    let hwnd = wait_gpui_hwnd(&mut session, Duration::from_secs(12), "vetra");
    assert!(!hwnd.is_null(), "expected GPUI HWND");

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-settings-ready\");\n",
    );
    let mut opened_settings = false;
    let dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if session.stdout().contains("smoke-settings-ready")
            && read_window_title(hwnd) == "Settings \u{2014} General • Vetra"
        {
            opened_settings = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(opened_settings, "expected vetra://settings tab to open");

    let (cw, _ch) = client_dims(hwnd);
    let wr = crate::common::window_rect(hwnd);
    let scale = (vetra_core::num::i32_to_f32(wr.right - wr.left) / 1280.0).clamp(0.75, 3.0);
    let logical_cw = vetra_core::num::i32_to_f32(cw) / scale;
    let card_left = 236.0 + ((logical_cw - 236.0 - 15.0) - 760.0).max(0.0) * 0.5 + 36.0;
    let card_right = card_left + 688.0;

    pump_window_paint(hwnd);
    post_left_click(
        hwnd,
        vetra_core::num::f32_to_i32((118.0_f32 * scale).round()),
        vetra_core::num::f32_to_i32((266.0_f32 * scale).round()),
    );

    let mut fetched_favicons = false;
    let dl = Instant::now() + Duration::from_secs(8);
    while Instant::now() < dl {
        pump_window_paint(hwnd);
        if counters.fav.load(Ordering::Acquire) >= 7
            && session.stdout().contains("Cached standalone site favicon")
        {
            fetched_favicons = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        fetched_favicons,
        "expected standalone CEF favicon fetches for all 7 search engines (hits={})\nSTDOUT:\n{}",
        counters.fav.load(Ordering::Acquire),
        session.stdout()
    );

    verify_set_ddg_default(&work_dir, hwnd, card_left, card_right, scale);
    verify_delete_ddg_confirmation_modal(&work_dir, session.pid(), hwnd, card_left, scale);
    let custom_origin = verify_custom_search_favicon_and_keyword(
        &work_dir,
        hwnd,
        &server.url("/custom-search?q"),
        &counters,
    );

    let clean_close = session.close_gracefully(hwnd, Duration::from_secs(6));
    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();
    assert!(
        clean_close,
        "expected clean close after standalone CEF favicon fetches\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );

    let fav_cache =
        vetra_core::FaviconCache::load_from_file(&work_dir.profile_dir().join("favicons.cache"));
    assert!(
        fav_cache.get("https://www.google.com/").is_some()
            && fav_cache.get("https://duckduckgo.com/").is_some()
            && fav_cache.get(&custom_origin).is_some(),
        "expected valid built-in and custom standalone favicons to persist in favicons.cache"
    );
    assert!(
        fav_cache.get("https://search.brave.com/").is_none(),
        "expected 404 HTML favicon response to be rejected without polluting favicons.cache"
    );
    assert_no_fatal_logs(
        "search settings standalone favicon smoke test",
        &stdout,
        &stderr,
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_settings_paths_launch2_restore(work_dir: &SmokeWorkDir, back_xy: (i32, i32)) {
    let mut session2 = VetraSession::spawn(work_dir, "cef");
    let mut hwnd2 = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        assert!(
            session2.is_running(),
            "vetra exited prematurely on Launch 2"
        );
        if session2.stdout().contains("GPUI window opened") {
            let candidate = find_live_gpui_window_hwnd(session2.pid());
            if !candidate.is_null() {
                pump_window_paint(candidate);
                if read_window_title(candidate) == "Настройки \u{2014} Вкладки • Vetra"
                {
                    hwnd2 = candidate;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        !hwnd2.is_null(),
        "expected Launch 2 to restore directly into 'Настройки — Вкладки'\nsession.cfg:\n{}",
        work_dir.read_profile("session.cfg")
    );
    let back_after_restart = click_and_wait_window_title(
        hwnd2,
        back_xy,
        "Настройки \u{2014} Общие • Vetra",
        Duration::from_secs(5),
    );
    let closed2 = session2.close_gracefully(hwnd2, Duration::from_secs(6));
    let (stdout2, stderr2) = session2.finish_and_read_logs();
    assert!(
        back_after_restart,
        "expected Back button after restart to step back from `/tabs` to `/general`\nSTDOUT:\n{stdout2}"
    );
    assert!(
        closed2,
        "expected clean close on Launch 2\nSTDOUT:\n{stdout2}\nSTDERR:\n{stderr2}"
    );
    assert_no_fatal_logs("settings section paths Launch 2", &stdout2, &stderr2);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn settings_section_paths_step_back_forward_open_in_new_tab_and_restore_on_restart() {
    let _live_guard = lock_live_smoke();
    let work_dir = SmokeWorkDir::new("settings-section-paths");
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nauto_hide_tabs = false\nrestore_previous_tabs = true\nhide_back_when_empty = false\nhide_forward_when_empty = false\n",
    );
    let mut session1 = VetraSession::spawn(&work_dir, "cef");
    let hwnd1 = wait_gpui_hwnd(&mut session1, Duration::from_secs(12), "Launch 1");
    assert!(!hwnd1.is_null(), "expected GPUI window on Launch 1");

    work_dir.write_profile(
        "init.js",
        "vetra.tabs.open(\"vetra://settings\");\nvetra.log(\"smoke-settings-paths-ready\");\n",
    );
    let mut opened_settings = false;
    let dl = Instant::now() + Duration::from_secs(6);
    while Instant::now() < dl {
        pump_window_paint(hwnd1);
        if session1.stdout().contains("smoke-settings-paths-ready")
            && read_window_title(hwnd1) == "Настройки \u{2014} Общие • Vetra"
        {
            opened_settings = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        opened_settings,
        "expected Settings — General window on Launch 1"
    );
    work_dir.write_profile("init.js", "// idle\n");

    let wr = crate::common::window_rect(hwnd1);
    let scale = (vetra_core::num::i32_to_f32(wr.right - wr.left) / 1280.0).clamp(0.75, 3.0);
    let px_s = |v: f32| vetra_core::num::f32_to_i32((v * scale).round());
    let (sidebar_x, general_nav_y, tabs_nav_y, sites_nav_y, url_bar_y) = (
        px_s(118.0),
        px_s(224.0),
        px_s(350.0),
        px_s(392.0),
        px_s(58.0),
    );
    let back_xy = (px_s(25.0), url_bar_y);
    let forward_xy = (px_s(65.0), url_bar_y);

    for (xy, title, msg) in [
        (
            (sidebar_x, tabs_nav_y),
            "Настройки \u{2014} Вкладки • Vetra",
            "clicking 'Вкладки'",
        ),
        (
            (sidebar_x, general_nav_y),
            "Настройки \u{2014} Общие • Vetra",
            "clicking 'Общие'",
        ),
        (
            (sidebar_x, tabs_nav_y),
            "Настройки \u{2014} Вкладки • Vetra",
            "clicking 'Вкладки' again",
        ),
        (back_xy, "Настройки \u{2014} Общие • Vetra", "clicking Back"),
        (
            forward_xy,
            "Настройки \u{2014} Вкладки • Vetra",
            "clicking Forward",
        ),
    ] {
        assert!(
            click_and_wait_window_title(hwnd1, xy, title, Duration::from_secs(5)),
            "expected {msg} to reach {title}"
        );
    }

    // Middle-click "Сайты" in sidebar -> opens background tab at `vetra://settings/sites`.
    pump_window_paint(hwnd1);
    crate::common::post_middle_click(hwnd1, sidebar_x, sites_nav_y);
    let mut middle_opened_sites = false;
    let dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < dl {
        pump_window_paint(hwnd1);
        let raw_sess = work_dir.read_profile("session.cfg");
        if raw_sess.contains("vetra://settings/sites")
            && raw_sess.contains("vetra://settings/tabs")
            && read_window_title(hwnd1) == "Настройки \u{2014} Вкладки • Vetra"
        {
            middle_opened_sites = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let closed1 = session1.close_gracefully(hwnd1, Duration::from_secs(6));
    let (stdout1, stderr1) = session1.finish_and_read_logs();
    assert!(
        closed1,
        "expected clean close on Launch 1\nSTDOUT:\n{stdout1}\nSTDERR:\n{stderr1}"
    );
    assert!(
        middle_opened_sites,
        "expected middle-clicking 'Сайты' in sidebar to open background vetra://settings/sites tab\nsession.cfg:\n{}",
        work_dir.read_profile("session.cfg")
    );
    assert_no_fatal_logs("settings section paths Launch 1", &stdout1, &stderr1);

    verify_settings_paths_launch2_restore(&work_dir, back_xy);
}
