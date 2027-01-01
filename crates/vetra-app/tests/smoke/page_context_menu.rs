#[cfg(all(feature = "cef", target_os = "windows"))]
use crate::common::{
    LocalHttpServer, SmokeWorkDir, VetraSession, assert_no_fatal_logs, click_popup_menu_item,
    find_all_gpui_window_hwnds, find_cef_widget_child_hwnd, find_live_gpui_window_hwnd,
    find_secondary_gpui_window_hwnd, lock_live_smoke_exclusive, post_right_click,
    pump_window_paint, read_popup_menu_snapshot, read_window_title,
};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::path::PathBuf;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::Arc;
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(all(feature = "cef", target_os = "windows"))]
use std::time::{Duration, Instant};
#[cfg(all(feature = "cef", target_os = "windows"))]
use windows_sys::Win32::Foundation::HWND;

// Minimal valid 1x1 blue PNG.
#[cfg(all(feature = "cef", target_os = "windows"))]
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0x60, 0x60, 0xF8, 0x0F,
    0x00, 0x01, 0x04, 0x01, 0x00, 0x5F, 0xE2, 0x2F, 0x54, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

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
        let png_name: [u16; 4] = [u16::from(b'P'), u16::from(b'N'), u16::from(b'G'), 0];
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
    exclude: &[HWND],
    timeout: Duration,
) -> HWND {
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
#[derive(Default)]
struct PageCtxServerState {
    target_hit: Arc<AtomicBool>,
    main_page_hits: Arc<AtomicUsize>,
    subframe_hits: Arc<AtomicUsize>,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl PageCtxServerState {
    fn start_server(&self) -> LocalHttpServer {
        let target_hit = self.target_hit.clone();
        let main_page_hits = self.main_page_hits.clone();
        let subframe_hits = self.subframe_hits.clone();

        LocalHttpServer::start(move |path| match path {
            "/ctx-page" => {
                main_page_hits.fetch_add(1, Ordering::AcqRel);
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
                subframe_hits.fetch_add(1, Ordering::AcqRel);
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    b"<!doctype html><html><body style='margin:0;background:#1d2633;color:#cfe;'>Embedded Frame</body></html>"
                        .to_vec(),
                )
            }
            "/tiny.png" => ("200 OK", "image/png", TINY_PNG.to_vec()),
            "/target-article" => {
                target_hit.store(true, Ordering::Release);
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
        })
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
struct PageCtxHarness<'a> {
    work_dir: &'a SmokeWorkDir,
    auto_save_dir: PathBuf,
    session: VetraSession,
    pid: u32,
    main_hwnd: HWND,
    cef_hwnd: HWND,
}

#[cfg(all(feature = "cef", target_os = "windows"))]
impl PageCtxHarness<'_> {
    fn wait_clipboard_text(timeout: Duration) -> Option<String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(txt) = probe_clipboard_unicode_text()
                && !txt.is_empty()
            {
                return Some(txt);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        None
    }

    fn wait_mhtml_saved(&self, filename: &str, timeout: Duration) -> String {
        let expected = self.auto_save_dir.join(filename);
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Ok(raw) = std::fs::read_to_string(&expected)
                && raw.contains("MHTML Snapshot Body Marker")
            {
                return raw;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        String::new()
    }

    fn verify_plain_page_menu_and_mhtml_export(&mut self) {
        post_right_click(self.cef_hwnd, 420, 320);
        let page_menu_hwnd = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(4),
        );
        assert!(
            !page_menu_hwnd.is_null(),
            "expected native GPUI page context menu popup HWND after right-clicking web page"
        );
        let plain_snap = read_popup_menu_snapshot(self.work_dir, page_menu_hwnd);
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
        // Replace an already-open page context menu directly via a second right-click.
        post_right_click(self.cef_hwnd, 430, 310);
        let replaced_hwnd = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd, page_menu_hwnd],
            Duration::from_secs(4),
        );
        assert!(
            !replaced_hwnd.is_null(),
            "expected replacement page context menu popup HWND on consecutive right-click"
        );
        click_popup_menu_item(self.work_dir, replaced_hwnd, "page-ctx-save-as");

        let mhtml = self.wait_mhtml_saved("Context Demo.mhtml", Duration::from_secs(6));
        assert!(
            mhtml.contains("Multipart")
                || mhtml.contains("multipart/related")
                || mhtml.contains("Saved by Blink"),
            "expected valid .mhtml archive, got len={}",
            mhtml.len()
        );
        std::thread::sleep(Duration::from_millis(220));
    }

    fn verify_iframe_submenu_copy_and_reload(
        &mut self,
        expected_subframe_url: &str,
        state: &PageCtxServerState,
    ) {
        clear_windows_clipboard_for_test();
        post_right_click(self.cef_hwnd, 60, 230);
        let iframe_menu = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(4),
        );
        assert!(
            !iframe_menu.is_null(),
            "expected context menu HWND inside <iframe>"
        );
        let iframe_snap = read_popup_menu_snapshot(self.work_dir, iframe_menu);
        assert!(
            iframe_snap
                .find_item("page-ctx-this-frame")
                .is_some_and(|i| i.label == "Этот фрейм" && !i.disabled),
            "expected enabled 'Этот фрейм' submenu when right-clicking inside <iframe>: {:?}",
            iframe_snap.items
        );
        click_popup_menu_item(self.work_dir, iframe_menu, "page-ctx-this-frame");
        let iframe_sub = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd, iframe_menu],
            Duration::from_secs(3),
        );
        assert!(
            !iframe_sub.is_null(),
            "expected 'Этот фрейм' submenu popup HWND"
        );
        let sub_snap = read_popup_menu_snapshot(self.work_dir, iframe_sub);
        for id in [
            "page-ctx-frame-reload",
            "page-ctx-frame-open-new-tab",
            "page-ctx-frame-copy-url",
            "page-ctx-frame-view-source",
        ] {
            assert!(
                sub_snap.find_item(id).is_some_and(|i| !i.disabled),
                "expected enabled {id} in 'Этот фрейм' submenu: {:?}",
                sub_snap.items
            );
        }
        click_popup_menu_item(self.work_dir, iframe_sub, "page-ctx-frame-copy-url");
        assert_eq!(
            Self::wait_clipboard_text(Duration::from_secs(4)).as_deref(),
            Some(expected_subframe_url),
            "expected 'Копировать адрес фрейма' to copy embedded iframe URL"
        );
        clear_windows_clipboard_for_test();
        std::thread::sleep(Duration::from_millis(220));

        let main_before = state.main_page_hits.load(Ordering::Acquire);
        let sub_before = state.subframe_hits.load(Ordering::Acquire);
        post_right_click(self.cef_hwnd, 60, 230);
        let iframe_menu2 = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(4),
        );
        assert!(
            !iframe_menu2.is_null(),
            "expected second context menu HWND inside <iframe>"
        );
        click_popup_menu_item(self.work_dir, iframe_menu2, "page-ctx-this-frame");
        let iframe_sub2 = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd, iframe_menu2],
            Duration::from_secs(3),
        );
        assert!(
            !iframe_sub2.is_null(),
            "expected second 'Этот фрейм' submenu popup HWND"
        );
        click_popup_menu_item(self.work_dir, iframe_sub2, "page-ctx-frame-reload");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && state.subframe_hits.load(Ordering::Acquire) <= sub_before
        {
            std::thread::sleep(Duration::from_millis(40));
        }
        assert!(
            state.subframe_hits.load(Ordering::Acquire) > sub_before,
            "expected 'Перезагрузить фрейм' to reload /subframe-box"
        );
        assert_eq!(
            state.main_page_hits.load(Ordering::Acquire),
            main_before,
            "'Перезагрузить фрейм' must reload only the embedded iframe without reloading main page"
        );
        std::thread::sleep(Duration::from_millis(220));
    }

    fn verify_link_submenu_opens_bg_tab(&mut self, state: &PageCtxServerState) {
        post_right_click(self.cef_hwnd, 60, 40);
        let link_menu = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(4),
        );
        assert!(!link_menu.is_null(), "expected link context menu HWND");
        let link_snap = read_popup_menu_snapshot(self.work_dir, link_menu);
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
        for id in [
            "page-ctx-reload",
            "page-ctx-save-as",
            "page-ctx-print",
            "page-ctx-copy-page-url",
            "page-ctx-view-source",
        ] {
            assert!(
                link_snap.find_item(id).is_some_and(|i| !i.disabled),
                "expected general page item {id} to remain available on link menu: {:?}",
                link_snap.items
            );
        }
        click_popup_menu_item(self.work_dir, link_menu, "page-ctx-open-link");
        std::thread::sleep(Duration::from_millis(120));
        assert!(
            !state.target_hit.load(Ordering::Acquire),
            "clicking parent 'Открыть ссылку' row must open submenu without navigating directly"
        );

        let submenu = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd, link_menu],
            Duration::from_secs(3),
        );
        assert!(
            !submenu.is_null(),
            "expected 'Открыть ссылку' submenu popup HWND"
        );
        let sub_snap = read_popup_menu_snapshot(self.work_dir, submenu);
        for id in [
            "page-ctx-open-link-new-tab",
            "page-ctx-open-link-bg-tab",
            "page-ctx-open-link-new-window",
            "page-ctx-open-link-anon-window",
        ] {
            assert!(
                sub_snap.find_item(id).is_some(),
                "missing {id} in Open Link submenu: {:?}",
                sub_snap.items
            );
        }
        click_popup_menu_item(self.work_dir, submenu, "page-ctx-open-link-bg-tab");

        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline && !state.target_hit.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            state.target_hit.load(Ordering::Acquire),
            "expected 'В фоновой вкладке' submenu action to load /target-article"
        );
        assert_eq!(
            read_window_title(self.main_hwnd),
            "Context Demo • Vetra",
            "background tab open from submenu must keep Context Demo tab active"
        );
        let dismiss_deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < dismiss_deadline
            && !find_secondary_gpui_window_hwnd(self.pid, self.main_hwnd).is_null()
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            find_secondary_gpui_window_hwnd(self.pid, self.main_hwnd).is_null(),
            "menus must dismiss cleanly after clicking submenu action"
        );
        std::thread::sleep(Duration::from_millis(220));
    }

    fn verify_image_copy_and_save(&mut self) {
        clear_windows_clipboard_for_test();
        post_right_click(self.cef_hwnd, 60, 130);
        let copy_menu = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(4),
        );
        assert!(
            !copy_menu.is_null(),
            "expected image context menu HWND for Copy Image"
        );
        let copy_snap = read_popup_menu_snapshot(self.work_dir, copy_menu);
        assert!(
            copy_snap
                .find_item("page-ctx-copy-image")
                .is_some_and(|i| !i.disabled),
            "expected enabled Copy Image item: {:?}",
            copy_snap.items
        );
        for id in [
            "page-ctx-reload",
            "page-ctx-save-as",
            "page-ctx-print",
            "page-ctx-copy-page-url",
            "page-ctx-view-source",
        ] {
            assert!(
                copy_snap.find_item(id).is_some_and(|i| !i.disabled),
                "expected general page item {id} to remain available on image menu: {:?}",
                copy_snap.items
            );
        }
        click_popup_menu_item(self.work_dir, copy_menu, "page-ctx-copy-image");

        let deadline = Instant::now() + Duration::from_secs(6);
        let mut copied_clip = None;
        while Instant::now() < deadline {
            if let Some(found) = probe_clipboard_copied_image() {
                copied_clip = Some(found);
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let (png_len, w, h, has_dibv5) = copied_clip.expect(
            "expected Copy Image to populate Windows clipboard with PNG + CF_DIBV5 + CF_DIB",
        );
        assert!(png_len > 24, "expected non-empty PNG clipboard data");
        assert_eq!((w, h), (1, 1), "expected 1x1 DIB dimensions");
        assert!(
            has_dibv5,
            "expected CF_DIBV5 clipboard format alongside PNG and CF_DIB"
        );
        clear_windows_clipboard_for_test();
        std::thread::sleep(Duration::from_millis(220));

        post_right_click(self.cef_hwnd, 60, 130);
        let img_menu = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(4),
        );
        assert!(!img_menu.is_null(), "expected image context menu HWND");
        let img_snap = read_popup_menu_snapshot(self.work_dir, img_menu);
        assert!(
            img_snap
                .find_item("page-ctx-copy-image-url")
                .is_some_and(|i| !i.disabled),
            "expected enabled Copy Image Address item: {:?}",
            img_snap.items
        );
        click_popup_menu_item(self.work_dir, img_menu, "page-ctx-save-image-as");

        let expected_png = self.auto_save_dir.join("tiny.png");
        let png_deadline = Instant::now() + Duration::from_secs(6);
        let mut saved_png = Vec::new();
        while Instant::now() < png_deadline {
            pump_window_paint(self.main_hwnd);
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
        pump_window_paint(self.main_hwnd);
        std::thread::sleep(Duration::from_millis(220));
    }

    fn verify_save_page_as_from_image(&mut self) {
        let _ = std::fs::remove_file(self.auto_save_dir.join("Context Demo.mhtml"));
        let mut pre_existing = vec![self.main_hwnd];
        for cand in find_all_gpui_window_hwnds(self.pid) {
            if cand != self.main_hwnd && !pre_existing.contains(&cand) {
                pre_existing.push(cand);
            }
        }
        post_right_click(self.cef_hwnd, 60, 130);
        let menu = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &pre_existing,
            Duration::from_secs(4),
        );
        assert!(
            !menu.is_null(),
            "expected image context menu HWND for Save Page As"
        );
        click_popup_menu_item(self.work_dir, menu, "page-ctx-save-as");

        let content = self.wait_mhtml_saved("Context Demo.mhtml", Duration::from_secs(6));
        assert!(
            content.contains("Saved by Blink") || content.contains("Multipart"),
            "expected 'Сохранить страницу как...' clicked on an <img> to export full page .mhtml, got len={}\nSTDOUT:\n{}\nSTDERR:\n{}",
            content.len(),
            self.session.stdout(),
            self.session.stderr()
        );
        std::thread::sleep(Duration::from_millis(220));
    }

    fn verify_view_source_prefix_and_copy_url(&mut self, page_url: &str) {
        post_right_click(self.cef_hwnd, 420, 320);
        let trigger = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(4),
        );
        assert!(
            !trigger.is_null(),
            "expected plain page context menu HWND before View Page Source"
        );
        click_popup_menu_item(self.work_dir, trigger, "page-ctx-view-source");

        let expected_vs_url = format!("view-source:{page_url}");
        let stripped = page_url.strip_prefix("http://").unwrap_or(page_url);
        let expected_win_title = format!("view-source:{stripped} • Vetra");
        let load_deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < load_deadline {
            if self
                .session
                .stdout()
                .matches("Tab TabId(3) loading=false")
                .count()
                >= 1
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            read_window_title(self.main_hwnd),
            expected_win_title,
            "View Page Source tab title must keep 'view-source:' prefix after load settles"
        );

        clear_windows_clipboard_for_test();
        let vs_cef_hwnd = find_cef_widget_child_hwnd(self.main_hwnd);
        assert!(
            !vs_cef_hwnd.is_null(),
            "expected live CEF child HWND for view-source tab"
        );
        post_right_click(vs_cef_hwnd, 420, 320);
        let vs_menu = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(4),
        );
        assert!(
            !vs_menu.is_null(),
            "expected context menu HWND on view-source tab"
        );
        let vs_snap = read_popup_menu_snapshot(self.work_dir, vs_menu);
        assert!(
            vs_snap
                .find_item("page-ctx-view-source")
                .is_some_and(|i| i.disabled),
            "View Page Source item must be disabled when already on a view-source: tab: {:?}",
            vs_snap.items
        );
        click_popup_menu_item(self.work_dir, vs_menu, "page-ctx-copy-page-url");

        assert_eq!(
            Self::wait_clipboard_text(Duration::from_secs(4)).as_deref(),
            Some(expected_vs_url.as_str()),
            "expected View Page Source tab URL to preserve full 'view-source:http://...' prefix"
        );
        clear_windows_clipboard_for_test();
        std::thread::sleep(Duration::from_millis(220));
    }

    fn verify_stop_replaces_reload_while_loading(&mut self, slow_url: &str) {
        self.work_dir
            .write_profile("init.js", format!("vetra.tabs.navigate(\"{slow_url}\");\n"));
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            let out = self.session.stdout();
            if out.matches("Tab TabId(3) loading=true").count() >= 1
                || out.matches("Tab TabId(1) loading=true").count() >= 2
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let active_cef = find_cef_widget_child_hwnd(self.main_hwnd);
        post_right_click(active_cef, 420, 320);
        let loading_menu = wait_for_popup_hwnd(
            &mut self.session,
            self.pid,
            &[self.main_hwnd],
            Duration::from_secs(2),
        );
        assert!(
            !loading_menu.is_null(),
            "expected page context menu HWND while tab is loading"
        );
        let snap = read_popup_menu_snapshot(self.work_dir, loading_menu);
        assert!(
            snap.find_item("page-ctx-stop")
                .is_some_and(|i| i.label == "Остановить" && !i.disabled),
            "expected 'Остановить' instead of 'Обновить' while loading: {:?}",
            snap.items
        );
        click_popup_menu_item(self.work_dir, loading_menu, "page-ctx-stop");
        std::thread::sleep(Duration::from_millis(220));
    }
}

#[cfg(all(feature = "cef", target_os = "windows"))]
#[test]
fn page_context_menu_supports_open_link_submenu_image_save_stop_and_mhtml_export_in_cef() {
    let _live_guard = lock_live_smoke_exclusive();
    let state = PageCtxServerState::default();
    let mut server = state.start_server();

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

    let mut harness = PageCtxHarness {
        work_dir: &work_dir,
        auto_save_dir,
        session,
        pid,
        main_hwnd,
        cef_hwnd,
    };

    harness.verify_plain_page_menu_and_mhtml_export();
    harness.verify_iframe_submenu_copy_and_reload(&server.url("/subframe-box"), &state);
    harness.verify_link_submenu_opens_bg_tab(&state);
    harness.verify_image_copy_and_save();
    harness.verify_save_page_as_from_image();
    harness.verify_view_source_prefix_and_copy_url(&page_url);
    harness.verify_stop_replaces_reload_while_loading(&server.url("/slow-loading"));

    let clean = harness
        .session
        .close_gracefully(main_hwnd, Duration::from_secs(6));
    let (stdout, stderr) = harness.session.finish_and_read_logs();
    server.stop();

    assert!(
        clean,
        "expected clean close after page context menu smoke test\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
    );
    assert_no_fatal_logs("CEF page context menu smoke test", &stdout, &stderr);
}
