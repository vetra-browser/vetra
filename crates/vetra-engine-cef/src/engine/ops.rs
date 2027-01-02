use super::zoom::{origins_share_chromium_host_zoom_bucket, sync_browser_zoom_for_url};
use super::{CefRuntime, CefUiResources};
use crate::app::{notify_pump_wake_host, notify_pump_wake_ui};
use crate::handlers;
use crate::handlers::find::{should_flush_short_find_delay, should_use_smooth_find_scroll};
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
use vetra_core::TabId;
use vetra_engine::{EngineEvent, EngineHostId};

impl CefRuntime {
    pub(super) fn ensure_anonymous_request_context(&self) -> Option<RequestContext> {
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

    fn browser_for_tab(&self, tab_id: TabId) -> Option<cef::Browser> {
        self.shared
            .lock()
            .expect("cef state lock")
            .browsers
            .get(&tab_id)
            .cloned()
    }

    fn download_callback(&self, engine_download_id: u32) -> Option<cef::DownloadItemCallback> {
        self.shared
            .lock()
            .expect("cef state lock")
            .active_downloads
            .get(&engine_download_id)
            .and_then(|d| d.callback.clone())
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
            if self.dispatch_engine_op(op) {
                needs_sync = true;
            }
        }
        if needs_sync {
            self.sync_windows_now();
        }
    }

    fn dispatch_engine_op(self: &Arc<Self>, op: EngineOp) -> bool {
        match op {
            EngineOp::EnsureTabLoaded {
                host_id,
                tab_id,
                initial_url,
            } => self.create_browser_now(host_id, tab_id, &initial_url),
            EngineOp::SyncWindows => return true,
            EngineOp::FocusHost { host_id } => {
                if let Ok(parent) = self.parent_cef_handle_for(host_id) {
                    focus_parent_window(parent);
                }
            }
            EngineOp::ExitFullscreen {
                tab_id,
                will_cause_resize,
            } => {
                if let Some(host) = self.browser_for_tab(tab_id).and_then(|b| b.host()) {
                    host.exit_fullscreen(i32::from(will_cause_resize));
                }
            }
            EngineOp::Navigate { tab_id, url } => self.handle_navigate_op(tab_id, &url),
            EngineOp::GoBack { tab_id } => {
                self.cancel_pending_js_dialog_for_tab(tab_id);
                self.shared
                    .lock()
                    .expect("cef state lock")
                    .recent_file_drag_enter
                    .remove(&tab_id);
                if let Some(browser) = self.browser_for_tab(tab_id) {
                    browser.go_back();
                }
            }
            EngineOp::GoForward { tab_id } => {
                self.cancel_pending_js_dialog_for_tab(tab_id);
                self.shared
                    .lock()
                    .expect("cef state lock")
                    .recent_file_drag_enter
                    .remove(&tab_id);
                if let Some(browser) = self.browser_for_tab(tab_id) {
                    browser.go_forward();
                }
            }
            EngineOp::Reload { tab_id } => {
                self.cancel_pending_js_dialog_for_tab(tab_id);
                self.shared
                    .lock()
                    .expect("cef state lock")
                    .recent_file_drag_enter
                    .remove(&tab_id);
                if let Some(browser) = self.browser_for_tab(tab_id) {
                    browser.reload();
                }
            }
            EngineOp::ReloadIgnoreCache { tab_id } => self.handle_reload_ignore_cache_op(tab_id),
            EngineOp::StopLoad { tab_id } => {
                if let Some(browser) = self.browser_for_tab(tab_id) {
                    browser.stop_load();
                }
            }
            EngineOp::RequestHistory { tab_id } => self.handle_request_history_op(tab_id),
            EngineOp::GoToHistoryDelta { tab_id, delta } => {
                self.handle_go_to_history_delta_op(tab_id, delta);
            }
            EngineOp::UnloadTab { tab_id } => return self.unload_tab_now(tab_id),
            EngineOp::TransferTab {
                tab_id,
                from_host,
                target_host,
            } => {
                self.transfer_tab_now(tab_id, from_host, target_host);
                return true;
            }
            EngineOp::TryCloseTab { tab_id } => self.try_close_tab_now(tab_id),
            EngineOp::RespondBeforeUnload { tab_id, proceed } => {
                self.respond_before_unload_now(tab_id, proceed);
            }
            EngineOp::CancelCloseTab { tab_id } => self.cancel_close_tab_now(tab_id),
            other => self.dispatch_secondary_engine_op(other),
        }
        false
    }

    fn dispatch_secondary_engine_op(&self, op: EngineOp) {
        match op {
            EngineOp::SetAudioMuted { tab_id, muted } => {
                if let Some(host) = self.browser_for_tab(tab_id).and_then(|b| b.host()) {
                    debug!(?tab_id, muted, "Setting CEF browser audio muted state");
                    host.set_audio_muted(i32::from(muted));
                }
            }
            EngineOp::ApplyTabZoom {
                tab_id,
                explicit_percent,
            } => self.apply_tab_zoom_now(tab_id, explicit_percent),
            EngineOp::FindInPage {
                tab_id,
                query,
                forward,
                match_case,
                find_next,
            } => self.dispatch_find_in_page_op(tab_id, &query, forward, match_case, find_next),
            EngineOp::StopFinding {
                tab_id,
                clear_selection,
            } => {
                self.shared
                    .lock()
                    .expect("cef state lock")
                    .clear_tab_find_state(tab_id);
                if let Some(host) = self.browser_for_tab(tab_id).and_then(|b| b.host()) {
                    debug!(?tab_id, clear_selection, "Stopping CEF find in page");
                    host.stop_finding(i32::from(clear_selection));
                }
            }
            EngineOp::ReleaseDeferredMedia { tab_id } => {
                self.handle_release_deferred_media_op(tab_id);
            }
            EngineOp::ExecuteContextMenuCommand {
                tab_id,
                menu_id,
                command,
            } => crate::page_ops::execute_context_menu_command_now(
                &self.shared,
                &self.pump_wake,
                tab_id,
                menu_id,
                command,
            ),
            EngineOp::DismissContextMenu { tab_id, menu_id } => {
                crate::page_ops::dismiss_context_menu_now(&self.shared, tab_id, menu_id);
            }
            EngineOp::SavePage {
                tab_id,
                path,
                format,
            } => crate::page_ops::save_page_now(&self.shared, tab_id, &path, format),
            other => self.dispatch_site_and_download_op(other),
        }
    }

    fn dispatch_site_and_download_op(&self, op: EngineOp) {
        match op {
            EngineOp::PauseDownload { engine_download_id } => {
                if let Some(cb) = self.download_callback(engine_download_id) {
                    cef::ImplDownloadItemCallback::pause(&cb);
                }
            }
            EngineOp::ResumeDownload { engine_download_id } => {
                if let Some(cb) = self.download_callback(engine_download_id) {
                    cef::ImplDownloadItemCallback::resume(&cb);
                }
            }
            EngineOp::CancelDownload { engine_download_id } => {
                if let Some(cb) = self.download_callback(engine_download_id) {
                    cef::ImplDownloadItemCallback::cancel(&cb);
                }
            }
            EngineOp::StartDownload { tab_id, url } => {
                if let Some(host) = self.browser_for_tab(tab_id).and_then(|b| b.host()) {
                    let cef_url = CefString::from(url.as_str());
                    host.start_download(Some(&cef_url));
                }
            }
            EngineOp::FetchStandaloneFavicon {
                is_anonymous,
                cache_url,
                candidate_urls,
            } => self.handle_fetch_standalone_favicon_op(is_anonymous, cache_url, candidate_urls),
            EngineOp::FetchSearchSuggestions {
                host_id,
                request_id,
                is_anonymous,
                url,
            } => self.handle_fetch_search_suggestions_op(host_id, request_id, is_anonymous, url),
            EngineOp::CancelSearchSuggestions { host_id } => {
                self.handle_cancel_search_suggestions_op(host_id);
            }
            EngineOp::RespondPermissionPrompt {
                tab_id,
                request_id,
                response,
            } => self.handle_respond_permission_prompt_op(tab_id, request_id, response),
            EngineOp::RespondJsDialog {
                tab_id,
                request_id,
                response,
            } => self.respond_js_dialog_now(tab_id, request_id, &response),
            EngineOp::SyncSitePermission {
                anonymous,
                origin,
                permission,
                decision,
            } => self.apply_content_setting_now(anonymous, origin.as_deref(), permission, decision),
            EngineOp::SyncAllSitePermissions {
                anonymous,
                permissions,
            } => self.handle_sync_all_site_permissions_op(anonymous, &permissions),
            EngineOp::RequestSiteCookiesCount { tab_id, url } => {
                let browser = self.browser_for_tab(tab_id);
                crate::handlers::security::request_site_cookies_count_now(
                    &self.shared,
                    &self.pump_wake,
                    browser.as_ref(),
                    tab_id,
                    &url,
                );
            }
            EngineOp::ClearSiteData { tab_id, url } => {
                let browser = self.browser_for_tab(tab_id);
                crate::handlers::security::clear_site_data_now(
                    &self.shared,
                    &self.pump_wake,
                    browser.as_ref(),
                    tab_id,
                    &url,
                );
            }
            other => self.dispatch_extension_op(other),
        }
    }

    fn dispatch_extension_op(&self, op: EngineOp) {
        match op {
            EngineOp::RefreshExtensions => {
                crate::extensions_bridge::refresh_extensions_now(&self.shared, &self.pump_wake);
            }
            EngineOp::RefreshExtensionActions { tab_id } => {
                crate::extensions_bridge::refresh_extension_actions_now(
                    &self.shared,
                    &self.pump_wake,
                    tab_id,
                );
            }
            EngineOp::RequestExtensionIcon {
                extension_id,
                tab_id,
            } => {
                crate::extensions_bridge::request_extension_icon_now(
                    &self.shared,
                    &self.pump_wake,
                    &extension_id,
                    tab_id,
                );
            }
            EngineOp::LoadUnpackedExtension { path } => {
                crate::extensions_bridge::load_unpacked_now(&self.shared, &self.pump_wake, &path);
            }
            EngineOp::InstallCrxExtension { path } => {
                crate::extensions_bridge::install_crx_now(&self.shared, &self.pump_wake, &path);
            }
            EngineOp::SetExtensionEnabled {
                extension_id,
                enabled,
            } => {
                crate::extensions_bridge::set_extension_enabled_now(&extension_id, enabled);
            }
            EngineOp::ReloadExtension { extension_id } => {
                crate::extensions_bridge::reload_extension_now(&extension_id);
            }
            EngineOp::UninstallExtension { extension_id } => {
                crate::extensions_bridge::uninstall_extension_now(&extension_id);
            }
            EngineOp::SetExtensionIncognitoEnabled {
                extension_id,
                enabled,
            } => {
                crate::extensions_bridge::set_extension_incognito_enabled_now(
                    &extension_id,
                    enabled,
                );
            }
            EngineOp::ClickExtensionAction {
                tab_id,
                extension_id,
            } => {
                crate::extensions_bridge::click_extension_action_now(
                    &self.shared,
                    &self.pump_wake,
                    tab_id,
                    &extension_id,
                );
            }
            EngineOp::OpenExtensionPopup {
                parent_handle,
                rect,
                popup_url,
            } => {
                crate::extensions_bridge::open_extension_popup_now(parent_handle, rect, &popup_url);
            }
            EngineOp::CloseExtensionPopup => {
                crate::extensions_bridge::close_extension_popup_now();
            }
            _ => {}
        }
    }

    fn dispatch_find_in_page_op(
        &self,
        tab_id: TabId,
        query: &str,
        forward: bool,
        match_case: bool,
        find_next: bool,
    ) {
        let Some(host) = self.browser_for_tab(tab_id).and_then(|b| b.host()) else {
            return;
        };
        if query.is_empty() {
            debug!(?tab_id, "Stopping CEF find for empty query");
            self.shared
                .lock()
                .expect("cef state lock")
                .clear_tab_find_state(tab_id);
            host.stop_finding(1);
            return;
        }
        let (flush_short_delay, allow_smooth) = {
            let mut state = self.shared.lock().expect("cef state lock");
            let now = std::time::Instant::now();
            let flush = should_flush_short_find_delay(
                state.last_find_query.get(&tab_id),
                query,
                match_case,
                find_next,
            );
            let smooth = should_use_smooth_find_scroll(
                state.animations_enabled,
                find_next,
                state.last_find_step_at.get(&tab_id).copied(),
                now,
            );
            state
                .last_find_query
                .insert(tab_id, (query.to_string(), match_case));
            state.find_scroll_smooth.insert(tab_id, smooth);
            if find_next {
                state.last_find_step_at.insert(tab_id, now);
            } else {
                state.last_find_step_at.remove(&tab_id);
                state.last_scrolled_find_match.remove(&tab_id);
            }
            (flush, smooth)
        };
        debug!(
            ?tab_id,
            forward,
            match_case,
            find_next,
            flush_short_delay,
            allow_smooth,
            "Dispatching CEF find in page"
        );
        let cef_query = CefString::from(query);
        // In Chromium 158, `CefBrowserHostBase::Find(..., findNext)` forwards `findNext` into
        // `FindTabHelper::StartFinding(..., find_match, ...)`: passing `0` only counts matches
        // (`active_match_ordinal = 0`), whereas `1` activates match #1 whenever
        // `searchText`/`matchCase` changes and steps next/prev when they stay the same.
        host.find(
            Some(&cef_query),
            i32::from(forward),
            i32::from(match_case),
            1,
        );
        if flush_short_delay {
            // Chromium's `FindRequestManager::Find` delays new queries shorter than
            // `kMinKeystrokesWithoutDelay` (4 UTF-16 code units) by 400ms, and immediately runs
            // the pending `delayed_find_task_` without advancing past match #1 when a second
            // `!new_session` `Find` arrives with the same query.
            host.find(
                Some(&cef_query),
                i32::from(forward),
                i32::from(match_case),
                1,
            );
        }
    }

    fn handle_release_deferred_media_op(&self, tab_id: TabId) {
        let browser = {
            let state = self.shared.lock().expect("cef state lock");
            (!state.media_deferred_tabs.contains(&tab_id))
                .then(|| state.browsers.get(&tab_id).cloned())
                .flatten()
        };
        if let Some(browser) = browser {
            debug!(?tab_id, "Releasing deferred media playback on tab");
            handlers::media::send_release_deferred_media_to_browser(&browser);
        }
    }

    fn handle_cancel_search_suggestions_op(&self, host_id: EngineHostId) {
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

    fn handle_navigate_op(&self, tab_id: TabId, url: &str) {
        self.cancel_pending_js_dialog_for_tab(tab_id);
        let browser = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.recent_file_drag_enter.remove(&tab_id);
            if let Some(b) = state.browsers.get(&tab_id).cloned() {
                Some(b)
            } else {
                if state.pending_creates.contains(&tab_id) {
                    state.pending_navigations.insert(tab_id, url.to_string());
                }
                None
            }
        };
        if let Some(browser) = browser
            && let Some(frame) = browser.main_frame()
        {
            let (vis_url, vis_disp) =
                handlers::navigation::inspect_visible_navigation_urls(Some(&browser));
            let cur_url = handlers::navigation::resolve_navigation_entry_url(&vis_url, &vis_disp);
            if let (Some(cur_orig), Some(next_orig)) = (
                vetra_core::resolve_zoom_origin(&cur_url),
                vetra_core::resolve_zoom_origin(url),
            ) && origins_share_chromium_host_zoom_bucket(&cur_orig, &next_orig)
            {
                sync_browser_zoom_for_url(&self.shared, tab_id, &browser, Some(url), None, true);
            }
            let cef_url = CefString::from(url);
            frame.load_url(Some(&cef_url));
        }
    }

    fn handle_reload_ignore_cache_op(&self, tab_id: TabId) {
        self.cancel_pending_js_dialog_for_tab(tab_id);
        let browser = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.recent_file_drag_enter.remove(&tab_id);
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

    fn handle_request_history_op(&self, tab_id: TabId) {
        let (back, current, forward) =
            if let Some(host) = self.browser_for_tab(tab_id).and_then(|b| b.host()) {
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

    fn handle_go_to_history_delta_op(&self, tab_id: TabId, delta: isize) {
        if delta != 0 {
            self.cancel_pending_js_dialog_for_tab(tab_id);
            self.shared
                .lock()
                .expect("cef state lock")
                .recent_file_drag_enter
                .remove(&tab_id);
        }
        if let Some(browser) = self.browser_for_tab(tab_id) {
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

    fn handle_fetch_standalone_favicon_op(
        &self,
        is_anonymous: bool,
        cache_url: String,
        candidate_urls: Vec<String>,
    ) {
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
            return;
        }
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

    fn handle_fetch_search_suggestions_op(
        &self,
        host_id: EngineHostId,
        request_id: u64,
        is_anonymous: bool,
        url: String,
    ) {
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
            return;
        }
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

    fn handle_respond_permission_prompt_op(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: vetra_engine::PermissionPromptResponse,
    ) {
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
            handlers::permission::resolve_pending_permission_callback(pending, response);
        }
    }

    fn handle_sync_all_site_permissions_op(
        &self,
        anonymous: bool,
        permissions: &vetra_core::SitePermissions,
    ) {
        if !anonymous {
            // Keep Chromium's silent built-in popup blocker open so non-gesture `window.open()`
            // reaches `LifeSpanHandler::on_before_popup`, where Vetra enforces
            // `SitePermission::Popups` and reports blocked popups to the UI.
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
