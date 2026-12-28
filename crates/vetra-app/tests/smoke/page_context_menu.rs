#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    find_all_gpui_window_hwnds, find_cef_widget_child_hwnd, find_live_gpui_window_hwnd,
    find_secondary_gpui_window_hwnd, lock_live_smoke, post_right_click, pump_window_paint,
    read_popup_menu_snapshot, read_window_title,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::Arc;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};

#[cfg(all(feature = "cef", target_os = "windows"))]
fn clear_windows_clipboard_for_test() {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) != 0 {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
        }
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn probe_clipboard_copied_image() -> Option<(usize, i32, i32, bool)> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const CF_DIB_FMT: u32 = 8;
    const CF_DIBV5_FMT: u32 = 17;
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

    unsafe {
        let png_name: [u16; 4] = [b'P' as u16, b'N' as u16, b'G' as u16, 0];
        let png_fmt = RegisterClipboardFormatW(png_name.as_ptr());
        if png_fmt == 0
            || IsClipboardFormatAvailable(png_fmt) == 0
            || IsClipboardFormatAvailable(CF_DIB_FMT) == 0
        {
            return None;
        }
        let has_dibv5 = IsClipboardFormatAvailable(CF_DIBV5_FMT) != 0;
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }

        let mut png_len = 0usize;
        let h_png = GetClipboardData(png_fmt);
        if !h_png.is_null() {
            let sz = GlobalSize(h_png);
            let ptr = GlobalLock(h_png).cast::<u8>();
            if !ptr.is_null() && sz >= PNG_SIG.len() {
                let slice = std::slice::from_raw_parts(ptr, sz);
                if &slice[..PNG_SIG.len()] == PNG_SIG {
                    png_len = sz;
                }
                let _ = GlobalUnlock(h_png);
            }
        }

        let mut dib_dims = None;
        let h_dib = GetClipboardData(CF_DIB_FMT);
        if !h_dib.is_null() {
            let sz = GlobalSize(h_dib);
            let ptr = GlobalLock(h_dib).cast::<u8>();
            if !ptr.is_null() && sz >= 16 {
                let slice = std::slice::from_raw_parts(ptr, 16);
                let w = i32::from_le_bytes(slice[4..8].try_into().ok()?);
                let h = i32::from_le_bytes(slice[8..12].try_into().ok()?).abs();
                dib_dims = Some((w, h));
                let _ = GlobalUnlock(h_dib);
            }
        }

        let _ = CloseClipboard();
        let (w, h) = dib_dims?;
        (png_len > 0).then_some((png_len, w, h, has_dibv5))
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn probe_clipboard_unicode_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const CF_UNICODETEXT_FMT: u32 = 13;

    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT_FMT) == 0
            || OpenClipboard(std::ptr::null_mut()) == 0
        {
            return None;
        }
        let mut out = None;
        let h_txt = GetClipboardData(CF_UNICODETEXT_FMT);
        if !h_txt.is_null() {
            let sz_bytes = GlobalSize(h_txt);
            let ptr = GlobalLock(h_txt).cast::<u16>();
            if !ptr.is_null() && sz_bytes >= 2 {
                let max_words = sz_bytes / 2;
                let words = std::slice::from_raw_parts(ptr, max_words);
                let len = words.iter().position(|&c| c == 0).unwrap_or(max_words);
                out = Some(String::from_utf16_lossy(&words[..len]));
                let _ = GlobalUnlock(h_txt);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
fn wait_for_popup_hwnd(
    session: &mut VetraSession,
    pid: u32,
    exclude: &[windows_sys::Win32::Foundation::HWND],
    timeout: Duration,
) -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        assert!(
            session.is_running(),
            "vetra exited prematurely while waiting for popup menu HWND"
        );
        for candidate in find_all_gpui_window_hwnds(pid) {
            if !exclude.contains(&candidate) && unsafe { IsWindowVisible(candidate) } != 0 {
                return candidate;
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    std::ptr::null_mut()
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn page_context_menu_supports_open_link_submenu_image_save_stop_and_mhtml_export_in_cef() {
    let _live_guard = lock_live_smoke();

    // Minimal valid 1x1 blue PNG.
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0x60,
        0x60, 0xF8, 0x0F, 0x00, 0x01, 0x04, 0x01, 0x00, 0x5F, 0xE2, 0x2F, 0x54, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let target_hit = Arc::new(AtomicBool::new(false));
    let target_hit_srv = target_hit.clone();
    let main_page_hits = Arc::new(AtomicUsize::new(0));
    let main_page_hits_srv = main_page_hits.clone();
    let subframe_hits = Arc::new(AtomicUsize::new(0));
    let subframe_hits_srv = subframe_hits.clone();

    let mut server = LocalHttpServer::start(move |path| match path {
        "/ctx-page" => {
            main_page_hits_srv.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                br#"<!doctype html><html><head><title>Context Demo</title>
<style>
  html, body { margin: 0; padding: 0; background: #141820; color: #eee; font-family: sans-serif; }
  #lnk { position: fixed; left: 16px; top: 16px; width: 240px; height: 64px; display: block; background: #223; }
  #pic { position: fixed; left: 16px; top: 100px; width: 240px; height: 80px; display: block; }
  #subf { position: fixed; left: 16px; top: 200px; width: 240px; height: 80px; border: 0; background: #1d2633; }
</style></head><body>
<a id="lnk" href="/target-article">Read Full Article</a>
<img id="pic" src="/tiny.png" alt="Sample">
<iframe id="subf" src="/subframe-box"></iframe>
<p style="margin-top:320px;">MHTML Snapshot Body Marker</p>
</body></html>"#
                    .to_vec(),
            )
        }
        "/subframe-box" => {
            subframe_hits_srv.fetch_add(1, Ordering::AcqRel);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><body style='margin:0;background:#1d2633;color:#cfe;'>Embedded Frame</body></html>"
                    .to_vec(),
            )
        }
        "/tiny.png" => ("200 OK", "image/png", TINY_PNG.to_vec()),
        "/target-article" => {
            target_hit_srv.store(true, Ordering::Release);
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Target Article</title></head><body>ok</body></html>"
                    .to_vec(),
            )
        }
        "/slow-loading" => {
            std::thread::sleep(Duration::from_millis(2200));
            (
                "200 OK",
                "text/html; charset=utf-8",
                b"<!doctype html><html><head><title>Slow Page</title></head><body>done</body></html>"
                    .to_vec(),
            )
        }
        _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
    });

    let work_dir = SmokeWorkDir::new("page-ctx-menu");
    let auto_save_dir = work_dir.root().join("auto_saves");
    std::fs::create_dir_all(&auto_save_dir).expect("create auto_saves dir");
    work_dir.write_profile("settings.cfg", "language = ru\n");

    let auto_save_env = auto_save_dir.to_string_lossy().to_string();
    let mut session = VetraSession::spawn_with(
        &work_dir,
        "cef",
        "",
        &[],
        &[("VETRA_TEST_AUTO_SAVE_DIR", auto_save_env.as_str())],
    );
    assert!(
        session.wait_for_log("GPUI window opened", Duration::from_secs(12)),
        "vetra exited prematurely or did not open GPUI window"
    );
    let pid = session.pid();
    let main_hwnd = find_live_gpui_window_hwnd(pid);

    let page_url = server.url("/ctx-page");
    work_dir.write_profile("init.js", format!("vetra.tabs.navigate(\"{page_url}\");\n"));
    assert!(
        session.wait_for_log("Tab TabId(1) loading=false", Duration::from_secs(10)),
        "context test page did not finish loading"
    );
    std::thread::sleep(Duration::from_millis(250));

    let cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(!cef_hwnd.is_null(), "expected live CEF child HWND");

    // 1. Right-click plain page background -> verify Russian items and Save Page As (.mhtml).
    post_right_click(cef_hwnd, 420, 320);
    let page_menu_hwnd =
        wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(4));
    assert!(
        !page_menu_hwnd.is_null(),
        "expected native GPUI page context menu popup HWND after right-clicking web page"
    );
    let plain_snap = read_popup_menu_snapshot(&work_dir, page_menu_hwnd);
    assert!(
        plain_snap
            .find_item("page-ctx-reload")
            .is_some_and(|i| i.label == "Обновить" && !i.disabled),
        "expected enabled 'Обновить' item in plain page context menu: {:?}",
        plain_snap.items
    );
    assert!(
        plain_snap
            .find_item("page-ctx-save-as")
            .is_some_and(|i| i.label == "Сохранить страницу как..." && !i.disabled),
        "expected enabled 'Сохранить страницу как...' item in plain page context menu: {:?}",
        plain_snap.items
    );
    assert!(
        plain_snap
            .find_item("page-ctx-print")
            .is_some_and(|i| i.label == "Печать..." && !i.disabled),
        "expected enabled 'Печать...' item in plain page context menu: {:?}",
        plain_snap.items
    );
    assert!(
        plain_snap.find_item("page-ctx-this-frame").is_none(),
        "top-level page background outside <iframe> must NOT show 'Этот фрейм': {:?}",
        plain_snap.items
    );
    // Replace an already-open page context menu directly via a second right-click to ensure
    // tearing down the superseded popup logs zero `window not found` errors.
    post_right_click(cef_hwnd, 430, 310);
    let replaced_page_menu_hwnd = wait_for_popup_hwnd(
        &mut session,
        pid,
        &[main_hwnd, page_menu_hwnd],
        Duration::from_secs(4),
    );
    assert!(
        !replaced_page_menu_hwnd.is_null(),
        "expected replacement page context menu popup HWND on consecutive right-click"
    );
    click_popup_menu_item(&work_dir, replaced_page_menu_hwnd, "page-ctx-save-as");

    let expected_mhtml = auto_save_dir.join("Context Demo.mhtml");
    let save_deadline = Instant::now() + Duration::from_secs(6);
    let mut mhtml_content = String::new();
    while Instant::now() < save_deadline {
        if let Ok(raw) = std::fs::read_to_string(&expected_mhtml)
            && raw.contains("MHTML Snapshot Body Marker")
        {
            mhtml_content = raw;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        mhtml_content.contains("Multipart")
            || mhtml_content.contains("multipart/related")
            || mhtml_content.contains("Saved by Blink"),
        "expected valid .mhtml archive at {}, got len={}",
        expected_mhtml.display(),
        mhtml_content.len()
    );

    // Wait for menu fade-out to complete before opening the next menu.
    std::thread::sleep(Duration::from_millis(220));

    // 1b. Right-click inside <iframe id="subf"> -> verify 'Этот фрейм' appears, copies iframe URL, and reloads only the iframe.
    clear_windows_clipboard_for_test();
    post_right_click(cef_hwnd, 60, 230);
    let iframe_menu_hwnd =
        wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(4));
    assert!(
        !iframe_menu_hwnd.is_null(),
        "expected context menu HWND inside <iframe>"
    );
    let iframe_snap = read_popup_menu_snapshot(&work_dir, iframe_menu_hwnd);
    assert!(
        iframe_snap
            .find_item("page-ctx-this-frame")
            .is_some_and(|i| i.label == "Этот фрейм" && !i.disabled),
        "expected enabled 'Этот фрейм' submenu when right-clicking inside <iframe>: {:?}",
        iframe_snap.items
    );
    click_popup_menu_item(&work_dir, iframe_menu_hwnd, "page-ctx-this-frame");
    let iframe_sub_hwnd = wait_for_popup_hwnd(
        &mut session,
        pid,
        &[main_hwnd, iframe_menu_hwnd],
        Duration::from_secs(3),
    );
    assert!(
        !iframe_sub_hwnd.is_null(),
        "expected 'Этот фрейм' submenu popup HWND"
    );
    let iframe_sub_snap = read_popup_menu_snapshot(&work_dir, iframe_sub_hwnd);
    for expected_frame_id in [
        "page-ctx-frame-reload",
        "page-ctx-frame-open-new-tab",
        "page-ctx-frame-copy-url",
        "page-ctx-frame-view-source",
    ] {
        assert!(
            iframe_sub_snap
                .find_item(expected_frame_id)
                .is_some_and(|i| !i.disabled),
            "expected enabled {expected_frame_id} in 'Этот фрейм' submenu: {:?}",
            iframe_sub_snap.items
        );
    }
    click_popup_menu_item(&work_dir, iframe_sub_hwnd, "page-ctx-frame-copy-url");
    let expected_subframe_url = server.url("/subframe-box");
    let frame_clip_deadline = Instant::now() + Duration::from_secs(4);
    let mut copied_frame_url = None;
    while Instant::now() < frame_clip_deadline {
        if let Some(txt) = probe_clipboard_unicode_text()
            && !txt.is_empty()
        {
            copied_frame_url = Some(txt);
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(
        copied_frame_url.as_deref(),
        Some(expected_subframe_url.as_str()),
        "expected 'Копировать адрес фрейма' to copy embedded iframe URL"
    );
    clear_windows_clipboard_for_test();
    std::thread::sleep(Duration::from_millis(220));

    let main_hits_before_frame_reload = main_page_hits.load(Ordering::Acquire);
    let sub_hits_before_frame_reload = subframe_hits.load(Ordering::Acquire);
    post_right_click(cef_hwnd, 60, 230);
    let iframe_menu_hwnd2 =
        wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(4));
    assert!(
        !iframe_menu_hwnd2.is_null(),
        "expected second context menu HWND inside <iframe>"
    );
    click_popup_menu_item(&work_dir, iframe_menu_hwnd2, "page-ctx-this-frame");
    let iframe_sub_hwnd2 = wait_for_popup_hwnd(
        &mut session,
        pid,
        &[main_hwnd, iframe_menu_hwnd2],
        Duration::from_secs(3),
    );
    assert!(
        !iframe_sub_hwnd2.is_null(),
        "expected second 'Этот фрейм' submenu popup HWND"
    );
    click_popup_menu_item(&work_dir, iframe_sub_hwnd2, "page-ctx-frame-reload");
    let reload_frame_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < reload_frame_deadline
        && subframe_hits.load(Ordering::Acquire) <= sub_hits_before_frame_reload
    {
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(
        subframe_hits.load(Ordering::Acquire) > sub_hits_before_frame_reload,
        "expected 'Перезагрузить фрейм' to reload /subframe-box"
    );
    assert_eq!(
        main_page_hits.load(Ordering::Acquire),
        main_hits_before_frame_reload,
        "'Перезагрузить фрейм' must reload only the embedded iframe without reloading main page"
    );
    std::thread::sleep(Duration::from_millis(220));

    // 2. Right-click link -> verify Copy Link Text / URL and 'Открыть ссылку' submenu (no parent navigation).
    post_right_click(cef_hwnd, 60, 40);
    let link_menu_hwnd =
        wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(4));
    assert!(!link_menu_hwnd.is_null(), "expected link context menu HWND");
    let link_snap = read_popup_menu_snapshot(&work_dir, link_menu_hwnd);
    assert!(
        link_snap.find_item("page-ctx-copy-link-url").is_some(),
        "expected Copy Link Address item: {:?}",
        link_snap.items
    );
    assert!(
        link_snap.find_item("page-ctx-copy-link-text").is_some(),
        "expected Copy Link Text item for non-empty link text: {:?}",
        link_snap.items
    );
    for expected_general_id in [
        "page-ctx-reload",
        "page-ctx-save-as",
        "page-ctx-print",
        "page-ctx-copy-page-url",
        "page-ctx-view-source",
    ] {
        assert!(
            link_snap
                .find_item(expected_general_id)
                .is_some_and(|i| !i.disabled),
            "expected general page item {expected_general_id} to remain available on link menu: {:?}",
            link_snap.items
        );
    }
    click_popup_menu_item(&work_dir, link_menu_hwnd, "page-ctx-open-link");
    std::thread::sleep(Duration::from_millis(120));
    assert!(
        !target_hit.load(Ordering::Acquire),
        "clicking parent 'Открыть ссылку' row must open submenu without navigating directly"
    );

    let submenu_hwnd = wait_for_popup_hwnd(
        &mut session,
        pid,
        &[main_hwnd, link_menu_hwnd],
        Duration::from_secs(3),
    );
    assert!(
        !submenu_hwnd.is_null(),
        "expected 'Открыть ссылку' submenu popup HWND"
    );
    let sub_snap = read_popup_menu_snapshot(&work_dir, submenu_hwnd);
    for expected_sub_id in [
        "page-ctx-open-link-new-tab",
        "page-ctx-open-link-bg-tab",
        "page-ctx-open-link-new-window",
        "page-ctx-open-link-anon-window",
    ] {
        assert!(
            sub_snap.find_item(expected_sub_id).is_some(),
            "missing {expected_sub_id} in Open Link submenu: {:?}",
            sub_snap.items
        );
    }
    click_popup_menu_item(&work_dir, submenu_hwnd, "page-ctx-open-link-bg-tab");

    let bg_deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < bg_deadline && !target_hit.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        target_hit.load(Ordering::Acquire),
        "expected 'В фоновой вкладке' submenu action to load /target-article"
    );
    assert_eq!(
        read_window_title(main_hwnd),
        "Context Demo • Vetra",
        "background tab open from submenu must keep Context Demo tab active"
    );
    let dismiss_deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < dismiss_deadline
        && !find_secondary_gpui_window_hwnd(pid, main_hwnd).is_null()
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        find_secondary_gpui_window_hwnd(pid, main_hwnd).is_null(),
        "menus must dismiss cleanly after clicking submenu action"
    );
    std::thread::sleep(Duration::from_millis(220));

    // 3. Right-click image -> verify Copy Image puts PNG + CF_DIBV5 + CF_DIB onto OS clipboard,
    //    and Save Image As... downloads tiny.png.
    clear_windows_clipboard_for_test();
    post_right_click(cef_hwnd, 60, 130);
    let copy_img_menu_hwnd =
        wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(4));
    assert!(
        !copy_img_menu_hwnd.is_null(),
        "expected image context menu HWND for Copy Image"
    );
    let copy_img_snap = read_popup_menu_snapshot(&work_dir, copy_img_menu_hwnd);
    assert!(
        copy_img_snap
            .find_item("page-ctx-copy-image")
            .is_some_and(|i| !i.disabled),
        "expected enabled Copy Image item: {:?}",
        copy_img_snap.items
    );
    for expected_general_id in [
        "page-ctx-reload",
        "page-ctx-save-as",
        "page-ctx-print",
        "page-ctx-copy-page-url",
        "page-ctx-view-source",
    ] {
        assert!(
            copy_img_snap
                .find_item(expected_general_id)
                .is_some_and(|i| !i.disabled),
            "expected general page item {expected_general_id} to remain available on image menu: {:?}",
            copy_img_snap.items
        );
    }
    click_popup_menu_item(&work_dir, copy_img_menu_hwnd, "page-ctx-copy-image");

    let clip_deadline = Instant::now() + Duration::from_secs(6);
    let mut copied_clip = None;
    while Instant::now() < clip_deadline {
        if let Some(found) = probe_clipboard_copied_image() {
            copied_clip = Some(found);
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let (clip_png_len, clip_dib_w, clip_dib_h, has_dibv5) = copied_clip
        .expect("expected Copy Image to populate Windows clipboard with PNG + CF_DIBV5 + CF_DIB");
    assert!(clip_png_len > 24, "expected non-empty PNG clipboard data");
    assert_eq!(
        (clip_dib_w, clip_dib_h),
        (1, 1),
        "expected 1x1 DIB dimensions"
    );
    assert!(
        has_dibv5,
        "expected CF_DIBV5 clipboard format alongside PNG and CF_DIB"
    );
    clear_windows_clipboard_for_test();
    std::thread::sleep(Duration::from_millis(220));

    post_right_click(cef_hwnd, 60, 130);
    let img_menu_hwnd =
        wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(4));
    assert!(!img_menu_hwnd.is_null(), "expected image context menu HWND");
    let img_snap = read_popup_menu_snapshot(&work_dir, img_menu_hwnd);
    assert!(
        img_snap
            .find_item("page-ctx-copy-image-url")
            .is_some_and(|i| !i.disabled),
        "expected enabled Copy Image Address item: {:?}",
        img_snap.items
    );
    click_popup_menu_item(&work_dir, img_menu_hwnd, "page-ctx-save-image-as");

    let expected_png = auto_save_dir.join("tiny.png");
    let png_deadline = Instant::now() + Duration::from_secs(6);
    let mut saved_png = Vec::new();
    while Instant::now() < png_deadline {
        pump_window_paint(main_hwnd);
        if let Ok(bytes) = std::fs::read(&expected_png)
            && bytes == TINY_PNG
        {
            saved_png = bytes;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        saved_png,
        TINY_PNG,
        "expected Save Image As to write exact PNG bytes to {}",
        expected_png.display()
    );
    pump_window_paint(main_hwnd);
    std::thread::sleep(Duration::from_millis(220));

    // 3b. Right-click image again and invoke 'Сохранить страницу как...' directly from the image menu.
    // Saving tiny.png auto-opens the Downloads popup; exclude any currently open secondary popup
    // HWNDs so we wait for the freshly created PageContextMenuView rather than the Downloads popup.
    let _ = std::fs::remove_file(&expected_mhtml);
    let mut pre_existing_popups = vec![main_hwnd];
    for cand in find_all_gpui_window_hwnds(pid) {
        if cand != main_hwnd && !pre_existing_popups.contains(&cand) {
            pre_existing_popups.push(cand);
        }
    }
    post_right_click(cef_hwnd, 60, 130);
    let img_save_page_hwnd = wait_for_popup_hwnd(
        &mut session,
        pid,
        &pre_existing_popups,
        Duration::from_secs(4),
    );
    assert!(
        !img_save_page_hwnd.is_null(),
        "expected image context menu HWND for Save Page As"
    );
    click_popup_menu_item(&work_dir, img_save_page_hwnd, "page-ctx-save-as");
    let img_mhtml_deadline = Instant::now() + Duration::from_secs(6);
    let mut img_mhtml_content = String::new();
    while Instant::now() < img_mhtml_deadline {
        if let Ok(raw) = std::fs::read_to_string(&expected_mhtml)
            && raw.contains("MHTML Snapshot Body Marker")
        {
            img_mhtml_content = raw;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        img_mhtml_content.contains("Saved by Blink") || img_mhtml_content.contains("Multipart"),
        "expected 'Сохранить страницу как...' clicked on an <img> to export full page .mhtml, got len={}\nSTDOUT:\n{}\nSTDERR:\n{}",
        img_mhtml_content.len(),
        session.stdout(),
        session.stderr()
    );
    std::thread::sleep(Duration::from_millis(220));

    // 4. Click 'Исходный код страницы' -> verify view-source: stays in tab title AND tab URL.
    post_right_click(cef_hwnd, 420, 320);
    let vs_trigger_hwnd =
        wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(4));
    assert!(
        !vs_trigger_hwnd.is_null(),
        "expected plain page context menu HWND before View Page Source"
    );
    click_popup_menu_item(&work_dir, vs_trigger_hwnd, "page-ctx-view-source");

    let expected_vs_url = format!("view-source:{page_url}");
    let stripped_host_path = page_url.strip_prefix("http://").unwrap_or(&page_url);
    let expected_vs_tab_title = format!("view-source:{stripped_host_path}");
    let expected_vs_win_title = format!("{expected_vs_tab_title} • Vetra");
    let vs_load_deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < vs_load_deadline {
        if session
            .stdout()
            .matches("Tab TabId(3) loading=false")
            .count()
            >= 1
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    // Give DisplayHandler + NavigationEntryVisitor reconciliation time to settle.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        read_window_title(main_hwnd),
        expected_vs_win_title,
        "View Page Source tab title must keep 'view-source:' prefix after load settles"
    );

    clear_windows_clipboard_for_test();
    let vs_cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    assert!(
        !vs_cef_hwnd.is_null(),
        "expected live CEF child HWND for view-source tab"
    );
    post_right_click(vs_cef_hwnd, 420, 320);
    let vs_menu_hwnd = wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(4));
    assert!(
        !vs_menu_hwnd.is_null(),
        "expected context menu HWND on view-source tab"
    );
    let vs_snap = read_popup_menu_snapshot(&work_dir, vs_menu_hwnd);
    assert!(
        vs_snap
            .find_item("page-ctx-view-source")
            .is_some_and(|i| i.disabled),
        "View Page Source item must be disabled when already on a view-source: tab: {:?}",
        vs_snap.items
    );
    click_popup_menu_item(&work_dir, vs_menu_hwnd, "page-ctx-copy-page-url");

    let url_clip_deadline = Instant::now() + Duration::from_secs(4);
    let mut copied_vs_url = None;
    while Instant::now() < url_clip_deadline {
        if let Some(txt) = probe_clipboard_unicode_text()
            && !txt.is_empty()
        {
            copied_vs_url = Some(txt);
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(
        copied_vs_url.as_deref(),
        Some(expected_vs_url.as_str()),
        "expected View Page Source tab URL to preserve full 'view-source:http://...' prefix"
    );
    clear_windows_clipboard_for_test();
    std::thread::sleep(Duration::from_millis(220));

    // 5. Start slow navigation -> right-click while loading -> verify 'Остановить' replaces 'Обновить'.
    let slow_url = server.url("/slow-loading");
    work_dir.write_profile("init.js", format!("vetra.tabs.navigate(\"{slow_url}\");\n"));
    let load_start_deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < load_start_deadline {
        if session
            .stdout()
            .matches("Tab TabId(3) loading=true")
            .count()
            >= 1
            || session
                .stdout()
                .matches("Tab TabId(1) loading=true")
                .count()
                >= 2
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let active_cef_hwnd = find_cef_widget_child_hwnd(main_hwnd);
    post_right_click(active_cef_hwnd, 420, 320);
    let loading_menu_hwnd =
        wait_for_popup_hwnd(&mut session, pid, &[main_hwnd], Duration::from_secs(2));
    assert!(
        !loading_menu_hwnd.is_null(),
        "expected page context menu HWND while tab is loading"
    );
    let loading_snap = read_popup_menu_snapshot(&work_dir, loading_menu_hwnd);
    assert!(
        loading_snap
            .find_item("page-ctx-stop")
            .is_some_and(|i| i.label == "Остановить" && !i.disabled),
        "expected 'Остановить' instead of 'Обновить' while loading: {:?}",
        loading_snap.items
    );
    click_popup_menu_item(&work_dir, loading_menu_hwnd, "page-ctx-stop");
    std::thread::sleep(Duration::from_millis(220));

    let clean = session.close_gracefully(main_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = session.finish_and_read_logs();
    server.stop();

    assert!(
        clean,
        "expected clean close after page context menu smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("CEF page context menu smoke test", &stdout, &stderr);
}
