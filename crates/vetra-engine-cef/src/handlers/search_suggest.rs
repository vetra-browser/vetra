use crate::app::{PumpWakeSlot, notify_pump_wake_host};
use crate::state::{SharedState, trigger_ui_work};
use cef::rc::Rc;
use cef::{
    CefString, ImplRequest, ImplResponse, ImplUrlrequest, ImplUrlrequestClient, RequestContext,
    Urlrequest, UrlrequestClient, UrlrequestStatus, WrapUrlrequestClient, request_create,
    urlrequest_create, wrap_urlrequest_client,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use tracing::debug;
use vetra_engine::{EngineEvent, EngineHostId};

const MAX_SEARCH_SUGGESTIONS_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct SearchSuggestionsRequestSpec {
    pub(crate) host_id: EngineHostId,
    pub(crate) request_id: u64,
    pub(crate) is_anonymous: bool,
    pub(crate) url: String,
}

#[derive(Default)]
struct SuggestDownloadBuffer {
    bytes: Vec<u8>,
    overflowed: bool,
}

pub(crate) fn complete_search_suggestions_request(
    shared: &Mutex<SharedState>,
    host_id: EngineHostId,
    request_id: u64,
    is_anonymous: bool,
    request_succeeded: bool,
    http_status: i32,
    payload: Vec<u8>,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if state.shutting_down {
        return false;
    }
    let Some(host) = state.hosts.get_mut(&host_id) else {
        return false;
    };
    if host.is_anonymous != is_anonymous {
        return false;
    }
    let body = if request_succeeded && (200..300).contains(&http_status) && !payload.is_empty() {
        Some(payload)
    } else {
        None
    };
    host.events
        .push(EngineEvent::SearchSuggestionsFetched { request_id, body });
    true
}

wrap_urlrequest_client! {
    struct VetraSearchSuggestClient {
        host_id: EngineHostId,
        request_id: u64,
        is_anonymous: bool,
        buffer: Arc<Mutex<SuggestDownloadBuffer>>,
        shared: Weak<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl UrlrequestClient {
        fn on_download_data(
            &self,
            request: Option<&mut Urlrequest>,
            data: *const u8,
            data_length: usize,
        ) {
            if data.is_null() || data_length == 0 {
                return;
            }
            let should_cancel = {
                let mut buf = self.buffer.lock().expect("suggest download buffer lock");
                if buf.overflowed {
                    return;
                }
                if buf.bytes.len().saturating_add(data_length) > MAX_SEARCH_SUGGESTIONS_BYTES {
                    buf.overflowed = true;
                    buf.bytes.clear();
                    true
                } else {
                    let chunk = unsafe { std::slice::from_raw_parts(data, data_length) };
                    buf.bytes.extend_from_slice(chunk);
                    false
                }
            };
            if should_cancel && let Some(req) = request {
                req.cancel();
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let Some(shared) = self.shared.upgrade() else {
                return;
            };
            let ui_sched = {
                let mut state = shared.lock().expect("cef state lock");
                state
                    .completed_suggest_request_hosts
                    .push((self.host_id, self.request_id));
                state.ui_work_scheduler()
            };
            let (succeeded, http_status) = match request {
                Some(req) => {
                    let ok =
                        req.request_status().get_raw() == UrlrequestStatus::SUCCESS.get_raw();
                    let status = req.response().map(|resp| resp.status()).unwrap_or(0);
                    (ok, status)
                }
                None => (false, 0),
            };
            let payload = {
                let mut buf = self.buffer.lock().expect("suggest download buffer lock");
                if buf.overflowed {
                    Vec::new()
                } else {
                    std::mem::take(&mut buf.bytes)
                }
            };
            if complete_search_suggestions_request(
                &shared,
                self.host_id,
                self.request_id,
                self.is_anonymous,
                succeeded,
                http_status,
                payload,
            ) {
                notify_pump_wake_host(&self.pump_wake, self.host_id);
            }
            trigger_ui_work(ui_sched);
        }
    }
}

pub(crate) fn start_search_suggestions_request(
    active_requests: &mut HashMap<EngineHostId, (u64, bool, Urlrequest)>,
    shared: &Arc<Mutex<SharedState>>,
    pump_wake: &PumpWakeSlot,
    spec: SearchSuggestionsRequestSpec,
    request_context: Option<&mut RequestContext>,
) {
    let SearchSuggestionsRequestSpec {
        host_id,
        request_id,
        is_anonymous,
        url,
    } = spec;
    if let Some((_, _, old_req)) = active_requests.remove(&host_id) {
        old_req.cancel();
    }

    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        if complete_search_suggestions_request(
            shared,
            host_id,
            request_id,
            is_anonymous,
            false,
            0,
            Vec::new(),
        ) {
            notify_pump_wake_host(pump_wake, host_id);
        }
        return;
    }

    let Some(mut req) = request_create() else {
        return;
    };
    let cef_url = CefString::from(trimmed);
    let cef_method = CefString::from("GET");
    req.set_url(Some(&cef_url));
    req.set_method(Some(&cef_method));
    req.set_flags(0);

    let mut client = VetraSearchSuggestClient::new(
        host_id,
        request_id,
        is_anonymous,
        Arc::new(Mutex::new(SuggestDownloadBuffer::default())),
        Arc::downgrade(shared),
        pump_wake.clone(),
    );
    debug!(
        ?host_id,
        request_id, is_anonymous, "Starting CEF search suggestions request"
    );
    if let Some(url_req) = urlrequest_create(Some(&mut req), Some(&mut client), request_context) {
        active_requests.insert(host_id, (request_id, is_anonymous, url_req));
    } else if complete_search_suggestions_request(
        shared,
        host_id,
        request_id,
        is_anonymous,
        false,
        0,
        Vec::new(),
    ) {
        notify_pump_wake_host(pump_wake, host_id);
    }
}
