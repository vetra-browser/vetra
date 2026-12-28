use super::zoom::{origins_share_chromium_host_zoom_bucket, sync_browser_zoom_for_url};
use super::{CefRuntime, CefUiResources};
use crate::app::{notify_pump_wake_host, notify_pump_wake_ui};
use crate::handlers;
use crate::handlers::navigation::{new_visitor, split_navigation_history};
use crate::state::EngineOp;
use crate::win32::focus_parent_window;
use cef::{
    CefString, ImplBrowser, ImplBrowserHost, ImplFrame, ImplRequestContext, ImplUrlrequest,
    RequestContext, RequestContextSettings, request_context_create_context,
    request_context_get_global_context,
};
use std::sync::{Arc, Mutex};
use tracing::debug;
use vetra_engine::EngineEvent;

impl CefRuntime {
    fn ensure_anonymous_request_context(&self) -> Option<RequestContext> {
        let existing = self
            .ui_resources
            .lock()
            .expect("cef ui resources lock")
            .anonymous_request_context
            .clone();
        if existing.is_some() {
            return existing;
        }
        let settings = RequestContextSettings::default();
        let created = request_context_create_context(Some(&settings), None);
        let mut res = self.ui_resources.lock().expect("cef ui resources lock");
        if res.anonymous_request_context.is_none() {
            res.anonymous_request_context = created;
        }
        res.anonymous_request_context.clone()
    }

    pub(super) fn flush_pending_ops(self: &Arc<Self>) {
        let ops = {
            let mut state = self.shared.lock().expect("cef state lock");
            std::mem::take(&mut state.pending_ops)
        };
        if ops.is_empty() {
            return;
        }
        let mut needs_sync = false;
        for op in ops {
            match op {
                EngineOp::EnsureTabLoaded {
                    host_id,
                    tab_id,
                    initial_url,
                } => {
                    self.create_browser_now(host_id, tab_id, &initial_url);
                }
                EngineOp::SyncWindows => {
                    needs_sync = true;
                }
                EngineOp::FocusHost { host_id } => {
                    if let Ok(parent) = self.parent_cef_handle_for(host_id) {
                        focus_parent_window(parent);
                    }
                }
                EngineOp::ExitFullscreen {
                    tab_id,
                    will_cause_resize,
                } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser
                        && let Some(host) = browser.host()
                    {
                        host.exit_fullscreen(i32::from(will_cause_resize));
                    }
                }
                EngineOp::Navigate { tab_id, url } => {
                    self.cancel_pending_js_dialog_for_tab(tab_id);
                    let browser = {
                        let mut state = self.shared.lock().expect("cef state lock");
                        if let Some(b) = state.browsers.get(&tab_id).cloned() {
                            Some(b)
                        } else {
                            if state.pending_creates.contains(&tab_id) {
                                state.pending_navigations.insert(tab_id, url.clone());
                            }
                            None
                        }
                    };
                    if let Some(browser) = browser
                        && let Some(frame) = browser.main_frame()
                    {
                        let (vis_url, vis_disp) =
                            handlers::navigation::inspect_visible_navigation_urls(Some(&browser));
                        let cur_url =
                            handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
                        if let (Some(cur_orig), Some(next_orig)) = (
                            vetra_core::resolve_zoom_origin(&cur_url),
                            vetra_core::resolve_zoom_origin(&url),
                        ) && origins_share_chromium_host_zoom_bucket(&cur_orig, &next_orig)
                        {
                            sync_browser_zoom_for_url(
                                &self.shared,
                                tab_id,
                                &browser,
                                Some(&url),
                                None,
                                true,
                            );
                        }
                        let cef_url = CefString::from(url.as_str());
                        frame.load_url(Some(&cef_url));
                    }
                }
                EngineOp::GoBack { tab_id } => {
                    self.cancel_pending_js_dialog_for_tab(tab_id);
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        browser.go_back();
                    }
                }
                EngineOp::GoForward { tab_id } => {
                    self.cancel_pending_js_dialog_for_tab(tab_id);
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        browser.go_forward();
                    }
                }
                EngineOp::Reload { tab_id } => {
                    self.cancel_pending_js_dialog_for_tab(tab_id);
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        browser.reload();
                    }
                }
                EngineOp::ReloadIgnoreCache { tab_id } => {
                    self.cancel_pending_js_dialog_for_tab(tab_id);
                    let browser = {
                        let mut state = self.shared.lock().expect("cef state lock");
                        let live = state.browsers.get(&tab_id).cloned();
                        if live.is_none() && state.pending_creates.contains(&tab_id) {
                            state.pending_reload_ignore_cache.insert(tab_id);
                        }
                        live
                    };
                    if let Some(browser) = browser {
                        browser.reload_ignore_cache();
                    }
                }
                EngineOp::StopLoad { tab_id } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        browser.stop_load();
                    }
                }
                EngineOp::RequestHistory { tab_id } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    let (back, current, forward) = if let Some(browser) = browser
                        && let Some(host) = browser.host()
                    {
                        let collected = Arc::new(Mutex::new(Vec::new()));
                        let mut visitor = new_visitor(collected.clone());
                        host.navigation_entries(Some(&mut visitor), 0);
                        let raw = collected.lock().expect("history entries lock").clone();
                        let raw_len = raw.len();
                        let (back, current, forward) = split_navigation_history(raw);
                        tracing::debug!(
                            ?tab_id,
                            raw_len,
                            back_len = back.len(),
                            forward_len = forward.len(),
                            "Navigation history entries collected"
                        );
                        (back, current, forward)
                    } else {
                        (Vec::new(), None, Vec::new())
                    };
                    let mut state = self.shared.lock().expect("cef state lock");
                    state.push_event_for_tab(
                        tab_id,
                        EngineEvent::HistoryEntriesReceived {
                            tab_id,
                            back,
                            current,
                            forward,
                        },
                    );
                    drop(state);
                    notify_pump_wake_ui(&self.pump_wake);
                }
                EngineOp::GoToHistoryDelta { tab_id, delta } => {
                    if delta != 0 {
                        self.cancel_pending_js_dialog_for_tab(tab_id);
                    }
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        match delta {
                            0 => {}
                            -1 => browser.go_back(),
                            1 => browser.go_forward(),
                            d => {
                                if let Some(frame) = browser.main_frame() {
                                    let script = format!("window.history.go({d});");
                                    let code = CefString::from(script.as_str());
                                    frame.execute_java_script(Some(&code), None, 0);
                                }
                            }
                        }
                    }
                }
                EngineOp::UnloadTab { tab_id } => {
                    if self.unload_tab_now(tab_id) {
                        needs_sync = true;
                    }
                }
                EngineOp::TransferTab {
                    tab_id,
                    from_host,
                    target_host,
                } => {
                    self.transfer_tab_now(tab_id, from_host, target_host);
                    needs_sync = true;
                }
                EngineOp::TryCloseTab { tab_id } => {
                    self.try_close_tab_now(tab_id);
                }
                EngineOp::RespondBeforeUnload { tab_id, proceed } => {
                    self.respond_before_unload_now(tab_id, proceed);
                }
                EngineOp::CancelCloseTab { tab_id } => {
                    self.cancel_close_tab_now(tab_id);
                }
                EngineOp::SetAudioMuted { tab_id, muted } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser
                        && let Some(host) = browser.host()
                    {
                        debug!(?tab_id, muted, "Setting CEF browser audio muted state");
                        host.set_audio_muted(i32::from(muted));
                    }
                }
                EngineOp::ApplyTabZoom {
                    tab_id,
                    explicit_percent,
                } => {
                    self.apply_tab_zoom_now(tab_id, explicit_percent);
                }
                EngineOp::ReleaseDeferredMedia { tab_id } => {
                    let browser = {
                        let state = self.shared.lock().expect("cef state lock");
                        if state.media_deferred_tabs.contains(&tab_id) {
                            None
                        } else {
                            state.browsers.get(&tab_id).cloned()
                        }
                    };
                    if let Some(browser) = browser {
                        debug!(?tab_id, "Releasing deferred media playback on tab");
                        handlers::media::send_release_deferred_media_to_browser(&browser);
                    }
                }
                EngineOp::ExecuteContextMenuCommand {
                    tab_id,
                    menu_id,
                    command,
                } => {
                    crate::page_ops::execute_context_menu_command_now(
                        &self.shared,
                        &self.pump_wake,
                        tab_id,
                        menu_id,
                        command,
                    );
                }
                EngineOp::DismissContextMenu { tab_id, menu_id } => {
                    crate::page_ops::dismiss_context_menu_now(&self.shared, tab_id, menu_id);
                }
                EngineOp::SavePage {
                    tab_id,
                    path,
                    format,
                } => {
                    crate::page_ops::save_page_now(&self.shared, tab_id, &path, format);
                }
                EngineOp::PauseDownload { engine_download_id } => {
                    let cb = {
                        let state = self.shared.lock().expect("cef state lock");
                        state
                            .active_downloads
                            .get(&engine_download_id)
                            .and_then(|d| d.callback.clone())
                    };
                    if let Some(cb) = cb {
                        cef::ImplDownloadItemCallback::pause(&cb);
                    }
                }
                EngineOp::ResumeDownload { engine_download_id } => {
                    let cb = {
                        let state = self.shared.lock().expect("cef state lock");
                        state
                            .active_downloads
                            .get(&engine_download_id)
                            .and_then(|d| d.callback.clone())
                    };
                    if let Some(cb) = cb {
                        cef::ImplDownloadItemCallback::resume(&cb);
                    }
                }
                EngineOp::CancelDownload { engine_download_id } => {
                    let cb = {
                        let state = self.shared.lock().expect("cef state lock");
                        state
                            .active_downloads
                            .get(&engine_download_id)
                            .and_then(|d| d.callback.clone())
                    };
                    if let Some(cb) = cb {
                        cef::ImplDownloadItemCallback::cancel(&cb);
                    }
                }
                EngineOp::StartDownload { tab_id, url } => {
                    let browser = {
                        let state = self.shared.lock().expect("cef state lock");
                        state.browsers.get(&tab_id).cloned()
                    };
                    if let Some(browser) = browser
                        && let Some(host) = browser.host()
                    {
                        let cef_url = CefString::from(url.as_str());
                        host.start_download(Some(&cef_url));
                    }
                }
                EngineOp::FetchStandaloneFavicon {
                    is_anonymous,
                    cache_url,
                    candidate_urls,
                } => {
                    let mut anon_ctx = if is_anonymous {
                        self.ensure_anonymous_request_context()
                    } else {
                        None
                    };
                    if is_anonymous && anon_ctx.is_none() {
                        let _ = handlers::favicon_fetch::complete_standalone_favicon_attempt(
                            &self.shared,
                            true,
                            &cache_url,
                            false,
                            0,
                            Vec::new(),
                            Vec::new(),
                        );
                        notify_pump_wake_ui(&self.pump_wake);
                    } else {
                        let mut res = self.ui_resources.lock().expect("cef ui resources lock");
                        let CefUiResources {
                            active_favicon_requests,
                            next_favicon_request_id,
                            ..
                        } = &mut *res;
                        handlers::favicon_fetch::start_standalone_favicon_request(
                            active_favicon_requests,
                            next_favicon_request_id,
                            &self.shared,
                            &self.pump_wake,
                            handlers::favicon_fetch::StandaloneFaviconRequestSpec {
                                is_anonymous,
                                cache_url,
                                candidate_urls,
                            },
                            anon_ctx.as_mut(),
                        );
                    }
                }
                EngineOp::FetchSearchSuggestions {
                    host_id,
                    request_id,
                    is_anonymous,
                    url,
                } => {
                    let mut anon_ctx = if is_anonymous {
                        self.ensure_anonymous_request_context()
                    } else {
                        None
                    };
                    if is_anonymous && anon_ctx.is_none() {
                        if handlers::search_suggest::complete_search_suggestions_request(
                            &self.shared,
                            host_id,
                            request_id,
                            true,
                            false,
                            0,
                            Vec::new(),
                        ) {
                            notify_pump_wake_host(&self.pump_wake, host_id);
                        }
                    } else {
                        let mut res = self.ui_resources.lock().expect("cef ui resources lock");
                        handlers::search_suggest::start_search_suggestions_request(
                            &mut res.active_suggest_requests,
                            &self.shared,
                            &self.pump_wake,
                            handlers::search_suggest::SearchSuggestionsRequestSpec {
                                host_id,
                                request_id,
                                is_anonymous,
                                url,
                            },
                            anon_ctx.as_mut(),
                        );
                    }
                }
                EngineOp::CancelSearchSuggestions { host_id } => {
                    let old_req = self
                        .ui_resources
                        .lock()
                        .expect("cef ui resources lock")
                        .active_suggest_requests
                        .remove(&host_id)
                        .map(|(_, _, req)| req);
                    if let Some(req) = old_req {
                        req.cancel();
                    }
                }
                EngineOp::RespondPermissionPrompt {
                    tab_id,
                    request_id,
                    response,
                } => {
                    let pending = {
                        let mut state = self.shared.lock().expect("cef state lock");
                        state
                            .pending_permission_prompts
                            .iter()
                            .position(|p| p.tab_id == tab_id && p.request_id == request_id)
                            .map(|idx| state.pending_permission_prompts.remove(idx))
                    };
                    if let Some(pending) = pending {
                        debug!(
                            ?tab_id,
                            request_id,
                            ?response,
                            "Resolving CEF permission prompt callback"
                        );
                        handlers::permission::resolve_pending_permission_callback(
                            pending, response,
                        );
                    }
                }
                EngineOp::RespondJsDialog {
                    tab_id,
                    request_id,
                    response,
                } => {
                    self.respond_js_dialog_now(tab_id, request_id, &response);
                }
                EngineOp::SyncSitePermission {
                    anonymous,
                    origin,
                    permission,
                    decision,
                } => {
                    self.apply_content_setting_now(
                        anonymous,
                        origin.as_deref(),
                        permission,
                        decision,
                    );
                }
                EngineOp::SyncAllSitePermissions {
                    anonymous,
                    permissions,
                } => {
                    if !anonymous {
                        // Keep Chromium's silent built-in popup blocker open so non-gesture
                        // `window.open()` reaches `LifeSpanHandler::on_before_popup`, where Vetra
                        // enforces `SitePermission::Popups` and reports blocked popups to the UI.
                        if let Some(ctx) = request_context_get_global_context() {
                            ctx.set_content_setting(
                                None,
                                None,
                                cef::ContentSettingTypes::POPUPS,
                                cef::ContentSettingValues::ALLOW,
                            );
                        }
                        for (&perm, &policy) in &permissions.defaults {
                            let val = if policy.to_decision() == perm.factory_default() {
                                None
                            } else {
                                Some(policy.to_decision())
                            };
                            self.apply_content_setting_now(false, None, perm, val);
                        }
                    }
                    for (origin, perms) in &permissions.sites {
                        for (&perm, &decision) in perms {
                            self.apply_content_setting_now(
                                anonymous,
                                Some(origin.as_str()),
                                perm,
                                Some(decision),
                            );
                        }
                    }
                    self.reconcile_all_tab_zooms_now(anonymous);
                }
            }
        }
        if needs_sync {
            self.sync_windows_now();
        }
    }
}
