#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn idle_timer_unloads_clean_tab_while_protecting_beforeunload_and_playing_media_with_cef() {
    use crate::common::{
        LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs,
        find_all_gpui_window_hwnds, find_cef_widget_child_hwnd, find_live_gpui_window_hwnd,
        lock_live_smoke, post_left_click, read_window_title,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, WM_CHAR, WM_CLOSE, WM_KEYDOWN, WM_KEYUP,
    };

    let _live_guard = lock_live_smoke();

    let clean_loaded = Arc::new(AtomicBool::new(false));
    let clean_loaded_srv = clean_loaded.clone();
    let dirty_loaded = Arc::new(AtomicBool::new(false));
    let dirty_loaded_srv = dirty_loaded.clone();
    let media_playing = Arc::new(AtomicBool::new(false));
    let media_playing_srv = media_playing.clone();
    let should_pause = Arc::new(AtomicBool::new(false));
    let should_pause_srv = should_pause.clone();
    let media_paused = Arc::new(AtomicBool::new(false));
    let media_paused_srv = media_paused.clone();
    let active_loaded = Arc::new(AtomicBool::new(false));
    let active_loaded_srv = active_loaded.clone();

    let server = LocalHttpServer::start(move |path| match path {
        "/clean" => {
            clean_loaded_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>Clean Idle Tab</title></head><body>clean</body></html>"#
                    .to_vec(),
            )
        }
        "/dirty" => {
            dirty_loaded_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html>
<html>
<head><title>Dirty Form Tab</title></head>
<body>
<input id="f" type="text" autofocus />
<script>
window.addEventListener('beforeunload', (e) => {
  e.preventDefault();
  e.returnValue = '';
});
</script>
</body>
</html>"#
                    .to_vec(),
            )
        }
        "/media" => (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html>
<html>
<head><title>Playing Media Tab</title></head>
<body>
<script>
(function() {
  const canvas = document.createElement('canvas');
  canvas.width = 16;
  canvas.height = 16;
  const ctx2d = canvas.getContext('2d');
  let tick = 0;
  const drawTimer = setInterval(() => {
    tick = (tick + 1) & 255;
    ctx2d.fillStyle = `rgb(${tick}, 80, 160)`;
    ctx2d.fillRect(0, 0, 16, 16);
  }, 60);

  const video = document.createElement('video');
  video.muted = true;
  video.playsInline = true;
  video.srcObject = canvas.captureStream(15);
  document.body.appendChild(video);
  video.addEventListener('playing', () => {
    fetch('/media-playing');
  }, { once: true });
  video.play();

  const timer = setInterval(async () => {
    try {
      const res = await fetch('/should-pause');
      const txt = await res.text();
      if (txt.trim() === '1' && !video.paused) {
        clearInterval(timer);
        clearInterval(drawTimer);
        video.pause();
        fetch('/media-paused');
      }
    } catch (_) {}
  }, 120);
})();
</script>
</body>
</html>"#
                .to_vec(),
        ),
        "/media-playing" => {
            media_playing_srv.store(true, Ordering::Release);
            ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec())
        }
        "/should-pause" => {
            let body = if should_pause_srv.load(Ordering::Acquire) {
                b"1".to_vec()
            } else {
                b"0".to_vec()
            };
            ("200 OK", "text/plain; charset=utf-8", body)
        }
        "/media-paused" => {
            media_paused_srv.store(true, Ordering::Release);
            ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec())
        }
        "/active" => {
            active_loaded_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>Active Foreground Tab</title></head><body>active</body></html>"#
                    .to_vec(),
            )
        }
        _ => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"not found".to_vec(),
        ),
    });

    let clean_url = server.url("/clean");
    let dirty_url = server.url("/dirty");
    let media_url = server.url("/media");
    let active_url = server.url("/active");

    let work_dir = SmokeWorkDir::new("idle-unload-cef");
    work_dir.write_profile("settings.cfg", "language = en\nidle_unload_timeout = 30m\n");
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{clean_url}\tClean Idle Tab\n"),
    );

    // Keep idle timeout slightly generous during tab setup (3.5s), then tighten or wait past it.
    let session = VetraSession::spawn_with(
        &work_dir,
        "cef",
        "",
        &[],
        &[
            ("VETRA_TEST_IDLE_UNLOAD_MS", "2500"),
            ("VETRA_TEST_IDLE_SWEEP_MS", "250"),
        ],
    );
    let pid = session.pid();

    // 1. Wait for Tab 1 (/clean) to finish loading.
    let deadline = Instant::now() + Duration::from_secs(14);
    while Instant::now() < deadline {
        if clean_loaded.load(Ordering::Acquire) && session.stdout().contains("loading=false") {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        clean_loaded.load(Ordering::Acquire),
        "expected /clean tab to load"
    );

    let main_gpui_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!main_gpui_hwnd.is_null(), "expected main GPUI HWND");

    // 2. Open Tab 2 (/dirty) via hot-reloaded init.js and perform user activation so Chromium
    //    honors its `beforeunload` listener.
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.open({dirty_url:?});\nvetra.log('smoke-step-open-dirty');\n"),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if dirty_loaded.load(Ordering::Acquire)
            && read_window_title(main_gpui_hwnd).contains("Dirty Form Tab")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        dirty_loaded.load(Ordering::Acquire),
        "expected /dirty tab to load"
    );
    std::thread::sleep(Duration::from_millis(200));
    let dirty_cef_hwnd = find_cef_widget_child_hwnd(main_gpui_hwnd);
    assert!(!dirty_cef_hwnd.is_null(), "expected CEF HWND for /dirty");
    post_left_click(dirty_cef_hwnd, 40, 24);
    std::thread::sleep(Duration::from_millis(60));
    const VK_A: usize = 0x41;
    unsafe {
        let _ = PostMessageW(dirty_cef_hwnd, WM_KEYDOWN, VK_A, 0x001E_0001);
        let _ = PostMessageW(dirty_cef_hwnd, WM_CHAR, 'a' as usize, 0x001E_0001);
        let _ = PostMessageW(dirty_cef_hwnd, WM_KEYUP, VK_A, 0xC01E_0001u32 as isize);
    }
    std::thread::sleep(Duration::from_millis(180));

    // 3. Open Tab 3 (/media) and wait until HTML5 audio playback is active AND reported to UI.
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.open({media_url:?});\nvetra.log('smoke-step-open-media');\n"),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if media_playing.load(Ordering::Acquire)
            && work_dir
                .read_profile("vetra.log")
                .contains("Tab media playback state changed tab_id=TabId(3) is_playing=true")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        media_playing.load(Ordering::Acquire),
        "expected /media tab to start playing\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );

    // 4. Open Tab 4 (/active) as the foreground tab so Tabs 1, 2, 3 sit in the background.
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.open({active_url:?});\nvetra.log('smoke-step-open-active');\n"),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if active_loaded.load(Ordering::Acquire)
            && read_window_title(main_gpui_hwnd).contains("Active Foreground Tab")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        active_loaded.load(Ordering::Acquire),
        "expected /active foreground tab to load"
    );

    // 5. Wait past the 2.2s idle timeout + sweep interval so background tabs 1, 2, 3 are evaluated.
    let sweep_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < sweep_deadline {
        let out = work_dir.read_profile("vetra.log");
        if out.contains("Auto-unloaded idle tabs count=1 ids=[TabId(1)]")
            && out.contains("Auto-unload skipped tab requesting beforeunload tab_id=TabId(2)")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    // Give one extra sweep cycle to prove TabId(3) (playing media) is STILL untouched!
    std::thread::sleep(Duration::from_millis(800));

    let mid_log = work_dir.read_profile("vetra.log");
    assert!(
        mid_log.contains("Auto-unloaded idle tabs count=1 ids=[TabId(1)]"),
        "expected clean background TabId(1) to auto-unload on idle timer\nLOG:\n{mid_log}"
    );
    assert!(
        mid_log.contains("Auto-unload skipped tab requesting beforeunload tab_id=TabId(2)"),
        "expected dirty beforeunload TabId(2) to be silently skipped by auto-unload\nLOG:\n{mid_log}"
    );
    assert!(
        !mid_log.contains("ids=[TabId(2)]"),
        "dirty TabId(2) must NOT be unloaded\nLOG:\n{mid_log}"
    );
    assert!(
        !mid_log.contains("ids=[TabId(3)]"),
        "playing-media TabId(3) must NOT be unloaded while playing\nLOG:\n{mid_log}"
    );
    assert_eq!(
        find_all_gpui_window_hwnds(pid).len(),
        1,
        "silent auto-unload beforeunload check must NEVER pop a modal dialog window"
    );
    assert!(
        read_window_title(main_gpui_hwnd).contains("Active Foreground Tab"),
        "silent auto-unload beforeunload check must NEVER steal active tab focus"
    );

    // 6. Pause background media in Tab 3 -> verify media state flips to false and Tab 3 unloads
    //    after a fresh idle timeout window!
    should_pause.store(true, Ordering::Release);
    let pause_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < pause_deadline {
        if media_paused.load(Ordering::Acquire)
            && work_dir
                .read_profile("vetra.log")
                .contains("Auto-unloaded idle tabs count=1 ids=[TabId(3)]")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let final_log = work_dir.read_profile("vetra.log");
    let final_stdout = session.stdout();
    let final_stderr = session.stderr();
    assert!(
        media_paused.load(Ordering::Acquire),
        "expected /media tab to acknowledge pause"
    );
    assert!(
        final_log.contains("Tab media playback state changed tab_id=TabId(3) is_playing=false"),
        "expected CEF renderer to report media playback stopped on pause\nLOG:\n{final_log}"
    );
    assert!(
        final_log.contains("Auto-unloaded idle tabs count=1 ids=[TabId(3)]"),
        "expected paused media TabId(3) to auto-unload after fresh idle timeout\nLOG:\n{final_log}"
    );
    assert!(
        !final_log.contains("ids=[TabId(4)]"),
        "active foreground TabId(4) must never auto-unload\nLOG:\n{final_log}"
    );

    // Cleanly terminate session (dirty Tab 2 would prompt on WM_CLOSE, so kill/drop via session).
    let _ = unsafe { PostMessageW(main_gpui_hwnd, WM_CLOSE, 0, 0) };
    std::thread::sleep(Duration::from_millis(150));
    drop(session);
    drop(server);

    assert_no_fatal_logs("idle unload smoke test", &final_stdout, &final_stderr);
}
