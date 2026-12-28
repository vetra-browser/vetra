use crate::app::{PumpWakeSlot, notify_pump_wake_host, notify_pump_wake_ui};
use crate::state::{EngineOp, SharedState, is_current_tab_browser, trigger_ui_work};
use crate::win32::{is_raw_parent_window_active, take_recent_child_pointer_down_for_browser};
use cef::rc::Rc;
use cef::{
    Browser, FocusHandler, FocusSource, ImplFocusHandler, WrapFocusHandler, wrap_focus_handler,
};
use std::sync::{Arc, Mutex};
use tracing::{debug, trace};
use vetra_core::TabId;
use vetra_engine::EngineEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CefFocusOrigin {
    Navigation,
    Other,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CefSetFocusContext {
    pub(crate) is_active_tab_in_host: bool,
    pub(crate) host_claims_focus: bool,
    pub(crate) parent_window_active: bool,
    pub(crate) origin: CefFocusOrigin,
}

pub(crate) fn should_cancel_cef_set_focus(ctx: CefSetFocusContext) -> bool {
    if !ctx.is_active_tab_in_host || ctx.host_claims_focus {
        return true;
    }
    ctx.origin == CefFocusOrigin::Navigation && !ctx.parent_window_active
}

wrap_focus_handler! {
    struct VetraFocusHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl FocusHandler {
        fn on_set_focus(
            &self,
            browser: Option<&mut Browser>,
            source: FocusSource,
        ) -> ::std::os::raw::c_int {
            let user_clicked_child =
                take_recent_child_pointer_down_for_browser(browser.as_deref());
            let (is_valid_active_tab, mut host_claims_focus, parent_handle, notify_webview_focus) = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || state.pending_js_dialogs.contains_key(&self.tab_id)
                    || !is_current_tab_browser(&state, self.tab_id, browser)
                {
                    return 1;
                }
                let host_id = state.tab_hosts.get(&self.tab_id).copied();
                let mut notify_focus = false;
                let (is_active, claims, handle) = if let Some(hid) = host_id
                    && let Some(host) = state.hosts.get_mut(&hid)
                {
                    let is_active = host.active_tab == Some(self.tab_id);
                    if is_active && user_clicked_child && host.chrome_claims_focus {
                        host.chrome_claims_focus = false;
                        host.events.push(EngineEvent::WebViewFocused {
                            tab_id: self.tab_id,
                        });
                        notify_focus = true;
                    }
                    (is_active, host.chrome_claims_focus, host.handle)
                } else {
                    (false, true, None)
                };
                (is_active, claims, handle, notify_focus)
            };
            if notify_webview_focus {
                host_claims_focus = false;
                notify_pump_wake_ui(&self.pump_wake);
            }

            let is_nav = source == FocusSource::NAVIGATION;
            let parent_active = if is_valid_active_tab && !host_claims_focus && is_nav {
                is_raw_parent_window_active(parent_handle)
            } else {
                true
            };
            let cancel = should_cancel_cef_set_focus(CefSetFocusContext {
                is_active_tab_in_host: is_valid_active_tab,
                host_claims_focus,
                parent_window_active: parent_active,
                origin: if is_nav {
                    CefFocusOrigin::Navigation
                } else {
                    CefFocusOrigin::Other
                },
            });
            if cancel {
                trace!(
                    tab_id = self.tab_id.0,
                    is_valid_active_tab,
                    host_claims_focus,
                    parent_active,
                    is_nav,
                    "Suppressed CEF focus steal"
                );
            }
            i32::from(cancel)
        }

        fn on_got_focus(&self, browser: Option<&mut Browser>) {
            let user_clicked_child =
                take_recent_child_pointer_down_for_browser(browser.as_deref());
            let (reclaim_host_id, notify_webview_focus, ui_sched) = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || !is_current_tab_browser(&state, self.tab_id, browser)
                {
                    return;
                }
                let Some(host_id) = state.tab_hosts.get(&self.tab_id).copied() else {
                    return;
                };
                let mut notify_focus = false;
                let reclaim = if let Some(host) = state.hosts.get_mut(&host_id) {
                    let is_active = host.active_tab == Some(self.tab_id);
                    if is_active && user_clicked_child {
                        if host.chrome_claims_focus {
                            host.chrome_claims_focus = false;
                            host.events.push(EngineEvent::WebViewFocused {
                                tab_id: self.tab_id,
                            });
                            notify_focus = true;
                        }
                        None
                    } else if !is_active || host.chrome_claims_focus {
                        Some((host_id, is_active, host.chrome_claims_focus))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some((hid, is_active, claims_focus)) = reclaim {
                    debug!(
                        tab_id = self.tab_id.0,
                        ?hid,
                        is_active,
                        claims_focus,
                        "CEF browser gained unauthorized native focus; reclaiming for GPUI host"
                    );
                    state.pending_ops.push(EngineOp::FocusHost { host_id: hid });
                    (Some(hid), notify_focus, state.ui_work_scheduler())
                } else {
                    (None, notify_focus, None)
                }
            };
            if notify_webview_focus {
                notify_pump_wake_ui(&self.pump_wake);
            }
            if let Some(hid) = reclaim_host_id {
                notify_pump_wake_host(&self.pump_wake, hid);
            }
            trigger_ui_work(ui_sched);
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> FocusHandler {
    VetraFocusHandler::new(tab_id, shared, pump_wake)
}

#[cfg(test)]
mod tests {
    use super::{CefFocusOrigin, CefSetFocusContext, should_cancel_cef_set_focus};

    fn check(
        is_active_tab_in_host: bool,
        host_claims_focus: bool,
        parent_window_active: bool,
        origin: CefFocusOrigin,
    ) -> bool {
        should_cancel_cef_set_focus(CefSetFocusContext {
            is_active_tab_in_host,
            host_claims_focus,
            parent_window_active,
            origin,
        })
    }

    #[test]
    fn suppresses_focus_steal_from_inactive_tabs_claimed_chrome_inputs_and_background_windows() {
        // Background web tab or internal page (`active_tab == None`, e.g. `vetra://newtab`) active:
        // neither navigation nor system focus on the hidden tab may steal focus from GPUI inputs.
        assert!(check(false, false, true, CefFocusOrigin::Navigation));
        assert!(check(false, false, true, CefFocusOrigin::Other));
        assert!(check(false, true, true, CefFocusOrigin::Navigation));
        assert!(check(false, false, false, CefFocusOrigin::Navigation));

        // Active web tab while GPUI chrome claims keyboard focus (e.g. focused address bar):
        // neither navigation nor programmatic focus may steal keyboard input from the address bar.
        assert!(check(true, true, true, CefFocusOrigin::Navigation));
        assert!(check(true, true, true, CefFocusOrigin::Other));

        // Active web tab inside a background browser window when chrome does not claim focus:
        // navigation commits must not call `SetFocus` (which activates and raises the background
        // window in Win32), whereas explicit user/system focus (`CefFocusOrigin::Other`) is allowed.
        assert!(check(true, false, false, CefFocusOrigin::Navigation));
        assert!(!check(true, false, false, CefFocusOrigin::Other));

        // Active web tab inside the active foreground browser window with unfocused chrome:
        // navigation and system focus both proceed normally.
        assert!(!check(true, false, true, CefFocusOrigin::Navigation));
        assert!(!check(true, false, true, CefFocusOrigin::Other));
    }
}
