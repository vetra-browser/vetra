use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{SharedState, is_current_tab_browser, record_fullscreen_mode_change};
use cef::rc::Rc;
use cef::{
    Browser, CefString, CefStringList, DisplayHandler, DownloadImageCallback, Frame, Image,
    ImplBinaryValue, ImplBrowser, ImplBrowserHost, ImplDisplayHandler, ImplDownloadImageCallback,
    ImplFrame, ImplImage, WrapDisplayHandler, WrapDownloadImageCallback, wrap_display_handler,
    wrap_download_image_callback,
};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, Weak};
use vetra_core::TabId;
use vetra_engine::EngineEvent;

const FAVICON_MAX_DOWNLOAD_SIZE_PX: u32 = 32;

/// Reads all strings from a borrowed `&mut CefStringList` without calling `CefStringList::clone()`.
///
/// Note: in `cef 158.1`, `CefStringList::clone()` downgrades `BorrowedMut` to `Borrowed`, and
/// `CefStringList::into_iter()` returns an empty iterator for `Borrowed` lists because it converts
/// via `From<&mut CefStringList> for *mut _cef_string_list_t`. Re-wrapping the raw `*mut` pointer
/// preserves `BorrowedMut` (with a no-op `Drop`) so every URL is read cleanly.
fn collect_cef_string_list(list: &mut CefStringList) -> Vec<String> {
    let raw: *mut cef::sys::_cef_string_list_t = list.into();
    if raw.is_null() {
        return Vec::new();
    }
    CefStringList::from(raw).into_iter().collect()
}

pub(crate) fn normalize_favicon_candidates(urls: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in urls {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn extract_png_from_cef_image(image: &mut Image) -> Option<Vec<u8>> {
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let mut pixel_w = 0;
    let mut pixel_h = 0;
    let bin = image
        .as_png(2.0, 1, Some(&mut pixel_w), Some(&mut pixel_h))
        .or_else(|| image.as_png(1.0, 1, Some(&mut pixel_w), Some(&mut pixel_h)))?;
    let size = bin.size();
    if size == 0 {
        return None;
    }
    let mut bytes = vec![0u8; size];
    let copied = bin.data(Some(&mut bytes), 0);
    if copied == 0 {
        return None;
    }
    bytes.truncate(copied);
    Some(bytes)
}

pub(crate) fn record_downloaded_favicon(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    generation: u64,
    png_bytes: Vec<u8>,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if state.shutting_down {
        return false;
    }
    if state.favicon_generations.get(&tab_id) != Some(&generation) {
        return false;
    }
    if !state.browsers.contains_key(&tab_id) && !state.pending_creates.contains(&tab_id) {
        return false;
    }
    state.push_event_for_tab(
        tab_id,
        EngineEvent::FaviconChanged {
            tab_id,
            png_bytes: Some(png_bytes),
        },
    );
    true
}

fn start_next_favicon_download(
    browser: Option<&mut Browser>,
    tab_id: TabId,
    generation: u64,
    mut candidates: Vec<String>,
    shared: Weak<Mutex<SharedState>>,
) {
    if candidates.is_empty() {
        return;
    }
    let Some(host) = browser.and_then(|b| b.host()) else {
        return;
    };
    let next_url = candidates.remove(0);
    let cef_url = CefString::from(next_url.as_str());
    let mut callback = VetraFaviconDownloadCallback::new(tab_id, generation, candidates, shared);
    host.download_image(
        Some(&cef_url),
        1,
        FAVICON_MAX_DOWNLOAD_SIZE_PX,
        0,
        Some(&mut callback),
    );
}

wrap_download_image_callback! {
    struct VetraFaviconDownloadCallback {
        tab_id: TabId,
        generation: u64,
        remaining_urls: Vec<String>,
        shared: Weak<Mutex<SharedState>>,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            _http_status_code: ::std::os::raw::c_int,
            image: Option<&mut Image>,
        ) {
            let Some(shared) = self.shared.upgrade() else {
                return;
            };
            if let Some(png_bytes) = image.and_then(extract_png_from_cef_image) {
                let _ = record_downloaded_favicon(
                    &shared,
                    self.tab_id,
                    self.generation,
                    png_bytes,
                );
                return;
            }
            if self.remaining_urls.is_empty() {
                return;
            }
            let mut browser = {
                let state = shared.lock().expect("cef state lock");
                if state.shutting_down
                    || state.favicon_generations.get(&self.tab_id) != Some(&self.generation)
                {
                    return;
                }
                state.browsers.get(&self.tab_id).cloned()
            };
            start_next_favicon_download(
                browser.as_mut(),
                self.tab_id,
                self.generation,
                self.remaining_urls.clone(),
                Arc::downgrade(&shared),
            );
        }
    }
}

wrap_display_handler! {
    struct VetraDisplayHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl DisplayHandler {
        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if frame.as_ref().is_some_and(|f| f.is_main() == 0) {
                return;
            }
            if let Some(url) = url {
                let mut browser = browser;
                let url_str = url.to_string();
                let (_, disp_url) = crate::handlers::navigation::inspect_visible_navigation_urls(
                    browser.as_deref(),
                );
                let resolved_url =
                    crate::handlers::navigation::resolve_navigation_entry_url(&url_str, &disp_url);
                {
                    let mut state = self.shared.lock().expect("cef state lock");
                    if !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut()) {
                        return;
                    }
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::UrlChanged {
                            tab_id: self.tab_id,
                            url: resolved_url.clone(),
                        },
                    );
                }
                if let Some(b) = browser.as_deref() {
                    crate::engine::sync_browser_zoom_for_url(
                        &self.shared,
                        self.tab_id,
                        b,
                        Some(&resolved_url),
                        None,
                        true,
                    );
                    crate::handlers::security::sync_tab_security_info(
                        &self.shared,
                        Some(&self.pump_wake),
                        self.tab_id,
                        Some(b),
                        &resolved_url,
                    );
                }
                notify_pump_wake_ui(&self.pump_wake);
            }
        }

        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let Some(title) = title {
                let title_str = title.to_string();
                let (vis_url, vis_disp) =
                    crate::handlers::navigation::inspect_visible_navigation_urls(
                        browser.as_deref(),
                    );
                let entry_url =
                    crate::handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
                let resolved_title = if vetra_core::strip_view_source_prefix(&entry_url).is_some() {
                    crate::handlers::navigation::resolve_navigation_entry_title(
                        &entry_url, &title_str,
                    )
                } else {
                    title_str
                };
                let mut state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
                state.push_event_for_tab(
                    self.tab_id,
                    EngineEvent::TitleChanged {
                        tab_id: self.tab_id,
                        title: resolved_title,
                    },
                );
            }
        }

        fn on_favicon_urlchange(
            &self,
            browser: Option<&mut Browser>,
            icon_urls: Option<&mut CefStringList>,
        ) {
            let mut browser = browser;
            let candidates = icon_urls
                .map_or_default(|list| normalize_favicon_candidates(collect_cef_string_list(list)));
            if candidates.is_empty() {
                return;
            }
            let generation = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
                {
                    return;
                }
                let entry = state.favicon_generations.entry(self.tab_id).or_insert(0);
                *entry = entry.wrapping_add(1);
                *entry
            };
            start_next_favicon_download(
                browser,
                self.tab_id,
                generation,
                candidates,
                Arc::downgrade(&self.shared),
            );
        }

        fn on_fullscreen_mode_change(
            &self,
            browser: Option<&mut Browser>,
            fullscreen: ::std::os::raw::c_int,
        ) {
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
            }
            if record_fullscreen_mode_change(&self.shared, self.tab_id, fullscreen != 0) {
                notify_pump_wake_ui(&self.pump_wake);
            }
        }

        fn on_media_access_change(
            &self,
            browser: Option<&mut Browser>,
            has_video_access: ::std::os::raw::c_int,
            has_audio_access: ::std::os::raw::c_int,
        ) {
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
            }
            let has_access = has_video_access != 0 || has_audio_access != 0;
            if crate::handlers::media::record_media_capture_change(
                &self.shared,
                self.tab_id,
                has_access,
            ) {
                notify_pump_wake_ui(&self.pump_wake);
            }
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> DisplayHandler {
    VetraDisplayHandler::new(tab_id, shared, pump_wake)
}
