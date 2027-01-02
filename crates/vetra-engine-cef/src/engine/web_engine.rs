use super::{CefEngine, CefUiShutdownTask, cef_build_info};
use crate::state::{EngineOp, queue_ensure_tab_loaded_for, queue_stop_load};
use crate::win32::{
    current_active_registered_host_hwnd, reconcile_main_thread_claimed_focus,
    reconcile_win32_host_focus,
};
use cef::{ThreadId, do_message_loop_work, post_task, shutdown};
use raw_window_handle::RawWindowHandle;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tracing::{info, warn};
use vetra_core::{
    JsDialogResponse, PageSaveFormat, PermissionDecision, SitePermission, SitePermissions, TabId,
};
use vetra_engine::{
    EngineBuildInfo, EngineContextCommand, EngineError, EngineEvent, EngineHostId,
    PermissionPromptResponse, PumpWakeSignal, ViewportRect, WebEngine,
};

impl WebEngine for CefEngine {
    fn backend_name(&self) -> &'static str {
        "cef"
    }

    fn build_info(&self) -> EngineBuildInfo {
        cef_build_info()
    }

    fn attach_host(
        &self,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        self.attach_host_for(EngineHostId(0), handle, viewport)
    }

    fn attach_host_for(
        &self,
        host_id: EngineHostId,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        if host_id == EngineHostId(0) {
            *self
                .runtime
                .host_handle
                .lock()
                .expect("cef host handle lock") = Some(handle);
        }
        if self.runtime.multi_threaded {
            crate::win32::ensure_main_thread_bg_test_hook();
        }
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            host.handle = Some(handle);
            host.viewport = viewport;
            state.pending_ops.push(EngineOp::SyncWindows);
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn set_host_anonymous(&self, host_id: EngineHostId, anonymous: bool) {
        let mut state = self.runtime.shared.lock().expect("cef state lock");
        state.hosts.entry(host_id).or_default().is_anonymous = anonymous;
    }

    fn detach_host(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        let stale_regs = self
            .runtime
            .shared
            .lock()
            .expect("cef state lock")
            .detach_host_state(host_id);
        drop(stale_regs);
        self.runtime
            .pump_wake
            .lock()
            .expect("pump wake slot lock")
            .remove(&host_id);
        self.runtime.schedule_ui_pump_for(EngineHostId(0));
        Ok(())
    }

    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError> {
        self.ensure_tab_loaded_for(EngineHostId(0), tab_id, initial_url)
    }

    fn ensure_tab_loaded_for(
        &self,
        host_id: EngineHostId,
        tab_id: TabId,
        initial_url: &str,
    ) -> Result<(), EngineError> {
        if queue_ensure_tab_loaded_for(&self.runtime.shared, host_id, tab_id, initial_url) {
            self.runtime.schedule_ui_pump_for(host_id);
        }
        Ok(())
    }

    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        self.set_active_tab_for(EngineHostId(0), tab_id)
    }

    fn set_active_tab_for(
        &self,
        host_id: EngineHostId,
        tab_id: Option<TabId>,
    ) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let _ = state.activate_tab_on_host(host_id, tab_id);
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
        self.set_viewport_for(EngineHostId(0), rect)
    }

    fn set_viewport_for(
        &self,
        host_id: EngineHostId,
        rect: ViewportRect,
    ) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            if host.viewport == rect {
                return Ok(());
            }
            host.viewport = rect;
            state.pending_ops.push(EngineOp::SyncWindows);
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::Navigate {
                tab_id,
                url: url.to_string(),
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn go_back(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::GoBack { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn go_forward(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::GoForward { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn reload(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::Reload { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn reload_ignore_cache(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::ReloadIgnoreCache { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn stop_load(&self, tab_id: TabId) -> Result<(), EngineError> {
        if queue_stop_load(&self.runtime.shared, tab_id) {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn request_history(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::RequestHistory { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn go_to_history_delta(&self, tab_id: TabId, delta: isize) -> Result<(), EngineError> {
        if delta == 0 {
            return Ok(());
        }
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::GoToHistoryDelta { tab_id, delta });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn unload_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_creates.remove(&tab_id);
            state.pending_reload_ignore_cache.remove(&tab_id);
            if state.browsers.contains_key(&tab_id) {
                state.pending_unloads.insert(tab_id);
            }
            state.pending_navigations.remove(&tab_id);
            state.tab_loads.remove(&tab_id);
            state.fullscreen_tabs.remove(&tab_id);
            state.media_deferred_tabs.remove(&tab_id);
            state.remove_tab_from_hide_queues(tab_id);
            state.pending_ops.push(EngineOp::UnloadTab { tab_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn transfer_tab(&self, tab_id: TabId, target_host: EngineHostId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let prev_host = state.tab_hosts.insert(tab_id, target_host);
            if let Some(prev_id) = prev_host
                && prev_id != target_host
                && let Some(prev) = state.hosts.get_mut(&prev_id)
                && prev.active_tab == Some(tab_id)
            {
                prev.active_tab = None;
            }
            if state
                .hosts
                .get(&target_host)
                .is_some_and(|h| h.active_tab == Some(tab_id))
                && state.media_deferred_tabs.remove(&tab_id)
            {
                state
                    .pending_ops
                    .push(EngineOp::ReleaseDeferredMedia { tab_id });
            }
            state.remove_tab_from_hide_queues(tab_id);
            state.pending_ops.push(EngineOp::TransferTab {
                tab_id,
                from_host: prev_host,
                target_host,
            });
        }
        self.runtime.schedule_ui_pump_for(target_host);
        Ok(())
    }

    fn request_close_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::TryCloseTab { tab_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn respond_before_unload(&self, tab_id: TabId, proceed: bool) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::RespondBeforeUnload { tab_id, proceed });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn respond_permission_prompt(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: PermissionPromptResponse,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::RespondPermissionPrompt {
                tab_id,
                request_id,
                response,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn sync_site_permission(
        &self,
        anonymous: bool,
        origin: Option<&str>,
        permission: SitePermission,
        decision: Option<PermissionDecision>,
    ) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let store = if anonymous {
                &mut state.anonymous_site_permissions
            } else {
                &mut state.site_permissions
            };
            match (origin, decision) {
                (Some(orig), dec) => {
                    store.set_site_override(orig, permission, dec);
                }
                (None, Some(dec)) => {
                    store.set_default_policy(
                        permission,
                        vetra_core::DefaultPermissionPolicy::from_decision(dec),
                    );
                }
                (None, None) => {
                    store.set_default_policy(
                        permission,
                        vetra_core::DefaultPermissionPolicy::from_decision(
                            permission.factory_default(),
                        ),
                    );
                }
            }
            state.pending_ops.push(EngineOp::SyncSitePermission {
                anonymous,
                origin: origin.map(str::to_string),
                permission,
                decision,
            });
        }
        self.runtime.schedule_ui_pump();
    }

    fn sync_all_site_permissions(&self, anonymous: bool, permissions: &SitePermissions) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if anonymous {
                state.anonymous_site_permissions = permissions.clone();
            } else {
                state.site_permissions = permissions.clone();
            }
            state.pending_ops.push(EngineOp::SyncAllSitePermissions {
                anonymous,
                permissions: permissions.clone(),
            });
        }
        self.runtime.schedule_ui_pump();
    }

    fn cancel_close_tab(&self, tab_id: TabId) {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::CancelCloseTab { tab_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
    }

    fn focus_host(&self) -> Result<(), EngineError> {
        self.focus_host_for(EngineHostId(0))
    }

    fn focus_host_for(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::FocusHost { host_id });
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn set_host_keyboard_focus_claimed(&self, claimed: bool) {
        self.set_host_keyboard_focus_claimed_for(EngineHostId(0), claimed);
    }

    fn set_host_keyboard_focus_claimed_for(&self, host_id: EngineHostId, claimed: bool) {
        let newly_claimed = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            let was_claimed = host.chrome_claims_focus;
            host.chrome_claims_focus = claimed;
            if claimed && !was_claimed {
                state.pending_ops.push(EngineOp::FocusHost { host_id });
                true
            } else {
                false
            }
        };
        if newly_claimed {
            self.runtime.schedule_ui_pump_for(host_id);
        }
    }

    fn set_tab_audio_muted(&self, tab_id: TabId, muted: bool) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if muted {
                state.muted_tabs.insert(tab_id);
            } else {
                state.muted_tabs.remove(&tab_id);
            }
            state
                .pending_ops
                .push(EngineOp::SetAudioMuted { tab_id, muted });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn set_tab_zoom(&self, tab_id: TabId, zoom_percent: u16) -> Result<(), EngineError> {
        let clamped = vetra_core::clamp_page_zoom_percent(zoom_percent);
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::ApplyTabZoom {
                tab_id,
                explicit_percent: Some(clamped),
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn find_in_page(
        &self,
        tab_id: TabId,
        query: &str,
        forward: bool,
        match_case: bool,
        find_next: bool,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if !find_next {
                state.pending_ops.retain(
                    |op| !matches!(op, EngineOp::FindInPage { tab_id: t, .. } if *t == tab_id),
                );
                state.drop_queued_find_results_for_tab(tab_id);
            }
            state.pending_ops.push(EngineOp::FindInPage {
                tab_id,
                query: query.to_string(),
                forward,
                match_case,
                find_next,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn stop_finding(&self, tab_id: TabId, clear_selection: bool) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .retain(|op| !matches!(op, EngineOp::FindInPage { tab_id: t, .. } if *t == tab_id));
            state.drop_queued_find_results_for_tab(tab_id);
            state.pending_ops.push(EngineOp::StopFinding {
                tab_id,
                clear_selection,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn set_defer_background_tab_media(&self, enabled: bool) {
        let released = self
            .runtime
            .shared
            .lock()
            .expect("cef state lock")
            .set_defer_background_tab_media_policy(enabled);
        if released > 0 {
            self.runtime.schedule_ui_pump();
        }
    }

    fn set_animations_enabled(&self, enabled: bool) {
        self.runtime
            .shared
            .lock()
            .expect("cef state lock")
            .animations_enabled = enabled;
    }

    fn exit_fullscreen(&self, tab_id: TabId, will_cause_resize: bool) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::ExitFullscreen {
                tab_id,
                will_cause_resize,
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn execute_context_menu_command(
        &self,
        tab_id: TabId,
        menu_id: u64,
        command: EngineContextCommand,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::ExecuteContextMenuCommand {
                tab_id,
                menu_id,
                command,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn dismiss_context_menu(&self, tab_id: TabId, menu_id: u64) {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::DismissContextMenu { tab_id, menu_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
    }

    fn respond_js_dialog(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: JsDialogResponse,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::RespondJsDialog {
                tab_id,
                request_id,
                response,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn save_page(
        &self,
        tab_id: TabId,
        path: PathBuf,
        format: PageSaveFormat,
    ) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::SavePage {
                tab_id,
                path,
                format,
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn set_download_preferences(&self, download_dir: Option<PathBuf>, ask_where_to_save: bool) {
        let mut state = self.runtime.shared.lock().expect("cef state lock");
        state.download_dir = download_dir;
        state.ask_where_to_save_downloads = ask_where_to_save;
    }

    fn pause_download(&self, engine_download_id: u32) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::PauseDownload { engine_download_id });
        }
        self.runtime.schedule_ui_pump();
    }

    fn resume_download(&self, engine_download_id: u32) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::ResumeDownload { engine_download_id });
        }
        self.runtime.schedule_ui_pump();
    }

    fn cancel_download(&self, engine_download_id: u32) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::CancelDownload { engine_download_id });
        }
        self.runtime.schedule_ui_pump();
    }

    fn start_download(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::StartDownload {
                tab_id,
                url: url.to_string(),
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn request_site_cookies_count(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::RequestSiteCookiesCount {
                tab_id,
                url: url.to_string(),
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn clear_site_data(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::ClearSiteData {
                tab_id,
                url: url.to_string(),
            });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            self.runtime.schedule_ui_pump_for(hid);
        } else {
            self.runtime.schedule_ui_pump();
        }
        Ok(())
    }

    fn fetch_standalone_favicon_for(
        &self,
        host_id: EngineHostId,
        cache_url: &str,
        candidate_urls: &[&str],
    ) -> Result<(), EngineError> {
        let urls: Vec<String> = candidate_urls
            .iter()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .collect();
        if urls.is_empty() {
            return Ok(());
        }
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            let is_anonymous = state
                .hosts
                .get(&host_id)
                .is_some_and(|host| host.is_anonymous);
            state.pending_ops.push(EngineOp::FetchStandaloneFavicon {
                is_anonymous,
                cache_url: cache_url.to_string(),
                candidate_urls: urls,
            });
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn fetch_search_suggestions_for(
        &self,
        host_id: EngineHostId,
        request_id: u64,
        url: &str,
    ) -> Result<(), EngineError> {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            let is_anonymous = state
                .hosts
                .get(&host_id)
                .is_some_and(|host| host.is_anonymous);
            state.pending_ops.push(EngineOp::FetchSearchSuggestions {
                host_id,
                request_id,
                is_anonymous,
                url: trimmed.to_string(),
            });
        }
        self.runtime.schedule_ui_pump_for(host_id);
        Ok(())
    }

    fn cancel_search_suggestions_for(&self, host_id: EngineHostId) {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return;
            }
            state
                .pending_ops
                .push(EngineOp::CancelSearchSuggestions { host_id });
        }
        self.runtime.schedule_ui_pump_for(host_id);
    }

    fn set_intercepted_shortcuts(&self, shortcuts: &[String]) -> Result<(), EngineError> {
        let normalized: HashSet<String> = shortcuts
            .iter()
            .filter_map(|s| vetra_core::normalize_shortcut(s))
            .collect();
        let mut state = self.runtime.shared.lock().expect("cef state lock");
        state.intercepted_shortcuts = normalized;
        Ok(())
    }

    fn set_pump_wake_signal(&self, signal: Option<Arc<PumpWakeSignal>>) {
        self.set_pump_wake_signal_for(EngineHostId(0), signal);
    }

    fn set_pump_wake_signal_for(&self, host_id: EngineHostId, signal: Option<Arc<PumpWakeSignal>>) {
        let has_pending = !self
            .runtime
            .shared
            .lock()
            .expect("cef state lock")
            .pending_ops
            .is_empty();
        if let Some(ref sig) = signal
            && has_pending
        {
            sig.wake_ui_now();
        }
        let mut slot = self.runtime.pump_wake.lock().expect("pump wake slot lock");
        if let Some(sig) = signal {
            slot.insert(host_id, sig);
        } else {
            slot.remove(&host_id);
        }
    }

    fn set_tab_id_allocator(&self, allocator: Arc<std::sync::atomic::AtomicU64>) {
        self.runtime
            .shared
            .lock()
            .expect("cef state lock")
            .tab_id_allocator = Some(allocator);
    }

    fn extensions_bridge_available(&self) -> bool {
        crate::extensions_bridge::is_bridge_available()
    }

    fn refresh_extensions(&self) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::RefreshExtensions);
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn refresh_extension_actions(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state
                .pending_ops
                .push(EngineOp::RefreshExtensionActions { tab_id });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn request_extension_icon(
        &self,
        extension_id: &str,
        tab_id: Option<TabId>,
    ) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::RequestExtensionIcon {
                extension_id: extension_id.to_string(),
                tab_id,
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn load_unpacked_extension(&self, path: &std::path::Path) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::LoadUnpackedExtension {
                path: path.to_path_buf(),
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn install_crx_extension(&self, path: &std::path::Path) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::InstallCrxExtension {
                path: path.to_path_buf(),
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn set_extension_enabled(&self, extension_id: &str, enabled: bool) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::SetExtensionEnabled {
                extension_id: extension_id.to_string(),
                enabled,
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn reload_extension(&self, extension_id: &str) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::ReloadExtension {
                extension_id: extension_id.to_string(),
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn uninstall_extension(&self, extension_id: &str) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::UninstallExtension {
                extension_id: extension_id.to_string(),
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn set_extension_incognito_enabled(
        &self,
        extension_id: &str,
        enabled: bool,
    ) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state
                .pending_ops
                .push(EngineOp::SetExtensionIncognitoEnabled {
                    extension_id: extension_id.to_string(),
                    enabled,
                });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn click_extension_action(
        &self,
        tab_id: Option<TabId>,
        extension_id: &str,
    ) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::ClickExtensionAction {
                tab_id,
                extension_id: extension_id.to_string(),
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn open_extension_popup(
        &self,
        parent_handle: RawWindowHandle,
        rect: ViewportRect,
        popup_url: &str,
    ) -> Result<(), EngineError> {
        let cef_parent = Self::raw_handle_to_cef(parent_handle)?;
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::OpenExtensionPopup {
                parent_handle: cef_parent,
                rect,
                popup_url: popup_url.to_string(),
            });
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn close_extension_popup(&self) -> Result<(), EngineError> {
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            if state.shutting_down {
                return Ok(());
            }
            state.pending_ops.push(EngineOp::CloseExtensionPopup);
        }
        self.runtime.schedule_ui_pump();
        Ok(())
    }

    fn tick(&self) {
        const MAX_CEF_WORK_DRAIN_ITERS: usize = 32;
        const MAX_CEF_WORK_DRAIN_BUDGET: std::time::Duration = std::time::Duration::from_millis(6);

        if !self.runtime.initialized.load(Ordering::Acquire) {
            return;
        }
        if self.runtime.multi_threaded {
            if self.runtime.has_immediate_ui_work() {
                self.runtime.schedule_ui_pump();
            }
            let focus_hosts = self.runtime.collect_host_focus_snapshots();
            reconcile_main_thread_claimed_focus(&focus_hosts);
            return;
        }

        let wake_sigs: Vec<Arc<PumpWakeSignal>> = self
            .runtime
            .pump_wake
            .lock()
            .expect("pump wake slot lock")
            .values()
            .cloned()
            .collect();
        for sig in &wake_sigs {
            sig.begin_tick();
        }
        let pre_focus_hosts = self.runtime.collect_host_focus_snapshots();
        let pre_active_host = current_active_registered_host_hwnd(&pre_focus_hosts);
        self.runtime.flush_pending_ops();
        if self
            .runtime
            .has_expired_pending_hides(std::time::Instant::now())
        {
            self.runtime.sync_windows_now();
        }
        self.runtime.flush_pending_destroys();
        let drain_start = std::time::Instant::now();
        let mut drained = 0usize;
        {
            let _key_guard = crate::win32::CefMessageLoopKeyGuard::enter();
            loop {
                do_message_loop_work();
                drained += 1;
                if drained >= MAX_CEF_WORK_DRAIN_ITERS
                    || drain_start.elapsed() >= MAX_CEF_WORK_DRAIN_BUDGET
                {
                    break;
                }
                let more = wake_sigs
                    .iter()
                    .any(|sig| sig.take_reentrant_work_pending());
                if !more {
                    break;
                }
            }
            self.runtime.flush_pending_ops();
            if crate::win32::take_recent_ctrl_wheel() {
                self.runtime.reconcile_ctrl_wheel_zoom_changes();
            }
            if self
                .runtime
                .has_expired_pending_hides(std::time::Instant::now())
            {
                self.runtime.sync_windows_now();
            }
            self.runtime.flush_pending_destroys();
            let post_focus_hosts = self.runtime.collect_host_focus_snapshots();
            reconcile_win32_host_focus(pre_active_host, &post_focus_hosts);
        }
        for sig in &wake_sigs {
            sig.end_tick();
        }
    }

    fn drain_events(&self) -> Vec<EngineEvent> {
        self.drain_events_for(EngineHostId(0))
    }

    fn drain_events_for(&self, host_id: EngineHostId) -> Vec<EngineEvent> {
        let mut state = self.runtime.shared.lock().expect("cef state lock");
        let mut events = state
            .hosts
            .get_mut(&host_id)
            .map_or_default(|h| std::mem::take(&mut h.events));
        if !state.events.is_empty() {
            events.extend(std::mem::take(&mut state.events));
        }
        events
    }

    fn shutdown(&self) {
        if !self.runtime.initialized.swap(false, Ordering::AcqRel) {
            return;
        }
        self.runtime
            .pump_wake
            .lock()
            .expect("pump wake slot lock")
            .clear();
        crate::win32::uninstall_mouse_gesture_hook();
        if self.runtime.multi_threaded {
            info!("Shutting down CEF engine (multi-threaded message loop)");
            {
                let mut state = self.runtime.shared.lock().expect("cef state lock");
                state.shutting_down = true;
            }
            let mut task = CefUiShutdownTask::new(Arc::clone(&self.runtime));
            if post_task(ThreadId::UI, Some(&mut task)) != 0 {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
                while !self.runtime.shutdown_done.load(Ordering::Acquire) {
                    if std::time::Instant::now() >= deadline {
                        warn!("Timed out waiting for CEF UI thread shutdown drain");
                        break;
                    }
                    #[cfg(target_os = "windows")]
                    crate::win32::pump_main_thread_messages_once();
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
            {
                let mut state = self.runtime.shared.lock().expect("cef state lock");
                state.ui_work_scheduler = None;
                state.browsers.clear();
            }
            shutdown();
            info!("CEF engine shutdown complete");
            return;
        }

        info!("Shutting down CEF engine");
        self.runtime.drain_and_close_for_shutdown();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while std::time::Instant::now() < deadline {
            self.runtime.flush_pending_destroys();
            do_message_loop_work();
            let all_closed = {
                let state = self.runtime.shared.lock().expect("cef state lock");
                state.live_cef_browser_count == 0 && state.browsers.is_empty()
            };
            if all_closed {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.runtime.flush_pending_destroys();
        do_message_loop_work();
        {
            let mut state = self.runtime.shared.lock().expect("cef state lock");
            state.browsers.clear();
        }
        let anon_ctx = self
            .runtime
            .ui_resources
            .lock()
            .expect("cef ui resources lock")
            .anonymous_request_context
            .take();
        drop(anon_ctx);
        shutdown();
        info!("CEF engine shutdown complete");
    }
}

impl Drop for CefEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}
