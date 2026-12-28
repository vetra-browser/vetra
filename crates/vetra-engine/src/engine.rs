use crate::events::{
    EngineBuildInfo, EngineContextCommand, EngineError, EngineEvent, EngineHostId,
    PermissionPromptResponse, ViewportRect,
};
use crate::wake::PumpWakeSignal;
use raw_window_handle::RawWindowHandle;
use std::path::PathBuf;
use std::sync::Arc;
use vetra_core::{
    JsDialogResponse, PageSaveFormat, PermissionDecision, SitePermission, SitePermissions, TabId,
};

/// Platform- and engine-agnostic contract between Vetra UI/core and any
/// rendering backend (CEF/Blink, Servo, WebView2, etc.).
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
    fn attach_host(
        &self,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError>;

    /// Attaches a specific host window (`host_id`) for multi-window engines.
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
    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError>;

    /// Ensures a live web view exists for `tab_id` attached to `host_id`.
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
    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError>;

    /// Shows `tab_id` in `host_id`'s viewport and hides other live tabs in that host.
    fn set_active_tab_for(
        &self,
        host_id: EngineHostId,
        tab_id: Option<TabId>,
    ) -> Result<(), EngineError> {
        let _ = host_id;
        self.set_active_tab(tab_id)
    }

    /// Updates the viewport rectangle of the active web view inside the host window.
    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError>;

    /// Updates the viewport rectangle for `host_id`.
    fn set_viewport_for(
        &self,
        host_id: EngineHostId,
        rect: ViewportRect,
    ) -> Result<(), EngineError> {
        let _ = host_id;
        self.set_viewport(rect)
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError>;
    fn go_back(&self, tab_id: TabId) -> Result<(), EngineError>;
    fn go_forward(&self, tab_id: TabId) -> Result<(), EngineError>;
    fn reload(&self, tab_id: TabId) -> Result<(), EngineError>;

    /// Reloads `tab_id` bypassing the local HTTP cache.
    fn reload_ignore_cache(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.reload(tab_id)
    }

    /// Stops any in-progress load for `tab_id`.
    fn stop_load(&self, tab_id: TabId) -> Result<(), EngineError> {
        let _ = tab_id;
        Ok(())
    }

    /// Requests back/forward session history entries for `tab_id`.
    /// Results arrive via `EngineEvent::HistoryEntriesReceived`.
    fn request_history(&self, tab_id: TabId) -> Result<(), EngineError> {
        let _ = tab_id;
        Ok(())
    }

    /// Navigates `tab_id` relative to the current history entry (`-1` = back, `+1` = forward).
    fn go_to_history_delta(&self, tab_id: TabId, delta: isize) -> Result<(), EngineError> {
        match delta {
            -1 => self.go_back(tab_id),
            1 => self.go_forward(tab_id),
            _ => Ok(()),
        }
    }

    /// Destroys the underlying web view / renderer process resources for `tab_id`.
    /// Metadata stays in `vetra-core`, so the tab can be seamlessly recreated later.
    fn unload_tab(&self, tab_id: TabId) -> Result<(), EngineError>;

    /// Transfers an existing tab (preserving its live web view if loaded) to `target_host`.
    fn transfer_tab(&self, tab_id: TabId, target_host: EngineHostId) -> Result<(), EngineError> {
        let _ = (tab_id, target_host);
        Ok(())
    }

    /// Requests closing `tab_id` while allowing JavaScript `beforeunload` handlers to prompt.
    /// Backends that support `beforeunload` emit `BeforeUnloadRequested` if the page asks to
    /// stay, and `TabCloseApproved` once closing is allowed to proceed.
    fn request_close_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.unload_tab(tab_id)
    }

    /// Responds to a pending `BeforeUnloadRequested` prompt (`proceed = true` to leave/reload,
    /// `false` to stay on the page).
    fn respond_before_unload(&self, tab_id: TabId, proceed: bool) -> Result<(), EngineError> {
        let _ = (tab_id, proceed);
        Ok(())
    }

    /// Responds to a pending `JsDialogRequested` prompt (`alert`, `confirm`, or `prompt`).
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
    fn focus_host(&self) -> Result<(), EngineError> {
        Ok(())
    }

    /// Returns native keyboard focus back to `host_id`.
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
    fn set_tab_audio_muted(&self, tab_id: TabId, muted: bool) -> Result<(), EngineError> {
        let _ = (tab_id, muted);
        Ok(())
    }

    /// Sets the page zoom percentage (e.g. `100` for `100%`) on `tab_id`.
    fn set_tab_zoom(&self, tab_id: TabId, zoom_percent: u16) -> Result<(), EngineError> {
        let _ = (tab_id, zoom_percent);
        Ok(())
    }

    /// Controls whether newly loaded background tabs defer media autoplay until the tab
    /// becomes active for the first time (or this setting is turned off).
    fn set_defer_background_tab_media(&self, enabled: bool) {
        let _ = enabled;
    }

    /// Requests the web view of `tab_id` to exit HTML5 content fullscreen.
    /// `will_cause_resize` tells the engine whether exiting fullscreen will resize the viewport.
    fn exit_fullscreen(&self, tab_id: TabId, will_cause_resize: bool) -> Result<(), EngineError> {
        let _ = (tab_id, will_cause_resize);
        Ok(())
    }

    /// Executes an action chosen from a previously emitted `ContextMenuRequested` event.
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
    fn start_download(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let _ = (tab_id, url);
        Ok(())
    }

    /// Asynchronously downloads a standalone site favicon (trying `candidate_urls` in order)
    /// without opening a tab, respecting `host_id`'s regular vs. anonymous request context,
    /// and emits [`EngineEvent::StandaloneFaviconFetched`] keyed by `cache_url`.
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
            assert!(in_cb.drain_events().is_empty());
        }));

        // Must not panic with `RefCell already mutably borrowed`.
        as_trait.tick();
        assert_eq!(mock.viewport.borrow().height, 700);
        assert_eq!(engine_for_reentry.backend_name(), "mock-reentrant");
    }
}
