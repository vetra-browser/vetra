use crate::state::{SharedState, is_current_tab_browser};
use cef::rc::Rc;
use cef::{
    BeforeDownloadCallback, Browser, CefString, DownloadHandler, DownloadItem,
    DownloadItemCallback, ImplBeforeDownloadCallback, ImplDownloadHandler, ImplDownloadItem,
    WrapDownloadHandler, wrap_download_handler,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tracing::debug;
use vetra_core::{TabId, sanitize_download_filename};

fn resolve_default_downloads_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(user_profile) = std::env::var_os("USERPROFILE")
            && !user_profile.is_empty()
        {
            let candidate = PathBuf::from(user_profile).join("Downloads");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DOWNLOAD_DIR")
            && !xdg.is_empty()
        {
            let candidate = PathBuf::from(xdg);
            if candidate.is_dir() {
                return candidate;
            }
        }
        if let Some(home) = std::env::var_os("HOME")
            && !home.is_empty()
        {
            let candidate = PathBuf::from(home).join("Downloads");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    std::env::temp_dir()
}

fn auto_save_test_dir() -> Option<PathBuf> {
    std::env::var_os("VETRA_TEST_AUTO_SAVE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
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
            let allowed = {
                let state = self.shared.lock().expect("cef state lock");
                !state.shutting_down && is_current_tab_browser(&state, self.tab_id, browser)
            };
            if !allowed {
                return 0;
            }

            let raw_name = suggested_name
                .map(ToString::to_string)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    download_item.map(|item| CefString::from(&item.suggested_file_name()).to_string())
                })
                .unwrap_or_default();
            let safe_name = sanitize_download_filename(&raw_name, "download", None);

            if let Some(test_dir) = auto_save_test_dir() {
                let _ = std::fs::create_dir_all(&test_dir);
                let dest = test_dir.join(&safe_name);
                let dest_str = dest.to_string_lossy();
                let cef_path = CefString::from(dest_str.as_ref());
                debug!(
                    tab_id = ?self.tab_id,
                    path = %dest.display(),
                    "CEF auto-saving download in test mode"
                );
                cb.cont(Some(&cef_path), 0);
                return 1;
            }

            let dest = resolve_default_downloads_dir().join(&safe_name);
            let dest_str = dest.to_string_lossy();
            let cef_path = CefString::from(dest_str.as_ref());
            debug!(
                tab_id = ?self.tab_id,
                suggested = %safe_name,
                "CEF prompting user Save As dialog for download"
            );
            cb.cont(Some(&cef_path), 1);
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            _callback: Option<&mut DownloadItemCallback>,
        ) {
            if let Some(item) = download_item {
                if item.is_complete() != 0 {
                    let full_path = CefString::from(&item.full_path()).to_string();
                    debug!(
                        tab_id = ?self.tab_id,
                        id = item.id(),
                        path = %full_path,
                        "CEF download completed"
                    );
                } else if item.is_canceled() != 0 || item.is_interrupted() != 0 {
                    debug!(
                        tab_id = ?self.tab_id,
                        id = item.id(),
                        canceled = item.is_canceled() != 0,
                        "CEF download stopped"
                    );
                }
            }
        }
    }
}

pub(crate) fn new(tab_id: TabId, shared: Arc<Mutex<SharedState>>) -> DownloadHandler {
    VetraDownloadHandler::new(tab_id, shared)
}
