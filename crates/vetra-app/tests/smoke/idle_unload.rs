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

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn tab_audio_icon_and_context_menu_mute_live_cef_audio_without_pausing_or_activating_background_tab()
 {
    use crate::common::{
        LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, client_dims,
        find_cef_widget_child_hwnd, find_live_gpui_window_hwnd, find_secondary_gpui_window_hwnd,
        lock_live_smoke, post_left_click, post_right_click, pump_window_paint, read_window_title,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, PostMessageW, WM_PAINT,
    };

    let _live_guard = lock_live_smoke();

    let audio_page_loaded = Arc::new(AtomicBool::new(false));
    let audio_page_loaded_srv = audio_page_loaded.clone();
    let audio_started = Arc::new(AtomicBool::new(false));
    let audio_started_srv = audio_started.clone();
    let fg_loaded = Arc::new(AtomicBool::new(false));
    let fg_loaded_srv = fg_loaded.clone();

    let server = LocalHttpServer::start(move |path| match path {
        "/audio" => {
            audio_page_loaded_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html>
<html>
<head><title>Audible Stream Tab</title></head>
<body>
<button id="start" style="width:200px;height:80px">Play</button>
<script>
let started = false;
async function startTone() {
  if (started) return;
  started = true;
  const ctx = new (window.AudioContext || window.webkitAudioContext)();
  await ctx.resume();
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  gain.gain.value = 0.0001;
  osc.connect(gain);
  gain.connect(ctx.destination);
  osc.start();
  fetch('/audio-started');
}
window.addEventListener('mousedown', startTone);
window.addEventListener('click', startTone);
</script>
</body>
</html>"#
                    .to_vec(),
            )
        }
        "/audio-started" => {
            audio_started_srv.store(true, Ordering::Release);
            ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec())
        }
        "/foreground" => {
            fg_loaded_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Quiet Foreground Tab</title></head><body>fg</body></html>".to_vec(),
            )
        }
        _ => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"404".to_vec(),
        ),
    });

    let audio_url = server.url("/audio");
    let fg_url = server.url("/foreground");

    let work_dir = SmokeWorkDir::new("tab-audio-mute");
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nrestore_previous_tabs = true\ntab_audio_icon_position = left_of_close\n",
    );
    work_dir.write_profile(
        "session.cfg",
        format!("active_index = 0\ntab = 0\t{audio_url}\tAudible Stream Tab\n"),
    );

    let mut session = VetraSession::spawn_with(&work_dir, "cef", "", &[], &[]);
    let pid = session.pid();

    let mut gpui_hwnd = std::ptr::null_mut();
    let mut audio_cef_hwnd = std::ptr::null_mut();
    let ready_deadline = Instant::now() + Duration::from_secs(14);
    while Instant::now() < ready_deadline {
        if audio_page_loaded.load(Ordering::Acquire) && session.stdout().contains("loading=false") {
            let parent = find_live_gpui_window_hwnd(pid);
            let cef = find_cef_widget_child_hwnd(parent);
            if !parent.is_null() && !cef.is_null() {
                gpui_hwnd = parent;
                audio_cef_hwnd = cef;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        !gpui_hwnd.is_null() && !audio_cef_hwnd.is_null(),
        "expected /audio tab and CEF HWND to load"
    );

    // Click inside /audio CEF child HWND to satisfy Chromium's user-gesture autoplay gate and start Web Audio.
    std::thread::sleep(Duration::from_millis(150));
    post_left_click(audio_cef_hwnd, 40, 24);
    let audible_deadline = Instant::now() + Duration::from_secs(8);
    let mut became_audible = false;
    while Instant::now() < audible_deadline {
        if audio_started.load(Ordering::Acquire)
            && work_dir.read_profile("vetra.log").contains(
                "Tab media playback state changed tab_id=TabId(1) is_playing=true is_audible=true",
            )
        {
            became_audible = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        became_audible,
        "expected Web Audio playback to report is_playing=true is_audible=true\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );

    // Open Tab 2 (/foreground) so Tab 1 sits in the background while still playing audio.
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.open({fg_url:?});\nvetra.log('smoke-opened-fg');\n"),
    );
    let fg_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < fg_deadline {
        if fg_loaded.load(Ordering::Acquire)
            && read_window_title(gpui_hwnd).contains("Quiet Foreground Tab")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        read_window_title(gpui_hwnd).contains("Quiet Foreground Tab"),
        "expected Tab 2 to become active foreground tab"
    );

    // 1. Click Tab 0's speaker icon at `left_of_close` (logical x = 208, y = 22 on 240px Tab 0):
    //    must mute TabId(1) in CEF without switching active tab or stopping playback!
    pump_window_paint(gpui_hwnd);
    let (cw, _) = client_dims(gpui_hwnd);
    let dpi_scale = (cw as f32 / 1280.0).clamp(0.75, 3.0);
    post_left_click(
        gpui_hwnd,
        (208.0 * dpi_scale).round() as i32,
        (22.0 * dpi_scale).round() as i32,
    );
    let mute1_deadline = Instant::now() + Duration::from_secs(4);
    let mut muted_via_left_of_close = false;
    while Instant::now() < mute1_deadline {
        pump_window_paint(gpui_hwnd);
        let log = work_dir.read_profile("vetra.log");
        if log.contains("Toggled tab audio mute tab_id=TabId(1) muted=true")
            && log.contains("Setting CEF browser audio muted state tab_id=TabId(1) muted=true")
        {
            muted_via_left_of_close = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        muted_via_left_of_close,
        "expected clicking background tab speaker icon (left_of_close) to mute CEF audio\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );
    assert!(
        read_window_title(gpui_hwnd).contains("Quiet Foreground Tab"),
        "clicking background tab speaker icon must NOT activate background tab"
    );
    assert!(
        !work_dir
            .read_profile("vetra.log")
            .contains("tab_id=TabId(1) is_playing=false"),
        "muting tab audio must NOT pause playback"
    );

    // 2. Switch `tab_audio_icon_position = right_of_icon` live via settings.cfg hot-reload and
    //    click Tab 0's speaker icon right of favicon (logical x = 49, y = 22) -> unmutes!
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nrestore_previous_tabs = true\ntab_audio_icon_position = right_of_icon\n",
    );
    assert!(
        session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4)),
        "expected settings.cfg hot-reload"
    );
    pump_window_paint(gpui_hwnd);
    post_left_click(
        gpui_hwnd,
        (49.0 * dpi_scale).round() as i32,
        (22.0 * dpi_scale).round() as i32,
    );
    let unmute_deadline = Instant::now() + Duration::from_secs(4);
    let mut unmuted_via_right_of_icon = false;
    while Instant::now() < unmute_deadline {
        pump_window_paint(gpui_hwnd);
        let log = work_dir.read_profile("vetra.log");
        if log.contains("Toggled tab audio mute tab_id=TabId(1) muted=false")
            && log.contains("Setting CEF browser audio muted state tab_id=TabId(1) muted=false")
        {
            unmuted_via_right_of_icon = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        unmuted_via_right_of_icon,
        "expected clicking speaker icon at right_of_icon to unmute CEF audio\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );

    // 3. Right-click audible Tab 0 -> context menu opens with top "Mute tab" row (14 items = 486px height);
    //    click row 1 (logical y = 21 out of 486) -> mutes TabId(1) again!
    pump_window_paint(gpui_hwnd);
    post_right_click(
        gpui_hwnd,
        (120.0 * dpi_scale).round() as i32,
        (22.0 * dpi_scale).round() as i32,
    );
    let mut menu_hwnd = std::ptr::null_mut();
    let menu_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < menu_deadline {
        let candidate = find_secondary_gpui_window_hwnd(pid, gpui_hwnd);
        if !candidate.is_null() && unsafe { IsWindowVisible(candidate) } != 0 {
            let (mw, mh) = client_dims(candidate);
            if (200..=550).contains(&mw) && (300..=760).contains(&mh) {
                menu_hwnd = candidate;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        !menu_hwnd.is_null(),
        "expected audible TabContextMenuView popup"
    );
    let (mw, mh) = client_dims(menu_hwnd);
    let menu_scale = (mh as f32 / 486.0).max(0.5);
    pump_window_paint(menu_hwnd);
    let log_len_before_ctx_click = work_dir.read_profile("vetra.log").len();
    post_left_click(
        menu_hwnd,
        (mw / 2).max(16),
        (21.0 * menu_scale).round() as i32,
    );
    let ctx_mute_deadline = Instant::now() + Duration::from_secs(4);
    let mut muted_via_context_menu = false;
    while Instant::now() < ctx_mute_deadline {
        unsafe {
            if IsWindow(menu_hwnd) != 0 {
                let _ = PostMessageW(menu_hwnd, WM_PAINT, 0, 0);
            }
            let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
        }
        let log = work_dir.read_profile("vetra.log");
        let tail = &log[log_len_before_ctx_click.min(log.len())..];
        if tail.contains("Toggled tab audio mute tab_id=TabId(1) muted=true") {
            muted_via_context_menu = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        muted_via_context_menu,
        "expected clicking top 'Mute tab' row in audible context menu to mute TabId(1)\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );

    let exited_cleanly = session.close_gracefully(gpui_hwnd, Duration::from_secs(8));
    let (stdout, stderr) = session.finish_and_read_logs();
    drop(server);

    assert!(
        exited_cleanly,
        "vetra hung or failed on clean WM_CLOSE exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("tab audio mute smoke test", &stdout, &stderr);
}
