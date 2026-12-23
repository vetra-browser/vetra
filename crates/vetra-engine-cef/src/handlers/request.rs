use super::load::{browser_nav_caps, is_main_cef_frame};
use crate::state::{SharedState, is_current_tab_browser, record_frame_before_browse};
use cef::rc::Rc;
use cef::{
    Browser, Frame, ImplRequestHandler, Request, RequestHandler, WrapRequestHandler,
    wrap_request_handler,
};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;

wrap_request_handler! {
    struct VetraRequestHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let mut browser = browser;
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut()) {
                    return 0;
                }
            }
            let is_main = is_main_cef_frame(frame);
            let nav_caps = if is_main {
                browser_nav_caps(browser)
            } else {
                None
            };
            let _ = record_frame_before_browse(&self.shared, self.tab_id, is_main, nav_caps);
            0
        }
    }
}

pub(crate) fn new(tab_id: TabId, shared: Arc<Mutex<SharedState>>) -> RequestHandler {
    VetraRequestHandler::new(tab_id, shared)
}
