use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::engine::CefEngine;
use crate::state::{EngineOp, SharedState, is_current_tab_browser, trigger_ui_work};
use crate::win32::{
    RecordedMouseGesture, configure_child_window_style, take_recent_mouse_gesture_for_browser,
};
use cef::rc::Rc;
use cef::{
    Browser, BrowserSettings, CefString, Client, DictionaryValue, Frame, ImplBrowser,
    ImplBrowserHost, ImplFrame, ImplLifeSpanHandler, LifeSpanHandler, PopupFeatures, Rect,
    RuntimeStyle, WindowInfo, WindowOpenDisposition, WrapLifeSpanHandler, wrap_life_span_handler,
};
use std::sync::{Arc, Mutex};
use vetra_core::{LinkClickGesture, TabId, normalize_permission_origin};
use vetra_engine::{EngineEvent, PopupWindowSpec};

pub(crate) fn is_allowed_popup_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank") {
        return true;
    }
    let Some((scheme, _)) = trimmed.split_once("://") else {
        return false;
    };
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

#[cfg(test)]
pub(crate) fn classify_popup_request(
    target_disposition: WindowOpenDisposition,
    features: Option<&PopupFeatures>,
) -> (bool, Option<PopupWindowSpec>) {
    let (activate, _, spec) =
        classify_popup_request_with_gesture(target_disposition, features, None);
    (activate, spec)
}

pub(crate) fn classify_popup_request_with_gesture(
    target_disposition: WindowOpenDisposition,
    features: Option<&PopupFeatures>,
    recent_gesture: Option<RecordedMouseGesture>,
) -> (bool, Option<LinkClickGesture>, Option<PopupWindowSpec>) {
    let is_popup_window = target_disposition == WindowOpenDisposition::NEW_POPUP
        || features.is_some_and(|f| f.is_popup != 0 || f.width_set != 0 || f.height_set != 0);
    if is_popup_window {
        let spec = features.map_or(
            PopupWindowSpec {
                x: None,
                y: None,
                width: None,
                height: None,
            },
            |f| PopupWindowSpec {
                x: (f.x_set != 0).then_some(f.x),
                y: (f.y_set != 0).then_some(f.y),
                width: (f.width_set != 0 && f.width > 0).then_some(f.width.cast_unsigned()),
                height: (f.height_set != 0 && f.height > 0).then_some(f.height.cast_unsigned()),
            },
        );
        (true, None, Some(spec))
    } else if target_disposition == WindowOpenDisposition::NEW_WINDOW {
        (true, Some(LinkClickGesture::ShiftClick), None)
    } else if target_disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB {
        let gesture = match recent_gesture {
            Some(g) if !g.is_middle && g.ctrl => LinkClickGesture::CtrlClick,
            _ => LinkClickGesture::MiddleClick,
        };
        (false, Some(gesture), None)
    } else {
        let gesture = match recent_gesture {
            Some(g) if g.is_middle && g.shift => Some(LinkClickGesture::ShiftMiddleClick),
            Some(g) if g.is_middle => Some(LinkClickGesture::MiddleClick),
            Some(g) if g.ctrl && g.shift => Some(LinkClickGesture::CtrlShiftClick),
            Some(g) if g.ctrl => Some(LinkClickGesture::CtrlClick),
            Some(g) if g.shift => Some(LinkClickGesture::ShiftClick),
            _ => None,
        };
        (true, gesture, None)
    }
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
            frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
            popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let url = target_url.map_or_default(std::string::ToString::to_string);
            if !is_allowed_popup_url(&url) {
                tracing::debug!(
                    tab_id = ?self.tab_id,
                    "Blocked popup with disallowed URL scheme"
                );
                return 1;
            }
            let mut browser = browser;
            if user_gesture == 0 {
                let source_url = frame
                    .as_deref()
                    .map(|f| CefString::from(&f.url()).to_string())
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        browser
                            .as_deref()
                            .and_then(cef::ImplBrowser::main_frame)
                            .map(|f| CefString::from(&f.url()).to_string())
                    })
                    .unwrap_or_default();
                let source_origin = normalize_permission_origin(&source_url);
                let (_, _, blocked_popup_window) =
                    classify_popup_request_with_gesture(target_disposition, popup_features, None);
                let allowed = {
                    let mut state = self.shared.lock().expect("cef state lock");
                    if state.shutting_down
                        || !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
                    {
                        return 1;
                    }
                    let allow = state
                        .should_allow_non_gesture_popup(self.tab_id, source_origin.as_deref());
                    if !allow {
                        let display_url = if url.trim().is_empty() {
                            "about:blank".to_string()
                        } else {
                            url.clone()
                        };
                        tracing::debug!(
                            tab_id = ?self.tab_id,
                            source_origin = ?source_origin,
                            target_url = %display_url,
                            popup_window = ?blocked_popup_window,
                            "Blocked popup without user gesture"
                        );
                        state.push_event_for_tab(
                            self.tab_id,
                            EngineEvent::PopupBlocked {
                                tab_id: self.tab_id,
                                source_origin: source_origin.unwrap_or_default(),
                                target_url: display_url,
                                popup_window: blocked_popup_window,
                            },
                        );
                    }
                    allow
                };
                if !allowed {
                    notify_pump_wake_ui(&self.pump_wake);
                    return 1;
                }
            }
            let (Some(window_info), Some(client_slot)) = (window_info, client) else {
                return 1;
            };
            let is_valid_tab = {
                let state = self.shared.lock().expect("cef state lock");
                !state.shutting_down
                    && is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
            };
            if !is_valid_tab {
                return 1;
            }
            let recent_gesture = take_recent_mouse_gesture_for_browser(browser.as_deref());
            let (activate, gesture, popup_window) = classify_popup_request_with_gesture(
                target_disposition,
                popup_features,
                recent_gesture,
            );
            let setup = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down || !is_current_tab_browser(&state, self.tab_id, browser) {
                    None
                } else if let Some(&host_id) = state.tab_hosts.get(&self.tab_id)
                    && let Some(host) = state.hosts.get(&host_id)
                    && let Some(parent_handle) = host.handle
                    && let Ok(parent_cef) = CefEngine::raw_handle_to_cef(parent_handle)
                {
                    let viewport = host.viewport;
                    let popup_tab_id = state.alloc_popup_tab_id();
                    state.tab_hosts.insert(popup_tab_id, host_id);
                    state.pending_creates.insert(popup_tab_id);
                    let defer_media = popup_window.is_none() && state.defer_background_tab_media;
                    if defer_media {
                        state.media_deferred_tabs.insert(popup_tab_id);
                    }
                    let display_url = if url.trim().is_empty() {
                        "about:blank".to_string()
                    } else {
                        url
                    };
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::PopupCreated {
                            source_tab_id: self.tab_id,
                            tab_id: popup_tab_id,
                            url: display_url,
                            activate,
                            gesture,
                            popup_window,
                        },
                    );
                    Some((popup_tab_id, parent_cef, viewport, defer_media))
                } else {
                    None
                }
            };
            let Some((popup_tab_id, parent_cef, viewport, defer_media)) = setup else {
                return 1;
            };
            if let Some(extra_slot) = extra_info {
                *extra_slot = super::media::build_browser_extra_info(defer_media);
            }
            let init_rect = match popup_window {
                Some(spec) => Rect {
                    x: 0,
                    y: 0,
                    width: spec.width.unwrap_or(800).clamp(100, 3840).cast_signed(),
                    height: spec.height.unwrap_or(600).clamp(100, 2160).cast_signed(),
                },
                None => Rect {
                    x: viewport.x,
                    y: viewport.y,
                    width: viewport.width.max(1).cast_signed(),
                    height: viewport.height.max(1).cast_signed(),
                },
            };
            *window_info = WindowInfo::default().set_as_child(parent_cef, &init_rect);
            configure_child_window_style(window_info, false);
            window_info.runtime_style = RuntimeStyle::ALLOY;
            *client_slot = Some(crate::handlers::new_client(
                popup_tab_id,
                self.shared.clone(),
                self.pump_wake.clone(),
            ));
            notify_pump_wake_ui(&self.pump_wake);
            // Allow CEF to create the real popup browser under `popup_tab_id` so
            // `window.opener`, `document.write`, and OAuth `postMessage` remain intact.
            0
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let ui_sched = {
                let mut state = self.shared.lock().expect("cef state lock");
                state.live_cef_browser_count += 1;
                let was_expected = state.pending_creates.remove(&self.tab_id);
                let reload_ignore_cache = state.pending_reload_ignore_cache.remove(&self.tab_id);
                let deferred_url = state.pending_navigations.remove(&self.tab_id);
                let needs_reparent = state.pending_reparent_tabs.remove(&self.tab_id);
                state.browsers.insert(self.tab_id, browser.clone());
                if was_expected {
                    if needs_reparent
                        && let Some(&target_host) = state.tab_hosts.get(&self.tab_id)
                    {
                        state.pending_ops.push(EngineOp::TransferTab {
                            tab_id: self.tab_id,
                            from_host: None,
                            target_host,
                        });
                    }
                    state.pending_ops.push(EngineOp::SyncWindows);
                    if state.muted_tabs.contains(&self.tab_id) {
                        state.pending_ops.push(EngineOp::SetAudioMuted {
                            tab_id: self.tab_id,
                            muted: true,
                        });
                    }
                    state.pending_ops.push(EngineOp::ApplyTabZoom {
                        tab_id: self.tab_id,
                        explicit_percent: None,
                    });
                    if !state.media_deferred_tabs.contains(&self.tab_id) {
                        state
                            .pending_ops
                            .push(EngineOp::ReleaseDeferredMedia { tab_id: self.tab_id });
                    }
                    if let Some(url) = deferred_url {
                        state.pending_ops.push(EngineOp::Navigate {
                            tab_id: self.tab_id,
                            url,
                        });
                    }
                    if reload_ignore_cache {
                        state.pending_ops.push(EngineOp::ReloadIgnoreCache {
                            tab_id: self.tab_id,
                        });
                    }
                } else {
                    // Tab was unloaded/closed before creation completed; close it cleanly on next tick.
                    state.pending_ops.push(EngineOp::UnloadTab { tab_id: self.tab_id });
                }
                state.ui_work_scheduler()
            };
            trigger_ui_work(ui_sched);
        }

        fn do_close(&self, browser: Option<&mut Browser>) -> ::std::os::raw::c_int {
            let mut browser = browser;
            let (notify_close, ui_sched) = {
                let mut state = self.shared.lock().expect("cef state lock");
                let was_user_close = state.pending_user_closes.remove(&self.tab_id);
                let approved = was_user_close && !state.shutting_down;
                let script_self_close = !approved
                    && !state.shutting_down
                    && is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
                    && !state.pending_unloads.contains(&self.tab_id)
                    && !state.pending_closes.contains(&self.tab_id);
                let mut needs_ui_flush = state.shutting_down;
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
                            needs_ui_flush = true;
                        }
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = browser;
                }
                if approved || script_self_close {
                    tracing::debug!(
                        tab_id = ?self.tab_id,
                        script_self_close,
                        "CEF do_close approved tab close"
                    );
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::TabCloseApproved {
                            tab_id: self.tab_id,
                        },
                    );
                }
                let sched = if needs_ui_flush {
                    state.ui_work_scheduler()
                } else {
                    None
                };
                (approved || script_self_close, sched)
            };
            if notify_close {
                notify_pump_wake_ui(&self.pump_wake);
            }
            trigger_ui_work(ui_sched);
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
            let (stale_cb, stale_js_dlg, approved_user_close, ui_sched) = {
                let mut state = self.shared.lock().expect("cef state lock");
                state.live_cef_browser_count = state.live_cef_browser_count.saturating_sub(1);
                let shutdown_sched = if state.shutting_down {
                    state.ui_work_scheduler()
                } else {
                    None
                };
                let matches_current = match (state.browsers.get(&self.tab_id), browser) {
                    (Some(cur), Some(closing)) => cur.is_same(Some(closing)) != 0,
                    (None, _) | (Some(_), None) => true,
                };
                if !matches_current {
                    drop(state);
                    trigger_ui_work(shutdown_sched);
                    return;
                }
                state.browsers.remove(&self.tab_id);
                let cb = state.pending_before_unload_callbacks.remove(&self.tab_id);
                let js_dlg = state.pending_js_dialogs.remove(&self.tab_id);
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
                    state.pending_reload_ignore_cache.remove(&self.tab_id);
                    state.pending_navigations.remove(&self.tab_id);
                    state.favicon_generations.remove(&self.tab_id);
                    state.last_security_info.remove(&self.tab_id);
                    state.tab_loads.remove(&self.tab_id);
                    state.fullscreen_tabs.remove(&self.tab_id);
                    state.js_dialog_counts.remove(&self.tab_id);
                    state.suppressed_js_dialog_tabs.remove(&self.tab_id);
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
                (
                    cb,
                    js_dlg,
                    was_user_close && !state.shutting_down,
                    shutdown_sched,
                )
            };
            drop(stale_cb);
            drop(stale_js_dlg);
            if approved_user_close {
                notify_pump_wake_ui(&self.pump_wake);
            }
            trigger_ui_work(ui_sched);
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
    use super::{classify_popup_request, is_allowed_popup_url};
    use cef::{PopupFeatures, WindowOpenDisposition};
    use vetra_engine::PopupWindowSpec;

    #[test]
    fn popup_url_filter_allows_http_https_and_blank() {
        assert!(is_allowed_popup_url("https://example.com/page"));
        assert!(is_allowed_popup_url("HTTP://localhost:8080/test"));
        assert!(is_allowed_popup_url(""));
        assert!(is_allowed_popup_url("about:blank"));
        assert!(is_allowed_popup_url("ABOUT:BLANK"));
        assert!(!is_allowed_popup_url("vetra://settings"));
        assert!(!is_allowed_popup_url("file:///C:/Windows/win.ini"));
        assert!(!is_allowed_popup_url("javascript:alert(1)"));
        assert!(!is_allowed_popup_url("chrome://settings"));
    }

    #[test]
    fn classify_popup_distinguishes_popup_window_from_tab() {
        let (activate, spec) =
            classify_popup_request(WindowOpenDisposition::NEW_FOREGROUND_TAB, None);
        assert!(activate);
        assert_eq!(spec, None);

        let (activate, spec) =
            classify_popup_request(WindowOpenDisposition::NEW_BACKGROUND_TAB, None);
        assert!(!activate);
        assert_eq!(spec, None);

        let features = PopupFeatures {
            size: std::mem::size_of::<PopupFeatures>(),
            x: 600,
            x_set: 1,
            y: 200,
            y_set: 1,
            width: 400,
            width_set: 1,
            height: 400,
            height_set: 1,
            is_popup: 1,
        };
        let (activate, spec) =
            classify_popup_request(WindowOpenDisposition::NEW_POPUP, Some(&features));
        assert!(activate);
        assert_eq!(
            spec,
            Some(PopupWindowSpec {
                x: Some(600),
                y: Some(200),
                width: Some(400),
                height: Some(400),
            })
        );
    }
}
