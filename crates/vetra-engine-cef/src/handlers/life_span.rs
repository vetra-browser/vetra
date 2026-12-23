use crate::state::{EngineOp, SharedState};
use cef::rc::Rc;
use cef::{
    Browser, ImplBrowser, ImplBrowserHost, ImplLifeSpanHandler, LifeSpanHandler,
    WrapLifeSpanHandler, wrap_life_span_handler,
};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;

wrap_life_span_handler! {
    struct VetraLifeSpanHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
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
            #[cfg(target_os = "windows")]
            {
                // For a child HWND inside a multi-tab host window, returning 0 causes CEF to
                // send WM_CLOSE to the top-level GPUI parent window. Instead, return 1 to cancel
                // the default parent close and destroy only this tab's child HWND on the next tick.
                if let Some(hwnd) = browser
                    .and_then(|b| b.host())
                    .map(|h| h.window_handle().0 as usize)
                    && hwnd != 0
                {
                    let mut state = self.shared.lock().expect("cef state lock");
                    state.pending_destroy_hwnds.push(hwnd);
                }
                1
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = browser;
                0
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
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
            if !state.pending_creates.contains(&self.tab_id) {
                state.pending_navigations.remove(&self.tab_id);
                state.favicon_generations.remove(&self.tab_id);
                state.tab_loads.remove(&self.tab_id);
                state.fullscreen_tabs.remove(&self.tab_id);
                state.remove_tab_from_hide_queues(self.tab_id);
                state.pending_closes.remove(&self.tab_id);
                state.tab_hosts.remove(&self.tab_id);
            }
        }
    }
}

pub(crate) fn new(tab_id: TabId, shared: Arc<Mutex<SharedState>>) -> LifeSpanHandler {
    VetraLifeSpanHandler::new(tab_id, shared)
}
