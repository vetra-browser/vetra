use cef::{Browser, ImplBrowser, JsdialogCallback};
use raw_window_handle::RawWindowHandle;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;
use vetra_engine::{EngineEvent, EngineHostId, ViewportRect};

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
    CancelCloseTab {
        tab_id: TabId,
    },
    SetAudioMuted {
        tab_id: TabId,
        muted: bool,
    },
    ReleaseDeferredMedia {
        tab_id: TabId,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TabLoadTracker {
    pub(crate) pending_main_commit: bool,
    pub(crate) committed_main_loading: bool,
    pub(crate) can_go_back: bool,
    pub(crate) can_go_forward: bool,
    pub(crate) last_emitted: (bool, bool, bool),
}

impl TabLoadTracker {
    pub(crate) fn is_loading(&self) -> bool {
        self.pending_main_commit || self.committed_main_loading
    }
}

/// Duration to keep an outgoing live tab's child HWND visible underneath the newly
/// activated `HWND_TOP` tab while Chromium's GPU process (`viz`) processes `WasShown`
/// and commits the incoming tab's DirectComposition visual.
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

#[derive(Default)]
pub(crate) struct HostState {
    pub(crate) handle: Option<RawWindowHandle>,
    pub(crate) active_tab: Option<TabId>,
    pub(crate) viewport: ViewportRect,
    pub(crate) last_synced_viewport: ViewportRect,
    pub(crate) pending_hide_until: HashMap<TabId, std::time::Instant>,
    pub(crate) events: Vec<EngineEvent>,
    pub(crate) is_anonymous: bool,
}

pub(crate) struct SharedState {
    pub(crate) shutting_down: bool,
    pub(crate) tab_id_allocator: Option<Arc<AtomicU64>>,
    pub(crate) fallback_popup_tab_id: u64,
    pub(crate) hosts: HashMap<EngineHostId, HostState>,
    pub(crate) tab_hosts: HashMap<TabId, EngineHostId>,
    pub(crate) browsers: HashMap<TabId, Browser>,
    pub(crate) pending_creates: HashSet<TabId>,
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
    pub(crate) media_deferred_tabs: HashSet<TabId>,
    pub(crate) intercepted_shortcuts: HashSet<String>,
    pub(crate) pending_hide_until: HashMap<TabId, std::time::Instant>,
    pub(crate) pending_closes: HashSet<TabId>,
    pub(crate) pending_user_closes: HashSet<TabId>,
    pub(crate) pending_before_unload_callbacks: HashMap<TabId, JsdialogCallback>,
    pub(crate) events: Vec<EngineEvent>,
    pub(crate) pending_ops: Vec<EngineOp>,
    #[cfg(target_os = "windows")]
    pub(crate) pending_destroy_hwnds: Vec<usize>,
    #[cfg(target_os = "windows")]
    pub(crate) pending_approved_close_hwnds: HashMap<TabId, (EngineHostId, usize)>,
}

impl SharedState {
    pub(crate) fn new() -> Self {
        Self {
            shutting_down: false,
            tab_id_allocator: None,
            fallback_popup_tab_id: 100_000,
            hosts: HashMap::new(),
            tab_hosts: HashMap::new(),
            browsers: HashMap::new(),
            pending_creates: HashSet::new(),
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
            media_deferred_tabs: HashSet::new(),
            intercepted_shortcuts: HashSet::new(),
            pending_hide_until: HashMap::new(),
            pending_closes: HashSet::new(),
            pending_user_closes: HashSet::new(),
            pending_before_unload_callbacks: HashMap::new(),
            events: Vec::new(),
            pending_ops: Vec::new(),
            #[cfg(target_os = "windows")]
            pending_destroy_hwnds: Vec::new(),
            #[cfg(target_os = "windows")]
            pending_approved_close_hwnds: HashMap::new(),
        }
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
