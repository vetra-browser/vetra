use crate::events::{
    EngineBuildInfo, EngineContextCommand, EngineError, EngineEvent, EngineHostId,
    PermissionPromptResponse, ViewportRect,
};
use crate::wake::PumpWakeSignal;
use raw_window_handle::RawWindowHandle;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vetra_core::{
    JsDialogResponse, PageSaveFormat, PermissionDecision, SitePermission, SitePermissions, TabId,
};

/// Platform- and engine-agnostic contract between Vetra UI/core and any
/// rendering backend (CEF/Blink, Servo, `WebView2`, etc.).
///
/// Methods take `&self` (interior mutability) so re-entrant Win32/OS callbacks
/// fired during `tick()` or window positioning never conflict with a UI-side
/// `RefCell` borrow.
pub trait WebEngine {
    fn backend_name(&self) -> &'static str;

    fn build_info(&self) -> EngineBuildInfo {
        EngineBuildInfo {
            display_name: self.backend_name().to_string(),
            source_label: None,
            source_url: None,
        }
    }

    /// Attaches the engine to the host window (e.g. Win32 HWND on Windows).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot attach to the host window.
    fn attach_host(
        &self,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError>;

    /// Attaches a specific host window (`host_id`) for multi-window engines.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot attach to `host_id`.
    fn attach_host_for(
        &self,
        host_id: EngineHostId,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        let _ = host_id;
        self.attach_host(handle, viewport)
    }

    /// Detaches a host window and closes all live web views owned by it without shutting down
    /// the shared engine process.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend fails to detach `host_id` or close its web views.
    fn detach_host(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        let _ = host_id;
        Ok(())
    }

    /// Marks `host_id` as an anonymous window backed by a shared in-memory request context
    /// that is discarded once the last anonymous host detaches.
    fn set_host_anonymous(&self, host_id: EngineHostId, anonymous: bool) {
        let _ = (host_id, anonymous);
    }

    /// Ensures a live web view exists for `tab_id` and navigates it if newly created.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot create or navigate the web view for `tab_id`.
    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError>;

    /// Ensures a live web view exists for `tab_id` attached to `host_id`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot create or attach the web view for `tab_id` on
    /// `host_id`.
    fn ensure_tab_loaded_for(
        &self,
        host_id: EngineHostId,
        tab_id: TabId,
        initial_url: &str,
    ) -> Result<(), EngineError> {
        let _ = host_id;
        self.ensure_tab_loaded(tab_id, initial_url)
    }

    /// Shows `tab_id` in the host viewport and hides other live tabs.
    /// Passing `None` hides all web views (e.g. when a native internal tab is active).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend fails to update tab visibility.
    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError>;

    /// Shows `tab_id` in `host_id`'s viewport and hides other live tabs in that host.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend fails to update tab visibility in `host_id`.
    fn set_active_tab_for(
        &self,
        host_id: EngineHostId,
        tab_id: Option<TabId>,
    ) -> Result<(), EngineError> {
        let _ = host_id;
        self.set_active_tab(tab_id)
    }

    /// Updates the viewport rectangle of the active web view inside the host window.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend fails to resize or reposition the active web view.
    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError>;

    /// Updates the viewport rectangle for `host_id`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend fails to resize or reposition the viewport for
    /// `host_id`.
    fn set_viewport_for(
        &self,
        host_id: EngineHostId,
        rect: ViewportRect,
    ) -> Result<(), EngineError> {
        let _ = host_id;
        self.set_viewport(rect)
    }

    /// Navigates `tab_id` to `url`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot navigate `tab_id`.
    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError>;

    /// Navigates `tab_id` back one entry in session history.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot dispatch the back navigation.
    fn go_back(&self, tab_id: TabId) -> Result<(), EngineError>;

    /// Navigates `tab_id` forward one entry in session history.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot dispatch the forward navigation.
    fn go_forward(&self, tab_id: TabId) -> Result<(), EngineError>;

    /// Reloads the current page in `tab_id`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot reload `tab_id`.
    fn reload(&self, tab_id: TabId) -> Result<(), EngineError>;

    /// Reloads `tab_id` bypassing the local HTTP cache.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot reload `tab_id`.
    fn reload_ignore_cache(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.reload(tab_id)
    }

    /// Stops any in-progress load for `tab_id`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot stop the active load.
    fn stop_load(&self, tab_id: TabId) -> Result<(), EngineError> {
        let _ = tab_id;
        Ok(())
    }

    /// Requests back/forward session history entries for `tab_id`.
    /// Results arrive via `EngineEvent::HistoryEntriesReceived`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot query session history for `tab_id`.
    fn request_history(&self, tab_id: TabId) -> Result<(), EngineError> {
        let _ = tab_id;
        Ok(())
    }

    /// Navigates `tab_id` relative to the current history entry (`-1` = back, `+1` = forward).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot navigate `tab_id` by `delta`.
    fn go_to_history_delta(&self, tab_id: TabId, delta: isize) -> Result<(), EngineError> {
        match delta {
            -1 => self.go_back(tab_id),
            1 => self.go_forward(tab_id),
            _ => Ok(()),
        }
    }

    /// Destroys the underlying web view / renderer process resources for `tab_id`.
    /// Metadata stays in `vetra-core`, so the tab can be seamlessly recreated later.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend fails to tear down `tab_id`.
    fn unload_tab(&self, tab_id: TabId) -> Result<(), EngineError>;

    /// Transfers an existing tab (preserving its live web view if loaded) to `target_host`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot reparent `tab_id` into `target_host`.
    fn transfer_tab(&self, tab_id: TabId, target_host: EngineHostId) -> Result<(), EngineError> {
        let _ = (tab_id, target_host);
        Ok(())
    }

    /// Requests closing `tab_id` while allowing JavaScript `beforeunload` handlers to prompt.
    /// Backends that support `beforeunload` emit `BeforeUnloadRequested` if the page asks to
    /// stay, and `TabCloseApproved` once closing is allowed to proceed.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend fails to initiate closing `tab_id`.
    fn request_close_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.unload_tab(tab_id)
    }

    /// Responds to a pending `BeforeUnloadRequested` prompt (`proceed = true` to leave/reload,
    /// `false` to stay on the page).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot deliver the `beforeunload` response.
    fn respond_before_unload(&self, tab_id: TabId, proceed: bool) -> Result<(), EngineError> {
        let _ = (tab_id, proceed);
        Ok(())
    }

    /// Responds to a pending `JsDialogRequested` prompt (`alert`, `confirm`, or `prompt`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot deliver the JavaScript dialog response.
    fn respond_js_dialog(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: JsDialogResponse,
    ) -> Result<(), EngineError> {
        let _ = (tab_id, request_id, response);
        Ok(())
    }

    /// Cancels a pending or previously approved `request_close_tab` without tearing down the tab
    /// (used when a later tab in a sequential close batch is cancelled via `beforeunload`).
    fn cancel_close_tab(&self, tab_id: TabId) {
        let _ = tab_id;
    }

    /// Returns native keyboard focus from the embedded webview back to the host UI window.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot return focus to the host window.
    fn focus_host(&self) -> Result<(), EngineError> {
        Ok(())
    }

    /// Returns native keyboard focus back to `host_id`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot return focus to `host_id`.
    fn focus_host_for(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        let _ = host_id;
        self.focus_host()
    }

    /// Updates whether the host UI chrome (such as a focused address bar or internal `vetra://`
    /// page) currently claims keyboard focus, preventing background or loading web views from
    /// stealing native focus until the user explicitly clicks inside an active web view.
    fn set_host_keyboard_focus_claimed(&self, claimed: bool) {
        let _ = claimed;
    }

    /// Host-scoped variant of [`WebEngine::set_host_keyboard_focus_claimed`].
    fn set_host_keyboard_focus_claimed_for(&self, host_id: EngineHostId, claimed: bool) {
        let _ = host_id;
        self.set_host_keyboard_focus_claimed(claimed);
    }

    /// Mutes or unmutes audio output for `tab_id` without pausing media playback.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot update the mute state for `tab_id`.
    fn set_tab_audio_muted(&self, tab_id: TabId, muted: bool) -> Result<(), EngineError> {
        let _ = (tab_id, muted);
        Ok(())
    }

    /// Sets the page zoom percentage (e.g. `100` for `100%`) on `tab_id`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot apply the zoom level to `tab_id`.
    fn set_tab_zoom(&self, tab_id: TabId, zoom_percent: u16) -> Result<(), EngineError> {
        let _ = (tab_id, zoom_percent);
        Ok(())
    }

    /// Searches for `query` within the active document of `tab_id`.
    /// Results arrive asynchronously via [`EngineEvent::FindResult`].
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot dispatch the find request for `tab_id`.
    fn find_in_page(
        &self,
        tab_id: TabId,
        query: &str,
        forward: bool,
        match_case: bool,
        find_next: bool,
    ) -> Result<(), EngineError> {
        let _ = (tab_id, query, forward, match_case, find_next);
        Ok(())
    }

    /// Cancels any active find-in-page session for `tab_id`, clearing match highlights
    /// (and optionally the active match selection when `clear_selection` is `true`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot stop finding on `tab_id`.
    fn stop_finding(&self, tab_id: TabId, clear_selection: bool) -> Result<(), EngineError> {
        let _ = (tab_id, clear_selection);
        Ok(())
    }

    /// Controls whether newly loaded background tabs defer media autoplay until the tab
    /// becomes active for the first time (or this setting is turned off).
    fn set_defer_background_tab_media(&self, enabled: bool) {
        let _ = enabled;
    }

    /// Updates whether UI/motion animations are enabled so engine-side motion (such as
    /// short-distance smooth scroll on find-in-page stepping) respects the user's preference.
    fn set_animations_enabled(&self, enabled: bool) {
        let _ = enabled;
    }

    /// Requests the web view of `tab_id` to exit HTML5 content fullscreen.
    /// `will_cause_resize` tells the engine whether exiting fullscreen will resize the viewport.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot request exiting fullscreen for `tab_id`.
    fn exit_fullscreen(&self, tab_id: TabId, will_cause_resize: bool) -> Result<(), EngineError> {
        let _ = (tab_id, will_cause_resize);
        Ok(())
    }

    /// Executes an action chosen from a previously emitted `ContextMenuRequested` event.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot execute the context-menu command.
    fn execute_context_menu_command(
        &self,
        tab_id: TabId,
        menu_id: u64,
        command: EngineContextCommand,
    ) -> Result<(), EngineError> {
        let _ = (tab_id, menu_id, command);
        Ok(())
    }

    /// Releases any pending engine state/callback for an open page context menu when dismissed.
    fn dismiss_context_menu(&self, tab_id: TabId, menu_id: u64) {
        let _ = (tab_id, menu_id);
    }

    /// Responds to a pending `PermissionPromptRequested` event (`Allow`, `Deny`, or `Dismiss`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot deliver the permission prompt response.
    fn respond_permission_prompt(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: PermissionPromptResponse,
    ) -> Result<(), EngineError> {
        let _ = (tab_id, request_id, response);
        Ok(())
    }

    /// Syncs a single per-origin permission rule (or global default when `origin` is `None`)
    /// into the engine's underlying content settings store for regular or anonymous contexts.
    /// Passing `None` resets the rule back to the inherited/factory default.
    fn sync_site_permission(
        &self,
        anonymous: bool,
        origin: Option<&str>,
        permission: SitePermission,
        decision: Option<PermissionDecision>,
    ) {
        let _ = (anonymous, origin, permission, decision);
    }

    /// Syncs all saved defaults and per-site rules from `permissions` into the engine.
    fn sync_all_site_permissions(&self, anonymous: bool, permissions: &SitePermissions) {
        let _ = (anonymous, permissions);
    }

    /// Saves the current document of `tab_id` to `path` in the requested `format`
    /// (`.mhtml` single-file snapshot, `.html` document source, or `.pdf`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot start saving the page for `tab_id`.
    fn save_page(
        &self,
        tab_id: TabId,
        path: PathBuf,
        format: PageSaveFormat,
    ) -> Result<(), EngineError> {
        let _ = (tab_id, path, format);
        Ok(())
    }

    /// Updates default download directory and Save As prompt preference for subsequent downloads.
    fn set_download_preferences(&self, download_dir: Option<PathBuf>, ask_where_to_save: bool) {
        let _ = (download_dir, ask_where_to_save);
    }

    /// Pauses an in-progress engine download by its engine-local ID.
    fn pause_download(&self, engine_download_id: u32) {
        let _ = engine_download_id;
    }

    /// Resumes a paused engine download by its engine-local ID.
    fn resume_download(&self, engine_download_id: u32) {
        let _ = engine_download_id;
    }

    /// Cancels an active engine download by its engine-local ID.
    fn cancel_download(&self, engine_download_id: u32) {
        let _ = engine_download_id;
    }

    /// Starts downloading `url` using `tab_id`'s live browser host (e.g. for retrying a download).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot start downloading `url` for `tab_id`.
    fn start_download(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let _ = (tab_id, url);
        Ok(())
    }

    /// Asynchronously downloads a standalone site favicon (trying `candidate_urls` in order)
    /// without opening a tab, respecting `host_id`'s regular vs. anonymous request context,
    /// and emits [`EngineEvent::StandaloneFaviconFetched`] keyed by `cache_url`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot dispatch the favicon request for `host_id`.
    fn fetch_standalone_favicon_for(
        &self,
        host_id: EngineHostId,
        cache_url: &str,
        candidate_urls: &[&str],
    ) -> Result<(), EngineError> {
        let _ = (host_id, cache_url, candidate_urls);
        Ok(())
    }

    /// Convenience wrapper on [`crate::HostEngine`] forwarding the host's own [`EngineHostId`].
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if [`Self::fetch_standalone_favicon_for`] fails.
    fn fetch_standalone_favicon(
        &self,
        cache_url: &str,
        candidate_urls: &[&str],
    ) -> Result<(), EngineError> {
        self.fetch_standalone_favicon_for(EngineHostId(0), cache_url, candidate_urls)
    }

    /// Asynchronously fetches search engine autocomplete suggestions for `host_id`,
    /// cancelling any previous in-flight suggestion request for that host and emitting
    /// [`EngineEvent::SearchSuggestionsFetched`] keyed by `request_id`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot dispatch the suggestion request for `host_id`.
    fn fetch_search_suggestions_for(
        &self,
        host_id: EngineHostId,
        request_id: u64,
        url: &str,
    ) -> Result<(), EngineError> {
        let _ = (host_id, request_id, url);
        Ok(())
    }

    /// Convenience wrapper on [`crate::HostEngine`] forwarding the host's own [`EngineHostId`].
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if [`Self::fetch_search_suggestions_for`] fails.
    fn fetch_search_suggestions(&self, request_id: u64, url: &str) -> Result<(), EngineError> {
        self.fetch_search_suggestions_for(EngineHostId(0), request_id, url)
    }

    /// Cancels any in-flight search suggestion request for `host_id`.
    fn cancel_search_suggestions_for(&self, host_id: EngineHostId) {
        let _ = host_id;
    }

    /// Convenience wrapper on [`crate::HostEngine`] forwarding the host's own [`EngineHostId`].
    fn cancel_search_suggestions(&self) {
        self.cancel_search_suggestions_for(EngineHostId(0));
    }

    /// Updates the set of browser-level shortcuts (canonical lowercased form, e.g. `"ctrl+b"`)
    /// that the engine must intercept before the web page and report via `HotkeyIntercepted`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot update its intercepted shortcut set.
    fn set_intercepted_shortcuts(&self, shortcuts: &[String]) -> Result<(), EngineError> {
        let _ = shortcuts;
        Ok(())
    }

    /// Attaches a thread-safe wakeup signal so the engine can wake the UI pump
    /// immediately when `EngineOp`s are queued or external message-pump work arrives.
    fn set_pump_wake_signal(&self, signal: Option<Arc<PumpWakeSignal>>) {
        let _ = signal;
    }

    /// Attaches or clears the wakeup signal for a specific host window (`host_id`).
    fn set_pump_wake_signal_for(&self, host_id: EngineHostId, signal: Option<Arc<PumpWakeSignal>>) {
        let _ = host_id;
        self.set_pump_wake_signal(signal);
    }

    /// Registers the UI's shared `TabId` counter so engine-initiated popups can allocate
    /// collision-free `TabId`s synchronously inside `on_before_popup`.
    fn set_tab_id_allocator(&self, allocator: Arc<std::sync::atomic::AtomicU64>) {
        let _ = allocator;
    }

    /// Queries the number of cookies stored for `url` in `tab_id`'s request context.
    /// Result arrives asynchronously via `EngineEvent::SiteCookiesCountReceived`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot query cookies for `tab_id`.
    fn request_site_cookies_count(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let _ = (tab_id, url);
        Ok(())
    }

    /// Clears cookies and origin site storage (`localStorage`, `IndexedDB`, `CacheStorage`,
    /// service workers) for `url` in `tab_id`'s request context.
    /// Completion arrives asynchronously via `EngineEvent::SiteDataCleared`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot clear site data for `tab_id`.
    fn clear_site_data(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let _ = (tab_id, url);
        Ok(())
    }

    /// Returns whether the runtime extensions bridge is available in the current backend build.
    fn extensions_bridge_available(&self) -> bool {
        false
    }

    /// Requests the current list of installed extensions (`EngineEvent::ExtensionsListUpdated`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot schedule the query.
    fn refresh_extensions(&self) -> Result<(), EngineError> {
        Ok(())
    }

    /// Requests per-tab `ExtensionAction` states (`EngineEvent::ExtensionActionsUpdated`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot schedule the query.
    fn refresh_extension_actions(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        let _ = tab_id;
        Ok(())
    }

    /// Requests PNG icon bytes for `extension_id` (`EngineEvent::ExtensionIconUpdated`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot schedule the icon fetch.
    fn request_extension_icon(
        &self,
        extension_id: &str,
        tab_id: Option<TabId>,
    ) -> Result<(), EngineError> {
        let _ = (extension_id, tab_id);
        Ok(())
    }

    /// Installs an unpacked extension from `path` (`EngineEvent::ExtensionInstallCompleted`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot start the install.
    fn load_unpacked_extension(&self, path: &Path) -> Result<(), EngineError> {
        let _ = path;
        Ok(())
    }

    /// Installs a packed `.crx` extension from `path` (`EngineEvent::ExtensionInstallCompleted`).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot start the install.
    fn install_crx_extension(&self, path: &Path) -> Result<(), EngineError> {
        let _ = path;
        Ok(())
    }

    /// Enables or disables an installed extension.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot update the extension state.
    fn set_extension_enabled(&self, extension_id: &str, enabled: bool) -> Result<(), EngineError> {
        let _ = (extension_id, enabled);
        Ok(())
    }

    /// Reloads an installed extension (typically unpacked).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot reload the extension.
    fn reload_extension(&self, extension_id: &str) -> Result<(), EngineError> {
        let _ = extension_id;
        Ok(())
    }

    /// Uninstalls an extension.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot uninstall the extension.
    fn uninstall_extension(&self, extension_id: &str) -> Result<(), EngineError> {
        let _ = extension_id;
        Ok(())
    }

    /// Toggles whether an extension is allowed in anonymous windows.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot update the incognito setting.
    fn set_extension_incognito_enabled(
        &self,
        extension_id: &str,
        enabled: bool,
    ) -> Result<(), EngineError> {
        let _ = (extension_id, enabled);
        Ok(())
    }

    /// Invokes an extension's toolbar action on `tab_id`. If the extension defines a popup,
    /// the backend emits `EngineEvent::ExtensionActionPopupRequested`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot dispatch the click.
    fn click_extension_action(
        &self,
        tab_id: Option<TabId>,
        extension_id: &str,
    ) -> Result<(), EngineError> {
        let _ = (tab_id, extension_id);
        Ok(())
    }

    /// Opens an extension popup `chrome-extension://...` inside `parent_handle` at `rect`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot create the popup browser.
    fn open_extension_popup(
        &self,
        parent_handle: RawWindowHandle,
        rect: ViewportRect,
        popup_url: &str,
    ) -> Result<(), EngineError> {
        let _ = (parent_handle, rect, popup_url);
        Ok(())
    }

    /// Closes any active extension popup web view.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError`] if the backend cannot close the popup browser.
    fn close_extension_popup(&self) -> Result<(), EngineError> {
        Ok(())
    }

    /// Pumps the engine message loop (no-op for backends running on their own thread).
    /// Must never hold internal locks across OS message dispatch.
    fn tick(&self);

    /// Drains pending events emitted by the engine since the last call.
    fn drain_events(&self) -> Vec<EngineEvent>;

    /// Drains pending events destined for `host_id`.
    fn drain_events_for(&self, host_id: EngineHostId) -> Vec<EngineEvent> {
        let _ = host_id;
        self.drain_events()
    }

    fn shutdown(&self);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct ReentrantMockEngine {
        on_tick: RefCell<Option<Box<dyn Fn()>>>,
        viewport: RefCell<ViewportRect>,
    }

    impl WebEngine for ReentrantMockEngine {
        fn backend_name(&self) -> &'static str {
            "mock-reentrant"
        }
        fn attach_host(&self, _: RawWindowHandle, v: ViewportRect) -> Result<(), EngineError> {
            *self.viewport.borrow_mut() = v;
            Ok(())
        }
        fn ensure_tab_loaded(&self, _: TabId, _: &str) -> Result<(), EngineError> {
            Ok(())
        }
        fn set_active_tab(&self, _: Option<TabId>) -> Result<(), EngineError> {
            Ok(())
        }
        fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
            *self.viewport.borrow_mut() = rect;
            Ok(())
        }
        fn navigate(&self, _: TabId, _: &str) -> Result<(), EngineError> {
            Ok(())
        }
        fn go_back(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn go_forward(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn reload(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn unload_tab(&self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn tick(&self) {
            // Simulate Win32 message dispatch re-entering UI during tick() without holding any borrow.
            let cb = self.on_tick.borrow_mut().take();
            if let Some(f) = cb {
                f();
            }
        }
        fn drain_events(&self) -> Vec<EngineEvent> {
            Vec::new()
        }
        fn shutdown(&self) {}
    }

    #[test]
    fn reentrant_tick_allows_concurrent_engine_reads_and_viewport_updates() {
        let engine: Rc<dyn WebEngine> = Rc::new(ReentrantMockEngine {
            on_tick: RefCell::new(None),
            viewport: RefCell::new(ViewportRect::default()),
        });
        let engine_for_reentry = engine.clone();
        // Downcast-free setup via a second Rc is cleaner; test directly with concrete type too:
        let mock = Rc::new(ReentrantMockEngine {
            on_tick: RefCell::new(None),
            viewport: RefCell::new(ViewportRect::default()),
        });
        let as_trait: Rc<dyn WebEngine> = mock.clone();
        let in_cb = as_trait.clone();
        *mock.on_tick.borrow_mut() = Some(Box::new(move || {
            assert_eq!(in_cb.backend_name(), "mock-reentrant");
            in_cb
                .set_viewport(ViewportRect {
                    x: 0,
                    y: 80,
                    width: 1280,
                    height: 700,
                })
                .unwrap();
            assert_eq!(in_cb.drain_events(), []);
        }));

        // Must not panic with `RefCell already mutably borrowed`.
        as_trait.tick();
        assert_eq!(mock.viewport.borrow().height, 700);
        assert_eq!(engine_for_reentry.backend_name(), "mock-reentrant");
    }
}
