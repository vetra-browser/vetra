#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    client_dims, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd,
    find_live_gpui_window_hwnd, find_secondary_gpui_window_hwnd, lock_live_smoke, post_left_click,
    post_right_click, pump_window_paint, read_window_title,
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
struct IdleTestFlags {
    clean_loaded: Arc<AtomicBool>,
    dirty_loaded: Arc<AtomicBool>,
    media_playing: Arc<AtomicBool>,
    should_pause: Arc<AtomicBool>,
    media_paused: Arc<AtomicBool>,
    active_loaded: Arc<AtomicBool>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
const IDLE_DIRTY_HTML: &[u8] = br#"<!doctype html>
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
</html>"#;

#[cfg(all(feature = "cef", target_os = "windows"))]
const IDLE_MEDIA_HTML: &[u8] = br"<!doctype html>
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
</html>";

#[cfg(all(feature = "cef", target_os = "windows"))]
impl IdleTestFlags {
    fn start_server(&self) -> LocalHttpServer {
        let clean_loaded = self.clean_loaded.clone();
        let dirty_loaded = self.dirty_loaded.clone();
        let media_playing = self.media_playing.clone();
        let should_pause = self.should_pause.clone();
        let media_paused = self.media_paused.clone();
        let active_loaded = self.active_loaded.clone();

        LocalHttpServer::start(move |path| match path {
            "/clean" => {
                clean_loaded.store(true, Ordering::Release);
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    br"<!doctype html><html><head><title>Clean Idle Tab</title></head><body>clean</body></html>"
                        .to_vec(),
                )
            }
            "/dirty" => {
                dirty_loaded.store(true, Ordering::Release);
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    IDLE_DIRTY_HTML.to_vec(),
                )
            }
            "/media" => (
                "200 OK",
                "text/html; charset=utf-8",
                IDLE_MEDIA_HTML.to_vec(),
            ),
            "/media-playing" => {
                media_playing.store(true, Ordering::Release);
                ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec())
            }
            "/should-pause" => {
                let body = if should_pause.load(Ordering::Acquire) {
                    b"1".to_vec()
                } else {
                    b"0".to_vec()
                };
                ("200 OK", "text/plain; charset=utf-8", body)
            }
            "/media-paused" => {
                media_paused.store(true, Ordering::Release);
                ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec())
            }
            "/active" => {
                active_loaded.store(true, Ordering::Release);
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    br"<!doctype html><html><head><title>Active Foreground Tab</title></head><body>active</body></html>"
                        .to_vec(),
                )
            }
            _ => (
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"not found".to_vec(),
            ),
        })
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_dirty_tab_with_user_activation(
    work_dir: &SmokeWorkDir,
    main_gpui_hwnd: HWND,
    dirty_url: &str,
    dirty_loaded: &AtomicBool,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, WM_CHAR, WM_KEYDOWN, WM_KEYUP,
    };
    const VK_A: usize = 0x41;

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
    unsafe {
        let _ = PostMessageW(dirty_cef_hwnd, WM_KEYDOWN, VK_A, 0x001E_0001);
        let _ = PostMessageW(dirty_cef_hwnd, WM_CHAR, 'a' as usize, 0x001E_0001);
        let _ = PostMessageW(
            dirty_cef_hwnd,
            WM_KEYUP,
            VK_A,
            vetra_core::num::u32_to_isize(0xC01E_0001u32),
        );
    }
    std::thread::sleep(Duration::from_millis(180));
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn open_media_and_active_tabs(
    work_dir: &SmokeWorkDir,
    main_gpui_hwnd: HWND,
    media_url: &str,
    active_url: &str,
    flags: &IdleTestFlags,
) {
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.open({media_url:?});\nvetra.log('smoke-step-open-media');\n"),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if flags.media_playing.load(Ordering::Acquire)
            && work_dir
                .read_profile("vetra.log")
                .contains("Tab media playback state changed tab_id=TabId(3) is_playing=true")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        flags.media_playing.load(Ordering::Acquire),
        "expected /media tab to start playing\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );

    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.open({active_url:?});\nvetra.log('smoke-step-open-active');\n"),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if flags.active_loaded.load(Ordering::Acquire)
            && read_window_title(main_gpui_hwnd).contains("Active Foreground Tab")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        flags.active_loaded.load(Ordering::Acquire),
        "expected /active foreground tab to load"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_idle_sweep_protections(work_dir: &SmokeWorkDir, pid: u32, main_gpui_hwnd: HWND) {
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
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn idle_timer_unloads_clean_tab_while_protecting_beforeunload_and_playing_media_with_cef() {
    let _live_guard = lock_live_smoke();
    let flags = IdleTestFlags::default();
    let server = flags.start_server();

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

    let deadline = Instant::now() + Duration::from_secs(14);
    while Instant::now() < deadline {
        if flags.clean_loaded.load(Ordering::Acquire) && session.stdout().contains("loading=false")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert!(
        flags.clean_loaded.load(Ordering::Acquire),
        "expected /clean tab to load"
    );

    let main_gpui_hwnd = find_live_gpui_window_hwnd(pid);
    assert!(!main_gpui_hwnd.is_null(), "expected main GPUI HWND");

    open_dirty_tab_with_user_activation(&work_dir, main_gpui_hwnd, &dirty_url, &flags.dirty_loaded);
    open_media_and_active_tabs(&work_dir, main_gpui_hwnd, &media_url, &active_url, &flags);
    verify_idle_sweep_protections(&work_dir, pid, main_gpui_hwnd);

    // Pause background media in Tab 3 -> verify media state flips to false and Tab 3 unloads.
    flags.should_pause.store(true, Ordering::Release);
    let pause_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < pause_deadline {
        if flags.media_paused.load(Ordering::Acquire)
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
        flags.media_paused.load(Ordering::Acquire),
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

    crate::common::post_close(main_gpui_hwnd);
    std::thread::sleep(Duration::from_millis(150));
    drop(session);
    drop(server);

    assert_no_fatal_logs("idle unload smoke test", &final_stdout, &final_stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[derive(Default)]
struct AudioMuteFlags {
    audio_page_loaded: Arc<AtomicBool>,
    audio_started: Arc<AtomicBool>,
    fg_loaded: Arc<AtomicBool>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl AudioMuteFlags {
    fn start_server(&self) -> LocalHttpServer {
        let audio_page_loaded = self.audio_page_loaded.clone();
        let audio_started = self.audio_started.clone();
        let fg_loaded = self.fg_loaded.clone();

        LocalHttpServer::start(move |path| match path {
            "/audio" => {
                audio_page_loaded.store(true, Ordering::Release);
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
                audio_started.store(true, Ordering::Release);
                ("200 OK", "text/plain; charset=utf-8", b"ok".to_vec())
            }
            "/foreground" => {
                fg_loaded.store(true, Ordering::Release);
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
        })
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_audio_tab_ready(session: &VetraSession, loaded: &AtomicBool) -> (HWND, HWND) {
    let pid = session.pid();
    let deadline = Instant::now() + Duration::from_secs(14);
    while Instant::now() < deadline {
        if loaded.load(Ordering::Acquire) && session.stdout().contains("loading=false") {
            let parent = find_live_gpui_window_hwnd(pid);
            let cef = find_cef_widget_child_hwnd(parent);
            if !parent.is_null() && !cef.is_null() {
                return (parent, cef);
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    (std::ptr::null_mut(), std::ptr::null_mut())
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_log_contains_both(
    work_dir: &SmokeWorkDir,
    gpui_hwnd: HWND,
    a: &str,
    b: &str,
    timeout: Duration,
) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        pump_window_paint(gpui_hwnd);
        let log = work_dir.read_profile("vetra.log");
        if log.contains(a) && log.contains(b) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn verify_mute_via_tab_context_menu(
    work_dir: &SmokeWorkDir,
    pid: u32,
    gpui_hwnd: HWND,
    dpi_scale: f32,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, PostMessageW, WM_PAINT,
    };

    pump_window_paint(gpui_hwnd);
    post_right_click(
        gpui_hwnd,
        vetra_core::num::f32_to_i32((120.0 * dpi_scale).round()),
        vetra_core::num::f32_to_i32((22.0 * dpi_scale).round()),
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
    let log_len_before = work_dir.read_profile("vetra.log").len();
    click_popup_menu_item(work_dir, menu_hwnd, "tab-ctx-mute");
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut muted_via_context_menu = false;
    while Instant::now() < deadline {
        unsafe {
            if IsWindow(menu_hwnd) != 0 {
                let _ = PostMessageW(menu_hwnd, WM_PAINT, 0, 0);
            }
            let _ = PostMessageW(gpui_hwnd, WM_PAINT, 0, 0);
        }
        let log = work_dir.read_profile("vetra.log");
        let tail = &log[log_len_before.min(log.len())..];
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
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn start_audible_audio_and_open_fg(
    work_dir: &SmokeWorkDir,
    gpui_hwnd: HWND,
    audio_cef_hwnd: HWND,
    fg_url: &str,
    flags: &AudioMuteFlags,
) {
    // Click inside /audio CEF child HWND to satisfy Chromium's user-gesture autoplay gate.
    std::thread::sleep(Duration::from_millis(150));
    post_left_click(audio_cef_hwnd, 40, 24);
    let audible_deadline = Instant::now() + Duration::from_secs(8);
    let mut became_audible = false;
    while Instant::now() < audible_deadline {
        if flags.audio_started.load(Ordering::Acquire)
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
        if flags.fg_loaded.load(Ordering::Acquire)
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
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn tab_audio_icon_and_context_menu_mute_live_cef_audio_without_pausing_or_activating_background_tab()
 {
    let _live_guard = lock_live_smoke();
    let flags = AudioMuteFlags::default();
    let server = flags.start_server();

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
    let (gpui_hwnd, audio_cef_hwnd) = wait_audio_tab_ready(&session, &flags.audio_page_loaded);
    assert!(
        !gpui_hwnd.is_null() && !audio_cef_hwnd.is_null(),
        "expected /audio tab and CEF HWND to load"
    );

    start_audible_audio_and_open_fg(&work_dir, gpui_hwnd, audio_cef_hwnd, &fg_url, &flags);

    // 1. Click Tab 0's speaker icon at `left_of_close` -> mutes without switching tab or pausing.
    pump_window_paint(gpui_hwnd);
    let (cw, _) = client_dims(gpui_hwnd);
    let dpi_scale = (vetra_core::num::i32_to_f32(cw) / 1280.0).clamp(0.75, 3.0);
    let y_px = vetra_core::num::f32_to_i32((22.0 * dpi_scale).round());
    post_left_click(
        gpui_hwnd,
        vetra_core::num::f32_to_i32((208.0 * dpi_scale).round()),
        y_px,
    );
    assert!(
        wait_log_contains_both(
            &work_dir,
            gpui_hwnd,
            "Toggled tab audio mute tab_id=TabId(1) muted=true",
            "Setting CEF browser audio muted state tab_id=TabId(1) muted=true",
            Duration::from_secs(4),
        ),
        "expected clicking background tab speaker icon (left_of_close) to mute CEF audio\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );
    assert!(
        read_window_title(gpui_hwnd).contains("Quiet Foreground Tab")
            && !work_dir
                .read_profile("vetra.log")
                .contains("tab_id=TabId(1) is_playing=false"),
        "clicking speaker icon must neither activate background tab nor pause playback"
    );

    // 2. Switch `tab_audio_icon_position = right_of_icon` live -> click speaker -> unmutes!
    work_dir.write_profile(
        "settings.cfg",
        "language = en\nanimations = false\nrestore_previous_tabs = true\ntab_audio_icon_position = right_of_icon\n",
    );
    assert!(session.wait_for_log("Hot-reloaded settings.cfg", Duration::from_secs(4)));
    pump_window_paint(gpui_hwnd);
    post_left_click(
        gpui_hwnd,
        vetra_core::num::f32_to_i32((49.0 * dpi_scale).round()),
        y_px,
    );
    assert!(
        wait_log_contains_both(
            &work_dir,
            gpui_hwnd,
            "Toggled tab audio mute tab_id=TabId(1) muted=false",
            "Setting CEF browser audio muted state tab_id=TabId(1) muted=false",
            Duration::from_secs(4),
        ),
        "expected clicking speaker icon at right_of_icon to unmute CEF audio\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );

    // 3. Right-click audible Tab 0 -> click "Mute tab" in context menu -> mutes TabId(1) again!
    verify_mute_via_tab_context_menu(&work_dir, pid, gpui_hwnd, dpi_scale);

    let exited_cleanly = session.close_gracefully(gpui_hwnd, Duration::from_secs(8));
    let (stdout, stderr) = session.finish_and_read_logs();
    drop(server);

    assert!(
        exited_cleanly,
        "vetra hung or failed on clean WM_CLOSE exit\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("tab audio mute smoke test", &stdout, &stderr);
}
