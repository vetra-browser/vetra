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

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn middle_click_on_links_opens_background_tabs_in_click_order_without_navigating_source_tab() {
    let _guard = lock_live_smoke();

    let bg_one_hit = Arc::new(AtomicBool::new(false));
    let bg_one_srv = bg_one_hit.clone();
    let bg_two_hit = Arc::new(AtomicBool::new(false));
    let bg_two_srv = bg_two_hit.clone();
    let bg_three_hit = Arc::new(AtomicBool::new(false));
    let bg_three_srv = bg_three_hit.clone();

    let mut server = LocalHttpServer::start(move |path| match path {
        "/links" => {
            let html = br#"<!doctype html><html><head><title>Source Links</title></head>
<body style="margin:0;padding:0;overflow:hidden;">
<a id="l1" href="/bg-one" style="display:block;width:100vw;height:33.3vh;background:#1e293b;">One</a>
<a id="l2" href="/bg-two" target="_blank" style="display:block;width:100vw;height:33.3vh;background:#334155;">Two</a>
<a id="l3" href="/bg-three" style="display:block;width:100vw;height:33.4vh;background:#475569;">Three</a>
</body></html>"#;
            ("200 OK", "text/html; charset=utf-8", html.to_vec())
        }
        "/bg-one" => {
            bg_one_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>BG One</title></head><body>1</body></html>"
                    .to_vec(),
            )
        }
        "/bg-two" => {
            bg_two_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>BG Two</title></head><body>2</body></html>"
                    .to_vec(),
            )
        }
        "/bg-three" => {
            bg_three_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>BG Three</title></head><body>3</body></html>"
                    .to_vec(),
            )
        }
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    });

    let work_dir = SmokeWorkDir::new("cef-middle-click-links");
    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely or did not open GPUI window"
    );

    let links_url = server.url("/links");
    let bg_one_url = server.url("/bg-one");
    let bg_two_url = server.url("/bg-two");
    let bg_three_url = server.url("/bg-three");

    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{links_url}\");\n"),
    );
    assert!(
        session.wait_for_log("Tab TabId(1) loading=false", Duration::from_secs(10)),
        "links page did not finish loading\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );
    std::thread::sleep(Duration::from_millis(220));

    let main_hwnd = find_live_gpui_window_hwnd(session.pid());
    let cef_hwnd = crate::common::find_cef_widget_child_hwnd(main_hwnd);
    assert!(!cef_hwnd.is_null(), "expected live CEF child HWND");

    let (client_w, client_h) = unsafe {
        let mut rc = windows_sys::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(cef_hwnd, &mut rc);
        assert!(ok != 0, "GetClientRect failed on CEF child HWND");
        ((rc.right - rc.left).max(60), (rc.bottom - rc.top).max(60))
    };

    // Middle-click all three stacked links in order (plain <a>, <a target="_blank">, plain <a>).
    const WM_MBUTTONDOWN: u32 = 0x0207;
    const WM_MBUTTONUP: u32 = 0x0208;
    const MK_MBUTTON: usize = 0x0010;
    let x = client_w / 2;
    for y in [client_h / 6, client_h / 2, (client_h * 5) / 6] {
        let lparam: isize = ((y as isize) << 16) | ((x as isize) & 0xFFFF);
        unsafe {
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                cef_hwnd,
                WM_MBUTTONDOWN,
                MK_MBUTTON,
                lparam,
            );
            let _ = windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                cef_hwnd,
                WM_MBUTTONUP,
                0,
                lparam,
            );
        }
        std::thread::sleep(Duration::from_millis(90));
    }

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if bg_one_hit.load(Ordering::Acquire)
            && bg_two_hit.load(Ordering::Acquire)
            && bg_three_hit.load(Ordering::Acquire)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Allow title/URL updates to flush into session state before closing.
    std::thread::sleep(Duration::from_millis(250));

    let clean = session.close_gracefully(main_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();
    let log = work_dir.read_profile("vetra.log");
    server.stop();

    assert_no_fatal_logs("cef-middle-click-links", &stdout, &stderr);
    assert!(
        clean,
        "expected clean exit after middle-clicking links\nLOG:\n{log}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    let saved_urls: Vec<String> =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .map(|s| s.tabs.iter().map(|t| t.url.clone()).collect())
            .unwrap_or_default();
    assert!(
        bg_one_hit.load(Ordering::Acquire)
            && bg_two_hit.load(Ordering::Acquire)
            && bg_three_hit.load(Ordering::Acquire),
        "expected all three middle-clicked links to load immediately in the background (hits=({}, {}, {}), saved_urls={saved_urls:?})\nLOG:\n{log}",
        bg_one_hit.load(Ordering::Acquire),
        bg_two_hit.load(Ordering::Acquire),
        bg_three_hit.load(Ordering::Acquire),
    );

    let saved =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .expect("expected persisted session.cfg after clean exit");
    let urls: Vec<String> = saved.tabs.iter().map(|t| t.url.clone()).collect();
    assert_eq!(
        saved.active_index, 0,
        "source tab must stay active when middle-clicking links in background, got tabs={urls:?}"
    );
    assert_eq!(
        urls,
        vec![links_url, bg_one_url, bg_two_url, bg_three_url],
        "background tabs opened via middle-click must preserve click order right of source tab without navigating source tab"
    );
}

/// Verifies two end-to-end link-click contracts in live CEF:
/// 1. Under default Chrome bindings (`Shift + Click -> New window`), `Shift + Left-click` on an
///    `<a target="_blank">` link opens a full regular browser window (matching plain `<a href>`),
///    leaving the source window on its original tab.
/// 2. Live-updating `link_shift_click = foreground_tab` in `settings.cfg` (Vivaldi-style mapping)
///    immediately remaps `Shift + Left-click` on both plain `<a href>` and `<a target="_blank">`
///    to open active foreground tabs in the current window instead of spawning a new window.
#[test]
#[cfg(all(feature = "cef", target_os = "windows"))]
fn shift_click_opens_target_blank_in_new_window_by_default_and_hot_reloads_custom_link_bindings() {
    use crate::common::{
        LocalHttpServer, client_dims, find_all_gpui_window_hwnds, find_cef_widget_child_hwnd,
        read_window_title,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_PAINT,
    };

    const MK_LBUTTON: usize = 0x0001;
    const MK_SHIFT: usize = 0x0004;

    let blank_default_hit = Arc::new(AtomicBool::new(false));
    let plain_hit = Arc::new(AtomicBool::new(false));
    let blank_custom_hit = Arc::new(AtomicBool::new(false));
    let unbound_hit = Arc::new(AtomicBool::new(false));

    let blank_default_srv = blank_default_hit.clone();
    let plain_srv = plain_hit.clone();
    let blank_custom_srv = blank_custom_hit.clone();
    let unbound_srv = unbound_hit.clone();

    let mut server = LocalHttpServer::start(move |path| {
        match path {
        "/links" => (
            "200 OK",
            "text/html; charset=utf-8",
            b"<!doctype html><html><head><title>Links Hub</title><style>html,body{margin:0;padding:0;height:100vh;}a{display:block;width:100vw;height:50vh;line-height:50vh;text-align:center;font-size:28px;}</style></head><body>\
              <a id=\"l_plain\" href=\"/plain\">Plain Link</a>\
              <a id=\"l_blank\" href=\"/blank-default\" target=\"_blank\">Blank Default</a>\
              </body></html>"
                .to_vec(),
        ),
        "/blank-default" => {
            blank_default_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Blank Default</title></head><body>default window</body></html>"
                    .to_vec(),
            )
        }
        "/plain" => {
            plain_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Plain Target</title><style>html,body{margin:0;padding:0;height:100vh;}a{display:block;width:100vw;height:100vh;line-height:100vh;text-align:center;font-size:28px;}</style></head><body>\
                  <a id=\"l_blank_custom\" href=\"/blank-custom\" target=\"_blank\">Blank Custom</a>\
                  </body></html>"
                    .to_vec(),
            )
        }
        "/blank-custom" => {
            blank_custom_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Blank Custom</title><style>html,body{margin:0;padding:0;height:100vh;}a{display:block;width:100vw;height:100vh;line-height:100vh;text-align:center;font-size:28px;}</style></head><body>\
                  <a id=\"l_unbound\" href=\"/unbound-ignored\">Unbound Target</a>\
                  </body></html>"
                    .to_vec(),
            )
        }
        "/unbound-ignored" => {
            unbound_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Unbound Should Not Open</title></head><body>unexpected</body></html>"
                    .to_vec(),
            )
        }
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    }
    });

    let work_dir = SmokeWorkDir::new("cef-shift-click-and-custom-link-bindings");
    let mut session = VetraSession::spawn(&work_dir, "cef");
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely or did not open GPUI window"
    );

    let links_url = server.url("/links");
    let plain_url = server.url("/plain");
    let blank_custom_url = server.url("/blank-custom");

    work_dir.write_profile(
        "init.js",
        format!("vetra.tabs.navigate(\"{links_url}\");\n"),
    );
    assert!(
        session.wait_for_log("Tab TabId(1) loading=false", Duration::from_secs(10)),
        "links page did not finish loading\nLOG:\n{}",
        work_dir.read_profile("vetra.log")
    );
    std::thread::sleep(Duration::from_millis(220));

    let pid = session.pid();
    let win1_hwnd = find_live_gpui_window_hwnd(pid);
    let cef1_hwnd = find_cef_widget_child_hwnd(win1_hwnd);
    assert!(
        !cef1_hwnd.is_null(),
        "expected live CEF child HWND in Window 1"
    );

    let (cw1, ch1) = client_dims(cef1_hwnd);
    let cw1 = cw1.max(60);
    let ch1 = ch1.max(60);

    // 1. Default Chrome binding: Shift + Left-click on <a target="_blank"> (bottom 50vh) must open
    //    a second full regular browser window while keeping Window 1 on "Links Hub • Vetra".
    let x = cw1 / 2;
    let y_bottom = (ch1 * 3) / 4;
    let lparam_bottom: isize = ((y_bottom as isize) << 16) | ((x as isize) & 0xFFFF);
    unsafe {
        let _ = PostMessageW(
            cef1_hwnd,
            WM_LBUTTONDOWN,
            MK_LBUTTON | MK_SHIFT,
            lparam_bottom,
        );
        let _ = PostMessageW(cef1_hwnd, WM_LBUTTONUP, MK_SHIFT, lparam_bottom);
    }

    let mut win2_hwnd: windows_sys::Win32::Foundation::HWND = std::ptr::null_mut();
    let win2_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < win2_deadline {
        unsafe {
            let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
        }
        for cand in find_all_gpui_window_hwnds(pid) {
            if cand == win1_hwnd {
                continue;
            }
            let (w, h) = client_dims(cand);
            if w >= 700 && h >= 500 {
                unsafe {
                    let _ = PostMessageW(cand, WM_PAINT, 0, 0);
                }
                if !find_cef_widget_child_hwnd(cand).is_null()
                    && read_window_title(cand) == "Blank Default • Vetra"
                {
                    win2_hwnd = cand;
                    break;
                }
            }
        }
        if !win2_hwnd.is_null() && blank_default_hit.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !win2_hwnd.is_null()
            && blank_default_hit.load(Ordering::Acquire)
            && read_window_title(win1_hwnd) == "Links Hub • Vetra",
        "expected Shift+Click on <a target=\"_blank\"> to open a second regular browser window on Blank Default while keeping Window 1 on Links Hub (win2={win2_hwnd:?}, win1_title={:?})\nLOG:\n{}",
        read_window_title(win1_hwnd),
        work_dir.read_profile("vetra.log")
    );

    // Close Window 2 by middle-clicking its sole tab in `#tab-bar` (`WM_CLOSE` on one of two
    // regular windows intentionally opens the multi-window close confirmation modal).
    unsafe {
        let _ = PostMessageW(win2_hwnd, WM_PAINT, 0, 0);
    }
    std::thread::sleep(Duration::from_millis(60));
    const WM_MBUTTONDOWN: u32 = 0x0207;
    const WM_MBUTTONUP: u32 = 0x0208;
    const MK_MBUTTON: usize = 0x0010;
    let tab0_lparam: isize = (18isize << 16) | 96isize;
    unsafe {
        let _ = PostMessageW(win2_hwnd, WM_MBUTTONDOWN, MK_MBUTTON, tab0_lparam);
        let _ = PostMessageW(win2_hwnd, WM_MBUTTONUP, 0, tab0_lparam);
    }
    let close_w2_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < close_w2_deadline && unsafe { IsWindow(win2_hwnd) } != 0 {
        unsafe {
            let _ = PostMessageW(win2_hwnd, WM_PAINT, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(
        unsafe { IsWindow(win2_hwnd) },
        0,
        "expected secondary window to close cleanly when its sole tab is middle-clicked"
    );

    // 2. Steal Shift+Click onto ForegroundTab (action-oriented link_open.foreground_tab) in
    //    settings.cfg and verify live hot-reload across both plain <a href="/plain"> and
    //    <a href="/blank-custom" target="_blank">.
    let settings_path = work_dir.profile_dir().join("settings.cfg");
    let mut custom_settings = vetra_core::AppSettings::load_from_file(&settings_path);
    let _ = custom_settings.link_clicks.assign_gesture(
        vetra_core::LinkOpenAction::ForegroundTab,
        None,
        vetra_core::LinkClickGesture::ShiftClick,
        true,
    );
    custom_settings
        .save_to_file(&settings_path)
        .expect("write custom settings.cfg");
    std::thread::sleep(Duration::from_millis(320));
    unsafe {
        let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
    }

    let y_top = ch1 / 4;
    let lparam_top: isize = ((y_top as isize) << 16) | ((x as isize) & 0xFFFF);
    unsafe {
        let _ = PostMessageW(cef1_hwnd, WM_LBUTTONDOWN, MK_LBUTTON | MK_SHIFT, lparam_top);
        let _ = PostMessageW(cef1_hwnd, WM_LBUTTONUP, MK_SHIFT, lparam_top);
    }

    let plain_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < plain_deadline {
        unsafe {
            let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
        }
        if plain_hit.load(Ordering::Acquire)
            && read_window_title(win1_hwnd) == "Plain Target • Vetra"
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        read_window_title(win1_hwnd),
        "Plain Target • Vetra",
        "expected remapped Shift+Click on plain <a> to activate Plain Target tab in Window 1"
    );
    assert_eq!(
        find_all_gpui_window_hwnds(pid).len(),
        1,
        "remapped Shift+Click must not spawn a second window"
    );

    // Wait past TAB_SWITCH_HIDE_GRACE (120ms) so `find_cef_widget_child_hwnd` resolves the
    // newly active `/plain` tab, then Shift+Click its `<a target="_blank" href="/blank-custom">`.
    std::thread::sleep(Duration::from_millis(220));
    let cef_plain_hwnd = find_cef_widget_child_hwnd(win1_hwnd);
    assert!(
        !cef_plain_hwnd.is_null(),
        "expected visible CEF child HWND for /plain"
    );
    let (cw_p, ch_p) = client_dims(cef_plain_hwnd);
    let lparam_mid: isize =
        (((ch_p.max(60) / 2) as isize) << 16) | (((cw_p.max(60) / 2) as isize) & 0xFFFF);
    unsafe {
        let _ = PostMessageW(
            cef_plain_hwnd,
            WM_LBUTTONDOWN,
            MK_LBUTTON | MK_SHIFT,
            lparam_mid,
        );
        let _ = PostMessageW(cef_plain_hwnd, WM_LBUTTONUP, MK_SHIFT, lparam_mid);
    }

    let custom_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < custom_deadline {
        unsafe {
            let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
        }
        if blank_custom_hit.load(Ordering::Acquire)
            && read_window_title(win1_hwnd) == "Blank Custom • Vetra"
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        read_window_title(win1_hwnd),
        "Blank Custom • Vetra",
        "expected remapped Shift+Click on <a target=\"_blank\"> to activate Blank Custom tab in Window 1"
    );
    assert_eq!(
        find_all_gpui_window_hwnds(pid).len(),
        1,
        "remapped Shift+Click on <a target=\"_blank\"> must not spawn a second window"
    );

    // 3. Unbind Shift+Click completely (as when clicking `×` on its chip in settings) and
    //    verify Shift+Click on `/blank-custom`'s link is ignored without opening a tab/window.
    assert!(
        custom_settings
            .link_clicks
            .gestures_for(vetra_core::LinkOpenAction::ForegroundTab)
            .contains(&vetra_core::LinkClickGesture::ShiftClick),
        "expected Shift+Click to be assigned to ForegroundTab before unbinding"
    );
    if let Some(shift_idx) = custom_settings
        .link_clicks
        .gestures_for(vetra_core::LinkOpenAction::ForegroundTab)
        .iter()
        .position(|&g| g == vetra_core::LinkClickGesture::ShiftClick)
    {
        assert!(
            custom_settings
                .link_clicks
                .remove_gesture_at(vetra_core::LinkOpenAction::ForegroundTab, shift_idx)
        );
    }
    custom_settings
        .save_to_file(&settings_path)
        .expect("write unbound Shift+Click settings.cfg");
    std::thread::sleep(Duration::from_millis(320));
    unsafe {
        let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
    }
    let cef_blank_hwnd = find_cef_widget_child_hwnd(win1_hwnd);
    assert!(
        !cef_blank_hwnd.is_null(),
        "expected visible CEF child HWND for /blank-custom"
    );
    let (cw_b, ch_b) = client_dims(cef_blank_hwnd);
    let lparam_blank: isize =
        (((ch_b.max(60) / 2) as isize) << 16) | (((cw_b.max(60) / 2) as isize) & 0xFFFF);
    unsafe {
        let _ = PostMessageW(
            cef_blank_hwnd,
            WM_LBUTTONDOWN,
            MK_LBUTTON | MK_SHIFT,
            lparam_blank,
        );
        let _ = PostMessageW(cef_blank_hwnd, WM_LBUTTONUP, MK_SHIFT, lparam_blank);
    }
    let ignore_until = Instant::now() + Duration::from_millis(550);
    while Instant::now() < ignore_until {
        unsafe {
            let _ = PostMessageW(win1_hwnd, WM_PAINT, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !unbound_hit.load(Ordering::Acquire),
        "expected unbound Shift+Click to be ignored without loading /unbound-ignored"
    );
    assert_eq!(
        read_window_title(win1_hwnd),
        "Blank Custom • Vetra",
        "unbound Shift+Click must keep Blank Custom active"
    );
    assert_eq!(
        find_all_gpui_window_hwnds(pid).len(),
        1,
        "unbound Shift+Click must not spawn a second window"
    );

    std::thread::sleep(Duration::from_millis(250));
    let clean = session.close_gracefully(win1_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();
    let log = work_dir.read_profile("vetra.log");
    server.stop();

    assert_no_fatal_logs("cef-shift-click-and-custom-link-bindings", &stdout, &stderr);
    assert!(
        clean,
        "expected clean exit after Shift+Click and custom link-click binding checks\nLOG:\n{log}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );

    let saved =
        vetra_core::SavedSession::load_from_file(&work_dir.profile_dir().join("session.cfg"))
            .expect("expected persisted session.cfg after clean exit");
    let urls: Vec<String> = saved.tabs.iter().map(|t| t.url.clone()).collect();
    assert_eq!(
        saved.active_index, 2,
        "expected Blank Custom tab to remain active"
    );
    assert_eq!(urls, vec![links_url, plain_url, blank_custom_url]);
}
