#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn background_tab_defers_media_until_first_activated_and_startup_restored_with_cef() {
    use crate::common::{
        LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, client_dims,
        find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, lock_live_smoke, read_window_title,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_PAINT,
    };

    const MK_MBUTTON: usize = 0x0010;

    #[derive(Default)]
    struct MediaTabProbe {
        loaded: AtomicBool,
        playing: AtomicBool,
        rejected: AtomicBool,
        paused_after_play: AtomicBool,
    }

    fn build_media_page_html(title: &str, prefix: &str) -> Vec<u8> {
        format!(
            r#"<!doctype html>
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
</html>"#
        )
        .into_bytes()
    }

    fn route_probe(path: &str, prefix: &str, probe: &MediaTabProbe) -> bool {
        if let Some(suffix) = path.strip_prefix(&format!("/{prefix}-")) {
            match suffix {
                "loaded" => probe.loaded.store(true, Ordering::Release),
                "playing" => probe.playing.store(true, Ordering::Release),
                "rejected" => probe.rejected.store(true, Ordering::Release),
                "paused-after-play" => probe.paused_after_play.store(true, Ordering::Release),
                _ => return false,
            }
            true
        } else {
            false
        }
    }

    let _live_guard = lock_live_smoke();

    let home_loaded = Arc::new(AtomicBool::new(false));
    let home_loaded_srv = home_loaded.clone();

    let restored_probe = Arc::new(MediaTabProbe::default());
    let restored_srv = restored_probe.clone();
    let plain_probe = Arc::new(MediaTabProbe::default());
    let plain_srv = plain_probe.clone();
    let blank_probe = Arc::new(MediaTabProbe::default());
    let blank_srv = blank_probe.clone();
    let live_toggle_probe = Arc::new(MediaTabProbe::default());
    let live_toggle_srv = live_toggle_probe.clone();
    let disabled_probe = Arc::new(MediaTabProbe::default());
    let disabled_srv = disabled_probe.clone();

    let mut server = LocalHttpServer::start(move |path| {
        if path == "/home" {
            home_loaded_srv.store(true, Ordering::Release);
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
        if path == "/restored-video" {
            return (
                "200 OK",
                "text/html; charset=utf-8",
                build_media_page_html("Restored Video", "restored"),
            );
        }
        if path == "/bg-plain" {
            return (
                "200 OK",
                "text/html; charset=utf-8",
                build_media_page_html("Plain BG Video", "plain"),
            );
        }
        if path == "/bg-blank" {
            return (
                "200 OK",
                "text/html; charset=utf-8",
                build_media_page_html("Blank BG Video", "blank"),
            );
        }
        if path == "/bg-live-toggle" {
            return (
                "200 OK",
                "text/html; charset=utf-8",
                build_media_page_html("Live Toggle Video", "toggle"),
            );
        }
        if path == "/bg-disabled" {
            return (
                "200 OK",
                "text/html; charset=utf-8",
                build_media_page_html("Disabled Setting Video", "disabled"),
            );
        }
        for (prefix, probe) in [
            ("restored", restored_srv.as_ref()),
            ("plain", plain_srv.as_ref()),
            ("blank", blank_srv.as_ref()),
            ("toggle", live_toggle_srv.as_ref()),
            ("disabled", disabled_srv.as_ref()),
        ] {
            if route_probe(path, prefix, probe) {
                return ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec());
            }
        }
        ("404 Not Found", "text/plain", b"not found".to_vec())
    });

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
    //    Tab 1 must load its DOM/JS without starting video or Web Audio playback in the background.
    let deadline = Instant::now() + Duration::from_secs(14);
    while Instant::now() < deadline {
        if home_loaded.load(Ordering::Acquire) && restored_probe.loaded.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        home_loaded.load(Ordering::Acquire) && restored_probe.loaded.load(Ordering::Acquire),
        "expected both /home and startup-restored /restored-video to load\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );
    std::thread::sleep(Duration::from_millis(450));
    assert!(
        !restored_probe.playing.load(Ordering::Acquire)
            && !restored_probe.rejected.load(Ordering::Acquire),
        "startup-restored background tab must hold video paused (without rejecting play()) until activated (playing={}, rejected={})",
        restored_probe.playing.load(Ordering::Acquire),
        restored_probe.rejected.load(Ordering::Acquire),
    );

    let main_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!main_hwnd.is_null(), "expected main GPUI HWND");
    let home_cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(
        !home_cef_hwnd.is_null(),
        "expected visible CEF child HWND for /home"
    );

    let (cw, ch) = client_dims(home_cef_hwnd);
    let cw = cw.max(80);
    let ch = ch.max(80);
    let x = cw / 2;

    let middle_click_at = |hwnd, y: i32| {
        let lparam: isize = ((y as isize) << 16) | ((x as isize) & 0xFFFF);
        unsafe {
            let _ = PostMessageW(hwnd, WM_MBUTTONDOWN, MK_MBUTTON, lparam);
            let _ = PostMessageW(hwnd, WM_MBUTTONUP, 0, lparam);
        }
    };

    // 2. Middle-click both plain `<a href="/bg-plain">` (row 0: y = ch/8) and
    //    `<a href="/bg-blank" target="_blank">` (row 1: y = 3*ch/8).
    //    Note: child tabs insert immediately after the active source tab (index 0).
    middle_click_at(home_cef_hwnd, ch / 8);
    std::thread::sleep(Duration::from_millis(120));
    middle_click_at(home_cef_hwnd, (ch * 3) / 8);

    let bg_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < bg_deadline {
        unsafe {
            let _ = PostMessageW(main_hwnd, WM_PAINT, 0, 0);
        }
        if plain_probe.loaded.load(Ordering::Acquire) && blank_probe.loaded.load(Ordering::Acquire)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        plain_probe.loaded.load(Ordering::Acquire) && blank_probe.loaded.load(Ordering::Acquire),
        "expected middle-clicked /bg-plain and /bg-blank tabs to load in background"
    );
    std::thread::sleep(Duration::from_millis(450));
    assert!(
        !plain_probe.playing.load(Ordering::Acquire)
            && !plain_probe.rejected.load(Ordering::Acquire)
            && !blank_probe.playing.load(Ordering::Acquire)
            && !blank_probe.rejected.load(Ordering::Acquire),
        "middle-clicked background tabs must defer video without rejecting play() (plain_playing={}, plain_rej={}, blank_playing={}, blank_rej={})",
        plain_probe.playing.load(Ordering::Acquire),
        plain_probe.rejected.load(Ordering::Acquire),
        blank_probe.playing.load(Ordering::Acquire),
        blank_probe.rejected.load(Ordering::Acquire),
    );
    assert_eq!(
        read_window_title(main_hwnd),
        "Media Links Hub • Vetra",
        "source tab must remain active after middle-clicking background video links"
    );

    // 3. Switching to each deferred background tab for the first time must automatically start
    //    its deferred video and Web Audio playback without clicking Play.
    //    Tab order right now: [0: /home, 1: /bg-blank, 2: /bg-plain, 3: /restored-video]
    //    (or [0: /home, 1: /bg-plain, 2: /bg-blank, 3: /restored-video] depending on insertion anchor;
    //    activating indices 1, 2, 3 in turn visits all three background tabs).
    let mut prev_title = read_window_title(main_hwnd);
    for (step_idx, tab_idx) in [1usize, 2, 3].into_iter().enumerate() {
        let marker = format!("activate-step-{step_idx}");
        work_dir.write_profile(
            "init.js",
            format!("vetra.tabs.activate({tab_idx});\nvetra.log('{marker}');\n"),
        );
        let step_deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < step_deadline {
            unsafe {
                let _ = PostMessageW(main_hwnd, WM_PAINT, 0, 0);
            }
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
                && blank_probe.playing.load(Ordering::Acquire))
                || (title.starts_with("Plain BG Video")
                    && plain_probe.playing.load(Ordering::Acquire))
                || (title.starts_with("Restored Video")
                    && restored_probe.playing.load(Ordering::Acquire));
            if matched_started {
                prev_title = title;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    assert!(
        restored_probe.playing.load(Ordering::Acquire)
            && plain_probe.playing.load(Ordering::Acquire)
            && blank_probe.playing.load(Ordering::Acquire),
        "switching to each deferred tab must automatically start video (restored={}, plain={}, blank={})",
        restored_probe.playing.load(Ordering::Acquire),
        plain_probe.playing.load(Ordering::Acquire),
        blank_probe.playing.load(Ordering::Acquire),
    );

    // Switch back to Tab 0 (/home): already-visited tabs must keep playing in the background!
    work_dir.write_profile(
        "init.js",
        "vetra.tabs.activate(0);\nvetra.log('back-to-home');\n",
    );
    let back_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < back_deadline {
        unsafe {
            let _ = PostMessageW(main_hwnd, WM_PAINT, 0, 0);
        }
        if read_window_title(main_hwnd) == "Media Links Hub • Vetra" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !restored_probe.paused_after_play.load(Ordering::Acquire)
            && !plain_probe.paused_after_play.load(Ordering::Acquire)
            && !blank_probe.paused_after_play.load(Ordering::Acquire),
        "switching away from an already-opened playing tab must not pause its playback"
    );

    // 4. Open `/bg-live-toggle` via middle-click (row 2: y = 5*ch/8), verify it waits while
    //    deferred, then turn `defer_background_tab_media = false` in `settings.cfg`: the waiting
    //    background tab must start immediately in the background, and a subsequent middle-clicked
    //    `/bg-disabled` tab (row 3: y = 7*ch/8) must play immediately without waiting for focus.
    let home_cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(!home_cef_hwnd.is_null(), "expected /home CEF child HWND");
    middle_click_at(home_cef_hwnd, (ch * 5) / 8);

    let toggle_load_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < toggle_load_deadline {
        unsafe {
            let _ = PostMessageW(main_hwnd, WM_PAINT, 0, 0);
        }
        if live_toggle_probe.loaded.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(live_toggle_probe.loaded.load(Ordering::Acquire));
    std::thread::sleep(Duration::from_millis(350));
    assert!(
        !live_toggle_probe.playing.load(Ordering::Acquire),
        "expected /bg-live-toggle to stay paused while setting is still enabled"
    );

    work_dir.write_profile(
        "settings.cfg",
        "language = ru\nrestore_previous_tabs = true\nunload_background_tabs_on_startup = false\ndefer_background_tab_media = false\n",
    );
    let release_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < release_deadline {
        unsafe {
            let _ = PostMessageW(main_hwnd, WM_PAINT, 0, 0);
        }
        if live_toggle_probe.playing.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        live_toggle_probe.playing.load(Ordering::Acquire),
        "disabling defer_background_tab_media must immediately release waiting background media"
    );

    middle_click_at(home_cef_hwnd, (ch * 7) / 8);
    let disabled_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < disabled_deadline {
        unsafe {
            let _ = PostMessageW(main_hwnd, WM_PAINT, 0, 0);
        }
        if disabled_probe.playing.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        disabled_probe.playing.load(Ordering::Acquire),
        "new background tab opened while defer_background_tab_media = false must play immediately"
    );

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
