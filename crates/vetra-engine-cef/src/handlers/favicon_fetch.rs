use crate::app::{PumpWakeSlot, notify_pump_schedule_cef, notify_pump_wake_ui};
use crate::state::{EngineOp, SharedState, trigger_ui_work};
use cef::rc::Rc;
use cef::{
    CefString, ImplRequest, ImplResponse, ImplUrlrequest, ImplUrlrequestClient, RequestContext,
    Urlrequest, UrlrequestClient, UrlrequestStatus, WrapUrlrequestClient, request_create,
    urlrequest_create, wrap_urlrequest_client,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use tracing::debug;
use vetra_engine::EngineEvent;

const MAX_STANDALONE_FAVICON_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct StandaloneFaviconRequestSpec {
    pub(crate) is_anonymous: bool,
    pub(crate) cache_url: String,
    pub(crate) candidate_urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StandaloneFaviconAttemptOutcome {
    Delivered,
    RetryNext(Vec<String>),
    Aborted,
}

#[derive(Default)]
struct DownloadBuffer {
    bytes: Vec<u8>,
    overflowed: bool,
}

fn trim_ascii_whitespace_and_bom(mut bytes: &[u8]) -> &[u8] {
    if let Some(rest) = bytes.strip_prefix(b"\xef\xbb\xbf") {
        bytes = rest;
    }
    while let Some((&first, rest)) = bytes.split_first() {
        if first.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

pub(crate) fn looks_like_supported_favicon_bytes(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() > MAX_STANDALONE_FAVICON_BYTES {
        return false;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\x00\x00\x01\x00")
        || bytes.starts_with(b"\xff\xd8\xff")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"BM")
    {
        return true;
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return true;
    }
    let trimmed = trim_ascii_whitespace_and_bom(bytes);
    if trimmed.starts_with(b"<") {
        let head_len = trimmed.len().min(512);
        let lower: Vec<u8> = trimmed[..head_len]
            .iter()
            .map(u8::to_ascii_lowercase)
            .collect();
        if lower.starts_with(b"<!doctype html") || lower.starts_with(b"<html") {
            return false;
        }
        return lower.windows(4).any(|w| w == b"<svg");
    }
    false
}

pub(crate) fn complete_standalone_favicon_attempt(
    shared: &Mutex<SharedState>,
    is_anonymous: bool,
    cache_url: &str,
    request_succeeded: bool,
    http_status: i32,
    payload: Vec<u8>,
    remaining_urls: Vec<String>,
) -> StandaloneFaviconAttemptOutcome {
    let mut state = shared.lock().expect("cef state lock");
    if state.shutting_down {
        return StandaloneFaviconAttemptOutcome::Aborted;
    }
    if !state
        .hosts
        .values()
        .any(|host| host.is_anonymous == is_anonymous)
    {
        return StandaloneFaviconAttemptOutcome::Aborted;
    }

    if request_succeeded
        && (200..300).contains(&http_status)
        && looks_like_supported_favicon_bytes(&payload)
    {
        let event = EngineEvent::StandaloneFaviconFetched {
            cache_url: cache_url.to_string(),
            image_bytes: Some(payload),
        };
        for host in state.hosts.values_mut() {
            if host.is_anonymous == is_anonymous {
                host.events.push(event.clone());
            }
        }
        return StandaloneFaviconAttemptOutcome::Delivered;
    }

    if !remaining_urls.is_empty() {
        return StandaloneFaviconAttemptOutcome::RetryNext(remaining_urls);
    }

    let fail_event = EngineEvent::StandaloneFaviconFetched {
        cache_url: cache_url.to_string(),
        image_bytes: None,
    };
    for host in state.hosts.values_mut() {
        if host.is_anonymous == is_anonymous {
            host.events.push(fail_event.clone());
        }
    }
    StandaloneFaviconAttemptOutcome::Delivered
}

wrap_urlrequest_client! {
    struct VetraStandaloneFaviconClient {
        req_id: u64,
        is_anonymous: bool,
        cache_url: String,
        remaining_urls: Vec<String>,
        buffer: Arc<Mutex<DownloadBuffer>>,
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
                let mut buf = self.buffer.lock().expect("favicon download buffer lock");
                if buf.overflowed {
                    return;
                }
                if buf.bytes.len().saturating_add(data_length) > MAX_STANDALONE_FAVICON_BYTES {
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
                state.completed_favicon_request_ids.push(self.req_id);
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
                let mut buf = self.buffer.lock().expect("favicon download buffer lock");
                if buf.overflowed {
                    Vec::new()
                } else {
                    std::mem::take(&mut buf.bytes)
                }
            };
            match complete_standalone_favicon_attempt(
                &shared,
                self.is_anonymous,
                &self.cache_url,
                succeeded,
                http_status,
                payload,
                self.remaining_urls.clone(),
            ) {
                StandaloneFaviconAttemptOutcome::Delivered => {
                    notify_pump_wake_ui(&self.pump_wake);
                }
                StandaloneFaviconAttemptOutcome::RetryNext(next_urls) => {
                    let retry_sched = {
                        let mut state = shared.lock().expect("cef state lock");
                        if state.shutting_down {
                            return;
                        }
                        state.pending_ops.push(EngineOp::FetchStandaloneFavicon {
                            is_anonymous: self.is_anonymous,
                            cache_url: self.cache_url.clone(),
                            candidate_urls: next_urls,
                        });
                        state.ui_work_scheduler()
                    };
                    if retry_sched.is_some() {
                        trigger_ui_work(retry_sched);
                    } else {
                        notify_pump_schedule_cef(&self.pump_wake, 0);
                    }
                    return;
                }
                StandaloneFaviconAttemptOutcome::Aborted => {}
            }
            trigger_ui_work(ui_sched);
        }
    }
}

pub(crate) fn start_standalone_favicon_request(
    active_requests: &mut HashMap<u64, (bool, Urlrequest)>,
    next_req_id: &mut u64,
    shared: &Arc<Mutex<SharedState>>,
    pump_wake: &PumpWakeSlot,
    spec: StandaloneFaviconRequestSpec,
    mut request_context: Option<&mut RequestContext>,
) {
    let StandaloneFaviconRequestSpec {
        is_anonymous,
        cache_url,
        candidate_urls,
    } = spec;
    let mut normalized = super::display::normalize_favicon_candidates(candidate_urls);
    normalized.retain(|u| u.starts_with("https://") || u.starts_with("http://"));
    if normalized.is_empty() {
        let _ = complete_standalone_favicon_attempt(
            shared,
            is_anonymous,
            &cache_url,
            false,
            0,
            Vec::new(),
            Vec::new(),
        );
        notify_pump_wake_ui(pump_wake);
        return;
    }

    let target_url = normalized.remove(0);
    let Some(mut req) = request_create() else {
        return;
    };
    let cef_url = CefString::from(target_url.as_str());
    let cef_method = CefString::from("GET");
    req.set_url(Some(&cef_url));
    req.set_method(Some(&cef_method));
    req.set_flags(0);

    *next_req_id = next_req_id.wrapping_add(1).max(1);
    let req_id = *next_req_id;
    let mut client = VetraStandaloneFaviconClient::new(
        req_id,
        is_anonymous,
        cache_url.clone(),
        normalized.clone(),
        Arc::new(Mutex::new(DownloadBuffer::default())),
        Arc::downgrade(shared),
        pump_wake.clone(),
    );
    debug!(
        req_id,
        is_anonymous,
        cache_url = %cache_url,
        target_url = %target_url,
        "Starting standalone CEF favicon request"
    );
    if let Some(url_req) = urlrequest_create(
        Some(&mut req),
        Some(&mut client),
        request_context.as_deref_mut(),
    ) {
        active_requests.insert(req_id, (is_anonymous, url_req));
    } else {
        let outcome = complete_standalone_favicon_attempt(
            shared,
            is_anonymous,
            &cache_url,
            false,
            0,
            Vec::new(),
            normalized,
        );
        if let StandaloneFaviconAttemptOutcome::RetryNext(next_urls) = outcome {
            start_standalone_favicon_request(
                active_requests,
                next_req_id,
                shared,
                pump_wake,
                StandaloneFaviconRequestSpec {
                    is_anonymous,
                    cache_url,
                    candidate_urls: next_urls,
                },
                request_context,
            );
        } else {
            notify_pump_wake_ui(pump_wake);
        }
    }
}
