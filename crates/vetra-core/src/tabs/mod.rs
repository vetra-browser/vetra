mod navigation;
mod unload;

pub use navigation::{
    MAX_TAB_HISTORY_ENTRIES, TabEngineNavBridge, TabHistoryDeltaPlan, TabHistoryItem, TabUrlNavPlan,
};
pub use unload::{AwakeClock, IdleUnloadTimeout, SLEEP_GAP_THRESHOLD, UnloadPolicy};

use crate::i18n::Language;
use crate::site_info::TabSecurityInfo;
use crate::url::{InternalPage, url_origin_key};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TabLifecycle {
    /// Currently visible and active in the viewport.
    Active,
    /// Loaded in memory in the web engine, but not currently visible.
    Loaded,
    /// Completely unloaded from the web engine; only metadata and cached favicon are retained.
    Unloaded,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent tab navigation, pinning, loading, and media state flags"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub lifecycle: TabLifecycle,
    pub pinned: bool,
    #[serde(default)]
    pub pinned_show_title: bool,
    pub parent: Option<TabId>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_loading: bool,
    pub nav_entries: Vec<TabHistoryItem>,
    pub nav_index: usize,
    #[serde(skip)]
    pub engine_bridge: Option<TabEngineNavBridge>,
    #[serde(skip)]
    pub favicon_png: Option<Arc<[u8]>>,
    #[serde(skip)]
    pub is_playing_media: bool,
    #[serde(skip)]
    pub is_audible: bool,
    #[serde(skip)]
    pub is_audio_muted: bool,
    #[serde(skip)]
    pub security: TabSecurityInfo,
    #[serde(skip)]
    pub last_active_awake: Duration,
    #[serde(skip, default = "Instant::now")]
    pub last_active_at: Instant,
}

impl Tab {
    pub fn new(id: TabId, url: impl Into<String>) -> Self {
        Self::new_localized(id, url, Language::default())
    }

    pub fn new_localized(id: TabId, url: impl Into<String>, language: Language) -> Self {
        let raw_url = url.into();
        let (url, title) = if let Some(page) = InternalPage::parse(&raw_url) {
            (page.url().to_string(), page.title_in(language).clone())
        } else {
            let title = if raw_url.is_empty() {
                language.strings().new_tab.to_string()
            } else {
                raw_url.clone()
            };
            (raw_url, title)
        };
        let nav_entries = if url.is_empty() {
            Vec::new()
        } else {
            vec![TabHistoryItem {
                url: url.clone(),
                title: title.clone(),
            }]
        };
        let security = TabSecurityInfo::from_url_fallback(&url);
        Self {
            id,
            title,
            url,
            lifecycle: TabLifecycle::Unloaded,
            pinned: false,
            pinned_show_title: false,
            parent: None,
            can_go_back: false,
            can_go_forward: false,
            is_loading: false,
            nav_entries,
            nav_index: 0,
            engine_bridge: None,
            favicon_png: None,
            is_playing_media: false,
            is_audible: false,
            is_audio_muted: false,
            security,
            last_active_awake: Duration::ZERO,
            last_active_at: Instant::now(),
        }
    }

    #[must_use]
    pub fn internal_page(&self) -> Option<InternalPage> {
        InternalPage::parse(&self.url)
    }

    #[must_use]
    pub fn is_internal(&self) -> bool {
        self.internal_page().is_some()
    }

    /// Returns `true` when this tab is pinned and currently displayed in compact icon-only mode.
    #[must_use]
    pub const fn is_pinned_icon_only(&self) -> bool {
        self.pinned && !self.pinned_show_title
    }

    /// Returns `true` when the tab should display its active audio/mute playback indicator
    /// and expose per-tab mute controls in menus and shortcuts:
    /// - loaded web tabs actively emitting sound (`is_audible`), OR
    /// - loaded web tabs with active playback (`is_playing_media`) whose tab audio is muted
    ///   (`is_audio_muted`), even when the in-page player's own volume is `0` / muted.
    #[must_use]
    pub fn shows_audio_indicator(&self) -> bool {
        !self.is_internal()
            && self.lifecycle != TabLifecycle::Unloaded
            && (self.is_audible || (self.is_playing_media && self.is_audio_muted))
    }

    pub(crate) fn mark_unloaded(&mut self) {
        self.lifecycle = TabLifecycle::Unloaded;
        self.is_loading = false;
        self.is_playing_media = false;
        self.is_audible = false;
        self.clear_engine_bridge();
    }

    /// Updates `self.url`, keeping a cached site `favicon_png` only when staying on the same
    /// HTTP(S) origin. Returns `true` if the origin changed (clearing any cached `favicon_png`).
    pub fn set_url(&mut self, new_url: String) -> bool {
        let same_site = match (url_origin_key(&self.url), url_origin_key(&new_url)) {
            (Some(prev), Some(next)) => prev == next,
            _ => false,
        };
        self.url = new_url;
        if !same_site {
            self.favicon_png = None;
        }
        !same_site
    }
}

pub const MAX_CLOSED_TABS: usize = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTab {
    pub url: String,
    pub title: String,
    pub index: usize,
    pub pinned: bool,
    pub pinned_show_title: bool,
    pub parent: Option<TabId>,
    pub favicon_png: Option<Arc<[u8]>>,
    pub nav_entries: Vec<TabHistoryItem>,
    pub nav_index: usize,
    pub is_audio_muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseTabPolicy {
    pub auto_load_unloaded: bool,
    pub prefer_related: bool,
    pub fallback: crate::settings::CloseTabActivation,
}

impl Default for CloseTabPolicy {
    fn default() -> Self {
        Self {
            auto_load_unloaded: true,
            prefer_related: true,
            fallback: crate::settings::CloseTabActivation::Right,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrowserState {
    next_tab_id: u64,
    tab_id_allocator: Option<Arc<AtomicU64>>,
    pub tabs: Vec<Tab>,
    pub active_tab: Option<TabId>,
    activation_history: Vec<TabId>,
    pub closed_tabs: Vec<ClosedTab>,
    pub unload_policy: UnloadPolicy,
    pub hidden_panels: HashSet<String>,
    pub language: Language,
    awake_elapsed: Duration,
}

impl Default for BrowserState {
    fn default() -> Self {
        Self::new(UnloadPolicy::default())
    }
}

impl BrowserState {
    #[must_use]
    pub fn new(unload_policy: UnloadPolicy) -> Self {
        Self {
            next_tab_id: 1,
            tab_id_allocator: None,
            tabs: Vec::new(),
            active_tab: None,
            activation_history: Vec::new(),
            closed_tabs: Vec::new(),
            unload_policy,
            hidden_panels: HashSet::new(),
            language: Language::default(),
            awake_elapsed: Duration::ZERO,
        }
    }

    pub fn with_tab_id_allocator(unload_policy: UnloadPolicy, allocator: Arc<AtomicU64>) -> Self {
        Self {
            tab_id_allocator: Some(allocator),
            ..Self::new(unload_policy)
        }
    }

    pub(crate) fn alloc_tab_id(&mut self) -> TabId {
        if let Some(ref allocator) = self.tab_id_allocator {
            TabId(allocator.fetch_add(1, Ordering::Relaxed))
        } else {
            let id = TabId(self.next_tab_id);
            self.next_tab_id += 1;
            id
        }
    }

    fn insert_new_tab(
        &mut self,
        insert_at: Option<usize>,
        url: impl Into<String>,
        activate: bool,
    ) -> TabId {
        self.insert_new_tab_with_parent(insert_at, None, url, activate)
    }

    fn insert_new_tab_with_parent(
        &mut self,
        insert_at: Option<usize>,
        parent: Option<TabId>,
        url: impl Into<String>,
        activate: bool,
    ) -> TabId {
        let id = self.alloc_tab_id();
        let mut tab = Tab::new_localized(id, url, self.language);
        tab.parent = parent;
        tab.last_active_awake = self.awake_elapsed;
        if activate {
            tab.lifecycle = TabLifecycle::Active;
            tab.last_active_at = Instant::now();
        } else if tab.is_internal() {
            tab.lifecycle = TabLifecycle::Loaded;
        } else {
            tab.lifecycle = TabLifecycle::Unloaded;
        }
        let pinned_count = self.pinned_tab_count();
        if let Some(idx) = insert_at {
            self.tabs
                .insert(idx.clamp(pinned_count, self.tabs.len()), tab);
        } else {
            self.tabs.push(tab);
        }
        if activate {
            self.activate_tab(id);
        }
        id
    }

    fn child_insertion_index(&self, parent_id: Option<TabId>) -> Option<usize> {
        let anchor = parent_id?;
        let anchor_idx = self.tabs.iter().position(|t| t.id == anchor)?;
        let pinned_count = self.pinned_tab_count();
        let mut group = HashSet::new();
        group.insert(anchor);
        let mut idx = (anchor_idx + 1).max(pinned_count);
        while idx < self.tabs.len() {
            if let Some(p) = self.tabs[idx].parent
                && group.contains(&p)
            {
                group.insert(self.tabs[idx].id);
                idx += 1;
            } else {
                break;
            }
        }
        Some(idx)
    }

    pub fn open_tab(&mut self, url: impl Into<String>, activate: bool) -> TabId {
        self.insert_new_tab(None, url, activate)
    }

    pub fn open_tab_before(
        &mut self,
        before_id: Option<TabId>,
        url: impl Into<String>,
        activate: bool,
    ) -> TabId {
        let insert_at = before_id.and_then(|anchor| self.tabs.iter().position(|t| t.id == anchor));
        self.insert_new_tab(insert_at, url, activate)
    }

    pub fn open_tab_after(
        &mut self,
        after_id: Option<TabId>,
        url: impl Into<String>,
        activate: bool,
    ) -> TabId {
        let insert_at = after_id
            .and_then(|anchor| self.tabs.iter().position(|t| t.id == anchor))
            .map(|idx| idx + 1);
        self.insert_new_tab(insert_at, url, activate)
    }

    /// Opens a child tab spawned from `parent_id` (such as middle-clicking or Ctrl-clicking links),
    /// appending after any contiguous sibling/descendant tabs already opened from `parent_id` so
    /// consecutive link clicks stay in click order (`1, 2, 3`).
    pub fn open_child_tab_after(
        &mut self,
        parent_id: Option<TabId>,
        url: impl Into<String>,
        activate: bool,
    ) -> TabId {
        let insert_at = self.child_insertion_index(parent_id);
        self.insert_new_tab_with_parent(insert_at, parent_id, url, activate)
    }

    /// Opens a child tab immediately after `parent_id` (for example, opening site settings from
    /// the current tab's site-info popup), preserving `parent_id` so closing returns to it.
    pub fn open_child_tab_immediately_after(
        &mut self,
        parent_id: Option<TabId>,
        url: impl Into<String>,
        activate: bool,
    ) -> TabId {
        let insert_at = parent_id
            .and_then(|anchor| self.tabs.iter().position(|t| t.id == anchor))
            .map(|idx| idx + 1);
        self.insert_new_tab_with_parent(insert_at, parent_id, url, activate)
    }

    /// Inserts a tab whose engine browser was already created with a pre-allocated [`TabId`]
    /// (for example, an in-window `window.open` / `target="_blank"` popup that preserves
    /// `window.opener`).
    pub fn insert_live_tab_after(
        &mut self,
        id: TabId,
        after_id: Option<TabId>,
        url: impl Into<String>,
        activate: bool,
    ) {
        let pinned_count = self.pinned_tab_count();
        let insert_at = self
            .child_insertion_index(after_id)
            .unwrap_or(self.tabs.len())
            .clamp(pinned_count, self.tabs.len());
        let mut tab = Tab::new_localized(id, url, self.language);
        tab.parent = after_id;
        tab.last_active_awake = self.awake_elapsed;
        tab.lifecycle = if activate {
            tab.last_active_at = Instant::now();
            TabLifecycle::Active
        } else {
            TabLifecycle::Loaded
        };
        self.tabs.insert(insert_at, tab);
        if activate {
            self.activate_tab(id);
        }
    }

    pub fn duplicate_tab(&mut self, id: TabId, activate: bool) -> Option<TabId> {
        let idx = self.tabs.iter().position(|t| t.id == id)?;
        let (url, title, favicon_png, is_internal, nav_entries, nav_index, is_audio_muted) = {
            let src = &self.tabs[idx];
            (
                src.url.clone(),
                src.title.clone(),
                src.favicon_png.clone(),
                src.is_internal(),
                src.nav_entries.clone(),
                src.nav_index,
                src.is_audio_muted,
            )
        };
        let new_id = self.alloc_tab_id();
        let mut dup = Tab::new_localized(new_id, url, self.language);
        if !is_internal && !title.is_empty() {
            dup.title = title;
        }
        dup.favicon_png = favicon_png;
        dup.parent = Some(id);
        dup.nav_entries = nav_entries;
        dup.nav_index = nav_index;
        dup.is_audio_muted = !is_internal && is_audio_muted;
        dup.sync_nav_flags();
        dup.last_active_awake = self.awake_elapsed;
        if activate {
            dup.lifecycle = TabLifecycle::Active;
            dup.last_active_at = Instant::now();
        } else if is_internal {
            dup.lifecycle = TabLifecycle::Loaded;
        } else {
            dup.lifecycle = TabLifecycle::Unloaded;
        }
        let insert_idx = (idx + 1).max(self.pinned_tab_count());
        self.tabs.insert(insert_idx, dup);
        if activate {
            self.activate_tab(new_id);
        }
        Some(new_id)
    }

    /// Activates a tab.
    pub fn activate_tab(&mut self, id: TabId) -> Vec<TabId> {
        self.activate_tab_with_policy(id, true)
    }

    /// Activates `id`. When `auto_load_unloaded` is `false`, an unloaded web tab becomes the
    /// selected `active_tab` while remaining `TabLifecycle::Unloaded` (rendering a placeholder)
    /// until explicitly loaded via [`Self::load_active_tab`] or [`Self::load_tab_in_place`].
    pub fn activate_tab_with_policy(&mut self, id: TabId, auto_load_unloaded: bool) -> Vec<TabId> {
        if !self.tabs.iter().any(|t| t.id == id) {
            return Vec::new();
        }
        let now = Instant::now();
        let awake_now = self.awake_elapsed;
        for tab in &mut self.tabs {
            if tab.id == id {
                tab.last_active_at = now;
                tab.last_active_awake = awake_now;
                if tab.is_internal()
                    || tab.lifecycle != TabLifecycle::Unloaded
                    || auto_load_unloaded
                {
                    tab.lifecycle = TabLifecycle::Active;
                }
            } else if tab.lifecycle == TabLifecycle::Active {
                tab.lifecycle = TabLifecycle::Loaded;
                tab.last_active_at = now;
                tab.last_active_awake = awake_now;
            }
        }
        self.active_tab = Some(id);
        self.activation_history.retain(|&seen| seen != id);
        self.activation_history.push(id);
        Vec::new()
    }

    /// Explicitly transitions the currently selected `active_tab` to `TabLifecycle::Active`
    /// (for example, when clicking "Load" on an unloaded tab placeholder).
    pub fn load_active_tab(&mut self) -> Option<(TabId, Vec<TabId>)> {
        let active_id = self.active_tab?;
        let evicted = self.load_tab_in_place(active_id)?;
        Some((active_id, evicted))
    }

    /// Transitions a web tab from `Unloaded` to `Active` (if currently selected) or `Loaded`
    /// (if in the background).
    pub fn load_tab_in_place(&mut self, id: TabId) -> Option<Vec<TabId>> {
        let is_selected = self.active_tab == Some(id);
        let awake_now = self.awake_elapsed;
        let tab = self.tabs.iter_mut().find(|t| t.id == id)?;
        if tab.is_internal() {
            return None;
        }
        tab.last_active_at = Instant::now();
        tab.last_active_awake = awake_now;
        tab.lifecycle = if is_selected {
            TabLifecycle::Active
        } else {
            TabLifecycle::Loaded
        };
        Some(Vec::new())
    }

    fn record_closed_tab(&mut self, index: usize, tab: &Tab) {
        let is_blank_new_tab =
            tab.internal_page() == Some(InternalPage::NewTab) && tab.nav_entries.len() <= 1;
        let is_empty = tab.url.trim().is_empty() && tab.nav_entries.is_empty();
        if is_blank_new_tab || is_empty {
            return;
        }
        if self.closed_tabs.len() >= MAX_CLOSED_TABS {
            self.closed_tabs.remove(0);
        }
        self.closed_tabs.push(ClosedTab {
            url: tab.url.clone(),
            title: tab.title.clone(),
            index,
            pinned: tab.pinned,
            pinned_show_title: tab.pinned && tab.pinned_show_title,
            parent: tab.parent,
            favicon_png: tab.favicon_png.clone(),
            nav_entries: tab.nav_entries.clone(),
            nav_index: tab.nav_index,
            is_audio_muted: !tab.is_internal() && tab.is_audio_muted,
        });
    }

    #[must_use]
    pub fn can_reopen_closed_tab(&self) -> bool {
        !self.closed_tabs.is_empty()
    }

    pub fn restore_closed_tab(&mut self, closed: ClosedTab, activate: bool) -> TabId {
        let new_id = self.alloc_tab_id();
        let mut tab = Tab::new_localized(new_id, closed.url, self.language);
        let is_internal = tab.is_internal();
        if !is_internal && !closed.title.is_empty() {
            tab.title = closed.title;
        }
        tab.favicon_png = closed.favicon_png;
        tab.pinned = closed.pinned;
        tab.pinned_show_title = closed.pinned && closed.pinned_show_title;
        tab.parent = closed.parent;
        tab.is_audio_muted = !is_internal && closed.is_audio_muted;
        if closed.nav_entries.is_empty() {
            tab.sync_nav_flags();
        } else {
            tab.restore_nav_history(closed.nav_entries, closed.nav_index, self.language);
        }
        tab.last_active_awake = self.awake_elapsed;
        if activate {
            tab.lifecycle = TabLifecycle::Active;
            tab.last_active_at = Instant::now();
        } else if is_internal {
            tab.lifecycle = TabLifecycle::Loaded;
        } else {
            tab.lifecycle = TabLifecycle::Unloaded;
        }
        let pinned_count = self.pinned_tab_count();
        let insert_idx = if closed.pinned {
            closed.index.min(pinned_count)
        } else {
            closed.index.clamp(pinned_count, self.tabs.len())
        };
        self.tabs.insert(insert_idx, tab);
        if activate {
            self.activate_tab(new_id);
        }
        new_id
    }

    pub fn reopen_closed_tab(&mut self, activate: bool) -> Option<TabId> {
        let closed = self.closed_tabs.pop()?;
        Some(self.restore_closed_tab(closed, activate))
    }

    pub fn close_tab(&mut self, id: TabId) -> Option<TabId> {
        self.close_tab_with_policy(id, true)
    }

    pub fn close_tab_with_policy(&mut self, id: TabId, auto_load_unloaded: bool) -> Option<TabId> {
        self.close_tab_with_settings(
            id,
            CloseTabPolicy {
                auto_load_unloaded,
                ..Default::default()
            },
        )
    }

    pub fn close_tab_with_settings(&mut self, id: TabId, policy: CloseTabPolicy) -> Option<TabId> {
        let idx = self.tabs.iter().position(|t| t.id == id)?;
        let removed = self.tabs.remove(idx);
        let removed_parent = removed.parent;
        self.activation_history.retain(|&seen| seen != id);
        self.record_closed_tab(idx, &removed);
        if self.active_tab == Some(id) {
            let next = self.pick_next_active_tab(idx, removed_parent, policy);
            self.active_tab = next;
            if let Some(next_id) = next {
                self.activate_tab_with_policy(next_id, policy.auto_load_unloaded);
            }
        }
        self.active_tab
    }

    fn pick_next_active_tab(
        &self,
        removed_idx: usize,
        removed_parent: Option<TabId>,
        policy: CloseTabPolicy,
    ) -> Option<TabId> {
        if self.tabs.is_empty() {
            return None;
        }
        if policy.prefer_related
            && let Some(parent_id) = removed_parent
        {
            if let Some(sibling_right) = self.tabs[removed_idx.min(self.tabs.len())..]
                .iter()
                .find(|t| t.parent == Some(parent_id))
            {
                return Some(sibling_right.id);
            }
            if let Some(sibling_left) = self.tabs[..removed_idx.min(self.tabs.len())]
                .iter()
                .rev()
                .find(|t| t.parent == Some(parent_id))
            {
                return Some(sibling_left.id);
            }
            if self.tabs.iter().any(|t| t.id == parent_id) {
                return Some(parent_id);
            }
        }
        let fallback_idx = removed_idx.min(self.tabs.len() - 1);
        match policy.fallback {
            crate::settings::CloseTabActivation::Right => Some(self.tabs[fallback_idx].id),
            crate::settings::CloseTabActivation::Left => {
                Some(self.tabs[removed_idx.saturating_sub(1)].id)
            }
            crate::settings::CloseTabActivation::RecentlyUsed => self
                .activation_history
                .iter()
                .rev()
                .copied()
                .find(|&id| self.tabs.iter().any(|t| t.id == id))
                .or_else(|| Some(self.tabs[fallback_idx].id)),
        }
    }

    pub fn close_other_tabs(&mut self, keep_id: TabId, auto_load_unloaded: bool) -> Vec<TabId> {
        if !self.tabs.iter().any(|t| t.id == keep_id) {
            return Vec::new();
        }
        let removed: Vec<(usize, Tab)> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.id != keep_id && !t.pinned)
            .map(|(idx, t)| (idx, t.clone()))
            .collect();
        if removed.is_empty() {
            return Vec::new();
        }
        let closed: Vec<TabId> = removed.iter().map(|(_, t)| t.id).collect();
        for (idx, tab) in &removed {
            self.record_closed_tab(*idx, tab);
        }
        self.tabs.retain(|t| t.id == keep_id || t.pinned);
        self.activation_history.retain(|id| !closed.contains(id));
        if self
            .active_tab
            .is_some_and(|active| closed.contains(&active))
        {
            self.activate_tab_with_policy(keep_id, auto_load_unloaded);
        }
        closed
    }

    pub fn close_tabs_to_right(&mut self, id: TabId, auto_load_unloaded: bool) -> Vec<TabId> {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else {
            return Vec::new();
        };
        if idx + 1 >= self.tabs.len() {
            return Vec::new();
        }
        let removed: Vec<(usize, Tab)> = self.tabs[(idx + 1)..]
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.pinned)
            .map(|(offset, t)| (idx + 1 + offset, t.clone()))
            .collect();
        if removed.is_empty() {
            return Vec::new();
        }
        let closed: Vec<TabId> = removed.iter().map(|(_, t)| t.id).collect();
        for (orig_idx, tab) in &removed {
            self.record_closed_tab(*orig_idx, tab);
        }
        let mut keep_idx = 0usize;
        self.tabs.retain(|t| {
            let cur = keep_idx;
            keep_idx += 1;
            cur <= idx || t.pinned
        });
        self.activation_history.retain(|id| !closed.contains(id));
        if self
            .active_tab
            .is_some_and(|active| closed.contains(&active))
        {
            self.activate_tab_with_policy(id, auto_load_unloaded);
        }
        closed
    }

    #[must_use]
    pub fn pinned_tab_count(&self) -> usize {
        self.tabs.iter().filter(|t| t.pinned).count()
    }

    /// Pins or unpins `id`, keeping all pinned tabs contiguously at the start of `self.tabs`.
    /// Returns `Some((from_index, final_index))` when the tab's pinned state changed.
    pub fn set_tab_pinned(&mut self, id: TabId, pinned: bool) -> Option<(usize, usize)> {
        let from_idx = self.tabs.iter().position(|t| t.id == id)?;
        if self.tabs[from_idx].pinned == pinned {
            return None;
        }
        let pinned_before = self.pinned_tab_count();
        let mut tab = self.tabs.remove(from_idx);
        tab.pinned = pinned;
        tab.pinned_show_title = false;
        tab.parent = None;
        let target_idx = if pinned {
            pinned_before.min(self.tabs.len())
        } else {
            pinned_before.saturating_sub(1).min(self.tabs.len())
        };
        self.tabs.insert(target_idx, tab);
        Some((from_idx, target_idx))
    }

    /// Toggles the pinned state of `id`.
    /// Returns `Some((new_pinned, from_index, final_index))` if the tab exists.
    pub fn toggle_tab_pinned(&mut self, id: TabId) -> Option<(bool, usize, usize)> {
        let next_pinned = !self.tabs.iter().find(|t| t.id == id)?.pinned;
        let (from_idx, to_idx) = self.set_tab_pinned(id, next_pinned)?;
        Some((next_pinned, from_idx, to_idx))
    }

    /// Sets whether a pinned tab displays its title (`true`) or stays compact icon-only (`false`).
    /// Returns `true` when the tab is pinned and the flag changed.
    pub fn set_tab_pinned_show_title(&mut self, id: TabId, show_title: bool) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if !tab.pinned || tab.pinned_show_title == show_title {
            return false;
        }
        tab.pinned_show_title = show_title;
        true
    }

    /// Toggles whether a pinned tab displays its title.
    /// Returns `Some(new_show_title)` when the tab exists and is pinned.
    pub fn toggle_tab_pinned_show_title(&mut self, id: TabId) -> Option<bool> {
        let tab = self.tabs.iter_mut().find(|t| t.id == id)?;
        if !tab.pinned {
            return None;
        }
        tab.pinned_show_title = !tab.pinned_show_title;
        Some(tab.pinned_show_title)
    }

    #[must_use]
    pub fn active_tab(&self) -> Option<&Tab> {
        let id = self.active_tab?;
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Moves the tab with `id` to `to_index`, clamped within its own section
    /// (`0..pinned_count` for pinned tabs, `pinned_count..len` for unpinned tabs).
    /// Returns `Some((from_index, final_index))` if the tab order changed.
    pub fn move_tab(&mut self, id: TabId, to_index: usize) -> Option<(usize, usize)> {
        if self.tabs.len() <= 1 {
            return None;
        }
        let from_idx = self.tabs.iter().position(|t| t.id == id)?;
        let is_pinned = self.tabs[from_idx].pinned;
        let pinned_count = self.pinned_tab_count();
        let (min_idx, max_idx) = if is_pinned {
            (0, pinned_count.saturating_sub(1))
        } else {
            (pinned_count, self.tabs.len().saturating_sub(1))
        };
        let clamped_to = to_index.clamp(min_idx, max_idx);
        if from_idx == clamped_to {
            return None;
        }
        let mut tab = self.tabs.remove(from_idx);
        tab.parent = None;
        self.tabs.insert(clamped_to, tab);
        Some((from_idx, clamped_to))
    }

    pub fn set_panel_visible(&mut self, panel: &str, visible: bool) {
        if visible {
            self.hidden_panels.remove(panel);
        } else {
            self.hidden_panels.insert(panel.to_string());
        }
    }

    #[must_use]
    pub fn is_panel_visible(&self, panel: &str) -> bool {
        !self.hidden_panels.contains(panel)
    }

    pub fn set_language(&mut self, language: Language) {
        self.language = language;
        for tab in &mut self.tabs {
            if let Some(page) = tab.internal_page() {
                tab.title.clone_from(&page.title_in(language));
            } else if tab.url.is_empty()
                && Language::ALL
                    .iter()
                    .any(|l| tab.title == l.strings().new_tab)
            {
                tab.title = language.strings().new_tab.to_string();
            }
            for entry in &mut tab.nav_entries {
                if let Some(page) = InternalPage::parse(&entry.url) {
                    entry.title.clone_from(&page.title_in(language));
                }
            }
        }
    }

    #[must_use]
    pub fn live_tab_count(&self) -> usize {
        self.tabs
            .iter()
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .count()
    }

    #[must_use]
    pub fn adjacent_tab_id(&self, step: isize) -> Option<TabId> {
        if self.tabs.len() <= 1 || step == 0 {
            return None;
        }
        let cur_idx = self
            .active_tab
            .and_then(|active| self.tabs.iter().position(|t| t.id == active))
            .unwrap_or(0);
        let next_idx = (cur_idx.cast_signed() + step)
            .rem_euclid(self.tabs.len().cast_signed())
            .cast_unsigned();
        let candidate = self.tabs[next_idx].id;
        (Some(candidate) != self.active_tab).then_some(candidate)
    }

    #[must_use]
    pub fn tab_id_for_position(&self, zero_based_or_last: Option<usize>) -> Option<TabId> {
        match zero_based_or_last {
            Some(idx) => self.tabs.get(idx).map(|t| t.id),
            None => self.tabs.last().map(|t| t.id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn newtab_internal_page_parses_retitles_on_language_switch_and_never_unloads() {
        assert_eq!(
            InternalPage::parse("vetra://newtab"),
            Some(InternalPage::NewTab)
        );
        assert_eq!(
            InternalPage::parse("VETRA://NewTab/"),
            Some(InternalPage::NewTab)
        );

        let mut state = BrowserState::new(UnloadPolicy {
            enabled: true,
            idle_unload_after: Duration::from_secs(0),
            protect_pinned: true,
        });
        let nt = state.open_tab("VETRA://NewTab/", true);
        let web = state.open_tab("https://example.com", true);

        assert_eq!(state.tab_mut(nt).unwrap().url, "vetra://newtab");
        assert_eq!(state.tab_mut(nt).unwrap().title, "New Tab");
        assert!(state.tab_mut(nt).unwrap().is_internal());
        assert_eq!(state.tab_mut(nt).unwrap().lifecycle, TabLifecycle::Loaded);

        state.set_language(Language::Russian);
        assert_eq!(state.tab_mut(nt).unwrap().title, "Новая вкладка");
        assert_eq!(state.active_tab, Some(web));
    }

    #[test]
    fn credits_internal_page_parses_aliases_retitles_on_language_switch_and_never_unloads() {
        assert_eq!(
            InternalPage::parse("vetra://credits"),
            Some(InternalPage::Credits)
        );
        assert_eq!(
            InternalPage::parse("VETRA://Licenses/"),
            Some(InternalPage::Credits)
        );

        let mut state = BrowserState::new(UnloadPolicy {
            enabled: true,
            idle_unload_after: Duration::from_secs(0),
            protect_pinned: true,
        });
        let credits = state.open_tab("vetra://licenses/", true);
        let web = state.open_tab("https://example.com", true);

        assert_eq!(state.tab_mut(credits).unwrap().url, "vetra://credits");
        assert_eq!(state.tab_mut(credits).unwrap().title, "Licenses");
        assert_eq!(state.live_tab_count(), 1);

        let unloaded = state.unload_all_inactive();
        assert_eq!(unloaded, []);
        assert_eq!(
            state.tab_mut(credits).unwrap().lifecycle,
            TabLifecycle::Loaded
        );
        assert_eq!(state.tab_mut(web).unwrap().lifecycle, TabLifecycle::Active);

        state.set_language(Language::Russian);
        assert_eq!(state.tab_mut(credits).unwrap().title, "Лицензии");
    }

    #[test]
    fn internal_tabs_default_to_english_titles_and_are_never_unloaded() {
        let mut state = BrowserState::new(UnloadPolicy {
            enabled: true,
            idle_unload_after: Duration::from_secs(0),
            protect_pinned: true,
        });

        let web1 = state.open_tab("https://a.test", true);
        let settings = state.open_tab(InternalPage::SETTINGS_DEFAULT.url(), true);
        let about = state.open_tab(InternalPage::About.url(), true);
        let web2 = state.open_tab("https://b.test", true);

        assert_eq!(
            state.tab_mut(settings).unwrap().title,
            "Settings \u{2014} General"
        );
        assert_eq!(state.tab_mut(about).unwrap().title, "About");
        assert_eq!(state.live_tab_count(), 2);
        assert_eq!(state.tab_mut(web1).unwrap().lifecycle, TabLifecycle::Loaded);
        assert_eq!(state.tab_mut(web2).unwrap().lifecycle, TabLifecycle::Active);
        assert_eq!(
            state.tab_mut(settings).unwrap().lifecycle,
            TabLifecycle::Loaded
        );
        assert_eq!(
            state.tab_mut(about).unwrap().lifecycle,
            TabLifecycle::Loaded
        );

        let unloaded = state.unload_all_inactive();
        assert_eq!(unloaded, vec![web1]);
        assert_eq!(
            state.tab_mut(settings).unwrap().lifecycle,
            TabLifecycle::Loaded
        );
        assert_eq!(
            state.tab_mut(about).unwrap().lifecycle,
            TabLifecycle::Loaded
        );

        state.advance_awake_time(Duration::from_secs(60));
        let swept = state.sweep_idle_tabs();
        assert_eq!(swept, []);
    }

    #[test]
    fn set_language_retitles_open_internal_and_blank_tabs_without_touching_web_tabs() {
        let mut state = BrowserState::default();
        let blank = state.open_tab("", true);
        let settings = state.open_tab(InternalPage::SETTINGS_DEFAULT.url(), true);
        let settings_tabs = state.open_tab("vetra://settings/tabs", true);
        let about = state.open_tab(InternalPage::About.url(), true);
        let web = state.open_tab("https://example.com", true);
        state.tab_mut(web).unwrap().title = "Example Domain".to_string();

        assert_eq!(state.tab_mut(blank).unwrap().title, "New Tab");
        assert_eq!(
            state.tab_mut(settings).unwrap().title,
            "Settings \u{2014} General"
        );
        assert_eq!(
            state.tab_mut(settings_tabs).unwrap().title,
            "Settings \u{2014} Tabs"
        );
        assert_eq!(state.tab_mut(about).unwrap().title, "About");

        state.set_language(Language::Russian);
        assert_eq!(state.tab_mut(blank).unwrap().title, "Новая вкладка");
        assert_eq!(
            state.tab_mut(settings).unwrap().title,
            "Настройки \u{2014} Общие"
        );
        assert_eq!(
            state.tab_mut(settings_tabs).unwrap().title,
            "Настройки \u{2014} Вкладки"
        );
        assert_eq!(state.tab_mut(about).unwrap().title, "О программе");
        assert_eq!(state.tab_mut(web).unwrap().title, "Example Domain");

        let blank_ru = state.open_tab("", true);
        assert_eq!(state.tab_mut(blank_ru).unwrap().title, "Новая вкладка");

        state.set_language(Language::English);
        assert_eq!(state.tab_mut(blank).unwrap().title, "New Tab");
        assert_eq!(state.tab_mut(blank_ru).unwrap().title, "New Tab");
        assert_eq!(
            state.tab_mut(settings).unwrap().title,
            "Settings \u{2014} General"
        );
        assert_eq!(
            state.tab_mut(settings_tabs).unwrap().title,
            "Settings \u{2014} Tabs"
        );
        assert_eq!(state.tab_mut(about).unwrap().title, "About");
        assert_eq!(state.tab_mut(web).unwrap().title, "Example Domain");
    }

    #[test]
    fn retains_favicon_across_same_origin_and_unload_but_clears_on_cross_origin() {
        let mut state = BrowserState::new(UnloadPolicy {
            enabled: true,
            idle_unload_after: Duration::from_secs(60),
            protect_pinned: true,
        });
        let t1 = state.open_tab("https://github.com/rust-lang/rust", true);
        let sample_png: Arc<[u8]> = Arc::from([0x89, b'P', b'N', b'G'].as_slice());
        state.tab_mut(t1).unwrap().favicon_png = Some(sample_png.clone());

        assert!(
            !state
                .tab_mut(t1)
                .unwrap()
                .set_url("https://GitHub.com/rust-lang/cargo#readme".to_string())
        );
        assert_eq!(
            state.tab_mut(t1).unwrap().favicon_png.as_deref(),
            Some(sample_png.as_ref())
        );

        let _t2 = state.open_tab("https://example.org", true);
        assert!(state.unload_tab(t1));
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(
            state.tab_mut(t1).unwrap().favicon_png.as_deref(),
            Some(sample_png.as_ref())
        );

        assert!(
            state
                .tab_mut(t1)
                .unwrap()
                .set_url("https://news.ycombinator.com/".to_string())
        );
        assert!(state.tab_mut(t1).unwrap().favicon_png.is_none());

        state.tab_mut(t1).unwrap().favicon_png = Some(sample_png);
        assert!(
            state
                .tab_mut(t1)
                .unwrap()
                .set_url("vetra://settings".to_string())
        );
        assert!(state.tab_mut(t1).unwrap().favicon_png.is_none());
    }

    #[test]
    fn context_menu_open_after_duplicate_unload_and_close_operations_preserve_invariants() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://one.example", true);
        let t2 = state.open_tab("https://two.example", false);
        state.activate_tab(t2);
        state.activate_tab(t1);
        state.tab_mut(t1).unwrap().title = "One Title".to_string();
        let icon: Arc<[u8]> = Arc::from([1_u8, 2, 3, 4]);
        state.tab_mut(t1).unwrap().favicon_png = Some(icon);

        let t_mid = state.open_tab_after(Some(t1), "https://mid.example", true);
        assert_eq!(
            state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![t1, t_mid, t2]
        );
        assert_eq!(state.active_tab, Some(t_mid));

        let t1_dup = state.duplicate_tab(t1, true).expect("duplicate t1");
        assert_eq!(
            state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![t1, t1_dup, t_mid, t2]
        );
        assert_eq!(state.active_tab, Some(t1_dup));
        let dup_ref = state.tab_mut(t1_dup).unwrap();
        assert_eq!(dup_ref.url, "https://one.example");
        assert_eq!(dup_ref.title, "One Title");
        assert_eq!(dup_ref.parent, Some(t1));
        assert_eq!(dup_ref.favicon_png.as_deref(), Some(&[1, 2, 3, 4][..]));

        assert!(state.unload_tab(t_mid));
        assert_eq!(
            state.tab_mut(t_mid).unwrap().lifecycle,
            TabLifecycle::Unloaded
        );
        assert!(
            !state.unload_tab(t_mid),
            "already unloaded tab returns false"
        );

        assert!(state.unload_tab(t1_dup));
        assert_eq!(state.active_tab, Some(t1_dup));
        assert_eq!(
            state.tab_mut(t1_dup).unwrap().lifecycle,
            TabLifecycle::Unloaded
        );

        let t_settings = state.open_tab("vetra://settings", false);
        assert!(!state.unload_tab(t_settings));

        state.activate_tab(t1);
        assert!(state.can_unload_other_tabs(t2));
        let unloaded_others = state.unload_other_tabs(t2);
        assert_eq!(unloaded_others, vec![t1]);
        assert_eq!(state.active_tab, Some(t1));
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Loaded);
        assert!(!state.can_unload_other_tabs(t2));

        let closed_right = state.close_tabs_to_right(t1_dup, false);
        assert_eq!(closed_right, vec![t_mid, t2, t_settings]);
        assert_eq!(
            state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![t1, t1_dup]
        );
        assert_eq!(state.active_tab, Some(t1));

        let closed_others = state.close_other_tabs(t1_dup, false);
        assert_eq!(closed_others, vec![t1]);
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.active_tab, Some(t1_dup));
        assert_eq!(
            state.tab_mut(t1_dup).unwrap().lifecycle,
            TabLifecycle::Unloaded
        );
    }

    #[test]
    fn activate_and_close_with_auto_load_disabled_keep_unloaded_web_tabs_as_placeholders() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://first.example", true);
        let t2 = state.open_tab("https://second.example", false);
        let t3 = state.open_tab("https://third.example", false);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(state.tab_mut(t3).unwrap().lifecycle, TabLifecycle::Unloaded);

        let evicted = state.activate_tab_with_policy(t2, false);
        assert_eq!(evicted, []);
        assert_eq!(state.active_tab, Some(t2));
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Loaded);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);

        let next = state.close_tab_with_policy(t2, false);
        assert_eq!(next, Some(t3));
        assert_eq!(state.active_tab, Some(t3));
        assert_eq!(state.tab_mut(t3).unwrap().lifecycle, TabLifecycle::Unloaded);

        let (loaded_id, _) = state.load_active_tab().expect("load active t3");
        assert_eq!(loaded_id, t3);
        assert_eq!(state.tab_mut(t3).unwrap().lifecycle, TabLifecycle::Active);
    }

    #[test]
    fn adjacent_and_numbered_tab_lookup_wrap_around_and_resolve_last_tab() {
        let mut state = BrowserState::default();
        assert_eq!(state.adjacent_tab_id(1), None);
        assert_eq!(state.tab_id_for_position(Some(0)), None);
        assert_eq!(state.tab_id_for_position(None), None);

        let t1 = state.open_tab("https://1.example", true);
        assert_eq!(
            state.adjacent_tab_id(1),
            None,
            "single tab must not cycle onto itself"
        );
        assert_eq!(state.tab_id_for_position(Some(0)), Some(t1));
        assert_eq!(state.tab_id_for_position(None), Some(t1));

        let t2 = state.open_tab("https://2.example", false);
        let t3 = state.open_tab("https://3.example", false);

        assert_eq!(state.adjacent_tab_id(1), Some(t2));
        assert_eq!(state.adjacent_tab_id(-1), Some(t3));

        state.activate_tab(t3);
        assert_eq!(state.adjacent_tab_id(1), Some(t1));
        assert_eq!(state.adjacent_tab_id(-1), Some(t2));

        assert_eq!(state.tab_id_for_position(Some(0)), Some(t1));
        assert_eq!(state.tab_id_for_position(Some(1)), Some(t2));
        assert_eq!(state.tab_id_for_position(Some(2)), Some(t3));
        assert_eq!(state.tab_id_for_position(Some(7)), None);
        assert_eq!(state.tab_id_for_position(None), Some(t3));
    }

    #[test]
    fn move_tab_reorders_preserves_active_and_clamps_bounds() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://1.example", true);
        let t2 = state.open_tab("https://2.example", false);
        let t3 = state.open_tab("https://3.example", false);
        let t4 = state.open_tab("https://4.example", false);

        let ids = |s: &BrowserState| s.tabs.iter().map(|t| t.id).collect::<Vec<_>>();

        assert_eq!(state.move_tab(t1, 2), Some((0, 2)));
        assert_eq!(ids(&state), vec![t2, t3, t1, t4]);
        assert_eq!(state.active_tab, Some(t1));

        assert_eq!(state.move_tab(t4, 0), Some((3, 0)));
        assert_eq!(ids(&state), vec![t4, t2, t3, t1]);
        assert_eq!(state.active_tab, Some(t1));

        assert_eq!(state.move_tab(t4, 99), Some((0, 3)));
        assert_eq!(ids(&state), vec![t2, t3, t1, t4]);

        assert_eq!(state.move_tab(t4, 3), None);
        assert_eq!(state.move_tab(TabId(999), 0), None);
    }

    #[test]
    fn reopen_closed_tab_restores_index_metadata_and_nav_history_lifo() {
        let mut state = BrowserState::default();
        assert!(!state.can_reopen_closed_tab());
        assert_eq!(state.reopen_closed_tab(true), None);

        let _t1 = state.open_tab("https://1.example", true);
        let t2 = state.open_tab("https://2.example", false);
        let t3 = state.open_tab("https://3.example", false);
        let t_new = state.open_tab(InternalPage::NewTab.url(), false);

        if let Some(tab) = state.tab_mut(t2) {
            tab.title = "Two".to_string();
            tab.push_nav_entry("https://2-next.example", "Two Next");
            tab.url = "https://2-next.example".to_string();
            tab.title = "Two Next".to_string();
        }

        // Plain empty NewTab without history is skipped.
        state.close_tab(t_new);
        assert!(!state.can_reopen_closed_tab());

        // Close t2 (index 1) and then t3 (index 1 after removal).
        state.close_tab(t2);
        state.close_tab(t3);
        assert!(state.can_reopen_closed_tab());

        // First reopen restores t3 at index 1.
        let r3 = state.reopen_closed_tab(true).expect("reopen t3");
        assert_eq!(state.tabs.iter().position(|t| t.id == r3), Some(1));
        assert_eq!(state.tabs[1].url, "https://3.example");
        assert_eq!(state.active_tab, Some(r3));

        // Second reopen restores t2 at index 1 with its title and Back/Forward history.
        let r2 = state.reopen_closed_tab(false).expect("reopen t2");
        assert_eq!(state.tabs.iter().position(|t| t.id == r2), Some(1));
        assert_eq!(state.tabs[1].url, "https://2-next.example");
        assert_eq!(state.tabs[1].title, "Two Next");
        assert!(state.tabs[1].can_go_back);
        assert_eq!(state.tabs[1].nav_entries.len(), 2);
        assert!(!state.can_reopen_closed_tab());
    }

    #[test]
    fn closed_tabs_stack_is_capped_and_tracks_bulk_closes() {
        let mut state = BrowserState::default();
        let keep = state.open_tab("https://keep.example", true);
        for i in 0..(MAX_CLOSED_TABS + 5) {
            state.open_tab(format!("https://t{i}.example"), false);
        }
        state.close_other_tabs(keep, true);
        assert_eq!(state.closed_tabs.len(), MAX_CLOSED_TABS);

        let last_url = format!("https://t{}.example", MAX_CLOSED_TABS + 4);
        let reopened = state.reopen_closed_tab(true).expect("reopen most recent");
        assert_eq!(state.active_tab, Some(reopened));
        assert_eq!(state.active_tab().unwrap().url, last_url);
    }

    #[test]
    fn open_tab_before_inserts_immediately_left_of_anchor_including_first_slot() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://1.example", true);
        let t2 = state.open_tab("https://2.example", false);

        let left_of_first = state.open_tab_before(Some(t1), "https://0.example", true);
        let left_of_second = state.open_tab_before(Some(t2), "https://1b.example", false);
        let ids: Vec<TabId> = state.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![left_of_first, t1, left_of_second, t2]);
    }

    #[test]
    fn shows_audio_indicator_keeps_muted_speaker_during_zero_volume_playback_and_hides_on_pause() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://video.example", true);

        // Silent/muted-in-player video on an unmuted tab hides the speaker icon.
        state.set_tab_media_state(t1, true, false);
        assert!(!state.tabs[0].shows_audio_indicator());

        // Normal audible playback shows the speaker icon.
        state.set_tab_media_state(t1, true, true);
        assert!(state.tabs[0].shows_audio_indicator());

        // Muting the tab and then muting the in-page player (volume = 0) keeps the crossed-out
        // speaker visible as long as playback continues.
        state.set_tab_audio_muted(t1, true);
        state.set_tab_media_state(t1, true, false);
        assert!(state.tabs[0].shows_audio_indicator());

        // Pausing playback hides the indicator while keeping session mute remembered.
        state.set_tab_media_state(t1, false, false);
        assert!(!state.tabs[0].shows_audio_indicator());
        assert!(state.tabs[0].is_audio_muted);
    }

    #[test]
    fn child_tabs_preserve_click_order_across_plain_and_popup_links_and_detach_on_manual_move() {
        let mut state = BrowserState::default();
        let tab_a = state.open_tab("https://source.example", true);
        let tab_b = state.open_tab("https://neighbor.example", false);

        // Three consecutive middle-clicks from `tab_a` (mixing normal links and `target="_blank"`
        // live popups) must queue in click order `[A, 1, 2, 3, B]` while keeping `A` active.
        let c1 = state.open_child_tab_after(Some(tab_a), "https://1.example", false);
        let c2 = state.alloc_tab_id();
        state.insert_live_tab_after(c2, Some(tab_a), "https://2.example", false);
        let c3 = state.open_child_tab_after(Some(tab_a), "https://3.example", false);

        let ids = |s: &BrowserState| s.tabs.iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&state), vec![tab_a, c1, c2, c3, tab_b]);
        assert_eq!(state.active_tab, Some(tab_a));
        assert_eq!(state.tab_mut(c1).unwrap().parent, Some(tab_a));
        assert_eq!(state.tab_mut(c2).unwrap().parent, Some(tab_a));
        assert_eq!(state.tab_mut(c3).unwrap().parent, Some(tab_a));

        // Visiting `c1`, opening nested child `c1a`, returning to `tab_a`, and Shift+MMB opening
        // `c4` keeps the whole opener subtree grouped `[A, 1, 1a, 2, 3, 4, B]` and activates `c4`.
        state.activate_tab(c1);
        let c1a = state.open_child_tab_after(Some(c1), "https://1a.example", false);
        state.activate_tab(tab_a);
        let c4 = state.open_child_tab_after(Some(tab_a), "https://4.example", true);
        assert_eq!(ids(&state), vec![tab_a, c1, c1a, c2, c3, c4, tab_b]);
        assert_eq!(state.active_tab, Some(c4));

        // Explicit context-menu "New tab to the right" (`open_tab_after`) still inserts
        // immediately right of the clicked tab rather than jumping past its child group.
        let immediate_right = state.open_tab_after(Some(tab_a), InternalPage::NewTab.url(), true);
        assert_eq!(
            ids(&state),
            vec![tab_a, immediate_right, c1, c1a, c2, c3, c4, tab_b]
        );
        assert_eq!(state.tab_mut(immediate_right).unwrap().parent, None);

        // Manually dragging/moving a child tab detaches its automatic opener grouping.
        assert!(state.move_tab(c3, 0).is_some());
        assert_eq!(state.tab_mut(c3).unwrap().parent, None);
    }

    #[test]
    fn close_tab_prefers_related_siblings_then_parent_then_fallback() {
        use crate::settings::CloseTabActivation;

        let mut state = BrowserState::default();
        let a = state.open_tab("https://a.example", true);
        let b = state.open_tab("https://b.example", false);
        let child1 = state.open_child_tab_after(Some(a), "https://c1.example", false);
        let child2 = state.open_child_tab_after(Some(a), "https://c2.example", true);
        // Strip is [a, child1, child2, b]; active is child2.
        // Closing child2 jumps to sibling child1 (not neighbor b).
        let after_c2 = state.close_tab(child2);
        assert_eq!(after_c2, Some(child1));

        // Closing child1 (last remaining child of a) returns to parent a (not neighbor b).
        let after_c1 = state.close_tab(child1);
        assert_eq!(after_c1, Some(a));

        // With `prefer_related = false`, fallback controls the target tab.
        let child3 = state.open_child_tab_after(Some(a), "https://c3.example", true);
        let next_right = state.close_tab_with_settings(
            child3,
            CloseTabPolicy {
                auto_load_unloaded: true,
                prefer_related: false,
                fallback: CloseTabActivation::Right,
            },
        );
        assert_eq!(next_right, Some(b));

        // Left fallback picks left neighbor.
        let c = state.open_tab("https://c.example", true);
        state.activate_tab(b);
        let next_left = state.close_tab_with_settings(
            b,
            CloseTabPolicy {
                auto_load_unloaded: true,
                prefer_related: false,
                fallback: CloseTabActivation::Left,
            },
        );
        assert_eq!(next_left, Some(a));

        // RecentlyUsed fallback returns to the most recently active tab.
        state.activate_tab(c);
        state.activate_tab(a);
        let d = state.open_tab("https://d.example", false);
        state.activate_tab(c);
        state.activate_tab(d);
        let next_mru = state.close_tab_with_settings(
            d,
            CloseTabPolicy {
                auto_load_unloaded: true,
                prefer_related: false,
                fallback: CloseTabActivation::RecentlyUsed,
            },
        );
        assert_eq!(next_mru, Some(c));
    }

    #[test]
    fn open_child_tab_immediately_after_inserts_right_after_anchor_and_returns_to_parent() {
        let mut state = BrowserState::default();
        let a = state.open_tab("https://site.example", true);
        let b = state.open_tab("https://other.example", false);
        let c1 = state.open_child_tab_after(Some(a), "https://child.example", false);

        // Even with existing child `c1`, inserting immediately after `a` places the new tab
        // right next to `a` (e.g. Site Settings opened from `a`'s popup) and preserves parent.
        let settings = state.open_child_tab_immediately_after(Some(a), "vetra://settings", true);
        let ids: Vec<TabId> = state.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![a, settings, c1, b]);
        assert_eq!(state.tab_mut(settings).unwrap().parent, Some(a));

        // When `a` has no other child tabs, closing `settings` returns directly to `a`.
        state.close_tab(c1);
        assert_eq!(state.close_tab(settings), Some(a));
    }

    #[test]
    fn pinning_and_unpinning_enforces_pinned_first_order_and_move_bounds() {
        let mut state = BrowserState::default();
        let a = state.open_tab("https://a.test", true);
        let b = state.open_tab("https://b.test", false);
        let c = state.open_tab("https://c.test", false);
        let d = state.open_tab("https://d.test", false);
        let ids = |s: &BrowserState| s.tabs.iter().map(|t| t.id).collect::<Vec<_>>();

        assert_eq!(state.pinned_tab_count(), 0);

        // Pin `c` -> moves to index 0 (start of strip).
        assert_eq!(state.set_tab_pinned(c, true), Some((2, 0)));
        assert_eq!(state.pinned_tab_count(), 1);
        assert!(state.tabs[0].pinned);
        assert_eq!(ids(&state), vec![c, a, b, d]);
        // Re-pinning an already-pinned tab is a no-op.
        assert_eq!(state.set_tab_pinned(c, true), None);

        // Pin `d` -> moves to end of pinned section (index 1).
        assert_eq!(state.set_tab_pinned(d, true), Some((3, 1)));
        assert_eq!(state.pinned_tab_count(), 2);
        assert_eq!(ids(&state), vec![c, d, a, b]);

        // Pinned tabs can reorder among themselves, but cannot move into unpinned section.
        assert_eq!(state.move_tab(c, 3), Some((0, 1)));
        assert_eq!(ids(&state), vec![d, c, a, b]);
        assert_eq!(state.move_tab(c, 3), None);

        // Unpinned tabs can reorder among themselves, but cannot move into pinned section.
        assert_eq!(state.move_tab(b, 0), Some((3, 2)));
        assert_eq!(ids(&state), vec![d, c, b, a]);
        assert_eq!(state.move_tab(b, 0), None);

        // Unpin `d` (index 0) -> moves to index 1 (start of unpinned section, after `c`).
        assert_eq!(state.set_tab_pinned(d, false), Some((0, 1)));
        assert_eq!(state.pinned_tab_count(), 1);
        assert!(!state.tabs[1].pinned);
        assert_eq!(ids(&state), vec![c, d, b, a]);

        // Toggle pin on `c` unpins it in place (index 0 -> index 0).
        assert_eq!(state.toggle_tab_pinned(c), Some((false, 0, 0)));
        assert_eq!(state.pinned_tab_count(), 0);
        assert_eq!(ids(&state), vec![c, d, b, a]);
    }

    #[test]
    fn opening_and_duplicating_from_pinned_tab_inserts_into_unpinned_section() {
        let mut state = BrowserState::default();
        let p1 = state.open_tab("https://p1.test", true);
        let p2 = state.open_tab("https://p2.test", false);
        let u1 = state.open_tab("https://u1.test", false);
        state.set_tab_pinned(p1, true);
        state.set_tab_pinned(p2, true);
        let ids = |s: &BrowserState| s.tabs.iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&state), vec![p1, p2, u1]);

        // Opening before/after a pinned tab clamps to the start of the unpinned section.
        let before = state.open_tab_before(Some(p1), "https://before.test", false);
        assert_eq!(ids(&state), vec![p1, p2, before, u1]);
        assert!(!state.tab_mut(before).unwrap().pinned);

        let after = state.open_tab_after(Some(p1), "https://after.test", false);
        assert_eq!(ids(&state), vec![p1, p2, after, before, u1]);

        // Child tabs opened from `p1` stay in click order right after the pinned section.
        let c1 = state.open_child_tab_after(Some(p1), "https://c1.test", false);
        let c2 = state.open_child_tab_after(Some(p1), "https://c2.test", false);
        assert_eq!(ids(&state), vec![p1, p2, c1, c2, after, before, u1]);

        // Duplicating a pinned tab creates an unpinned copy at the start of the unpinned section.
        let dup = state.duplicate_tab(p1, false).expect("duplicate p1");
        assert!(!state.tab_mut(dup).unwrap().pinned);
        assert_eq!(ids(&state), vec![p1, p2, dup, c1, c2, after, before, u1]);
    }

    #[test]
    fn bulk_close_skips_pinned_and_reopen_restores_pinned_at_original_index() {
        let mut state = BrowserState::default();
        let p1 = state.open_tab("https://p1.test", true);
        let p2 = state.open_tab("https://p2.test", false);
        let p3 = state.open_tab("https://p3.test", false);
        let u1 = state.open_tab("https://u1.test", false);
        let u2 = state.open_tab("https://u2.test", false);
        state.set_tab_pinned(p1, true);
        state.set_tab_pinned(p2, true);
        state.set_tab_pinned(p3, true);
        let ids = |s: &BrowserState| s.tabs.iter().map(|t| t.id).collect::<Vec<_>>();

        // Close tabs to the right of `p1` only closes unpinned tabs (`u1`, `u2`).
        let closed_right = state.close_tabs_to_right(p1, true);
        assert_eq!(closed_right, vec![u1, u2]);
        assert_eq!(ids(&state), vec![p1, p2, p3]);

        // Re-add unpinned tabs and test `close_other_tabs` keeping `u3`: pinned tabs survive.
        let u3 = state.open_tab("https://u3.test", false);
        let u4 = state.open_tab("https://u4.test", false);
        let closed_others = state.close_other_tabs(u3, true);
        assert_eq!(closed_others, vec![u4]);
        assert_eq!(ids(&state), vec![p1, p2, p3, u3]);

        // Closing a pinned tab (`p2` at index 1) and reopening restores it pinned at index 1.
        state.close_tab(p2);
        assert_eq!(ids(&state), vec![p1, p3, u3]);
        assert_eq!(state.pinned_tab_count(), 2);

        let reopened = state.reopen_closed_tab(true).expect("reopen p2");
        assert_eq!(state.pinned_tab_count(), 3);
        assert_eq!(state.tabs[1].id, reopened);
        assert!(state.tabs[1].pinned);
        assert_eq!(state.tabs[1].url, "https://p2.test");
    }

    #[test]
    fn pinned_tabs_default_to_icon_only_toggle_title_reset_on_unpin_and_reopen_preserves_flag() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://a.test", true);
        let t2 = state.open_tab("https://b.test", false);

        // Unpinned tabs ignore pinned_show_title toggles.
        assert_eq!(state.toggle_tab_pinned_show_title(t1), None);
        assert!(!state.tab_mut(t1).unwrap().is_pinned_icon_only());

        // Pinning defaults to icon-only (`pinned_show_title == false`).
        state.set_tab_pinned(t1, true);
        assert!(state.tab_mut(t1).unwrap().is_pinned_icon_only());
        assert!(!state.tab_mut(t1).unwrap().pinned_show_title);

        // Toggle title on and verify `is_pinned_icon_only()` flips.
        assert_eq!(state.toggle_tab_pinned_show_title(t1), Some(true));
        assert!(state.tab_mut(t1).unwrap().pinned_show_title);
        assert!(!state.tab_mut(t1).unwrap().is_pinned_icon_only());

        // Closing and reopening preserves `pinned_show_title = true`.
        state.close_tab(t1);
        let reopened = state.reopen_closed_tab(true).expect("reopen pinned tab");
        assert!(state.tab_mut(reopened).unwrap().pinned);
        assert!(state.tab_mut(reopened).unwrap().pinned_show_title);
        assert!(!state.tab_mut(reopened).unwrap().is_pinned_icon_only());

        // Unpinning and re-pinning resets back to icon-only default.
        state.set_tab_pinned(reopened, false);
        assert!(!state.tab_mut(reopened).unwrap().pinned_show_title);
        state.set_tab_pinned(reopened, true);
        assert!(state.tab_mut(reopened).unwrap().is_pinned_icon_only());

        // Duplicating a pinned tab with title creates an unpinned tab with default flag.
        assert_eq!(state.toggle_tab_pinned_show_title(reopened), Some(true));
        let dup = state.duplicate_tab(reopened, false).expect("duplicate");
        assert!(!state.tab_mut(dup).unwrap().pinned);
        assert!(!state.tab_mut(dup).unwrap().pinned_show_title);
        assert!(state.tab_mut(t2).is_some());
    }
}
