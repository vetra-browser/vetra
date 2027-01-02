use crate::engine::WebEngine;
use crate::events::{
    EngineBuildInfo, EngineContextCommand, EngineError, EngineEvent, EngineHostId,
    PermissionPromptResponse, ViewportRect,
};
use crate::wake::PumpWakeSignal;
use raw_window_handle::RawWindowHandle;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use vetra_core::{
    JsDialogResponse, PageSaveFormat, PermissionDecision, SitePermission, SitePermissions, TabId,
};

/// Per-window facade over a shared multi-window `WebEngine`.
///
/// Scopes host attachment, viewport updates, active-tab visibility, focus return,
/// wakeup signals, and event draining to `host_id`. Dropping or calling `shutdown()`
/// on a `HostEngine` never shuts down the underlying shared engine process.
pub struct HostEngine {
    inner: Rc<dyn WebEngine>,
    host_id: EngineHostId,
}

impl HostEngine {
    pub fn new(inner: Rc<dyn WebEngine>, host_id: EngineHostId) -> Self {
        Self { inner, host_id }
    }

    #[must_use]
    pub fn host_id(&self) -> EngineHostId {
        self.host_id
    }

    pub fn set_anonymous(&self, anonymous: bool) {
        self.inner.set_host_anonymous(self.host_id, anonymous);
    }
}

impl WebEngine for HostEngine {
    fn backend_name(&self) -> &'static str {
        self.inner.backend_name()
    }

    fn build_info(&self) -> EngineBuildInfo {
        self.inner.build_info()
    }

    fn attach_host(
        &self,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        self.inner.attach_host_for(self.host_id, handle, viewport)
    }

    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError> {
        self.inner
            .ensure_tab_loaded_for(self.host_id, tab_id, initial_url)
    }

    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        self.inner.set_active_tab_for(self.host_id, tab_id)
    }

    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
        self.inner.set_viewport_for(self.host_id, rect)
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        self.inner.navigate(tab_id, url)
    }

    fn go_back(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.inner.go_back(tab_id)
    }

    fn go_forward(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.inner.go_forward(tab_id)
    }

    fn reload(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.inner.reload(tab_id)
    }

    fn reload_ignore_cache(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.inner.reload_ignore_cache(tab_id)
    }

    fn stop_load(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.inner.stop_load(tab_id)
    }

    fn request_history(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.inner.request_history(tab_id)
    }

    fn go_to_history_delta(&self, tab_id: TabId, delta: isize) -> Result<(), EngineError> {
        self.inner.go_to_history_delta(tab_id, delta)
    }

    fn unload_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.inner.unload_tab(tab_id)
    }

    fn transfer_tab(&self, tab_id: TabId, target_host: EngineHostId) -> Result<(), EngineError> {
        self.inner.transfer_tab(tab_id, target_host)
    }

    fn request_close_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.inner.request_close_tab(tab_id)
    }

    fn respond_before_unload(&self, tab_id: TabId, proceed: bool) -> Result<(), EngineError> {
        self.inner.respond_before_unload(tab_id, proceed)
    }

    fn respond_js_dialog(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: JsDialogResponse,
    ) -> Result<(), EngineError> {
        self.inner.respond_js_dialog(tab_id, request_id, response)
    }

    fn cancel_close_tab(&self, tab_id: TabId) {
        self.inner.cancel_close_tab(tab_id);
    }

    fn focus_host(&self) -> Result<(), EngineError> {
        self.inner.focus_host_for(self.host_id)
    }

    fn set_host_keyboard_focus_claimed(&self, claimed: bool) {
        self.inner
            .set_host_keyboard_focus_claimed_for(self.host_id, claimed);
    }

    fn set_tab_audio_muted(&self, tab_id: TabId, muted: bool) -> Result<(), EngineError> {
        self.inner.set_tab_audio_muted(tab_id, muted)
    }

    fn set_tab_zoom(&self, tab_id: TabId, zoom_percent: u16) -> Result<(), EngineError> {
        self.inner.set_tab_zoom(tab_id, zoom_percent)
    }

    fn find_in_page(
        &self,
        tab_id: TabId,
        query: &str,
        forward: bool,
        match_case: bool,
        find_next: bool,
    ) -> Result<(), EngineError> {
        self.inner
            .find_in_page(tab_id, query, forward, match_case, find_next)
    }

    fn stop_finding(&self, tab_id: TabId, clear_selection: bool) -> Result<(), EngineError> {
        self.inner.stop_finding(tab_id, clear_selection)
    }

    fn set_defer_background_tab_media(&self, enabled: bool) {
        self.inner.set_defer_background_tab_media(enabled);
    }

    fn set_animations_enabled(&self, enabled: bool) {
        self.inner.set_animations_enabled(enabled);
    }

    fn exit_fullscreen(&self, tab_id: TabId, will_cause_resize: bool) -> Result<(), EngineError> {
        self.inner.exit_fullscreen(tab_id, will_cause_resize)
    }

    fn execute_context_menu_command(
        &self,
        tab_id: TabId,
        menu_id: u64,
        command: EngineContextCommand,
    ) -> Result<(), EngineError> {
        self.inner
            .execute_context_menu_command(tab_id, menu_id, command)
    }

    fn dismiss_context_menu(&self, tab_id: TabId, menu_id: u64) {
        self.inner.dismiss_context_menu(tab_id, menu_id);
    }

    fn respond_permission_prompt(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: PermissionPromptResponse,
    ) -> Result<(), EngineError> {
        self.inner
            .respond_permission_prompt(tab_id, request_id, response)
    }

    fn sync_site_permission(
        &self,
        anonymous: bool,
        origin: Option<&str>,
        permission: SitePermission,
        decision: Option<PermissionDecision>,
    ) {
        self.inner
            .sync_site_permission(anonymous, origin, permission, decision);
    }

    fn sync_all_site_permissions(&self, anonymous: bool, permissions: &SitePermissions) {
        self.inner.sync_all_site_permissions(anonymous, permissions);
    }

    fn save_page(
        &self,
        tab_id: TabId,
        path: PathBuf,
        format: PageSaveFormat,
    ) -> Result<(), EngineError> {
        self.inner.save_page(tab_id, path, format)
    }

    fn set_download_preferences(&self, download_dir: Option<PathBuf>, ask_where_to_save: bool) {
        self.inner
            .set_download_preferences(download_dir, ask_where_to_save);
    }

    fn pause_download(&self, engine_download_id: u32) {
        self.inner.pause_download(engine_download_id);
    }

    fn resume_download(&self, engine_download_id: u32) {
        self.inner.resume_download(engine_download_id);
    }

    fn cancel_download(&self, engine_download_id: u32) {
        self.inner.cancel_download(engine_download_id);
    }

    fn start_download(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        self.inner.start_download(tab_id, url)
    }

    fn request_site_cookies_count(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        self.inner.request_site_cookies_count(tab_id, url)
    }

    fn clear_site_data(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        self.inner.clear_site_data(tab_id, url)
    }

    fn extensions_bridge_available(&self) -> bool {
        self.inner.extensions_bridge_available()
    }

    fn refresh_extensions(&self) -> Result<(), EngineError> {
        self.inner.refresh_extensions()
    }

    fn refresh_extension_actions(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        self.inner.refresh_extension_actions(tab_id)
    }

    fn request_extension_icon(
        &self,
        extension_id: &str,
        tab_id: Option<TabId>,
    ) -> Result<(), EngineError> {
        self.inner.request_extension_icon(extension_id, tab_id)
    }

    fn load_unpacked_extension(&self, path: &Path) -> Result<(), EngineError> {
        self.inner.load_unpacked_extension(path)
    }

    fn install_crx_extension(&self, path: &Path) -> Result<(), EngineError> {
        self.inner.install_crx_extension(path)
    }

    fn set_extension_enabled(&self, extension_id: &str, enabled: bool) -> Result<(), EngineError> {
        self.inner.set_extension_enabled(extension_id, enabled)
    }

    fn reload_extension(&self, extension_id: &str) -> Result<(), EngineError> {
        self.inner.reload_extension(extension_id)
    }

    fn uninstall_extension(&self, extension_id: &str) -> Result<(), EngineError> {
        self.inner.uninstall_extension(extension_id)
    }

    fn set_extension_incognito_enabled(
        &self,
        extension_id: &str,
        enabled: bool,
    ) -> Result<(), EngineError> {
        self.inner
            .set_extension_incognito_enabled(extension_id, enabled)
    }

    fn click_extension_action(
        &self,
        tab_id: Option<TabId>,
        extension_id: &str,
    ) -> Result<(), EngineError> {
        self.inner.click_extension_action(tab_id, extension_id)
    }

    fn open_extension_popup(
        &self,
        parent_handle: RawWindowHandle,
        rect: ViewportRect,
        popup_url: &str,
    ) -> Result<(), EngineError> {
        self.inner
            .open_extension_popup(parent_handle, rect, popup_url)
    }

    fn close_extension_popup(&self) -> Result<(), EngineError> {
        self.inner.close_extension_popup()
    }

    fn fetch_standalone_favicon_for(
        &self,
        host_id: EngineHostId,
        cache_url: &str,
        candidate_urls: &[&str],
    ) -> Result<(), EngineError> {
        self.inner
            .fetch_standalone_favicon_for(host_id, cache_url, candidate_urls)
    }

    fn fetch_standalone_favicon(
        &self,
        cache_url: &str,
        candidate_urls: &[&str],
    ) -> Result<(), EngineError> {
        self.inner
            .fetch_standalone_favicon_for(self.host_id, cache_url, candidate_urls)
    }

    fn fetch_search_suggestions_for(
        &self,
        host_id: EngineHostId,
        request_id: u64,
        url: &str,
    ) -> Result<(), EngineError> {
        self.inner
            .fetch_search_suggestions_for(host_id, request_id, url)
    }

    fn fetch_search_suggestions(&self, request_id: u64, url: &str) -> Result<(), EngineError> {
        self.inner
            .fetch_search_suggestions_for(self.host_id, request_id, url)
    }

    fn cancel_search_suggestions_for(&self, host_id: EngineHostId) {
        self.inner.cancel_search_suggestions_for(host_id);
    }

    fn cancel_search_suggestions(&self) {
        self.inner.cancel_search_suggestions_for(self.host_id);
    }

    fn set_intercepted_shortcuts(&self, shortcuts: &[String]) -> Result<(), EngineError> {
        self.inner.set_intercepted_shortcuts(shortcuts)
    }

    fn set_pump_wake_signal(&self, signal: Option<Arc<PumpWakeSignal>>) {
        self.inner.set_pump_wake_signal_for(self.host_id, signal);
    }

    fn tick(&self) {
        self.inner.tick();
    }

    fn drain_events(&self) -> Vec<EngineEvent> {
        self.inner.drain_events_for(self.host_id)
    }

    fn shutdown(&self) {
        let _ = self.inner.detach_host(self.host_id);
    }
}
