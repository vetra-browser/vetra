use super::url_fetch::{BoundedDownloadBuffer, create_get_request, extract_request_result};
use crate::app::{PumpWakeSlot, notify_pump_wake_host};
use crate::state::{SharedState, trigger_ui_work};
use cef::rc::Rc;
use cef::{
    ImplUrlrequest, ImplUrlrequestClient, RequestContext, Urlrequest, UrlrequestClient,
    WrapUrlrequestClient, urlrequest_create, wrap_urlrequest_client,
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
        buffer: Arc<Mutex<BoundedDownloadBuffer>>,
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
            let should_cancel = unsafe {
                BoundedDownloadBuffer::push_chunk(
                    &self.buffer,
                    data,
                    data_length,
                    MAX_SEARCH_SUGGESTIONS_BYTES,
                )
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
            let (succeeded, http_status) = extract_request_result(request);
            let payload = BoundedDownloadBuffer::take_payload(&self.buffer);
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

    let Some(mut req) = create_get_request(trimmed) else {
        return;
    };

    let mut client = VetraSearchSuggestClient::new(
        host_id,
        request_id,
        is_anonymous,
        Arc::new(Mutex::new(BoundedDownloadBuffer::default())),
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
