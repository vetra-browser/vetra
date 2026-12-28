use cef::{
    CefString, ImplRequest, ImplResponse, ImplUrlrequest, Request, Urlrequest, UrlrequestStatus,
    request_create,
};
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct BoundedDownloadBuffer {
    bytes: Vec<u8>,
    overflowed: bool,
}

impl BoundedDownloadBuffer {
    /// Appends a raw CEF download chunk to the buffer, returning `true` if `max_bytes` was
    /// exceeded and the caller should cancel the request.
    ///
    /// # Safety
    /// `data` must be valid for `data_length` bytes when non-null and `data_length > 0`.
    pub(crate) unsafe fn push_chunk(
        buf_lock: &Mutex<Self>,
        data: *const u8,
        data_length: usize,
        max_bytes: usize,
    ) -> bool {
        if data.is_null() || data_length == 0 {
            return false;
        }
        let mut buf = buf_lock.lock().expect("cef download buffer lock");
        if buf.overflowed {
            return false;
        }
        if buf.bytes.len().saturating_add(data_length) > max_bytes {
            buf.overflowed = true;
            buf.bytes.clear();
            true
        } else {
            let chunk = unsafe { std::slice::from_raw_parts(data, data_length) };
            buf.bytes.extend_from_slice(chunk);
            false
        }
    }

    pub(crate) fn take_payload(buf_lock: &Mutex<Self>) -> Vec<u8> {
        let mut buf = buf_lock.lock().expect("cef download buffer lock");
        if buf.overflowed {
            Vec::new()
        } else {
            std::mem::take(&mut buf.bytes)
        }
    }
}

pub(crate) fn create_get_request(url: &str) -> Option<Request> {
    let req = request_create()?;
    let cef_url = CefString::from(url);
    let cef_method = CefString::from("GET");
    req.set_url(Some(&cef_url));
    req.set_method(Some(&cef_method));
    req.set_flags(0);
    Some(req)
}

pub(crate) fn extract_request_result(request: Option<&mut Urlrequest>) -> (bool, i32) {
    match request {
        Some(req) => {
            let ok = req.request_status().get_raw() == UrlrequestStatus::SUCCESS.get_raw();
            let status = req.response().map(|resp| resp.status()).unwrap_or(0);
            (ok, status)
        }
        None => (false, 0),
    }
}
