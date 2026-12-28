use raw_window_handle::RawWindowHandle;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::Waker;
use std::time::{Duration, Instant};
use thiserror::Error;
use vetra_core::{
    DownloadState, JsDialogRequest, JsDialogResponse, LinkClickGesture, LinkOpenAction,
    PageContextMenuRequest, PageSaveFormat, PermissionDecision, SitePermission, SitePermissions,
    TabId,
};

const MIN_ENGINE_REWAKE_FLOOR: Duration = Duration::from_millis(1);

#[derive(Default)]
struct PumpWakeInner {
    ui_immediate: bool,
    engine_immediate: bool,
    in_tick: bool,
    last_tick_end: Option<Instant>,
    reentrant_floor_at: Option<Instant>,
    delayed_at: Option<Instant>,
    sleeping_until: Option<Instant>,
    waker: Option<Waker>,
}

impl PumpWakeInner {
    fn earliest_scheduled(&self) -> Option<Instant> {
        match (self.reentrant_floor_at, self.delayed_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }
}

/// Thread-safe wakeup coordinator between `WebEngine` backends (such as CEF's
/// multi-thread `on_schedule_message_pump_work` callback and queued `EngineOp`s)
/// and the UI thread's async engine pump loop.
#[derive(Default)]
pub struct PumpWakeSignal {
    inner: Mutex<PumpWakeInner>,
}

impl PumpWakeSignal {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn wake_ui_now(&self) {
        let waker = {
            let mut inner = self.inner.lock().expect("pump wake lock");
            inner.ui_immediate = true;
            inner.sleeping_until = None;
            inner.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    pub fn schedule_engine_work(&self, delay_ms: i64) {
        self.schedule_engine_work_at(delay_ms, Instant::now());
    }

    pub fn schedule_engine_work_at(&self, delay_ms: i64, now: Instant) {
        let waker = {
            let mut inner = self.inner.lock().expect("pump wake lock");
            if delay_ms <= 0 {
                let within_reentrant_floor = inner.in_tick
                    || inner.last_tick_end.is_some_and(|t| {
                        now.saturating_duration_since(t) < MIN_ENGINE_REWAKE_FLOOR
                    });
                if within_reentrant_floor {
                    let base = inner.last_tick_end.unwrap_or(now).max(now);
                    let floor_at = base + MIN_ENGINE_REWAKE_FLOOR;
                    inner.reentrant_floor_at = Some(floor_at);
                    if !inner.ui_immediate
                        && !inner.engine_immediate
                        && inner.sleeping_until.is_some_and(|until| floor_at < until)
                    {
                        inner.sleeping_until = None;
                        inner.waker.take()
                    } else {
                        None
                    }
                } else {
                    inner.engine_immediate = true;
                    inner.reentrant_floor_at = None;
                    inner.sleeping_until = None;
                    inner.waker.take()
                }
            } else {
                let clamped_ms = (delay_ms as u64).min(60_000);
                let target = now + Duration::from_millis(clamped_ms);
                inner.delayed_at = Some(target);
                if !inner.ui_immediate
                    && !inner.engine_immediate
                    && inner.sleeping_until.is_some_and(|until| target < until)
                {
                    inner.sleeping_until = None;
                    inner.waker.take()
                } else {
                    None
                }
            }
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    pub fn begin_tick(&self) {
        self.begin_tick_at(Instant::now());
    }

    pub fn begin_tick_at(&self, now: Instant) {
        let mut inner = self.inner.lock().expect("pump wake lock");
        inner.in_tick = true;
        inner.ui_immediate = false;
        inner.engine_immediate = false;
        inner.reentrant_floor_at = None;
        inner.sleeping_until = None;
        if inner.delayed_at.is_some_and(|at| at <= now) {
            inner.delayed_at = None;
        }
    }

    pub fn end_tick(&self) {
        self.end_tick_at(Instant::now());
    }

    pub fn end_tick_at(&self, now: Instant) {
        let mut inner = self.inner.lock().expect("pump wake lock");
        inner.in_tick = false;
        inner.last_tick_end = Some(now);
    }

    /// Returns `true` and clears the pending re-entrant work flag if
    /// `schedule_engine_work(<= 0)` fired during the current `tick()`.
    /// Allows `WebEngine::tick()` to drain a bounded burst of back-to-back
    /// CEF message-loop turns without paying Windows' ~15.6ms timer sleep
    /// between every single task.
    pub fn take_reentrant_work_pending(&self) -> bool {
        let mut inner = self.inner.lock().expect("pump wake lock");
        inner.reentrant_floor_at.take().is_some()
    }

    pub fn has_immediate_work(&self, now: Instant) -> bool {
        let inner = self.inner.lock().expect("pump wake lock");
        inner.ui_immediate
            || inner.engine_immediate
            || inner.earliest_scheduled().is_some_and(|at| at <= now)
    }

    pub fn poll_next_turn(
        &self,
        now: Instant,
        max_interval: Duration,
        waker: Option<&Waker>,
    ) -> Option<Duration> {
        let mut inner = self.inner.lock().expect("pump wake lock");
        if inner.ui_immediate || inner.engine_immediate {
            inner.ui_immediate = false;
            inner.engine_immediate = false;
            inner.reentrant_floor_at = None;
            inner.sleeping_until = None;
            if inner.delayed_at.is_some_and(|at| at <= now) {
                inner.delayed_at = None;
            }
            return None;
        }
        let floor_due = inner.reentrant_floor_at.is_some_and(|at| at <= now);
        let delayed_due = inner.delayed_at.is_some_and(|at| at <= now);
        if floor_due || delayed_due {
            if floor_due {
                inner.reentrant_floor_at = None;
            }
            if delayed_due {
                inner.delayed_at = None;
            }
            inner.sleeping_until = None;
            return None;
        }
        let max_deadline = now + max_interval;
        let wake_at = inner
            .earliest_scheduled()
            .map_or(max_deadline, |at| at.min(max_deadline));
        let wait = wake_at
            .saturating_duration_since(now)
            .max(Duration::from_micros(100));
        inner.sleeping_until = Some(now + wait);
        if let Some(w) = waker {
            match &mut inner.waker {
                Some(existing) if existing.will_wake(w) => {}
                slot => *slot = Some(w.clone()),
            }
        }
        Some(wait)
    }
}

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("Web engine initialization failed: {0}")]
    Init(String),
    #[error("Another Vetra instance is already using this profile")]
    AlreadyRunning,
    #[error("Web view operation failed: {0}")]
    Operation(String),
    #[error("Unsupported platform handle")]
    UnsupportedHandle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct EngineHostId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewportRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationHistoryEntry {
    /// Relative offset from the active entry (`-1` = previous page, `-2` = two back,
    /// `+1` = next page, `+2` = two forward).
    pub delta: isize,
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupWindowSpec {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenTabDisposition {
    BackgroundTab,
    ForegroundTab,
    NewWindow,
}

impl OpenTabDisposition {
    pub const fn from_link_open_action(action: LinkOpenAction) -> Self {
        match action {
            LinkOpenAction::BackgroundTab => Self::BackgroundTab,
            LinkOpenAction::ForegroundTab => Self::ForegroundTab,
            LinkOpenAction::NewWindow => Self::NewWindow,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionPromptRequest {
    pub request_id: u64,
    pub origin: String,
    pub permissions: Vec<SitePermission>,
    pub is_media_access: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionPromptResponse {
    Allow,
    Deny,
    Dismiss,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadUpdateEvent {
    pub tab_id: TabId,
    pub is_anonymous: bool,
    pub cef_download_id: u32,
    pub url: String,
    pub original_url: String,
    pub suggested_name: String,
    pub full_path: PathBuf,
    pub mime_type: String,
    pub total_bytes: i64,
    pub received_bytes: i64,
    pub current_speed_bps: i64,
    pub state: DownloadState,
    pub is_new: bool,
    pub can_resume: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    UrlChanged {
        tab_id: TabId,
        url: String,
    },
    TitleChanged {
        tab_id: TabId,
        title: String,
    },
    LoadingStateChanged {
        tab_id: TabId,
        is_loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    HistoryEntriesReceived {
        tab_id: TabId,
        /// Entries behind the active page, ordered nearest-first (`delta = -1, -2, ...`).
        back: Vec<NavigationHistoryEntry>,
        /// Active navigation entry (`delta = 0`) if present.
        current: Option<NavigationHistoryEntry>,
        /// Entries ahead of the active page, ordered nearest-first (`delta = +1, +2, ...`).
        forward: Vec<NavigationHistoryEntry>,
    },
    FaviconChanged {
        tab_id: TabId,
        png_bytes: Option<Vec<u8>>,
    },
    StandaloneFaviconFetched {
        cache_url: String,
        image_bytes: Option<Vec<u8>>,
    },
    SearchSuggestionsFetched {
        request_id: u64,
        body: Option<Vec<u8>>,
    },
    FullscreenChanged {
        tab_id: TabId,
        fullscreen: bool,
    },
    FullscreenExitRequested {
        tab_id: TabId,
    },
    MediaPlaybackChanged {
        tab_id: TabId,
        is_playing: bool,
        is_audible: bool,
    },
    BeforeUnloadRequested {
        tab_id: TabId,
        is_reload: bool,
    },
    BeforeUnloadDismissed {
        tab_id: TabId,
    },
    TabCloseApproved {
        tab_id: TabId,
    },
    PopupCreated {
        source_tab_id: TabId,
        tab_id: TabId,
        url: String,
        activate: bool,
        gesture: Option<LinkClickGesture>,
        popup_window: Option<PopupWindowSpec>,
    },
    PopupBlocked {
        tab_id: TabId,
        source_origin: String,
        target_url: String,
        popup_window: Option<PopupWindowSpec>,
    },
    OpenUrlFromTab {
        source_tab_id: TabId,
        url: String,
        disposition: OpenTabDisposition,
        gesture: Option<LinkClickGesture>,
    },
    HotkeyIntercepted {
        shortcut: String,
    },
    WebViewFocused {
        tab_id: TabId,
    },
    ContextMenuRequested {
        tab_id: TabId,
        request: PageContextMenuRequest,
    },
    ClipboardImageReady {
        tab_id: TabId,
        png_bytes: Vec<u8>,
        width: u32,
        height: u32,
        bgra_bytes: Vec<u8>,
    },
    PermissionPromptRequested {
        tab_id: TabId,
        request: PermissionPromptRequest,
    },
    PermissionPromptDismissed {
        tab_id: TabId,
        request_id: u64,
    },
    JsDialogRequested {
        tab_id: TabId,
        request: JsDialogRequest,
    },
    JsDialogDismissed {
        tab_id: TabId,
        request_id: u64,
    },
    ZoomChanged {
        tab_id: TabId,
        zoom_percent: u16,
    },
    DownloadUpdated(DownloadUpdateEvent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineContextCommand {
    Print,
    InspectElement { x_dip: i32, y_dip: i32 },
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PastePlain,
    Delete,
    SelectAll,
    ReplaceMisspelling { word: String },
    AddToDictionary { word: String },
    CopyLinkToText,
    SaveLinkAs { url: String },
    SaveImageAs { url: String },
    CopyImage { url: String },
    MediaTogglePlay,
    MediaToggleMute,
    MediaToggleLoop,
    MediaToggleControls,
    MediaTogglePictureInPicture,
    CopyVideoFrame,
    SaveVideoFrameAs,
    SaveMediaAs { url: String },
    ReloadFrame,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineBuildInfo {
    pub display_name: String,
    pub source_label: Option<String>,
    pub source_url: Option<String>,
}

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
    fn pause_download(&self, cef_download_id: u32) {
        let _ = cef_download_id;
    }

    /// Resumes a paused engine download by its engine-local ID.
    fn resume_download(&self, cef_download_id: u32) {
        let _ = cef_download_id;
    }

    /// Cancels an active engine download by its engine-local ID.
    fn cancel_download(&self, cef_download_id: u32) {
        let _ = cef_download_id;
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

    /// Convenience wrapper on [`HostEngine`] forwarding the host's own [`EngineHostId`].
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

    /// Convenience wrapper on [`HostEngine`] forwarding the host's own [`EngineHostId`].
    fn fetch_search_suggestions(&self, request_id: u64, url: &str) -> Result<(), EngineError> {
        self.fetch_search_suggestions_for(EngineHostId(0), request_id, url)
    }

    /// Cancels any in-flight search suggestion request for `host_id`.
    fn cancel_search_suggestions_for(&self, host_id: EngineHostId) {
        let _ = host_id;
    }

    /// Convenience wrapper on [`HostEngine`] forwarding the host's own [`EngineHostId`].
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

    fn set_defer_background_tab_media(&self, enabled: bool) {
        self.inner.set_defer_background_tab_media(enabled);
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

    fn pause_download(&self, cef_download_id: u32) {
        self.inner.pause_download(cef_download_id);
    }

    fn resume_download(&self, cef_download_id: u32) {
        self.inner.resume_download(cef_download_id);
    }

    fn cancel_download(&self, cef_download_id: u32) {
        self.inner.cancel_download(cef_download_id);
    }

    fn start_download(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        self.inner.start_download(tab_id, url)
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

struct StubState {
    viewport: ViewportRect,
    live_tabs: HashMap<TabId, String>,
    muted_tabs: HashSet<TabId>,
    tab_zooms: HashMap<TabId, u16>,
    defer_background_tab_media: bool,
    anonymous_hosts: HashSet<EngineHostId>,
    active: Option<TabId>,
    events: Vec<EngineEvent>,
    reloads: Vec<(TabId, bool)>,
    js_dialog_responses: Vec<(TabId, u64, JsDialogResponse)>,
}

impl Default for StubState {
    fn default() -> Self {
        Self {
            viewport: ViewportRect::default(),
            live_tabs: HashMap::new(),
            muted_tabs: HashSet::new(),
            tab_zooms: HashMap::new(),
            defer_background_tab_media: true,
            anonymous_hosts: HashSet::new(),
            active: None,
            events: Vec::new(),
            reloads: Vec::new(),
            js_dialog_responses: Vec::new(),
        }
    }
}

/// Lightweight in-memory stub engine for unit tests and headless UI development
/// when CEF binaries are not present yet.
#[derive(Default)]
pub struct StubEngine {
    state: RefCell<StubState>,
}

impl StubEngine {
    pub fn is_tab_audio_muted(&self, tab_id: TabId) -> bool {
        self.state.borrow().muted_tabs.contains(&tab_id)
    }

    pub fn tab_zoom_percent(&self, tab_id: TabId) -> Option<u16> {
        self.state.borrow().tab_zooms.get(&tab_id).copied()
    }

    pub fn defer_background_tab_media(&self) -> bool {
        self.state.borrow().defer_background_tab_media
    }

    pub fn is_host_anonymous(&self, host_id: EngineHostId) -> bool {
        self.state.borrow().anonymous_hosts.contains(&host_id)
    }

    pub fn take_reloads(&self) -> Vec<(TabId, bool)> {
        std::mem::take(&mut self.state.borrow_mut().reloads)
    }

    pub fn take_js_dialog_responses(&self) -> Vec<(TabId, u64, JsDialogResponse)> {
        std::mem::take(&mut self.state.borrow_mut().js_dialog_responses)
    }
}

impl WebEngine for StubEngine {
    fn backend_name(&self) -> &'static str {
        "stub"
    }

    fn attach_host(
        &self,
        _handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        self.state.borrow_mut().viewport = viewport;
        Ok(())
    }

    fn detach_host(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        self.state.borrow_mut().anonymous_hosts.remove(&host_id);
        Ok(())
    }

    fn set_host_anonymous(&self, host_id: EngineHostId, anonymous: bool) {
        let mut st = self.state.borrow_mut();
        if anonymous {
            st.anonymous_hosts.insert(host_id);
        } else {
            st.anonymous_hosts.remove(&host_id);
        }
    }

    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .live_tabs
            .entry(tab_id)
            .or_insert_with(|| initial_url.to_string());
        Ok(())
    }

    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        self.state.borrow_mut().active = tab_id;
        Ok(())
    }

    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
        self.state.borrow_mut().viewport = rect;
        Ok(())
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.live_tabs.insert(tab_id, url.to_string());
        st.events.push(EngineEvent::UrlChanged {
            tab_id,
            url: url.to_string(),
        });
        st.events.push(EngineEvent::TitleChanged {
            tab_id,
            title: format!("{url} [stub]"),
        });
        Ok(())
    }

    fn go_back(&self, _tab_id: TabId) -> Result<(), EngineError> {
        Ok(())
    }

    fn go_forward(&self, _tab_id: TabId) -> Result<(), EngineError> {
        Ok(())
    }

    fn reload(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.state.borrow_mut().reloads.push((tab_id, false));
        Ok(())
    }

    fn reload_ignore_cache(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.state.borrow_mut().reloads.push((tab_id, true));
        Ok(())
    }

    fn request_history(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .events
            .push(EngineEvent::HistoryEntriesReceived {
                tab_id,
                back: Vec::new(),
                current: None,
                forward: Vec::new(),
            });
        Ok(())
    }

    fn unload_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.live_tabs.remove(&tab_id);
        st.tab_zooms.remove(&tab_id);
        Ok(())
    }

    fn request_close_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.live_tabs.remove(&tab_id);
        st.tab_zooms.remove(&tab_id);
        st.events.push(EngineEvent::TabCloseApproved { tab_id });
        Ok(())
    }

    fn respond_js_dialog(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: JsDialogResponse,
    ) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .js_dialog_responses
            .push((tab_id, request_id, response));
        Ok(())
    }

    fn set_tab_audio_muted(&self, tab_id: TabId, muted: bool) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        if muted {
            st.muted_tabs.insert(tab_id);
        } else {
            st.muted_tabs.remove(&tab_id);
        }
        Ok(())
    }

    fn set_tab_zoom(&self, tab_id: TabId, zoom_percent: u16) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .tab_zooms
            .insert(tab_id, vetra_core::clamp_page_zoom_percent(zoom_percent));
        Ok(())
    }

    fn set_defer_background_tab_media(&self, enabled: bool) {
        self.state.borrow_mut().defer_background_tab_media = enabled;
    }

    fn tick(&self) {}

    fn drain_events(&self) -> Vec<EngineEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    fn shutdown(&self) {
        let mut st = self.state.borrow_mut();
        st.live_tabs.clear();
        st.muted_tabs.clear();
        st.tab_zooms.clear();
        st.anonymous_hosts.clear();
        st.reloads.clear();
        st.js_dialog_responses.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn pump_wake_signal_wakes_immediately_for_ui_and_idle_ipc_while_throttling_reentrant_cef_bursts()
     {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::{RawWaker, RawWakerVTable};

        fn counting_waker(counter: Arc<AtomicUsize>) -> Waker {
            unsafe fn clone_raw(data: *const ()) -> RawWaker {
                let arc = unsafe { Arc::from_raw(data.cast::<AtomicUsize>()) };
                let cloned = arc.clone();
                std::mem::forget(arc);
                RawWaker::new(Arc::into_raw(cloned).cast(), &VTABLE)
            }
            unsafe fn wake_raw(data: *const ()) {
                let arc = unsafe { Arc::from_raw(data.cast::<AtomicUsize>()) };
                arc.fetch_add(1, Ordering::SeqCst);
            }
            unsafe fn wake_by_ref_raw(data: *const ()) {
                let arc = unsafe { Arc::from_raw(data.cast::<AtomicUsize>()) };
                arc.fetch_add(1, Ordering::SeqCst);
                std::mem::forget(arc);
            }
            unsafe fn drop_raw(data: *const ()) {
                let _ = unsafe { Arc::from_raw(data.cast::<AtomicUsize>()) };
            }
            static VTABLE: RawWakerVTable =
                RawWakerVTable::new(clone_raw, wake_raw, wake_by_ref_raw, drop_raw);
            let raw = RawWaker::new(Arc::into_raw(counter).cast(), &VTABLE);
            unsafe { Waker::from_raw(raw) }
        }

        let sig = PumpWakeSignal::new();
        let max_iv = Duration::from_millis(16);
        let t0 = Instant::now();
        let wakes = Arc::new(AtomicUsize::new(0));
        let waker = counting_waker(wakes.clone());

        // 1. Idle pump sleeps for the full 16ms max interval.
        assert_eq!(sig.poll_next_turn(t0, max_iv, Some(&waker)), Some(max_iv));
        assert_eq!(wakes.load(Ordering::SeqCst), 0);

        // 2. Queuing a UI/engine op wakes the parked waker immediately (`None`).
        sig.wake_ui_now();
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
        assert!(sig.has_immediate_work(t0));
        assert_eq!(sig.poll_next_turn(t0, max_iv, Some(&waker)), None);
        assert!(!sig.has_immediate_work(t0));

        // 3. Re-entrant `on_schedule_message_pump_work(0)` during `tick()` must NOT spin at 0ms;
        //    it schedules a 1ms yield floor so GPUI can service `WM_PAINT` / `WM_SIZE` first,
        //    and `take_reentrant_work_pending()` lets `tick()` drain a bounded burst inline.
        sig.begin_tick_at(t0);
        assert!(!sig.take_reentrant_work_pending());
        sig.schedule_engine_work_at(0, t0);
        assert!(sig.take_reentrant_work_pending());
        assert!(!sig.take_reentrant_work_pending());
        sig.schedule_engine_work_at(0, t0);
        sig.end_tick_at(t0);
        assert!(!sig.has_immediate_work(t0));
        let wait_reentrant = sig
            .poll_next_turn(t0, max_iv, Some(&waker))
            .expect("expected 1ms floor after re-entrant CEF work");
        assert_eq!(wait_reentrant, Duration::from_millis(1));

        // UI op still overrides the 1ms CEF floor immediately.
        sig.wake_ui_now();
        assert_eq!(wakes.load(Ordering::SeqCst), 2);
        assert_eq!(sig.poll_next_turn(t0, max_iv, Some(&waker)), None);

        // 4. Once idle past the 1ms floor, incoming CEF IPC (`delay_ms <= 0`) wakes immediately,
        //    and `delay_ms > 0` shortens sleep only when earlier than the current 16ms deadline.
        let t_idle = t0 + Duration::from_millis(5);
        assert_eq!(
            sig.poll_next_turn(t_idle, max_iv, Some(&waker)),
            Some(max_iv)
        );
        sig.schedule_engine_work_at(40, t_idle);
        assert_eq!(
            wakes.load(Ordering::SeqCst),
            2,
            "40ms schedule must not wake a pump already sleeping <=16ms"
        );
        sig.schedule_engine_work_at(4, t_idle);
        assert_eq!(wakes.load(Ordering::SeqCst), 3);
        assert_eq!(
            sig.poll_next_turn(t_idle, max_iv, Some(&waker)),
            Some(Duration::from_millis(4))
        );
        sig.schedule_engine_work_at(0, t_idle);
        assert_eq!(wakes.load(Ordering::SeqCst), 4);
        assert_eq!(sig.poll_next_turn(t_idle, max_iv, Some(&waker)), None);
    }
}
