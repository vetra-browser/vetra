use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{PendingCefJsDialog, SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    Browser, CefString, ImplJsdialogCallback, ImplJsdialogHandler, JsdialogCallback,
    JsdialogHandler, JsdialogType, WrapJsdialogHandler, wrap_jsdialog_handler,
};
use std::sync::{Arc, Mutex};
use tracing::debug;
use vetra_core::{JsDialogKind, JsDialogRequest, JsDialogResponse, TabId};
use vetra_engine::EngineEvent;

pub(crate) fn map_cef_jsdialog_type(
    dialog_type: JsdialogType,
    default_prompt_text: String,
) -> Option<JsDialogKind> {
    if dialog_type == JsdialogType::ALERT {
        Some(JsDialogKind::Alert)
    } else if dialog_type == JsdialogType::CONFIRM {
        Some(JsDialogKind::Confirm)
    } else if dialog_type == JsdialogType::PROMPT {
        Some(JsDialogKind::Prompt {
            default_text: default_prompt_text,
        })
    } else {
        None
    }
}

pub(crate) fn resolve_pending_js_dialog_callback(
    pending: &PendingCefJsDialog,
    response: &JsDialogResponse,
) {
    match pending.kind {
        JsDialogKind::Alert => {
            pending.callback.cont(1, None);
        }
        JsDialogKind::Confirm => {
            pending.callback.cont(i32::from(response.confirmed), None);
        }
        JsDialogKind::Prompt { .. } => {
            if response.confirmed {
                let text = CefString::from(response.user_input.as_deref().unwrap_or(""));
                pending.callback.cont(1, Some(&text));
            } else {
                pending.callback.cont(0, None);
            }
        }
    }
}

wrap_jsdialog_handler! {
    struct VetraJsdialogHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            suppress_message: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let default_text = default_prompt_text
                .map(std::string::ToString::to_string)
                .unwrap_or_default();
            let Some(kind) = map_cef_jsdialog_type(dialog_type, default_text) else {
                return 0;
            };
            let Some(callback) = callback else {
                return 0;
            };
            let cb = callback.clone();
            let origin = origin_url.map(std::string::ToString::to_string).unwrap_or_default();
            let message = message_text.map(std::string::ToString::to_string).unwrap_or_default();

            let (should_suppress, stale_prev) = {
                let mut state = self.shared.lock().expect("cef state lock");
                #[cfg(target_os = "windows")]
                let approved_close_pending =
                    state.pending_approved_close_hwnds.contains_key(&self.tab_id);
                #[cfg(not(target_os = "windows"))]
                let approved_close_pending = false;
                let blocked = state.shutting_down
                    || state.pending_closes.contains(&self.tab_id)
                    || state.pending_unloads.contains(&self.tab_id)
                    || state.pending_user_closes.contains(&self.tab_id)
                    || approved_close_pending
                    || state.suppressed_js_dialog_tabs.contains(&self.tab_id)
                    || !is_current_tab_browser(&state, self.tab_id, browser);
                if blocked {
                    (true, None)
                } else {
                    let prev_count = state.js_dialog_counts.get(&self.tab_id).copied().unwrap_or(0);
                    state
                        .js_dialog_counts
                        .insert(self.tab_id, prev_count.saturating_add(1));
                    let can_suppress = prev_count >= 1;
                    let request_id = state.next_js_dialog_request_id;
                    state.next_js_dialog_request_id = request_id.saturating_add(1);
                    let prev = state.pending_js_dialogs.insert(
                        self.tab_id,
                        PendingCefJsDialog {
                            request_id,
                            kind: kind.clone(),
                            callback: cb,
                        },
                    );
                    debug!(
                        tab_id = ?self.tab_id,
                        request_id,
                        ?kind,
                        can_suppress,
                        "CEF requested JS dialog"
                    );
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::JsDialogRequested {
                            tab_id: self.tab_id,
                            request: JsDialogRequest {
                                request_id,
                                origin_url: origin,
                                kind,
                                message,
                                can_suppress,
                            },
                        },
                    );
                    (false, prev)
                }
            };

            if let Some(prev) = stale_prev {
                prev.callback.cont(0, None);
            }
            if should_suppress {
                debug!(
                    tab_id = ?self.tab_id,
                    "Suppressing CEF JS dialog"
                );
                if let Some(suppress) = suppress_message {
                    *suppress = 1;
                }
                0
            } else {
                if let Some(suppress) = suppress_message {
                    *suppress = 0;
                }
                notify_pump_wake_ui(&self.pump_wake);
                1
            }
        }

        fn on_before_unload_dialog(
            &self,
            browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            is_reload: ::std::os::raw::c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(callback) = callback else {
                return 0;
            };
            let cb = callback.clone();
            let (auto_proceed, stale_cb) = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || state.pending_closes.contains(&self.tab_id)
                    || !is_current_tab_browser(&state, self.tab_id, browser)
                {
                    (true, None)
                } else {
                    let prev = state
                        .pending_before_unload_callbacks
                        .insert(self.tab_id, cb.clone());
                    debug!(
                        tab_id = ?self.tab_id,
                        is_reload = is_reload != 0,
                        "CEF requested beforeunload confirmation"
                    );
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::BeforeUnloadRequested {
                            tab_id: self.tab_id,
                            is_reload: is_reload != 0,
                        },
                    );
                    (false, prev)
                }
            };
            if let Some(prev) = stale_cb {
                prev.cont(0, None);
            }
            if auto_proceed {
                debug!(
                    tab_id = ?self.tab_id,
                    is_reload = is_reload != 0,
                    "Auto-proceeding CEF beforeunload confirmation"
                );
                cb.cont(1, None);
            } else {
                notify_pump_wake_ui(&self.pump_wake);
            }
            1
        }

        fn on_reset_dialog_state(&self, browser: Option<&mut Browser>) {
            let (had_bu_cb, had_js_dlg) = {
                let mut state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
                // Keep `pending_user_closes` intact here: Chromium calls `on_reset_dialog_state`
                // immediately after `callback.cont(1, None)` before invoking `do_close`.
                let removed_bu = state.pending_before_unload_callbacks.remove(&self.tab_id);
                if removed_bu.is_some() {
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::BeforeUnloadDismissed {
                            tab_id: self.tab_id,
                        },
                    );
                }
                let removed_js = state.pending_js_dialogs.remove(&self.tab_id);
                if let Some(ref dlg) = removed_js {
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::JsDialogDismissed {
                            tab_id: self.tab_id,
                            request_id: dlg.request_id,
                        },
                    );
                }
                (removed_bu, removed_js)
            };
            let should_wake = had_bu_cb.is_some() || had_js_dlg.is_some();
            drop(had_bu_cb);
            drop(had_js_dlg);
            if should_wake {
                debug!(tab_id = ?self.tab_id, should_wake, "CEF reset dialog state");
                notify_pump_wake_ui(&self.pump_wake);
            }
        }

        fn on_dialog_closed(&self, browser: Option<&mut Browser>) {
            let (removed_bu, removed_js) = {
                let mut state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
                let cb = state.pending_before_unload_callbacks.remove(&self.tab_id);
                if cb.is_some() {
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::BeforeUnloadDismissed {
                            tab_id: self.tab_id,
                        },
                    );
                }
                let dlg = state.pending_js_dialogs.remove(&self.tab_id);
                if let Some(ref pending) = dlg {
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::JsDialogDismissed {
                            tab_id: self.tab_id,
                            request_id: pending.request_id,
                        },
                    );
                }
                (cb, dlg)
            };
            let should_wake = removed_bu.is_some() || removed_js.is_some();
            drop(removed_bu);
            drop(removed_js);
            if should_wake {
                notify_pump_wake_ui(&self.pump_wake);
            }
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> JsdialogHandler {
    VetraJsdialogHandler::new(tab_id, shared, pump_wake)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{is_live_or_pending_tab, record_frame_load_start};

    #[test]
    fn maps_cef_jsdialog_types_to_vetra_kinds() {
        assert_eq!(
            map_cef_jsdialog_type(JsdialogType::ALERT, "ignored".to_string()),
            Some(JsDialogKind::Alert)
        );
        assert_eq!(
            map_cef_jsdialog_type(JsdialogType::CONFIRM, "ignored".to_string()),
            Some(JsDialogKind::Confirm)
        );
        assert_eq!(
            map_cef_jsdialog_type(JsdialogType::PROMPT, "default".to_string()),
            Some(JsDialogKind::Prompt {
                default_text: "default".to_string()
            })
        );
        assert_eq!(
            map_cef_jsdialog_type(JsdialogType::NUM_VALUES, String::new()),
            None
        );
    }

    #[test]
    fn main_frame_load_start_resets_js_dialog_count_and_suppression_while_subframe_preserves_them()
    {
        let shared = Mutex::new(SharedState::new());
        let tab_id = TabId(7);
        {
            let mut state = shared.lock().unwrap();
            state.pending_creates.insert(tab_id);
            state.js_dialog_counts.insert(tab_id, 3);
            state.suppressed_js_dialog_tabs.insert(tab_id);
            assert!(is_live_or_pending_tab(&state, tab_id));
        }

        // Subframe navigation must not clear main-page dialog suppression.
        record_frame_load_start(&shared, tab_id, false, None);
        {
            let state = shared.lock().unwrap();
            assert_eq!(state.js_dialog_counts.get(&tab_id), Some(&3));
            assert!(state.suppressed_js_dialog_tabs.contains(&tab_id));
        }

        // Main-frame navigation resets both counter and suppression.
        record_frame_load_start(&shared, tab_id, true, Some((false, false)));
        {
            let state = shared.lock().unwrap();
            assert!(!state.js_dialog_counts.contains_key(&tab_id));
            assert!(!state.suppressed_js_dialog_tabs.contains(&tab_id));
        }
    }
}
