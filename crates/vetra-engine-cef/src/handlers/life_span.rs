use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{EngineOp, SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    Browser, BrowserSettings, CefString, Client, DictionaryValue, Frame, ImplBrowser,
    ImplBrowserHost, ImplLifeSpanHandler, LifeSpanHandler, PopupFeatures, WindowInfo,
    WindowOpenDisposition, WrapLifeSpanHandler, wrap_life_span_handler,
};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;
use vetra_engine::EngineEvent;

pub(crate) fn is_allowed_popup_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some((scheme, _)) = trimmed.split_once("://") else {
        return false;
    };
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

wrap_life_span_handler! {
    struct VetraLifeSpanHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            if user_gesture == 0 {
                tracing::debug!(
                    tab_id = ?self.tab_id,
                    "Blocked popup without user gesture"
                );
                return 1;
            }
            if !is_allowed_popup_url(&url) {
                tracing::debug!(
                    tab_id = ?self.tab_id,
                    "Blocked popup with disallowed URL scheme"
                );
                return 1;
            }
            let activate = target_disposition != WindowOpenDisposition::NEW_BACKGROUND_TAB;
            let emitted = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down || !is_current_tab_browser(&state, self.tab_id, browser) {
                    false
                } else {
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::PopupRequested {
                            source_tab_id: self.tab_id,
                            url,
                            activate,
                        },
                    );
                    true
                }
            };
            if emitted {
                notify_pump_wake_ui(&self.pump_wake);
            }
            // Always cancel CEF's unmanaged native popup window so popups never bypass
            // Vetra's tab model or share `VetraClient` with the opener tab.
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let mut state = self.shared.lock().expect("cef state lock");
            let was_expected = state.pending_creates.remove(&self.tab_id);
            let deferred_url = state.pending_navigations.remove(&self.tab_id);
            state.browsers.insert(self.tab_id, browser.clone());
            if was_expected {
                state.pending_ops.push(EngineOp::SyncWindows);
                if state.muted_tabs.contains(&self.tab_id) {
                    state.pending_ops.push(EngineOp::SetAudioMuted {
                        tab_id: self.tab_id,
                        muted: true,
                    });
                }
                if let Some(url) = deferred_url {
                    state.pending_ops.push(EngineOp::Navigate {
                        tab_id: self.tab_id,
                        url,
                    });
                }
            } else {
                // Tab was unloaded/closed before creation completed; close it cleanly on next tick.
                state.pending_ops.push(EngineOp::UnloadTab { tab_id: self.tab_id });
            }
        }

        fn do_close(&self, browser: Option<&mut Browser>) -> ::std::os::raw::c_int {
            let approved_user_close = {
                let mut state = self.shared.lock().expect("cef state lock");
                let was_user_close = state.pending_user_closes.remove(&self.tab_id);
                let approved = was_user_close && !state.shutting_down;
                #[cfg(target_os = "windows")]
                {
                    // For a child HWND inside a multi-tab host window, returning 0 causes CEF to
                    // send WM_CLOSE to the top-level GPUI parent window. Instead, return 1 to cancel
                    // the default parent close and destroy only this tab's child HWND later.
                    if let Some(hwnd) = browser
                        .and_then(|b| b.host())
                        .map(|h| h.window_handle().0 as usize)
                        && hwnd != 0
                    {
                        if approved
                            && let Some(&host_id) = state.tab_hosts.get(&self.tab_id)
                        {
                            // Keep the approved closing tab's HWND alive until UI processes
                            // `TabCloseApproved` and switches to the incoming live tab so
                            // the overlapped close handoff never flashes bare backdrop.
                            state
                                .pending_approved_close_hwnds
                                .insert(self.tab_id, (host_id, hwnd));
                        } else {
                            state.pending_destroy_hwnds.push(hwnd);
                        }
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = browser;
                }
                if approved {
                    tracing::debug!(tab_id = ?self.tab_id, "CEF do_close approved tab close");
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::TabCloseApproved {
                            tab_id: self.tab_id,
                        },
                    );
                }
                approved
            };
            if approved_user_close {
                notify_pump_wake_ui(&self.pump_wake);
            }
            #[cfg(target_os = "windows")]
            {
                1
            }
            #[cfg(not(target_os = "windows"))]
            {
                0
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let (stale_cb, approved_user_close) = {
                let mut state = self.shared.lock().expect("cef state lock");
                let matches_current = match (state.browsers.get(&self.tab_id), browser) {
                    (Some(cur), Some(closing)) => cur.is_same(Some(closing)) != 0,
                    (None, _) => true,
                    (Some(_), None) => true,
                };
                if !matches_current {
                    return;
                }
                state.browsers.remove(&self.tab_id);
                let cb = state.pending_before_unload_callbacks.remove(&self.tab_id);
                let was_user_close = state.pending_user_closes.remove(&self.tab_id);
                if was_user_close && !state.shutting_down {
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::TabCloseApproved {
                            tab_id: self.tab_id,
                        },
                    );
                }
                if !state.pending_creates.contains(&self.tab_id) {
                    state.pending_navigations.remove(&self.tab_id);
                    state.favicon_generations.remove(&self.tab_id);
                    state.tab_loads.remove(&self.tab_id);
                    state.fullscreen_tabs.remove(&self.tab_id);
                    state.clear_tab_media_state(self.tab_id);
                    state.remove_tab_from_hide_queues(self.tab_id);
                    state.pending_closes.remove(&self.tab_id);
                    #[cfg(target_os = "windows")]
                    let keep_host = state.pending_approved_close_hwnds.contains_key(&self.tab_id);
                    #[cfg(not(target_os = "windows"))]
                    let keep_host = false;
                    if !keep_host {
                        state.tab_hosts.remove(&self.tab_id);
                    }
                }
                (cb, was_user_close && !state.shutting_down)
            };
            drop(stale_cb);
            if approved_user_close {
                notify_pump_wake_ui(&self.pump_wake);
            }
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> LifeSpanHandler {
    VetraLifeSpanHandler::new(tab_id, shared, pump_wake)
}

#[cfg(test)]
mod tests {
    use super::is_allowed_popup_url;

    #[test]
    fn popup_url_filter_allows_only_http_and_https() {
        assert!(is_allowed_popup_url("https://example.com/page"));
        assert!(is_allowed_popup_url("HTTP://localhost:8080/test"));
        assert!(!is_allowed_popup_url(""));
        assert!(!is_allowed_popup_url("about:blank"));
        assert!(!is_allowed_popup_url("vetra://settings"));
        assert!(!is_allowed_popup_url("file:///C:/Windows/win.ini"));
        assert!(!is_allowed_popup_url("javascript:alert(1)"));
        assert!(!is_allowed_popup_url("chrome://settings"));
    }
}
