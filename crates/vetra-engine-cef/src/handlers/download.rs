use crate::state::{ActiveCefDownload, SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    BeforeDownloadCallback, Browser, CefString, DownloadHandler, DownloadItem,
    DownloadItemCallback, ImplBeforeDownloadCallback, ImplDownloadHandler, ImplDownloadItem,
    WrapDownloadHandler, wrap_download_handler,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::debug;
use vetra_core::{
    DownloadState, TabId, default_downloads_dir, sanitize_download_filename, unique_download_path,
};
use vetra_engine::{DownloadUpdateEvent, EngineEvent};

const PROGRESS_EMIT_MIN_INTERVAL: Duration = Duration::from_millis(100);

fn auto_save_test_dir() -> Option<PathBuf> {
    std::env::var_os("VETRA_TEST_AUTO_SAVE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn url_host_is_webstore_download(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, h)| h)
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        host.as_str(),
        "clients2.google.com"
            | "clients2.googleusercontent.com"
            | "chrome.google.com"
            | "chromewebstore.google.com"
    )
}

fn is_webstore_crx_download(
    url: &str,
    original_url: &str,
    mime_type: &str,
    filename: &str,
) -> bool {
    let is_crx = mime_type.eq_ignore_ascii_case("application/x-chrome-extension")
        || filename.to_ascii_lowercase().ends_with(".crx");
    is_crx && (url_host_is_webstore_download(url) || url_host_is_webstore_download(original_url))
}

fn resolve_webstore_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("vetra-webstore");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn resolve_target_download_dir(configured: Option<&PathBuf>) -> PathBuf {
    if let Some(dir) = configured
        && !dir.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(dir);
        if dir.is_dir() {
            return dir.clone();
        }
    }
    let fallback = default_downloads_dir();
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

fn classify_download_state(item: &DownloadItem) -> DownloadState {
    if item.is_complete() != 0 {
        DownloadState::Completed
    } else if item.is_canceled() != 0 {
        DownloadState::Canceled
    } else if item.is_interrupted() != 0 {
        DownloadState::Interrupted
    } else if item.is_paused() != 0 {
        DownloadState::Paused
    } else {
        DownloadState::InProgress
    }
}

wrap_download_handler! {
    struct VetraDownloadHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
    }

    impl DownloadHandler {
        fn can_download(
            &self,
            browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> ::std::os::raw::c_int {
            let state = self.shared.lock().expect("cef state lock");
            i32::from(!state.shutting_down && is_current_tab_browser(&state, self.tab_id, browser))
        }

        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(callback) = callback else {
                return 0;
            };
            let cb = callback.clone();
            let raw_name = suggested_name
                .map(ToString::to_string)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    download_item
                        .as_deref()
                        .map(|item| CefString::from(&item.suggested_file_name()).to_string())
                })
                .unwrap_or_default();
            let safe_name = sanitize_download_filename(&raw_name, "download", None);
            let engine_download_id = download_item.as_deref().map(cef::ImplDownloadItem::id);
            let item_url = download_item
                .as_deref()
                .map_or_default(|item| CefString::from(&item.url()).to_string());
            let item_original_url = download_item
                .as_deref()
                .map_or_default(|item| CefString::from(&item.original_url()).to_string());
            let item_mime_type = download_item
                .as_deref()
                .map_or_default(|item| CefString::from(&item.mime_type()).to_string());
            let is_webstore_crx = is_webstore_crx_download(
                &item_url,
                &item_original_url,
                &item_mime_type,
                &safe_name,
            );

            let (allowed, configured_dir, ask_where_to_save, is_anonymous) = {
                let mut state = self.shared.lock().expect("cef state lock");
                let allowed =
                    !state.shutting_down && is_current_tab_browser(&state, self.tab_id, browser);
                let is_anonymous = state
                    .tab_hosts
                    .get(&self.tab_id)
                    .and_then(|hid| state.hosts.get(hid))
                    .is_some_and(|h| h.is_anonymous);
                if allowed && let Some(dl_id) = engine_download_id {
                    state.active_downloads.insert(
                        dl_id,
                        ActiveCefDownload {
                            tab_id: self.tab_id,
                            is_anonymous,
                            suppress_ui: is_webstore_crx,
                            suggested_name: safe_name.clone(),
                            started: false,
                            last_state: None,
                            last_emit: None,
                            callback: None,
                        },
                    );
                }
                (
                    allowed,
                    state.download_dir.clone(),
                    state.ask_where_to_save_downloads,
                    is_anonymous,
                )
            };
            if !allowed {
                return 0;
            }

            if is_webstore_crx {
                let target_dir = resolve_webstore_temp_dir();
                let dest = unique_download_path(&target_dir, &safe_name);
                let dest_str = dest.to_string_lossy();
                let cef_path = CefString::from(dest_str.as_ref());
                debug!(
                    tab_id = ?self.tab_id,
                    path = %dest.display(),
                    "CEF auto-saving internal Web Store CRX download"
                );
                cb.cont(Some(&cef_path), 0);
                return 1;
            }

            if let Some(test_dir) = auto_save_test_dir() {
                let _ = std::fs::create_dir_all(&test_dir);
                let dest = test_dir.join(&safe_name);
                let dest_str = dest.to_string_lossy();
                let cef_path = CefString::from(dest_str.as_ref());
                debug!(
                    tab_id = ?self.tab_id,
                    anonymous = is_anonymous,
                    path = %dest.display(),
                    "CEF auto-saving download in test mode"
                );
                cb.cont(Some(&cef_path), 0);
                return 1;
            }

            let target_dir = resolve_target_download_dir(configured_dir.as_ref());
            let dest = unique_download_path(&target_dir, &safe_name);
            let show_dialog = i32::from(ask_where_to_save);
            let dest_str = dest.to_string_lossy();
            let cef_path = CefString::from(dest_str.as_ref());
            debug!(
                tab_id = ?self.tab_id,
                anonymous = is_anonymous,
                show_dialog,
                path = %dest.display(),
                "CEF continuing download"
            );
            cb.cont(Some(&cef_path), show_dialog);
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else {
                return;
            };
            let engine_download_id = item.id();
            let dl_state = classify_download_state(item);
            let full_path_str = CefString::from(&item.full_path()).to_string();
            let url = CefString::from(&item.url()).to_string();
            let original_url = CefString::from(&item.original_url()).to_string();
            let suggested_from_item = CefString::from(&item.suggested_file_name()).to_string();
            let mime_type = CefString::from(&item.mime_type()).to_string();
            let total_bytes = item.total_bytes();
            let received_bytes = item.received_bytes();
            let current_speed_bps = if dl_state == DownloadState::InProgress {
                item.current_speed().max(0)
            } else {
                0
            };
            let cb_cloned = callback.map(|cb| cb.clone());
            let now = Instant::now();

            let mut state = self.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return;
            }
            let fallback_anonymous = state
                .tab_hosts
                .get(&self.tab_id)
                .and_then(|hid| state.hosts.get(hid))
                .is_some_and(|h| h.is_anonymous);

            let entry = state
                .active_downloads
                .entry(engine_download_id)
                .or_insert_with(|| ActiveCefDownload {
                    tab_id: self.tab_id,
                    is_anonymous: fallback_anonymous,
                    suppress_ui: is_webstore_crx_download(
                        &url,
                        &original_url,
                        &mime_type,
                        &suggested_from_item,
                    ),
                    suggested_name: sanitize_download_filename(
                        &suggested_from_item,
                        "download",
                        None,
                    ),
                    started: false,
                    last_state: None,
                    last_emit: None,
                    callback: None,
                });

            if entry.suppress_ui {
                if dl_state.is_finished() {
                    state.active_downloads.remove(&engine_download_id);
                }
                return;
            }

            let has_path = !full_path_str.trim().is_empty();
            if !has_path && !entry.started {
                if dl_state.is_finished() {
                    // User dismissed Save As before the download started.
                    state.active_downloads.remove(&engine_download_id);
                } else if let Some(cb) = cb_cloned {
                    entry.callback = Some(cb);
                }
                return;
            }

            let is_new = !entry.started;
            let state_changed = entry.last_state != Some(dl_state);
            let throttled = !is_new
                && !state_changed
                && dl_state == DownloadState::InProgress
                && entry
                    .last_emit
                    .is_some_and(|prev| now.saturating_duration_since(prev) < PROGRESS_EMIT_MIN_INTERVAL);

            let keep_callback = dl_state.is_active() || dl_state == DownloadState::Interrupted;
            if keep_callback {
                if let Some(cb) = cb_cloned {
                    entry.callback = Some(cb);
                }
            } else {
                entry.callback = None;
            }

            if throttled {
                return;
            }

            entry.started = true;
            entry.last_state = Some(dl_state);
            entry.last_emit = Some(now);
            let is_anonymous = entry.is_anonymous;
            let tab_id = entry.tab_id;
            let fallback_name = entry.suggested_name.clone();
            let can_resume = matches!(dl_state, DownloadState::Paused | DownloadState::Interrupted)
                && entry.callback.is_some();

            if dl_state.is_finished() && !can_resume {
                state.active_downloads.remove(&engine_download_id);
            }

            let full_path = PathBuf::from(&full_path_str);
            let display_name = full_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(fallback_name);

            debug!(
                tab_id = ?tab_id,
                engine_download_id,
                ?dl_state,
                received_bytes,
                total_bytes,
                path = %full_path.display(),
                "CEF download updated"
            );

            state.push_event_for_tab(
                tab_id,
                EngineEvent::DownloadUpdated(DownloadUpdateEvent {
                    tab_id,
                    is_anonymous,
                    engine_download_id,
                    url,
                    original_url,
                    suggested_name: display_name,
                    full_path,
                    mime_type,
                    total_bytes,
                    received_bytes,
                    current_speed_bps,
                    state: dl_state,
                    is_new,
                    can_resume,
                }),
            );
        }
    }
}

pub(crate) fn new(tab_id: TabId, shared: Arc<Mutex<SharedState>>) -> DownloadHandler {
    VetraDownloadHandler::new(tab_id, shared)
}

#[cfg(test)]
mod tests {
    use super::is_webstore_crx_download;

    #[test]
    fn recognizes_chrome_web_store_crx_downloads() {
        assert!(is_webstore_crx_download(
            "https://clients2.googleusercontent.com/crx/blobs/abc123/ddkjiahejlhfcafbddmgiahcphecmpfh.crx",
            "https://clients2.google.com/service/update2/crx?response=redirect&x=id%3Dddkjiahejlhfcafbddmgiahcphecmpfh",
            "application/x-chrome-extension",
            "ddkjiahejlhfcafbddmgiahcphecmpfh_2027_101_1758_0.crx",
        ));
        assert!(is_webstore_crx_download(
            "https://clients2.google.com/service/update2/crx",
            "",
            "",
            "ext.crx",
        ));
        assert!(!is_webstore_crx_download(
            "https://example.com/files/ext.crx",
            "https://example.com/files/ext.crx",
            "application/x-chrome-extension",
            "ext.crx",
        ));
        assert!(!is_webstore_crx_download(
            "https://clients2.google.com/other/file.zip",
            "",
            "application/zip",
            "file.zip",
        ));
    }
}
