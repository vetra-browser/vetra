use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    Browser, CefString, ImplJsdialogCallback, ImplJsdialogHandler, JsdialogCallback,
    JsdialogHandler, WrapJsdialogHandler, wrap_jsdialog_handler,
};
use std::sync::{Arc, Mutex};
use tracing::debug;
use vetra_core::TabId;
use vetra_engine::EngineEvent;

wrap_jsdialog_handler! {
    struct VetraJsdialogHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl JsdialogHandler {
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
            let had_cb = {
                let mut state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
                // Keep `pending_user_closes` intact here: Chromium calls `on_reset_dialog_state`
                // immediately after `callback.cont(1, None)` before invoking `do_close`.
                let removed = state.pending_before_unload_callbacks.remove(&self.tab_id);
                if removed.is_some() {
                    state.push_event_for_tab(
                        self.tab_id,
                        EngineEvent::BeforeUnloadDismissed {
                            tab_id: self.tab_id,
                        },
                    );
                }
                removed
            };
            let should_wake = had_cb.is_some();
            drop(had_cb);
            if should_wake {
                debug!(tab_id = ?self.tab_id, should_wake, "CEF reset dialog state");
                notify_pump_wake_ui(&self.pump_wake);
            }
        }

        fn on_dialog_closed(&self, browser: Option<&mut Browser>) {
            let removed = {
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
                cb
            };
            if removed.is_some() {
                drop(removed);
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
