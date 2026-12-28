#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, client_dims,
    find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, lock_live_smoke, read_window_title,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::Arc;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::HWND;

#[cfg(all(feature = "cef", target_os = "windows"))]
#[derive(Default)]
struct MediaTabProbe {
    loaded: AtomicBool,
    playing: AtomicBool,
    rejected: AtomicBool,
    paused_after_play: AtomicBool,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[derive(Default)]
struct MediaProbes {
    home_loaded: Arc<AtomicBool>,
    restored: Arc<MediaTabProbe>,
    plain: Arc<MediaTabProbe>,
    blank: Arc<MediaTabProbe>,
    live_toggle: Arc<MediaTabProbe>,
    disabled: Arc<MediaTabProbe>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn build_media_page_html(title: &str, prefix: &str) -> Vec<u8> {
    format!(
        r"<!doctype html>
<html>
<head><title>{title}</title></head>
<body>
<script>
(function() {{
  fetch('/{prefix}-loaded');

  const canvas = document.createElement('canvas');
  canvas.width = 16;
  canvas.height = 16;
  const ctx2d = canvas.getContext('2d');
  ctx2d.fillStyle = 'rgb(40, 90, 170)';
  ctx2d.fillRect(0, 0, 16, 16);
  let tick = 0;
  setInterval(() => {{
    tick = (tick + 1) & 255;
    ctx2d.fillStyle = `rgb(${{tick}}, 90, 170)`;
    ctx2d.fillRect(0, 0, 16, 16);
  }}, 60);

  const video = document.createElement('video');
  video.muted = true;
  video.playsInline = true;
  video.srcObject = canvas.captureStream(15);
  document.body.appendChild(video);

  let startedOnce = false;
  video.addEventListener('playing', () => {{
    startedOnce = true;
    fetch('/{prefix}-playing');
  }});
  video.addEventListener('pause', () => {{
    if (startedOnce) {{
      fetch('/{prefix}-paused-after-play');
    }}
  }});

  const p = video.play();
  if (p && typeof p.then === 'function') {{
    p.then(
      () => {{
        if (!video.paused) {{
          startedOnce = true;
          fetch('/{prefix}-playing');
        }}
      }},
      () => {{
        fetch('/{prefix}-rejected');
      }}
    );
  }}
}})();
</script>
</body>
</html>"
    )
    .into_bytes()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn route_probe(path: &str, prefix: &str, probe: &MediaTabProbe) -> bool {
    let Some(suffix) = path.strip_prefix(&format!("/{prefix}-")) else {
        return false;
    };
    match suffix {
        "loaded" => probe.loaded.store(true, Ordering::Release),
        "playing" => probe.playing.store(true, Ordering::Release),
        "rejected" => probe.rejected.store(true, Ordering::Release),
        "paused-after-play" => probe.paused_after_play.store(true, Ordering::Release),
        _ => return false,
    }
    true
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl MediaProbes {
    fn start_server(&self) -> LocalHttpServer {
        let home_loaded = self.home_loaded.clone();
        let restored = self.restored.clone();
        let plain = self.plain.clone();
        let blank = self.blank.clone();
        let live_toggle = self.live_toggle.clone();
        let disabled = self.disabled.clone();

        LocalHttpServer::start(move |path| {
            if path == "/home" {
                home_loaded.store(true, Ordering::Release);
                return (
                    "200 OK",
                    "text/html; charset=utf-8",
                    b"<!doctype html><html><head><title>Media Links Hub</title>\
                      <style>html,body{margin:0;padding:0;height:100vh;}a{display:block;width:100vw;height:25vh;line-height:25vh;text-align:center;font-size:22px;}</style></head><body>\
                      <a id=\"l_plain\" href=\"/bg-plain\">Plain BG Video</a>\
                      <a id=\"l_blank\" href=\"/bg-blank\" target=\"_blank\">Blank BG Video</a>\
                      <a id=\"l_toggle\" href=\"/bg-live-toggle\">Live Toggle Video</a>\
                      <a id=\"l_disabled\" href=\"/bg-disabled\">Disabled Setting Video</a>\
                      </body></html>"
                        .to_vec(),
                );
            }
            let page = match path {
                "/restored-video" => Some(("Restored Video", "restored")),
                "/bg-plain" => Some(("Plain BG Video", "plain")),
                "/bg-blank" => Some(("Blank BG Video", "blank")),
                "/bg-live-toggle" => Some(("Live Toggle Video", "toggle")),
                "/bg-disabled" => Some(("Disabled Setting Video", "disabled")),
                _ => None,
            };
            if let Some((title, prefix)) = page {
                return (
                    "200 OK",
                    "text/html; charset=utf-8",
                    build_media_page_html(title, prefix),
                );
            }
            for (prefix, probe) in [
                ("restored", restored.as_ref()),
                ("plain", plain.as_ref()),
                ("blank", blank.as_ref()),
                ("toggle", live_toggle.as_ref()),
                ("disabled", disabled.as_ref()),
            ] {
                if route_probe(path, prefix, probe) {
                    return ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec());
                }
            }
            ("404 Not Found", "text/plain", b"not found".to_vec())
        })
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn middle_click_cef_point(hwnd: HWND, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MBUTTONDOWN, WM_MBUTTONUP};
    const MK_MBUTTON: usize = 0x0010;
    let lparam: isize = ((y as isize) << 16) | ((x as isize) & 0xFFFF);
    unsafe {
        let _ = PostMessageW(hwnd, WM_MBUTTONDOWN, MK_MBUTTON, lparam);
        let _ = PostMessageW(hwnd, WM_MBUTTONUP, 0, lparam);
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_flag_with_paint(main_hwnd: HWND, flag: &AtomicBool, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        crate::common::post_paint(main_hwnd);
        if flag.load(Ordering::Acquire) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    flag.load(Ordering::Acquire)
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_startup_restored_deferral(work_dir: &SmokeWorkDir, probes: &MediaProbes) {
    let deadline = Instant::now() + Duration::from_secs(14);
    while Instant::now() < deadline {
        if probes.home_loaded.load(Ordering::Acquire)
            && probes.restored.loaded.load(Ordering::Acquire)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        probes.home_loaded.load(Ordering::Acquire)
            && probes.restored.loaded.load(Ordering::Acquire),
        "expected both /home and startup-restored /restored-video to load\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );
    std::thread::sleep(Duration::from_millis(450));
    assert!(
        !probes.restored.playing.load(Ordering::Acquire)
            && !probes.restored.rejected.load(Ordering::Acquire),
        "startup-restored background tab must hold video paused (without rejecting play()) until activated (playing={}, rejected={})",
        probes.restored.playing.load(Ordering::Acquire),
        probes.restored.rejected.load(Ordering::Acquire),
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_middle_clicked_bg_tabs_deferred(
    main_hwnd: HWND,
    home_cef_hwnd: HWND,
    x: i32,
    ch: i32,
    probes: &MediaProbes,
) {
    middle_click_cef_point(home_cef_hwnd, x, ch / 8);
    std::thread::sleep(Duration::from_millis(120));
    middle_click_cef_point(home_cef_hwnd, x, (ch * 3) / 8);

    let bg_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < bg_deadline {
        crate::common::post_paint(main_hwnd);
        if probes.plain.loaded.load(Ordering::Acquire)
            && probes.blank.loaded.load(Ordering::Acquire)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        probes.plain.loaded.load(Ordering::Acquire) && probes.blank.loaded.load(Ordering::Acquire),
        "expected middle-clicked /bg-plain and /bg-blank tabs to load in background"
    );
    std::thread::sleep(Duration::from_millis(450));
    assert!(
        !probes.plain.playing.load(Ordering::Acquire)
            && !probes.plain.rejected.load(Ordering::Acquire)
            && !probes.blank.playing.load(Ordering::Acquire)
            && !probes.blank.rejected.load(Ordering::Acquire),
        "middle-clicked background tabs must defer video without rejecting play() (plain_playing={}, plain_rej={}, blank_playing={}, blank_rej={})",
        probes.plain.playing.load(Ordering::Acquire),
        probes.plain.rejected.load(Ordering::Acquire),
        probes.blank.playing.load(Ordering::Acquire),
        probes.blank.rejected.load(Ordering::Acquire),
    );
    assert_eq!(
        read_window_title(main_hwnd),
        "Media Links Hub • Vetra",
        "source tab must remain active after middle-clicking background video links"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_activation_starts_deferred_media(
    work_dir: &SmokeWorkDir,
    main_hwnd: HWND,
    probes: &MediaProbes,
) {
    let mut prev_title = read_window_title(main_hwnd);
    for (step_idx, tab_idx) in [1usize, 2, 3].into_iter().enumerate() {
        let marker = format!("activate-step-{step_idx}");
        work_dir.write_profile(
            "init.js",
            format!("vetra.tabs.activate({tab_idx});\nvetra.log('{marker}');\n"),
        );
        let step_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < step_deadline {
            crate::common::post_paint(main_hwnd);
            if !work_dir.read_profile("vetra.log").contains(&marker) {
                std::thread::sleep(Duration::from_millis(40));
                continue;
            }
            let title = read_window_title(main_hwnd);
            if title == prev_title {
                std::thread::sleep(Duration::from_millis(40));
                continue;
            }
            let matched_started = (title.starts_with("Blank BG Video")
                && probes.blank.playing.load(Ordering::Acquire))
                || (title.starts_with("Plain BG Video")
                    && probes.plain.playing.load(Ordering::Acquire))
                || (title.starts_with("Restored Video")
                    && probes.restored.playing.load(Ordering::Acquire));
            if matched_started {
                prev_title = title;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    assert!(
        probes.restored.playing.load(Ordering::Acquire)
            && probes.plain.playing.load(Ordering::Acquire)
            && probes.blank.playing.load(Ordering::Acquire),
        "switching to each deferred tab must automatically start video (restored={}, plain={}, blank={})",
        probes.restored.playing.load(Ordering::Acquire),
        probes.plain.playing.load(Ordering::Acquire),
        probes.blank.playing.load(Ordering::Acquire),
    );

    // Switch back to Tab 0 (/home): already-visited tabs must keep playing in the background!
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log('back-to-home');\n",
    );
    let back_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < back_deadline {
        crate::common::post_paint(main_hwnd);
        if read_window_title(main_hwnd) == "Media Links Hub • Vetra" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !probes.restored.paused_after_play.load(Ordering::Acquire)
            && !probes.plain.paused_after_play.load(Ordering::Acquire)
            && !probes.blank.paused_after_play.load(Ordering::Acquire),
        "switching away from an already-opened playing tab must not pause its playback"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_live_toggle_releases_deferred_media(
    work_dir: &SmokeWorkDir,
    main_hwnd: HWND,
    x: i32,
    ch: i32,
    probes: &MediaProbes,
) {
    let home_cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(!home_cef_hwnd.is_null(), "expected /home CEF child HWND");
    middle_click_cef_point(home_cef_hwnd, x, (ch * 5) / 8);

    assert!(wait_flag_with_paint(
        main_hwnd,
        &probes.live_toggle.loaded,
        Duration::from_secs(8)
    ));
    std::thread::sleep(Duration::from_millis(350));
    assert!(
        !probes.live_toggle.playing.load(Ordering::Acquire),
        "expected /bg-live-toggle to stay paused while setting is still enabled"
    );

    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\ndefer_background_tab_media = false\n",
    );
    assert!(
        wait_flag_with_paint(
            main_hwnd,
            &probes.live_toggle.playing,
            Duration::from_secs(8)
        ),
        "disabling defer_background_tab_media must immediately release waiting background media"
    );

    middle_click_cef_point(home_cef_hwnd, x, (ch * 7) / 8);
    assert!(
        wait_flag_with_paint(main_hwnd, &probes.disabled.playing, Duration::from_secs(8)),
        "new background tab opened while defer_background_tab_media = false must play immediately"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn background_tab_defers_media_until_first_activated_and_startup_restored_with_cef() {
    let _live_guard = lock_live_smoke();
    let probes = MediaProbes::default();
    let mut server = probes.start_server();

    let home_url = server.url("/home");
    let restored_url = server.url("/restored-video");

    let work_dir = SmokeWorkDir::new("cef-defer-bg-tab-media");
    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!(
            "active_index = 0\ntab = 0\t{home_url}\tMedia Links Hub\ntab = 0\t{restored_url}\tRestored Video\n"
        ),
    );

    let mut session = VetraSession::spawn(&work_dir, "cef");
    let pid = session.pid();

    // 1. Startup restore: Tab 0 (/home) is active, Tab 1 (/restored-video) loads in the background.
    verify_startup_restored_deferral(&work_dir, &probes);

    let main_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!main_hwnd.is_null(), "expected main GPUI HWND");
    let home_cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(
        !home_cef_hwnd.is_null(),
        "expected visible CEF child HWND for /home"
    );

    let (cw, ch) = client_dims(home_cef_hwnd);
    let x = cw.max(80) / 2;
    let ch = ch.max(80);

    // 2. Middle-click plain and target=_blank links -> both stay deferred in background.
    verify_middle_clicked_bg_tabs_deferred(main_hwnd, home_cef_hwnd, x, ch, &probes);

    // 3. Switching to each deferred tab starts playback; switching away keeps it playing.
    verify_activation_starts_deferred_media(&work_dir, main_hwnd, &probes);

    // 4. Live-toggling `defer_background_tab_media = false` releases waiting & new background tabs.
    verify_live_toggle_releases_deferred_media(&work_dir, main_hwnd, x, ch, &probes);

    let clean = session.close_gracefully(main_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();
    let log = work_dir.read_profile("vetra.log");
    server.stop();

    assert_no_fatal_logs("cef-defer-bg-tab-media", &stdout, &stderr);
    assert!(
        clean,
        "expected clean exit after background media deferral smoke test\nLOG:\n{log}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
}
