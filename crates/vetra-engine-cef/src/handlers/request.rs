use super::life_span::is_allowed_popup_url;
use super::load::{browser_nav_caps, is_main_cef_frame};
use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::state::{
    SharedState, is_current_tab_browser, is_live_or_pending_tab, record_frame_before_browse,
};
use crate::win32::{RecordedMouseGesture, take_recent_mouse_gesture_for_browser};
use cef::rc::Rc;
use cef::{
    Browser, CefString, Frame, ImplRequest, ImplRequestHandler, Request, RequestHandler,
    WindowOpenDisposition, WrapRequestHandler, wrap_request_handler,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vetra_core::{LinkClickGesture, TabId};
use vetra_engine::{EngineEvent, OpenTabDisposition};

pub(crate) fn classify_open_url_trigger(
    target_disposition: WindowOpenDisposition,
    recent_gesture: Option<RecordedMouseGesture>,
) -> Option<(OpenTabDisposition, LinkClickGesture)> {
    if target_disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB {
        let gesture = match recent_gesture {
            Some(g) if !g.is_middle && g.ctrl => LinkClickGesture::CtrlClick,
            _ => LinkClickGesture::MiddleClick,
        };
        Some((OpenTabDisposition::BackgroundTab, gesture))
    } else if target_disposition == WindowOpenDisposition::NEW_FOREGROUND_TAB
        || target_disposition == WindowOpenDisposition::SINGLETON_TAB
        || target_disposition == WindowOpenDisposition::SWITCH_TO_TAB
    {
        let gesture = match recent_gesture {
            Some(g) if g.is_middle && g.shift => LinkClickGesture::ShiftMiddleClick,
            Some(g) if g.is_middle => LinkClickGesture::MiddleClick,
            Some(g) if !g.ctrl && g.shift => LinkClickGesture::ShiftClick,
            _ => LinkClickGesture::CtrlShiftClick,
        };
        Some((OpenTabDisposition::ForegroundTab, gesture))
    } else if target_disposition == WindowOpenDisposition::NEW_WINDOW {
        Some((OpenTabDisposition::NewWindow, LinkClickGesture::ShiftClick))
    } else {
        None
    }
}

pub(crate) fn is_allowed_open_from_tab_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty() && is_allowed_popup_url(trimmed)
}

#[cfg(test)]
pub(crate) fn handle_open_url_from_tab(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    raw_url: &str,
    target_disposition: WindowOpenDisposition,
    has_user_gesture: bool,
) -> ::std::os::raw::c_int {
    handle_open_url_from_tab_with_gesture(
        shared,
        tab_id,
        raw_url,
        target_disposition,
        has_user_gesture,
        None,
    )
}

pub(crate) fn handle_open_url_from_tab_with_gesture(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    raw_url: &str,
    target_disposition: WindowOpenDisposition,
    has_user_gesture: bool,
    recent_gesture: Option<RecordedMouseGesture>,
) -> ::std::os::raw::c_int {
    if target_disposition == WindowOpenDisposition::IGNORE_ACTION {
        return 1;
    }
    let Some((disposition, gesture)) =
        classify_open_url_trigger(target_disposition, recent_gesture)
    else {
        return 0;
    };
    if !has_user_gesture {
        tracing::debug!(?tab_id, "Blocked open_url_from_tab without user gesture");
        return 1;
    }
    let trimmed = raw_url.trim();
    if maybe_intercept_dropped_file_browse(shared, tab_id, true, trimmed, false, Instant::now()) {
        tracing::debug!(
            ?tab_id,
            url = %trimmed,
            "Opened dropped file from on_open_urlfrom_tab in new tab"
        );
        return 1;
    }
    if !is_allowed_open_from_tab_url(trimmed) {
        tracing::debug!(
            ?tab_id,
            "Blocked open_url_from_tab with disallowed URL scheme"
        );
        return 1;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return 1;
    }
    state.push_event_for_tab(
        tab_id,
        EngineEvent::OpenUrlFromTab {
            source_tab_id: tab_id,
            url: trimmed.to_string(),
            disposition,
            gesture: Some(gesture),
        },
    );
    1
}

pub(crate) const EXTERNAL_FILE_DROP_NAV_WINDOW: Duration = Duration::from_secs(60);

pub(crate) fn maybe_intercept_dropped_file_browse(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main: bool,
    url: &str,
    is_link_transition: bool,
    now: Instant,
) -> bool {
    if !is_main || is_link_transition {
        return false;
    }
    let trimmed = url.trim();
    if !trimmed
        .as_bytes()
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"file://"))
    {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if state.shutting_down {
        return false;
    }
    let Some(entered_at) = state.recent_file_drag_enter.get(&tab_id).copied() else {
        return false;
    };
    if now.saturating_duration_since(entered_at) > EXTERNAL_FILE_DROP_NAV_WINDOW {
        state.recent_file_drag_enter.remove(&tab_id);
        return false;
    }
    state.recent_file_drag_enter.remove(&tab_id);
    state.push_event_for_tab(
        tab_id,
        EngineEvent::ExternalFileDropped {
            source_tab_id: tab_id,
            url: trimmed.to_string(),
        },
    );
    true
}

wrap_request_handler! {
    struct VetraRequestHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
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
            if is_main && let Some(req) = request.as_deref() {
                let url = CefString::from(&req.url()).to_string();
                let raw_tt: cef::sys::cef_transition_type_t = req.transition_type().into();
                let tt_bits = raw_tt as u32;
                let is_link_transition = (tt_bits
                    & (cef::sys::cef_transition_type_t::TT_SOURCE_MASK as u32))
                    == (cef::sys::cef_transition_type_t::TT_LINK as u32);
                if maybe_intercept_dropped_file_browse(
                    &self.shared,
                    self.tab_id,
                    is_main,
                    &url,
                    is_link_transition,
                    Instant::now(),
                ) {
                    tracing::debug!(
                        tab_id = ?self.tab_id,
                        %url,
                        transition = tt_bits,
                        "Intercepted unhandled file drop navigation on page; opening in new tab"
                    );
                    notify_pump_wake_ui(&self.pump_wake);
                    return 1;
                }
            }
            let nav_caps = if is_main {
                browser_nav_caps(browser)
            } else {
                None
            };
            let _ = record_frame_before_browse(&self.shared, self.tab_id, is_main, nav_caps);
            0
        }

        fn on_open_urlfrom_tab(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let mut browser = browser;
            {
                let state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
                {
                    return 1;
                }
            }
            let recent_gesture = take_recent_mouse_gesture_for_browser(browser.as_deref());
            let url = target_url.map_or_default(std::string::ToString::to_string);
            tracing::debug!(
                tab_id = ?self.tab_id,
                %url,
                ?target_disposition,
                ?recent_gesture,
                user_gesture,
                "CEF on_open_urlfrom_tab"
            );
            let handled = handle_open_url_from_tab_with_gesture(
                &self.shared,
                self.tab_id,
                &url,
                target_disposition,
                user_gesture != 0,
                recent_gesture,
            );
            if handled != 0 {
                notify_pump_wake_ui(&self.pump_wake);
            }
            handled
        }
    }
}

pub(crate) fn new(
    tab_id: TabId,
    shared: Arc<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) -> RequestHandler {
    VetraRequestHandler::new(tab_id, shared, pump_wake)
}
