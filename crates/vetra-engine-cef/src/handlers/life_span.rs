use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{EngineOp, SharedState};
use cef::rc::Rc;
use cef::{
    Browser, ImplBrowser, ImplBrowserHost, ImplLifeSpanHandler, LifeSpanHandler,
    WrapLifeSpanHandler, wrap_life_span_handler,
};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;
use vetra_engine::EngineEvent;

wrap_life_span_handler! {
    struct VetraLifeSpanHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl LifeSpanHandler {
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
