use crate::state::{
    SharedState, is_current_tab_browser, record_frame_load_end, record_frame_load_error,
    record_frame_load_start, record_loading_state_change,
};
use cef::rc::Rc;
use cef::{
    Browser, CefString, Errorcode, Frame, ImplBrowser, ImplFrame, ImplLoadHandler, LoadHandler,
    TransitionType, WrapLoadHandler, wrap_load_handler,
};
use std::sync::{Arc, Mutex};
use tracing::debug;
use vetra_core::TabId;

pub(crate) fn is_main_cef_frame(frame: Option<&mut Frame>) -> bool {
    frame.is_some_and(|f| f.is_main() != 0)
}

pub(crate) fn browser_nav_caps(browser: Option<&mut Browser>) -> Option<(bool, bool)> {
    browser.map(|b| (b.can_go_back() != 0, b.can_go_forward() != 0))
}

wrap_load_handler! {
    struct VetraLoadHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            let mut browser = browser;
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut()) {
                    return;
                }
            }
            let changed = record_loading_state_change(
                &self.shared,
                self.tab_id,
                is_loading != 0,
                can_go_back != 0,
                can_go_forward != 0,
            );
            if is_loading == 0 && let Some(b) = browser.as_deref() {
                let (vis_url, vis_disp) =
                    crate::handlers::navigation::inspect_visible_navigation_urls(Some(b));
                let resolved_url =
                    crate::handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
                crate::handlers::security::sync_tab_security_info(
                    &self.shared,
                    None,
                    self.tab_id,
                    Some(b),
                    &resolved_url,
                );
            }
            debug!(
                tab_id = ?self.tab_id,
                is_loading = is_loading != 0,
                changed,
                "CEF on_loading_state_change"
            );
        }

        fn on_load_start(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            let mut browser = browser;
            let (valid, should_release_media) = {
                let state = self.shared.lock().expect("cef state lock");
                let valid = is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut());
                let release = valid && !state.media_deferred_tabs.contains(&self.tab_id);
                (valid, release)
            };
            if !valid {
                return;
            }
            let mut frame = frame;
            if should_release_media {
                super::media::send_release_deferred_media_to_frame(frame.as_deref());
            }
            let is_main = is_main_cef_frame(frame.as_deref_mut());
            let frame_url = if is_main {
                frame
                    .as_deref()
                    .map(|f| CefString::from(&f.url()).to_string())
            } else {
                None
            };
            let nav_caps = if is_main {
                browser_nav_caps(browser.as_deref_mut())
            } else {
                None
            };
            let _ = record_frame_load_start(&self.shared, self.tab_id, is_main, nav_caps);
            if is_main {
                debug!(tab_id = ?self.tab_id, "CEF main frame on_load_start");
            }
            if is_main && let Some(b) = browser.as_deref() {
                crate::engine::sync_browser_zoom_for_url(
                    &self.shared,
                    self.tab_id,
                    b,
                    frame_url.as_deref(),
                    None,
                    true,
                );
                if let Some(ref url) = frame_url {
                    crate::handlers::security::sync_tab_security_info(
                        &self.shared,
                        None,
                        self.tab_id,
                        Some(b),
                        url,
                    );
                    super::webstore::maybe_inject_webstore_branding(frame.as_deref(), url);
                }
            }
        }

        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            http_status_code: ::std::os::raw::c_int,
        ) {
            let mut browser = browser;
            let (valid, should_release_media) = {
                let state = self.shared.lock().expect("cef state lock");
                let valid = is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut());
                let release = valid && !state.media_deferred_tabs.contains(&self.tab_id);
                (valid, release)
            };
            if !valid {
                return;
            }
            let mut frame = frame;
            if should_release_media {
                super::media::send_release_deferred_media_to_frame(frame.as_deref());
            }
            let is_main = is_main_cef_frame(frame.as_deref_mut());
            let frame_url = if is_main {
                frame
                    .as_deref()
                    .map(|f| CefString::from(&f.url()).to_string())
            } else {
                None
            };
            let nav_caps = if is_main {
                browser_nav_caps(browser.as_deref_mut())
            } else {
                None
            };
            let _ = record_frame_load_end(&self.shared, self.tab_id, is_main, nav_caps);
            if is_main {
                debug!(
                    tab_id = ?self.tab_id,
                    http_status_code,
                    "CEF main frame on_load_end"
                );
            }
            if is_main && let Some(b) = browser.as_deref() {
                crate::engine::sync_browser_zoom_for_url(
                    &self.shared,
                    self.tab_id,
                    b,
                    frame_url.as_deref(),
                    None,
                    true,
                );
                if let Some(ref url) = frame_url {
                    crate::handlers::security::sync_tab_security_info(
                        &self.shared,
                        None,
                        self.tab_id,
                        Some(b),
                        url,
                    );
                    super::webstore::maybe_inject_webstore_branding(frame.as_deref(), url);
                }
            }
        }

        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            _error_text: Option<&CefString>,
            _failed_url: Option<&CefString>,
        ) {
            let mut browser = browser;
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut()) {
                    return;
                }
            }
            let is_main = is_main_cef_frame(frame);
            let nav_caps = if is_main {
                browser_nav_caps(browser)
            } else {
                None
            };
            let _ = record_frame_load_error(&self.shared, self.tab_id, is_main, nav_caps);
            if is_main {
                debug!(
                    tab_id = ?self.tab_id,
                    ?error_code,
                    "CEF main frame on_load_error"
                );
            }
        }
    }
}

pub(crate) fn new(tab_id: TabId, shared: Arc<Mutex<SharedState>>) -> LoadHandler {
    VetraLoadHandler::new(tab_id, shared)
}
