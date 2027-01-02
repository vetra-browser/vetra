use cef::{
    Browser, DownloadItemCallback, ImplBrowser, JsdialogCallback, MediaAccessCallback,
    PermissionPromptCallback, Registration, RunContextMenuCallback,
};
use raw_window_handle::RawWindowHandle;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use vetra_core::{
    JsDialogKind, JsDialogResponse, PageSaveFormat, PermissionDecision, SitePermission,
    SitePermissions, TabId, TabSecurityInfo,
};
use vetra_engine::{
    EngineContextCommand, EngineEvent, EngineHostId, PermissionPromptResponse, ViewportRect,
};

pub(crate) enum PendingPermissionCallback {
    Prompt {
        cef_prompt_id: u64,
        callback: PermissionPromptCallback,
    },
    Media {
        requested_mask: u32,
        callback: MediaAccessCallback,
    },
}

pub(crate) struct PendingPermissionPrompt {
    pub(crate) tab_id: TabId,
    pub(crate) request_id: u64,
    pub(crate) callback: PendingPermissionCallback,
}

pub(crate) struct PendingCefJsDialog {
    pub(crate) request_id: u64,
    pub(crate) kind: JsDialogKind,
    pub(crate) callback: JsdialogCallback,
}

pub(crate) struct ActiveCefContextMenu {
    pub(crate) menu_id: u64,
    pub(crate) frame_id: String,
    pub(crate) callback: RunContextMenuCallback,
    pub(crate) enabled_commands: HashSet<i32>,
}

pub(crate) struct ActiveCefDownload {
    pub(crate) tab_id: TabId,
    pub(crate) is_anonymous: bool,
    pub(crate) suppress_ui: bool,
    pub(crate) suggested_name: String,
    pub(crate) started: bool,
    pub(crate) last_state: Option<vetra_core::DownloadState>,
    pub(crate) last_emit: Option<std::time::Instant>,
    pub(crate) callback: Option<DownloadItemCallback>,
}

pub(crate) enum EngineOp {
    EnsureTabLoaded {
        host_id: EngineHostId,
        tab_id: TabId,
        initial_url: String,
    },
    SyncWindows,
    FocusHost {
        host_id: EngineHostId,
    },
    ExitFullscreen {
        tab_id: TabId,
        will_cause_resize: bool,
    },
    Navigate {
        tab_id: TabId,
        url: String,
    },
    GoBack {
        tab_id: TabId,
    },
    GoForward {
        tab_id: TabId,
    },
    Reload {
        tab_id: TabId,
    },
    ReloadIgnoreCache {
        tab_id: TabId,
    },
    StopLoad {
        tab_id: TabId,
    },
    RequestHistory {
        tab_id: TabId,
    },
    GoToHistoryDelta {
        tab_id: TabId,
        delta: isize,
    },
    UnloadTab {
        tab_id: TabId,
    },
    TransferTab {
        tab_id: TabId,
        from_host: Option<EngineHostId>,
        target_host: EngineHostId,
    },
    TryCloseTab {
        tab_id: TabId,
    },
    RespondBeforeUnload {
        tab_id: TabId,
        proceed: bool,
    },
    RespondJsDialog {
        tab_id: TabId,
        request_id: u64,
        response: JsDialogResponse,
    },
    CancelCloseTab {
        tab_id: TabId,
    },
    SetAudioMuted {
        tab_id: TabId,
        muted: bool,
    },
    ApplyTabZoom {
        tab_id: TabId,
        explicit_percent: Option<u16>,
    },
    FindInPage {
        tab_id: TabId,
        query: String,
        forward: bool,
        match_case: bool,
        find_next: bool,
    },
    StopFinding {
        tab_id: TabId,
        clear_selection: bool,
    },
    ReleaseDeferredMedia {
        tab_id: TabId,
    },
    ExecuteContextMenuCommand {
        tab_id: TabId,
        menu_id: u64,
        command: EngineContextCommand,
    },
    DismissContextMenu {
        tab_id: TabId,
        menu_id: u64,
    },
    SavePage {
        tab_id: TabId,
        path: PathBuf,
        format: PageSaveFormat,
    },
    PauseDownload {
        engine_download_id: u32,
    },
    ResumeDownload {
        engine_download_id: u32,
    },
    CancelDownload {
        engine_download_id: u32,
    },
    StartDownload {
        tab_id: TabId,
        url: String,
    },
    FetchStandaloneFavicon {
        is_anonymous: bool,
        cache_url: String,
        candidate_urls: Vec<String>,
    },
    FetchSearchSuggestions {
        host_id: EngineHostId,
        request_id: u64,
        is_anonymous: bool,
        url: String,
    },
    CancelSearchSuggestions {
        host_id: EngineHostId,
    },
    RespondPermissionPrompt {
        tab_id: TabId,
        request_id: u64,
        response: PermissionPromptResponse,
    },
    SyncSitePermission {
        anonymous: bool,
        origin: Option<String>,
        permission: SitePermission,
        decision: Option<PermissionDecision>,
    },
    SyncAllSitePermissions {
        anonymous: bool,
        permissions: SitePermissions,
    },
    RequestSiteCookiesCount {
        tab_id: TabId,
        url: String,
    },
    ClearSiteData {
        tab_id: TabId,
        url: String,
    },
    RefreshExtensions,
    RefreshExtensionActions {
        tab_id: Option<TabId>,
    },
    RequestExtensionIcon {
        extension_id: String,
        tab_id: Option<TabId>,
    },
    LoadUnpackedExtension {
        path: PathBuf,
    },
    InstallCrxExtension {
        path: PathBuf,
    },
    SetExtensionEnabled {
        extension_id: String,
        enabled: bool,
    },
    ReloadExtension {
        extension_id: String,
    },
    UninstallExtension {
        extension_id: String,
    },
    SetExtensionIncognitoEnabled {
        extension_id: String,
        enabled: bool,
    },
    ClickExtensionAction {
        tab_id: Option<TabId>,
        extension_id: String,
    },
    OpenExtensionPopup {
        parent_handle: cef::sys::cef_window_handle_t,
        rect: ViewportRect,
        popup_url: String,
    },
    CloseExtensionPopup,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "tracks independent CEF main-frame loading and navigation capability flags"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TabLoadTracker {
    pub(crate) pending_main_commit: bool,
    pub(crate) committed_main_loading: bool,
    pub(crate) can_go_back: bool,
    pub(crate) can_go_forward: bool,
    pub(crate) last_emitted: (bool, bool, bool),
}

impl TabLoadTracker {
    pub(crate) fn is_loading(self) -> bool {
        self.pending_main_commit || self.committed_main_loading
    }
}

/// Duration to keep an outgoing live tab's child HWND visible underneath the newly
/// activated `HWND_TOP` tab while Chromium's GPU process (`viz`) processes `WasShown`
/// and commits the incoming tab's `DirectComposition` visual.
pub(crate) const TAB_SWITCH_HIDE_GRACE: std::time::Duration = std::time::Duration::from_millis(120);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowVisibilityPlan {
    pub(crate) show_top: Option<TabId>,
    pub(crate) keep_underneath: Vec<TabId>,
    pub(crate) hide_now: Vec<TabId>,
    pub(crate) next_wakeup_after: Option<std::time::Duration>,
}

pub(crate) fn plan_window_visibility_sync(
    active_tab: Option<TabId>,
    live_tabs: &[(TabId, bool)],
    pending_hide_until: &mut HashMap<TabId, std::time::Instant>,
    now: std::time::Instant,
    grace: std::time::Duration,
) -> WindowVisibilityPlan {
    pending_hide_until
        .retain(|id, _| Some(*id) != active_tab && live_tabs.iter().any(|(tid, _)| tid == id));

    let active_entry =
        active_tab.and_then(|act| live_tabs.iter().copied().find(|(id, _)| *id == act));

    let Some((act_id, act_was_visible)) = active_entry else {
        pending_hide_until.clear();
        let hide_now = live_tabs
            .iter()
            .filter_map(|&(id, self_visible)| self_visible.then_some(id))
            .collect();
        return WindowVisibilityPlan {
            show_top: None,
            keep_underneath: Vec::new(),
            hide_now,
            next_wakeup_after: None,
        };
    };

    let mut keep_underneath = Vec::new();
    let mut hide_now = Vec::new();
    let mut earliest_deadline: Option<std::time::Instant> = None;

    for &(id, self_visible) in live_tabs {
        if id == act_id {
            continue;
        }
        if !self_visible {
            pending_hide_until.remove(&id);
            continue;
        }
        let deadline = if !act_was_visible && !grace.is_zero() {
            let target = now + grace;
            pending_hide_until.insert(id, target);
            target
        } else if let Some(&existing) = pending_hide_until.get(&id) {
            existing
        } else {
            hide_now.push(id);
            continue;
        };

        if now < deadline {
            keep_underneath.push(id);
            earliest_deadline = Some(match earliest_deadline {
                Some(prev) => prev.min(deadline),
                None => deadline,
            });
        } else {
            pending_hide_until.remove(&id);
            hide_now.push(id);
        }
    }

    WindowVisibilityPlan {
        show_top: Some(act_id),
        keep_underneath,
        hide_now,
        next_wakeup_after: earliest_deadline.map(|d| d.saturating_duration_since(now)),
    }
}

pub(crate) fn should_defer_unload_close(
    shutting_down: bool,
    tab_id: TabId,
    tab_self_visible: bool,
    active_tab: Option<TabId>,
    active_tab_has_browser: bool,
) -> bool {
    !shutting_down
        && tab_self_visible
        && matches!(active_tab, Some(act) if act != tab_id && active_tab_has_browser)
}

pub(crate) const fn host_should_hold_win32_focus(
    active_tab: Option<TabId>,
    chrome_claims_focus: bool,
) -> bool {
    chrome_claims_focus || active_tab.is_none()
}

#[derive(Default)]
pub(crate) struct HostState {
    pub(crate) handle: Option<RawWindowHandle>,
    pub(crate) active_tab: Option<TabId>,
    pub(crate) chrome_claims_focus: bool,
    pub(crate) viewport: ViewportRect,
    pub(crate) last_synced_viewport: ViewportRect,
    pub(crate) pending_hide_until: HashMap<TabId, std::time::Instant>,
    pub(crate) events: Vec<EngineEvent>,
    pub(crate) is_anonymous: bool,
}

pub(crate) type UiWorkScheduler = Arc<dyn Fn()>;

pub(crate) fn trigger_ui_work(sched: Option<UiWorkScheduler>) {
    if let Some(f) = sched {
        f();
    }
}

pub(crate) type ScrolledFindMatchKey = (i32, usize);

#[expect(
    clippy::struct_excessive_bools,
    reason = "central CEF runtime state holding independent lifecycle and preference flags"
)]
pub(crate) struct SharedState {
    pub(crate) shutting_down: bool,
    pub(crate) ui_work_scheduler: Option<UiWorkScheduler>,
    pub(crate) tab_id_allocator: Option<Arc<AtomicU64>>,
    pub(crate) fallback_popup_tab_id: u64,
    pub(crate) hosts: HashMap<EngineHostId, HostState>,
    pub(crate) tab_hosts: HashMap<TabId, EngineHostId>,
    pub(crate) browsers: HashMap<TabId, Browser>,
    pub(crate) live_cef_browser_count: usize,
    pub(crate) pending_creates: HashSet<TabId>,
    pub(crate) pending_reload_ignore_cache: HashSet<TabId>,
    pub(crate) pending_reparent_tabs: HashSet<TabId>,
    pub(crate) pending_unloads: HashSet<TabId>,
    pub(crate) pending_navigations: HashMap<TabId, String>,
    pub(crate) favicon_generations: HashMap<TabId, u64>,
    pub(crate) tab_loads: HashMap<TabId, TabLoadTracker>,
    pub(crate) fullscreen_tabs: HashSet<TabId>,
    pub(crate) playing_media_frames: HashMap<TabId, HashSet<String>>,
    pub(crate) audible_media_frames: HashMap<TabId, HashSet<String>>,
    pub(crate) media_capture_tabs: HashSet<TabId>,
    pub(crate) reported_media_playing: HashSet<TabId>,
    pub(crate) reported_media_audible: HashSet<TabId>,
    pub(crate) muted_tabs: HashSet<TabId>,
    pub(crate) defer_background_tab_media: bool,
    pub(crate) animations_enabled: bool,
    pub(crate) media_deferred_tabs: HashSet<TabId>,
    pub(crate) intercepted_shortcuts: HashSet<String>,
    pub(crate) pending_hide_until: HashMap<TabId, std::time::Instant>,
    pub(crate) pending_closes: HashSet<TabId>,
    pub(crate) pending_user_closes: HashSet<TabId>,
    pub(crate) pending_before_unload_callbacks: HashMap<TabId, JsdialogCallback>,
    pub(crate) pending_js_dialogs: HashMap<TabId, PendingCefJsDialog>,
    pub(crate) next_js_dialog_request_id: u64,
    pub(crate) js_dialog_counts: HashMap<TabId, u32>,
    pub(crate) suppressed_js_dialog_tabs: HashSet<TabId>,
    pub(crate) pending_permission_prompts: Vec<PendingPermissionPrompt>,
    pub(crate) next_permission_request_id: u64,
    pub(crate) site_permissions: SitePermissions,
    pub(crate) anonymous_site_permissions: SitePermissions,
    pub(crate) download_dir: Option<PathBuf>,
    pub(crate) ask_where_to_save_downloads: bool,
    pub(crate) active_downloads: HashMap<u32, ActiveCefDownload>,
    pub(crate) active_context_menus: HashMap<TabId, ActiveCefContextMenu>,
    pub(crate) last_context_link_text: HashMap<TabId, String>,
    pub(crate) recent_file_drag_enter: HashMap<TabId, std::time::Instant>,
    pub(crate) last_find_query: HashMap<TabId, (String, bool)>,
    pub(crate) last_scrolled_find_match: HashMap<TabId, ScrolledFindMatchKey>,
    pub(crate) find_scroll_smooth: HashMap<TabId, bool>,
    pub(crate) last_find_step_at: HashMap<TabId, std::time::Instant>,
    pub(crate) next_context_menu_id: u64,
    pub(crate) next_devtools_msg_id: i32,
    pub(crate) pending_devtools_registrations: HashMap<(TabId, i32), Registration>,
    pub(crate) last_security_info: HashMap<TabId, TabSecurityInfo>,
    pub(crate) events: Vec<EngineEvent>,
    pub(crate) pending_ops: Vec<EngineOp>,
    pub(crate) pending_detached_browsers: Vec<Browser>,
    pub(crate) pending_cancel_context_menus: Vec<ActiveCefContextMenu>,
    pub(crate) pending_approve_before_unload: Vec<JsdialogCallback>,
    pub(crate) pending_cancel_js_dialogs: Vec<PendingCefJsDialog>,
    pub(crate) pending_dismiss_permission_prompts: Vec<PendingPermissionPrompt>,
    pub(crate) completed_favicon_request_ids: Vec<u64>,
    pub(crate) completed_suggest_request_hosts: Vec<(EngineHostId, u64)>,
    pub(crate) pending_drop_anonymous_ctx: bool,
    #[cfg(target_os = "windows")]
    pub(crate) pending_destroy_hwnds: Vec<usize>,
    #[cfg(target_os = "windows")]
    pub(crate) pending_approved_close_hwnds: HashMap<TabId, (EngineHostId, usize)>,
}

impl SharedState {
    pub(crate) fn new() -> Self {
        Self {
            shutting_down: false,
            ui_work_scheduler: None,
            tab_id_allocator: None,
            fallback_popup_tab_id: 100_000,
            hosts: HashMap::new(),
            tab_hosts: HashMap::new(),
            browsers: HashMap::new(),
            live_cef_browser_count: 0,
            pending_creates: HashSet::new(),
            pending_reload_ignore_cache: HashSet::new(),
            pending_reparent_tabs: HashSet::new(),
            pending_unloads: HashSet::new(),
            pending_navigations: HashMap::new(),
            favicon_generations: HashMap::new(),
            tab_loads: HashMap::new(),
            fullscreen_tabs: HashSet::new(),
            playing_media_frames: HashMap::new(),
            audible_media_frames: HashMap::new(),
            media_capture_tabs: HashSet::new(),
            reported_media_playing: HashSet::new(),
            reported_media_audible: HashSet::new(),
            muted_tabs: HashSet::new(),
            defer_background_tab_media: true,
            animations_enabled: true,
            media_deferred_tabs: HashSet::new(),
            intercepted_shortcuts: HashSet::new(),
            pending_hide_until: HashMap::new(),
            pending_closes: HashSet::new(),
            pending_user_closes: HashSet::new(),
            pending_before_unload_callbacks: HashMap::new(),
            pending_js_dialogs: HashMap::new(),
            next_js_dialog_request_id: 1,
            js_dialog_counts: HashMap::new(),
            suppressed_js_dialog_tabs: HashSet::new(),
            pending_permission_prompts: Vec::new(),
            next_permission_request_id: 1,
            site_permissions: SitePermissions::default(),
            anonymous_site_permissions: SitePermissions::default(),
            download_dir: None,
            ask_where_to_save_downloads: true,
            active_downloads: HashMap::new(),
            active_context_menus: HashMap::new(),
            last_context_link_text: HashMap::new(),
            recent_file_drag_enter: HashMap::new(),
            last_find_query: HashMap::new(),
            last_scrolled_find_match: HashMap::new(),
            find_scroll_smooth: HashMap::new(),
            last_find_step_at: HashMap::new(),
            next_context_menu_id: 1,
            next_devtools_msg_id: 1,
            pending_devtools_registrations: HashMap::new(),
            last_security_info: HashMap::new(),
            events: Vec::new(),
            pending_ops: Vec::new(),
            pending_detached_browsers: Vec::new(),
            pending_cancel_context_menus: Vec::new(),
            pending_approve_before_unload: Vec::new(),
            pending_cancel_js_dialogs: Vec::new(),
            pending_dismiss_permission_prompts: Vec::new(),
            completed_favicon_request_ids: Vec::new(),
            completed_suggest_request_hosts: Vec::new(),
            pending_drop_anonymous_ctx: false,
            #[cfg(target_os = "windows")]
            pending_destroy_hwnds: Vec::new(),
            #[cfg(target_os = "windows")]
            pending_approved_close_hwnds: HashMap::new(),
        }
    }

    pub(crate) fn ui_work_scheduler(&self) -> Option<UiWorkScheduler> {
        self.ui_work_scheduler.clone()
    }

    /// Removes `host_id` and all its owned tab records under lock without invoking any Win32 or
    /// CEF calls, queuing native browser/HWND/callback teardown for `flush_pending_destroys()` or
    /// `shutdown()` strictly outside GPUI's `App` borrow.
    pub(crate) fn detach_host_state(&mut self, host_id: EngineHostId) -> Vec<Registration> {
        let removed_was_anonymous = self.hosts.remove(&host_id).is_some_and(|h| h.is_anonymous);
        if removed_was_anonymous && !self.hosts.values().any(|h| h.is_anonymous) {
            self.pending_drop_anonymous_ctx = true;
            self.anonymous_site_permissions = SitePermissions::default();
        }
        let tab_ids: Vec<TabId> = self
            .tab_hosts
            .iter()
            .filter_map(|(&tab_id, &owner)| (owner == host_id).then_some(tab_id))
            .collect();
        let mut regs = Vec::new();
        for tab_id in tab_ids {
            self.tab_hosts.remove(&tab_id);
            self.pending_creates.remove(&tab_id);
            self.pending_reload_ignore_cache.remove(&tab_id);
            self.pending_navigations.remove(&tab_id);
            self.favicon_generations.remove(&tab_id);
            self.last_security_info.remove(&tab_id);
            self.tab_loads.remove(&tab_id);
            self.fullscreen_tabs.remove(&tab_id);
            self.media_deferred_tabs.remove(&tab_id);
            self.pending_closes.remove(&tab_id);
            self.pending_user_closes.remove(&tab_id);
            self.js_dialog_counts.remove(&tab_id);
            self.suppressed_js_dialog_tabs.remove(&tab_id);
            self.last_context_link_text.remove(&tab_id);
            self.recent_file_drag_enter.remove(&tab_id);
            self.clear_tab_find_state(tab_id);
            regs.extend(self.take_tab_devtools_registrations(tab_id));
            if let Some(menu) = self.active_context_menus.remove(&tab_id) {
                self.pending_cancel_context_menus.push(menu);
            }
            if let Some(cb) = self.pending_before_unload_callbacks.remove(&tab_id) {
                self.pending_approve_before_unload.push(cb);
            }
            if let Some(dlg) = self.pending_js_dialogs.remove(&tab_id) {
                self.pending_cancel_js_dialogs.push(dlg);
            }
            self.drain_tab_permission_prompts_into_pending_dismiss(tab_id);
            self.remove_tab_from_hide_queues(tab_id);
            if let Some(browser) = self.browsers.remove(&tab_id) {
                self.pending_detached_browsers.push(browser);
            }
        }
        #[cfg(target_os = "windows")]
        {
            let approved_ids: Vec<TabId> = self
                .pending_approved_close_hwnds
                .iter()
                .filter_map(|(&tid, &(owner, _))| (owner == host_id).then_some(tid))
                .collect();
            for tid in approved_ids {
                if let Some((_, hwnd)) = self.pending_approved_close_hwnds.remove(&tid) {
                    self.pending_destroy_hwnds.push(hwnd);
                }
            }
        }
        regs
    }

    pub(crate) fn alloc_popup_tab_id(&mut self) -> TabId {
        if let Some(ref alloc) = self.tab_id_allocator {
            TabId(alloc.fetch_add(1, Ordering::Relaxed))
        } else {
            let id = self.fallback_popup_tab_id;
            self.fallback_popup_tab_id += 1;
            TabId(id)
        }
    }

    pub(crate) fn alloc_context_menu_id(&mut self) -> u64 {
        let id = self.next_context_menu_id;
        self.next_context_menu_id = self.next_context_menu_id.wrapping_add(1).max(1);
        id
    }

    pub(crate) fn alloc_permission_request_id(&mut self) -> u64 {
        let id = self.next_permission_request_id;
        self.next_permission_request_id = self.next_permission_request_id.wrapping_add(1).max(1);
        id
    }

    pub(crate) fn take_tab_permission_prompts(
        &mut self,
        tab_id: TabId,
    ) -> Vec<PendingPermissionPrompt> {
        let mut taken = Vec::new();
        let mut i = 0;
        while i < self.pending_permission_prompts.len() {
            if self.pending_permission_prompts[i].tab_id == tab_id {
                taken.push(self.pending_permission_prompts.remove(i));
            } else {
                i += 1;
            }
        }
        taken
    }

    pub(crate) fn drain_tab_permission_prompts_into_pending_dismiss(&mut self, tab_id: TabId) {
        let taken = self.take_tab_permission_prompts(tab_id);
        self.pending_dismiss_permission_prompts.extend(taken);
    }

    pub(crate) fn alloc_devtools_message_id(&mut self) -> i32 {
        let id = self.next_devtools_msg_id;
        self.next_devtools_msg_id = if self.next_devtools_msg_id >= i32::MAX - 1 {
            1
        } else {
            self.next_devtools_msg_id + 1
        };
        id
    }

    pub(crate) fn take_tab_devtools_registrations(&mut self, tab_id: TabId) -> Vec<Registration> {
        let keys: Vec<(TabId, i32)> = self
            .pending_devtools_registrations
            .keys()
            .copied()
            .filter(|(tid, _)| *tid == tab_id)
            .collect();
        let mut regs = Vec::with_capacity(keys.len());
        for k in keys {
            if let Some(reg) = self.pending_devtools_registrations.remove(&k) {
                regs.push(reg);
            }
        }
        regs
    }

    pub(crate) fn is_tab_anonymous(&self, tab_id: TabId) -> bool {
        self.tab_hosts
            .get(&tab_id)
            .and_then(|hid| self.hosts.get(hid))
            .is_some_and(|h| h.is_anonymous)
    }

    pub(crate) fn should_allow_non_gesture_popup(
        &self,
        tab_id: TabId,
        source_origin: Option<&str>,
    ) -> bool {
        let is_anon = self.is_tab_anonymous(tab_id);
        let decision = if is_anon {
            if let Some(orig) = source_origin {
                if let Some(site_dec) = self
                    .anonymous_site_permissions
                    .site_override(orig, SitePermission::Popups)
                {
                    site_dec
                } else {
                    self.site_permissions
                        .default_policy(SitePermission::Popups)
                        .to_decision()
                }
            } else {
                self.site_permissions
                    .default_policy(SitePermission::Popups)
                    .to_decision()
            }
        } else if let Some(orig) = source_origin {
            self.site_permissions
                .effective_decision(orig, SitePermission::Popups)
        } else {
            self.site_permissions
                .default_policy(SitePermission::Popups)
                .to_decision()
        };
        decision == PermissionDecision::Allow
    }

    pub(crate) fn clear_tab_find_state(&mut self, tab_id: TabId) {
        self.last_find_query.remove(&tab_id);
        self.last_scrolled_find_match.remove(&tab_id);
        self.find_scroll_smooth.remove(&tab_id);
        self.last_find_step_at.remove(&tab_id);
    }

    pub(crate) fn drop_queued_find_results_for_tab(&mut self, tab_id: TabId) {
        let keep = |ev: &EngineEvent| !matches!(ev, EngineEvent::FindResult { tab_id: t, .. } if *t == tab_id);
        self.events.retain(keep);
        if let Some(&host_id) = self.tab_hosts.get(&tab_id)
            && let Some(host) = self.hosts.get_mut(&host_id)
        {
            host.events.retain(keep);
        }
    }

    pub(crate) fn push_event_for_tab(&mut self, tab_id: TabId, event: EngineEvent) {
        if let Some(&host_id) = self.tab_hosts.get(&tab_id)
            && let Some(host) = self.hosts.get_mut(&host_id)
        {
            host.events.push(event);
        } else {
            self.events.push(event);
        }
    }

    pub(crate) fn remove_tab_from_hide_queues(&mut self, tab_id: TabId) {
        self.pending_hide_until.remove(&tab_id);
        for host in self.hosts.values_mut() {
            host.pending_hide_until.remove(&tab_id);
        }
    }

    pub(crate) fn sync_tab_media_playing(&mut self, tab_id: TabId) -> bool {
        let has_frames = self
            .playing_media_frames
            .get(&tab_id)
            .is_some_and(|frames| !frames.is_empty());
        let has_audible_frames = self
            .audible_media_frames
            .get(&tab_id)
            .is_some_and(|frames| !frames.is_empty());
        let has_capture = self.media_capture_tabs.contains(&tab_id);
        let is_playing = has_frames || has_capture;
        let is_audible = is_playing && has_audible_frames;
        let was_playing = self.reported_media_playing.contains(&tab_id);
        let was_audible = self.reported_media_audible.contains(&tab_id);
        if is_playing == was_playing && is_audible == was_audible {
            return false;
        }
        if is_playing {
            self.reported_media_playing.insert(tab_id);
        } else {
            self.reported_media_playing.remove(&tab_id);
        }
        if is_audible {
            self.reported_media_audible.insert(tab_id);
        } else {
            self.reported_media_audible.remove(&tab_id);
        }
        self.push_event_for_tab(
            tab_id,
            EngineEvent::MediaPlaybackChanged {
                tab_id,
                is_playing,
                is_audible,
            },
        );
        true
    }

    pub(crate) fn clear_tab_media_state(&mut self, tab_id: TabId) {
        self.playing_media_frames.remove(&tab_id);
        self.audible_media_frames.remove(&tab_id);
        self.media_capture_tabs.remove(&tab_id);
        self.reported_media_playing.remove(&tab_id);
        self.reported_media_audible.remove(&tab_id);
    }

    pub(crate) fn should_defer_new_tab_media(&self, host_id: EngineHostId, tab_id: TabId) -> bool {
        self.defer_background_tab_media
            && self.hosts.get(&host_id).and_then(|h| h.active_tab) != Some(tab_id)
    }

    pub(crate) fn activate_tab_on_host(
        &mut self,
        host_id: EngineHostId,
        tab_id: Option<TabId>,
    ) -> bool {
        let host = self.hosts.entry(host_id).or_default();
        host.active_tab = tab_id;
        let released = tab_id.is_some_and(|active_id| self.media_deferred_tabs.remove(&active_id));
        if let Some(active_id) = tab_id
            && released
        {
            self.pending_ops
                .push(EngineOp::ReleaseDeferredMedia { tab_id: active_id });
        }
        self.pending_ops.push(EngineOp::SyncWindows);
        released
    }

    pub(crate) fn set_defer_background_tab_media_policy(&mut self, enabled: bool) -> usize {
        self.defer_background_tab_media = enabled;
        if enabled || self.media_deferred_tabs.is_empty() {
            return 0;
        }
        let mut released_ids: Vec<TabId> = self.media_deferred_tabs.drain().collect();
        released_ids.sort_by_key(|id| id.0);
        let count = released_ids.len();
        for tab_id in released_ids {
            self.pending_ops
                .push(EngineOp::ReleaseDeferredMedia { tab_id });
        }
        count
    }
}

pub(crate) fn is_current_tab_browser(
    state: &SharedState,
    tab_id: TabId,
    browser: Option<&mut Browser>,
) -> bool {
    match (state.browsers.get(&tab_id), browser) {
        (Some(cur), Some(candidate)) => cur.is_same(Some(candidate)) != 0,
        _ => false,
    }
}

pub(crate) fn is_live_or_pending_tab(state: &SharedState, tab_id: TabId) -> bool {
    !state.shutting_down
        && !state.pending_closes.contains(&tab_id)
        && (state.browsers.contains_key(&tab_id) || state.pending_creates.contains(&tab_id))
}

pub(crate) fn emit_tab_load_if_changed(state: &mut SharedState, tab_id: TabId) -> bool {
    let Some(tracker) = state.tab_loads.get_mut(&tab_id) else {
        return false;
    };
    let snapshot = (
        tracker.is_loading(),
        tracker.can_go_back,
        tracker.can_go_forward,
    );
    if tracker.last_emitted == snapshot {
        return false;
    }
    tracker.last_emitted = snapshot;
    state.push_event_for_tab(
        tab_id,
        EngineEvent::LoadingStateChanged {
            tab_id,
            is_loading: snapshot.0,
            can_go_back: snapshot.1,
            can_go_forward: snapshot.2,
        },
    );
    true
}

pub(crate) fn queue_ensure_tab_loaded_for(
    shared: &Mutex<SharedState>,
    host_id: EngineHostId,
    tab_id: TabId,
    initial_url: &str,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    let has_active_browser =
        state.browsers.contains_key(&tab_id) && !state.pending_unloads.contains(&tab_id);
    if state.shutting_down || has_active_browser || !state.pending_creates.insert(tab_id) {
        return false;
    }
    state.pending_unloads.remove(&tab_id);
    state.tab_hosts.insert(tab_id, host_id);
    if state.should_defer_new_tab_media(host_id, tab_id) {
        state.media_deferred_tabs.insert(tab_id);
    } else {
        state.media_deferred_tabs.remove(&tab_id);
    }
    let has_url = !initial_url.trim().is_empty();
    state.tab_loads.insert(
        tab_id,
        TabLoadTracker {
            pending_main_commit: has_url,
            ..TabLoadTracker::default()
        },
    );
    if has_url {
        let _ = emit_tab_load_if_changed(&mut state, tab_id);
    }
    state.pending_ops.push(EngineOp::EnsureTabLoaded {
        host_id,
        tab_id,
        initial_url: initial_url.to_string(),
    });
    true
}

#[cfg(test)]
pub(crate) fn queue_ensure_tab_loaded(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    initial_url: &str,
) -> bool {
    queue_ensure_tab_loaded_for(shared, EngineHostId(0), tab_id, initial_url)
}

pub(crate) fn queue_stop_load(shared: &Mutex<SharedState>, tab_id: TabId) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.pending_main_commit = false;
    tracker.committed_main_loading = false;
    let _ = emit_tab_load_if_changed(&mut state, tab_id);
    state.pending_ops.push(EngineOp::StopLoad { tab_id });
    true
}

pub(crate) fn record_frame_before_browse(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main_frame: bool,
    nav_caps: Option<(bool, bool)>,
) -> bool {
    if !is_main_frame {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.pending_main_commit = true;
    if let Some((back, forward)) = nav_caps {
        tracker.can_go_back = back;
        tracker.can_go_forward = forward;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

pub(crate) fn record_frame_load_start(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main_frame: bool,
    nav_caps: Option<(bool, bool)>,
) -> bool {
    if !is_main_frame {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.pending_main_commit = false;
    tracker.committed_main_loading = true;
    if let Some((back, forward)) = nav_caps {
        tracker.can_go_back = back;
        tracker.can_go_forward = forward;
    }
    state.playing_media_frames.remove(&tab_id);
    state.js_dialog_counts.remove(&tab_id);
    state.suppressed_js_dialog_tabs.remove(&tab_id);
    state.clear_tab_find_state(tab_id);
    let _ = state.sync_tab_media_playing(tab_id);
    emit_tab_load_if_changed(&mut state, tab_id)
}

pub(crate) fn record_frame_load_end(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main_frame: bool,
    nav_caps: Option<(bool, bool)>,
) -> bool {
    if !is_main_frame {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.committed_main_loading = false;
    if let Some((back, forward)) = nav_caps {
        tracker.can_go_back = back;
        tracker.can_go_forward = forward;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

pub(crate) fn record_frame_load_error(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main_frame: bool,
    nav_caps: Option<(bool, bool)>,
) -> bool {
    if !is_main_frame {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.pending_main_commit = false;
    if let Some((back, forward)) = nav_caps {
        tracker.can_go_back = back;
        tracker.can_go_forward = forward;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

pub(crate) fn record_loading_state_change(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    browser_is_loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.can_go_back = can_go_back;
    tracker.can_go_forward = can_go_forward;
    // Subframe (`<iframe>`) navigations trigger `browser_is_loading = true` even when the main
    // document is idle, so never turn the tab spinner ON here; only clear main-frame flags when
    // the entire browser goes idle (`browser_is_loading = false`) as a safety floor.
    if !browser_is_loading {
        tracker.pending_main_commit = false;
        tracker.committed_main_loading = false;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

pub(crate) fn record_fullscreen_mode_change(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_fullscreen: bool,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        state.fullscreen_tabs.remove(&tab_id);
        return false;
    }
    let changed = if is_fullscreen {
        state.fullscreen_tabs.insert(tab_id)
    } else {
        state.fullscreen_tabs.remove(&tab_id)
    };
    if changed {
        state.push_event_for_tab(
            tab_id,
            EngineEvent::FullscreenChanged {
                tab_id,
                fullscreen: is_fullscreen,
            },
        );
    }
    changed
}

#[cfg(test)]
mod detach_tests {
    use super::*;

    #[test]
    fn detach_host_state_queues_deferred_teardowns_and_guards_shared_anonymous_context() {
        let mut state = SharedState::new();
        let host_a = EngineHostId(1);
        let host_b = EngineHostId(2);
        state.hosts.insert(
            host_a,
            HostState {
                is_anonymous: true,
                ..Default::default()
            },
        );
        state.hosts.insert(
            host_b,
            HostState {
                is_anonymous: true,
                ..Default::default()
            },
        );
        state.tab_hosts.insert(TabId(10), host_a);
        state.tab_hosts.insert(TabId(20), host_b);
        state.pending_creates.insert(TabId(10));
        #[cfg(target_os = "windows")]
        {
            state
                .pending_approved_close_hwnds
                .insert(TabId(10), (host_a, 0x1111));
            state
                .pending_approved_close_hwnds
                .insert(TabId(20), (host_b, 0x2222));
        }

        let _ = state.detach_host_state(host_a);
        assert!(
            !state.pending_drop_anonymous_ctx,
            "shared anonymous RequestContext must stay alive while another anonymous host exists"
        );
        assert!(!state.tab_hosts.contains_key(&TabId(10)));
        assert!(state.tab_hosts.contains_key(&TabId(20)));
        assert!(!state.pending_creates.contains(&TabId(10)));
        #[cfg(target_os = "windows")]
        {
            assert_eq!(state.pending_destroy_hwnds, vec![0x1111]);
            assert!(state.pending_approved_close_hwnds.contains_key(&TabId(20)));
        }

        let _ = state.detach_host_state(host_b);
        assert!(
            state.pending_drop_anonymous_ctx,
            "closing the last anonymous host must queue anonymous RequestContext drop"
        );
        #[cfg(target_os = "windows")]
        {
            assert_eq!(state.pending_destroy_hwnds, vec![0x1111, 0x2222]);
            assert!(state.pending_approved_close_hwnds.is_empty());
        }
    }

    #[test]
    fn non_gesture_popup_policy_honors_defaults_site_overrides_and_anonymous_isolation() {
        let mut state = SharedState::new();
        let normal_host = EngineHostId(1);
        let anon_host = EngineHostId(2);
        state.hosts.insert(
            normal_host,
            HostState {
                is_anonymous: false,
                ..Default::default()
            },
        );
        state.hosts.insert(
            anon_host,
            HostState {
                is_anonymous: true,
                ..Default::default()
            },
        );
        state.tab_hosts.insert(TabId(1), normal_host);
        state.tab_hosts.insert(TabId(2), anon_host);

        let origin = "https://example.com";
        assert!(!state.should_allow_non_gesture_popup(TabId(1), Some(origin)));
        assert!(!state.should_allow_non_gesture_popup(TabId(2), Some(origin)));

        // Allowing popups for example.com in normal profile allows normal tab, not anonymous tab.
        state.site_permissions.set_site_override(
            origin,
            SitePermission::Popups,
            Some(PermissionDecision::Allow),
        );
        assert!(state.should_allow_non_gesture_popup(TabId(1), Some(origin)));
        assert!(!state.should_allow_non_gesture_popup(TabId(2), Some(origin)));

        // Allowing in anonymous store allows anonymous tab without touching other origins.
        state.anonymous_site_permissions.set_site_override(
            origin,
            SitePermission::Popups,
            Some(PermissionDecision::Allow),
        );
        assert!(state.should_allow_non_gesture_popup(TabId(2), Some(origin)));
        assert!(!state.should_allow_non_gesture_popup(TabId(2), Some("https://other.example")));

        // Detaching the last anonymous host wipes anonymous permissions.
        let _ = state.detach_host_state(anon_host);
        assert!(state.anonymous_site_permissions.sites.is_empty());
    }
}
