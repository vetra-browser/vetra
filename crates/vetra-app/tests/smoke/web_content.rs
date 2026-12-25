#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, find_live_gpui_window_hwnd,
    lock_live_smoke,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::{Arc, Mutex};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn downloads_and_renders_raster_and_svg_favicons_with_404_fallback_in_cef() {
    let _live_guard = lock_live_smoke();

    const REAL_ICO_BYTES: &[u8] = include_bytes!("../../../../assets/icon.ico");
    const SAMPLE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" rx="5" fill="#3b82f6"/></svg>"##;

    let late_iframe_served = Arc::new(AtomicBool::new(false));
    let late_iframe_served_for_server = late_iframe_served.clone();

    let mut server = LocalHttpServer::start(move |path| {
        match path {
        "/raster" => (
            "200 OK",
            "text/html; charset=utf-8",
            br#"<!doctype html><html><head><title>Raster Favicon Page</title><link rel="icon" href="/broken-404.png"><link rel="icon" type="image/x-icon" href="/good.ico"></head><body>ok</body></html>"#.to_vec(),
        ),
        "/good.ico" => ("200 OK", "image/x-icon", REAL_ICO_BYTES.to_vec()),
        "/svg" => {
            // Hold response briefly so GPUI renders multiple live frames of the
            // animated tab loading spinner before transitioning to the SVG favicon,
            // then mount a post-onload dynamic `<iframe>` (like Twitch SPA) to verify
            // subframe navigations do not flash the tab loading spinner again.
            std::thread::sleep(Duration::from_millis(240));
            (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>SVG Favicon Page</title><link rel="icon" type="image/svg+xml" href="/icon.svg"></head><body>svg<script>window.addEventListener("load",()=>{setTimeout(()=>{const f=document.createElement("iframe");f.src="/late-iframe";document.body.appendChild(f);},120);});</script></body></html>"#.to_vec(),
            )
        }
        "/late-iframe" => {
            std::thread::sleep(Duration::from_millis(140));
            late_iframe_served_for_server.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><body>subframe</body></html>".to_vec(),
            )
        }
        "/icon.svg" => ("200 OK", "image/svg+xml", SAMPLE_SVG.to_vec()),
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    }
    });

    let work_dir = SmokeWorkDir::new("favicons");
    let raster_url = server.url("/raster");
    let svg_url = server.url("/svg");

    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely or did not open GPUI window"
    );
    std::thread::sleep(Duration::from_millis(600));

    // 1. Navigate active tab to /raster (first <link> returns 404, second <link> serves /good.ico).
    work_dir.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.navigate("{raster_url}");
vetra.log("smoke-favicon-raster-nav");
"#
        ),
    );

    let mut first_favicon_loaded = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely while loading first favicon"
        );
        let log = session.stdout();
        if log.contains("smoke-favicon-raster-nav") && log.contains("Updated tab favicon") {
            first_favicon_loaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    // Open second tab with SVG favicon and unload inactive tab 0 to exercise unloaded favicon rendering.
    work_dir.write_profile(
        "init.js",
        format!(
            r#"
vetra.tabs.open("{svg_url}");
vetra.tabs.unloadInactive();
vetra.log("smoke-favicon-svg-opened");
"#
        ),
    );

    let mut second_favicon_loaded = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if !session.is_running() {
            break;
        }
        let log = session.stdout();
        if log.contains("smoke-favicon-svg-opened")
            && log.matches("Updated tab favicon").count() >= 2
            && late_iframe_served.load(Ordering::Acquire)
        {
            std::thread::sleep(Duration::from_millis(250));
            second_favicon_loaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        first_favicon_loaded,
        "expected CEF to fall back past 404 icon and load /good.ico favicon\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        second_favicon_loaded,
        "expected CEF to rasterize and deliver /icon.svg favicon on second tab\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        late_iframe_served.load(Ordering::Acquire),
        "expected post-onload dynamic iframe to be fetched by CEF\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        stdout.matches("Tab TabId(2) loading=true").count(),
        1,
        "expected TabId(2) spinner to start once for main frame and NOT re-trigger on post-onload iframe\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_eq!(
        stdout.matches("Tab TabId(2) loading=false").count(),
        1,
        "expected TabId(2) spinner to finish once for main frame without iframe flicker\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("CEF favicon smoke test", &stdout, &stderr);
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn supports_proprietary_media_codecs_for_twitch_playback_in_cef() {
    let _live_guard = lock_live_smoke();

    const CODEC_PROBE_HTML: &[u8] = br#"<!doctype html>
<html><head><title>Codec Probe</title></head><body>
<video id="v" muted playsinline></video>
<script>
(async () => {
  const result = {
    mse_h264_main_aac: MediaSource.isTypeSupported('video/mp4; codecs="avc1.4D401F, mp4a.40.2"'),
    mse_h264_high_aac: MediaSource.isTypeSupported('video/mp4; codecs="avc1.64002A, mp4a.40.2"'),
    mse_av1_aac: MediaSource.isTypeSupported('video/mp4; codecs="av01.0.08M.08, mp4a.40.2"'),
    mse_aac: MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"'),
    mse_hevc_aac: MediaSource.isTypeSupported('video/mp4; codecs="hvc1.1.6.L123.B0, mp4a.40.2"'),
    video_h264_aac: document.getElementById('v').canPlayType('video/mp4; codecs="avc1.42E01E, mp4a.40.2"') || 'none',
    source_buffer_ok: false,
    aac_decode_ok: false,
  };
  try {
    const ms = new MediaSource();
    const video = document.getElementById('v');
    const opened = new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('sourceopen timeout')), 2000);
      ms.addEventListener('sourceopen', () => {
        clearTimeout(timer);
        resolve();
      }, { once: true });
    });
    video.src = URL.createObjectURL(ms);
    await opened;
    ms.addSourceBuffer('video/mp4; codecs="avc1.4D401F, mp4a.40.2"');
    result.source_buffer_ok = true;
  } catch (_err) {
    result.source_buffer_ok = false;
  }
  try {
    let decodedFrames = 0;
    const decoder = new AudioDecoder({
      output: (audioData) => {
        decodedFrames += audioData.numberOfFrames;
        audioData.close();
      },
      error: () => {},
    });
    decoder.configure({
      codec: 'mp4a.40.2',
      sampleRate: 48000,
      numberOfChannels: 2,
      description: new Uint8Array([0x11, 0x90]),
    });
    const silentAac = new Uint8Array([0x21, 0x10, 0x04, 0x60, 0x8c, 0x1c]);
    for (let i = 0; i < 3; i++) {
      decoder.decode(new EncodedAudioChunk({
        type: 'key',
        timestamp: i * 21333,
        duration: 21333,
        data: silentAac,
      }));
    }
    await decoder.flush();
    decoder.close();
    result.aac_decode_ok = decodedFrames > 0;
  } catch (_err) {
    result.aac_decode_ok = false;
  }
  await fetch('/report?' + new URLSearchParams(result).toString());
})();
</script>
</body></html>"#;

    let captured_query: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let captured_for_server = captured_query.clone();

    let mut server = LocalHttpServer::start(move |target| {
        if let Some(query) = target.strip_prefix("/report?") {
            *captured_for_server.lock().expect("query lock") = Some(query.to_string());
            ("200 OK", "text/plain", b"ok".to_vec())
        } else if target == "/codecs" {
            (
                "200 OK",
                "text/html; charset=utf-8",
                CODEC_PROBE_HTML.to_vec(),
            )
        } else {
            ("404 Not Found", "text/plain", b"not found".to_vec())
        }
    });

    let work_dir = SmokeWorkDir::new("codecs");
    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely or did not open GPUI window"
    );
    std::thread::sleep(Duration::from_millis(400));

    let probe_url = server.url("/codecs");
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{probe_url}\");\n"),
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if !session.is_running() {
            break;
        }
        if captured_query.lock().expect("query lock").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    server.stop();
    let (stdout, stderr) = session.finish_and_read_logs();

    let report = captured_query
        .lock()
        .expect("query lock")
        .clone()
        .unwrap_or_else(|| {
            panic!(
                "timed out waiting for CEF codec report from {probe_url}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
            )
        });

    for expected in [
        "mse_h264_main_aac=true",
        "mse_h264_high_aac=true",
        "mse_av1_aac=true",
        "mse_aac=true",
        "video_h264_aac=probably",
        "source_buffer_ok=true",
        "aac_decode_ok=true",
    ] {
        assert!(
            report.split('&').any(|kv| kv == expected),
            "expected CEF proprietary codec capability `{expected}` for Twitch playback, got `{report}`\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
        );
    }

    assert_no_fatal_logs("CEF codec smoke test", &stdout, &stderr);
}

#[test]
#[cfg(all(target_os = "windows", feature = "cef"))]
fn cef_scrollbars_use_permanent_fluent_scrollbar_by_default() {
    let _live_guard = lock_live_smoke();

    const SCROLLBAR_PROBE_HTML: &[u8] = br#"<!doctype html>
<html><head><title>Scrollbar Probe</title>
<style>html, body { margin: 0; padding: 0; height: 3200px; overflow-y: scroll; }</style>
</head><body>
<div style="height: 3200px;">Tall content</div>
<script>
window.addEventListener('load', () => {
  requestAnimationFrame(() => {
    const gutter = window.innerWidth - document.documentElement.clientWidth;
    fetch('/report?gutter=' + encodeURIComponent(String(gutter)));
  });
});
</script>
</body></html>"#;

    let captured_query: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let captured_for_server = captured_query.clone();

    let mut server = LocalHttpServer::start(move |target| {
        if let Some(query) = target.strip_prefix("/report?") {
            *captured_for_server.lock().expect("query lock") = Some(query.to_string());
            ("200 OK", "text/plain", b"ok".to_vec())
        } else if target == "/scrollbar" {
            (
                "200 OK",
                "text/html; charset=utf-8",
                SCROLLBAR_PROBE_HTML.to_vec(),
            )
        } else {
            ("404 Not Found", "text/plain", b"not found".to_vec())
        }
    });

    let work_dir = SmokeWorkDir::new("cef-scrollbar");
    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely or did not open GPUI window"
    );
    std::thread::sleep(Duration::from_millis(350));

    let probe_url = server.url("/scrollbar");
    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{probe_url}\");\n"),
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if !session.is_running() {
            break;
        }
        if captured_query.lock().expect("query lock").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    server.stop();

    let hwnd = find_live_gpui_window_hwnd(session.pid());
    // Also exercise `vetra://credits` smooth wheel + keyboard scrolling + overlay fade timer on the
    // live GPUI window before closing so any RefCell or animation-frame regression fails here.
    work_dir.write_profile("init.js", "vetra.tabs.navigate(\"vetra://credits\");\n");
    std::thread::sleep(Duration::from_millis(250));
    if !hwnd.is_null() {
        const WM_MOUSEWHEEL_MSG: u32 = 0x020A;
        const WM_KEYDOWN_MSG: u32 = 0x0100;
        const WM_KEYUP_MSG: u32 = 0x0101;
        const VK_NEXT_KEY: usize = 0x22;
        const VK_END_KEY: usize = 0x23;
        const VK_HOME_KEY: usize = 0x24;
        // Two wheel notches down (`-120` each in high word) at client `(300, 300)`, then PageDown/End/Home.
        let wheel_down_wparam = ((-120i16 as u16 as usize) << 16) & 0xFFFF_0000;
        let wheel_lparam: isize = (300 << 16) | 300;
        unsafe {
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_MOUSEWHEEL_MSG,
                wheel_down_wparam,
                wheel_lparam,
            );
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_MOUSEWHEEL_MSG,
                wheel_down_wparam,
                wheel_lparam,
            );
            for vk in [VK_NEXT_KEY, VK_END_KEY, VK_HOME_KEY] {
                let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_KEYDOWN_MSG,
                    vk,
                    0,
                );
                let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WM_KEYUP_MSG,
                    vk,
                    0,
                );
            }
        }
        // Wait past the 750ms overlay fade delay to exercise timer wakeup + fade-out completion.
        std::thread::sleep(Duration::from_millis(920));
    }

    let clean = session.close_gracefully(hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();

    assert!(
        clean,
        "expected clean close after scrollbar probe\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    let query = captured_query
        .lock()
        .expect("query lock")
        .clone()
        .unwrap_or_else(|| {
            panic!("scrollbar probe did not report back\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}")
        });
    let gutter_px: i32 = query
        .strip_prefix("gutter=")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("unexpected scrollbar probe query: {query:?}"));

    assert!(
        gutter_px >= 12,
        "expected permanent Fluent scrollbar gutter (~15px) by default on websites, got {gutter_px}px"
    );
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn cef_runs_with_os_sandbox_and_intercepts_popups_without_breaking_exit() {
    let _guard = lock_live_smoke();

    let blank_written_with_opener = Arc::new(AtomicBool::new(false));
    let blank_written_srv = blank_written_with_opener.clone();
    let popup_target_hit = Arc::new(AtomicBool::new(false));
    let popup_target_hit_srv = popup_target_hit.clone();
    let mut server = LocalHttpServer::start(move |path| {
        if path == "/popup-test" {
            let html = br#"<!doctype html><html><body style="margin:0;width:100vw;height:100vh;">
<button id="go" style="width:100vw;height:100vh;" onclick="const w = window.open('', '_blank', 'width=400,height=400 top=200,left=600'); if (w) { w.document.write('<title>Blank Popup</title><script>fetch(\'/popup-blank-ok?opener=\' + Boolean(window.opener)).then(() => { location.href = \'/popup-target\'; });<\/script>'); w.document.close(); }">Open</button>
</body></html>"#;
            ("200 OK", "text/html; charset=utf-8", html.to_vec())
        } else if path == "/popup-blank-ok?opener=true" {
            blank_written_srv.store(true, Ordering::Release);
            ("200 OK", "text/plain", b"ok".to_vec())
        } else if path == "/popup-target" {
            popup_target_hit_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<title>Popup Window</title><p>ok</p><script>setTimeout(() => window.close(), 150);</script>".to_vec(),
            )
        } else {
            ("404 Not Found", "text/plain", b"not found".to_vec())
        }
    });

    let work_dir = SmokeWorkDir::new("cef-sandbox-popup");
    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely or did not open GPUI window"
    );

    let url = server.url("/popup-test");
    work_dir.write_profile("init.js", format!("vetra.tabs.navigate(\"{url}\");\n"));
    assert!(
        session.wait_for_log("Tab TabId(1) loading=false", Duration::from_secs(10)),
        "popup test page did not finish loading\nLOG:\n{}",
        std::fs::read_to_string(work_dir.profile_dir().join("vetra.log")).unwrap_or_default()
    );
    std::thread::sleep(Duration::from_millis(200));

    let main_hwnd = find_live_gpui_window_hwnd(session.pid());
    let cef_hwnd = crate::common::find_cef_widget_child_hwnd(main_hwnd);
    assert!(!cef_hwnd.is_null(), "expected live CEF child HWND");

    // Click inside the CEF page to trigger a user-gesture blank popup window with document.write + opener.
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const MK_LBUTTON: usize = 0x0001;
    let lparam: isize = (160 << 16) | 160;
    unsafe {
        let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
            cef_hwnd,
            WM_LBUTTONDOWN,
            MK_LBUTTON,
            lparam,
        );
        let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
            cef_hwnd,
            WM_LBUTTONUP,
            0,
            lparam,
        );
    }

    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && !popup_target_hit.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        session.wait_for_log("Browser window closed", Duration::from_secs(6)),
        "expected popup window to open as EngineHostId(2) and close via window.close()\nLOG:\n{}",
        std::fs::read_to_string(work_dir.profile_dir().join("vetra.log")).unwrap_or_default()
    );

    let clean = session.close_gracefully(main_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();
    let log = std::fs::read_to_string(work_dir.profile_dir().join("vetra.log")).unwrap_or_default();
    server.stop();

    assert_no_fatal_logs("cef-sandbox-popup", &stdout, &stderr);
    assert!(
        blank_written_with_opener.load(Ordering::Acquire),
        "expected blank window.open('') popup to support document.write with live window.opener\nLOG:\n{log}"
    );
    assert!(
        popup_target_hit.load(Ordering::Acquire),
        "expected popup window to navigate to /popup-target\nLOG:\n{log}"
    );
    assert!(
        log.contains("GPUI window opened host_id=EngineHostId(2)"),
        "expected popup request with width/height to open a dedicated Vetra popup window\nLOG:\n{log}"
    );
    assert!(
        clean,
        "expected clean exit after popup window lifecycle\nLOG:\n{log}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert!(
        log.contains("sandbox=true"),
        "expected CEF to initialize with OS-level sandbox enabled\nLOG:\n{log}"
    );
    assert!(
        !log.contains("sandbox=false"),
        "CEF must not fall back to sandbox=false when launched via vetra.exe\nLOG:\n{log}"
    );
}
