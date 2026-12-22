use crate::i18n::Language;
use crate::session::SavedSession;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GroupId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InternalPage {
    NewTab,
    Settings,
    About,
    Credits,
}

impl InternalPage {
    pub fn parse(url: &str) -> Option<Self> {
        let trimmed = url.trim().trim_end_matches('/');
        if trimmed.eq_ignore_ascii_case("vetra://newtab") {
            Some(Self::NewTab)
        } else if trimmed.eq_ignore_ascii_case("vetra://settings") {
            Some(Self::Settings)
        } else if trimmed.eq_ignore_ascii_case("vetra://about") {
            Some(Self::About)
        } else if trimmed.eq_ignore_ascii_case("vetra://credits")
            || trimmed.eq_ignore_ascii_case("vetra://licenses")
        {
            Some(Self::Credits)
        } else {
            None
        }
    }

    pub const fn url(self) -> &'static str {
        match self {
            Self::NewTab => "vetra://newtab",
            Self::Settings => "vetra://settings",
            Self::About => "vetra://about",
            Self::Credits => "vetra://credits",
        }
    }

    pub const fn title(self) -> &'static str {
        self.title_in(Language::English)
    }

    pub const fn title_in(self, language: Language) -> &'static str {
        match self {
            Self::NewTab => language.strings().new_tab,
            Self::Settings => language.strings().settings_title,
            Self::About => language.strings().menu_about,
            Self::Credits => language.strings().credits_tab_title,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TabLifecycle {
    /// Currently visible and active in the viewport.
    Active,
    /// Loaded in memory in the web engine, but not currently visible.
    Loaded,
    /// Completely unloaded from the web engine; only metadata and cached favicon are retained.
    Unloaded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub lifecycle: TabLifecycle,
    pub pinned: bool,
    pub parent: Option<TabId>,
    pub group: Option<GroupId>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_loading: bool,
    #[serde(skip)]
    pub favicon_png: Option<Arc<[u8]>>,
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
            (page.url().to_string(), page.title_in(language).to_string())
        } else {
            let title = if raw_url.is_empty() {
                language.strings().new_tab.to_string()
            } else {
                raw_url.clone()
            };
            (raw_url, title)
        };
        Self {
            id,
            title,
            url,
            lifecycle: TabLifecycle::Unloaded,
            pinned: false,
            parent: None,
            group: None,
            can_go_back: false,
            can_go_forward: false,
            is_loading: false,
            favicon_png: None,
            last_active_at: Instant::now(),
        }
    }

    pub fn internal_page(&self) -> Option<InternalPage> {
        InternalPage::parse(&self.url)
    }

    pub fn is_internal(&self) -> bool {
        self.internal_page().is_some()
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabGroup {
    pub id: GroupId,
    pub name: String,
    pub collapsed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PanelId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnloadPolicy {
    /// Whether automatic LRU (`max_live_tabs`) and idle (`idle_unload_after`) tab
    /// unloading are active. Manual triggers (`unload_all_inactive`) remain available.
    pub enabled: bool,
    /// Maximum number of simultaneously live (Active + Loaded) tabs when `enabled` is `true`.
    /// Any extra inactive tabs are unloaded in LRU order.
    pub max_live_tabs: usize,
    /// Inactive tabs older than this duration are eligible for automatic unload when `enabled` is `true`.
    pub idle_unload_after: Duration,
    /// Never unload pinned tabs.
    pub protect_pinned: bool,
}

impl Default for UnloadPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            max_live_tabs: 4,
            idle_unload_after: Duration::from_secs(5 * 60),
            protect_pinned: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrowserState {
    next_tab_id: u64,
    tab_id_allocator: Option<Arc<AtomicU64>>,
    next_group_id: u64,
    pub tabs: Vec<Tab>,
    pub groups: HashMap<GroupId, TabGroup>,
    pub active_tab: Option<TabId>,
    pub unload_policy: UnloadPolicy,
    pub hidden_panels: HashSet<String>,
    pub language: Language,
}

impl Default for BrowserState {
    fn default() -> Self {
        Self::new(UnloadPolicy::default())
    }
}

impl BrowserState {
    pub fn new(unload_policy: UnloadPolicy) -> Self {
        Self {
            next_tab_id: 1,
            tab_id_allocator: None,
            next_group_id: 1,
            tabs: Vec::new(),
            groups: HashMap::new(),
            active_tab: None,
            unload_policy,
            hidden_panels: HashSet::new(),
            language: Language::default(),
        }
    }

    pub fn with_tab_id_allocator(
        unload_policy: UnloadPolicy,
        allocator: Arc<AtomicU64>,
    ) -> Self {
        Self {
            tab_id_allocator: Some(allocator),
            ..Self::new(unload_policy)
        }
    }

    fn alloc_tab_id(&mut self) -> TabId {
        if let Some(ref allocator) = self.tab_id_allocator {
            TabId(allocator.fetch_add(1, Ordering::Relaxed))
        } else {
            let id = TabId(self.next_tab_id);
            self.next_tab_id += 1;
            id
        }
    }

    pub fn open_tab(&mut self, url: impl Into<String>, activate: bool) -> TabId {
        self.open_tab_after(None, url, activate)
    }

    pub fn open_tab_after(
        &mut self,
        after_id: Option<TabId>,
        url: impl Into<String>,
        activate: bool,
    ) -> TabId {
        let id = self.alloc_tab_id();
        let mut tab = Tab::new_localized(id, url, self.language);
        if activate {
            tab.lifecycle = TabLifecycle::Active;
            tab.last_active_at = Instant::now();
        } else if tab.is_internal() {
            tab.lifecycle = TabLifecycle::Loaded;
        } else {
            tab.lifecycle = TabLifecycle::Unloaded;
        }
        if let Some(anchor) = after_id
            && let Some(idx) = self.tabs.iter().position(|t| t.id == anchor)
        {
            self.tabs.insert(idx + 1, tab);
        } else {
            self.tabs.push(tab);
        }
        if activate {
            self.activate_tab(id);
        }
        id
    }

    pub fn duplicate_tab(&mut self, id: TabId, activate: bool) -> Option<TabId> {
        let idx = self.tabs.iter().position(|t| t.id == id)?;
        let (url, title, favicon_png, group, is_internal) = {
            let src = &self.tabs[idx];
            (
                src.url.clone(),
                src.title.clone(),
                src.favicon_png.clone(),
                src.group,
                src.is_internal(),
            )
        };
        let new_id = self.alloc_tab_id();
        let mut dup = Tab::new_localized(new_id, url, self.language);
        if !is_internal && !title.is_empty() {
            dup.title = title;
        }
        dup.favicon_png = favicon_png;
        dup.group = group;
        dup.parent = Some(id);
        if activate {
            dup.lifecycle = TabLifecycle::Active;
            dup.last_active_at = Instant::now();
        } else if is_internal {
            dup.lifecycle = TabLifecycle::Loaded;
        } else {
            dup.lifecycle = TabLifecycle::Unloaded;
        }
        self.tabs.insert(idx + 1, dup);
        if activate {
            self.activate_tab(new_id);
        }
        Some(new_id)
    }

    pub fn create_group(&mut self, name: impl Into<String>) -> GroupId {
        let id = GroupId(self.next_group_id);
        self.next_group_id += 1;
        self.groups.insert(
            id,
            TabGroup {
                id,
                name: name.into(),
                collapsed: false,
            },
        );
        id
    }

    /// Activates a tab and returns the list of tab IDs that must be unloaded
    /// immediately to satisfy `unload_policy.max_live_tabs`.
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
        for tab in &mut self.tabs {
            if tab.id == id {
                tab.last_active_at = now;
                if tab.is_internal()
                    || tab.lifecycle != TabLifecycle::Unloaded
                    || auto_load_unloaded
                {
                    tab.lifecycle = TabLifecycle::Active;
                }
            } else if tab.lifecycle == TabLifecycle::Active {
                tab.lifecycle = TabLifecycle::Loaded;
                tab.last_active_at = now;
            }
        }
        self.active_tab = Some(id);
        self.enforce_live_limit()
    }

    /// Explicitly transitions the currently selected `active_tab` to `TabLifecycle::Active`
    /// (for example, when clicking "Load" on an unloaded tab placeholder).
    pub fn load_active_tab(&mut self) -> Option<(TabId, Vec<TabId>)> {
        let active_id = self.active_tab?;
        let evicted = self.load_tab_in_place(active_id)?;
        Some((active_id, evicted))
    }

    /// Transitions a web tab from `Unloaded` to `Active` (if currently selected) or `Loaded`
    /// (if in the background), enforcing `max_live_tabs`.
    pub fn load_tab_in_place(&mut self, id: TabId) -> Option<Vec<TabId>> {
        let is_selected = self.active_tab == Some(id);
        let tab = self.tabs.iter_mut().find(|t| t.id == id)?;
        if tab.is_internal() {
            return None;
        }
        tab.last_active_at = Instant::now();
        tab.lifecycle = if is_selected {
            TabLifecycle::Active
        } else {
            TabLifecycle::Loaded
        };
        Some(self.enforce_live_limit())
    }

    /// Manually unloads a single web tab (whether background `Loaded` or currently `Active`),
    /// returning `true` if its lifecycle changed to `Unloaded`.
    pub fn unload_tab(&mut self, id: TabId) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if tab.is_internal() || tab.lifecycle == TabLifecycle::Unloaded {
            return false;
        }
        tab.lifecycle = TabLifecycle::Unloaded;
        tab.is_loading = false;
        true
    }

    pub fn can_unload_other_tabs(&self, keep_id: TabId) -> bool {
        let protect_pinned = self.unload_policy.protect_pinned;
        self.tabs.iter().any(|tab| {
            tab.id != keep_id
                && !tab.is_internal()
                && !(protect_pinned && tab.pinned)
                && tab.lifecycle != TabLifecycle::Unloaded
        })
    }

    /// Unloads all loaded/active web tabs other than `keep_id`.
    pub fn unload_other_tabs(&mut self, keep_id: TabId) -> Vec<TabId> {
        let protect_pinned = self.unload_policy.protect_pinned;
        let mut unloaded = Vec::new();
        for tab in &mut self.tabs {
            if tab.id == keep_id || tab.is_internal() {
                continue;
            }
            if protect_pinned && tab.pinned {
                continue;
            }
            if tab.lifecycle != TabLifecycle::Unloaded {
                tab.lifecycle = TabLifecycle::Unloaded;
                tab.is_loading = false;
                unloaded.push(tab.id);
            }
        }
        unloaded
    }

    pub fn close_tab(&mut self, id: TabId) -> Option<TabId> {
        self.close_tab_with_policy(id, true)
    }

    pub fn close_tab_with_policy(&mut self, id: TabId, auto_load_unloaded: bool) -> Option<TabId> {
        let idx = self.tabs.iter().position(|t| t.id == id)?;
        self.tabs.remove(idx);
        if self.active_tab == Some(id) {
            let next = if self.tabs.is_empty() {
                None
            } else {
                let next_idx = idx.min(self.tabs.len() - 1);
                Some(self.tabs[next_idx].id)
            };
            self.active_tab = next;
            if let Some(next_id) = next {
                self.activate_tab_with_policy(next_id, auto_load_unloaded);
            }
        }
        self.active_tab
    }

    pub fn close_other_tabs(&mut self, keep_id: TabId, auto_load_unloaded: bool) -> Vec<TabId> {
        if !self.tabs.iter().any(|t| t.id == keep_id) {
            return Vec::new();
        }
        let closed: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|t| t.id != keep_id)
            .map(|t| t.id)
            .collect();
        if closed.is_empty() {
            return closed;
        }
        self.tabs.retain(|t| t.id == keep_id);
        if self.active_tab != Some(keep_id) {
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
        let closed: Vec<TabId> = self.tabs.drain((idx + 1)..).map(|t| t.id).collect();
        if self
            .active_tab
            .is_some_and(|active| closed.contains(&active))
        {
            self.activate_tab_with_policy(id, auto_load_unloaded);
        }
        closed
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        let id = self.active_tab?;
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Moves the tab with `id` to `to_index` (clamped to the valid range).
    /// Returns `Some((from_index, final_index))` if the tab order changed.
    pub fn move_tab(&mut self, id: TabId, to_index: usize) -> Option<(usize, usize)> {
        if self.tabs.len() <= 1 {
            return None;
        }
        let from_idx = self.tabs.iter().position(|t| t.id == id)?;
        let clamped_to = to_index.min(self.tabs.len() - 1);
        if from_idx == clamped_to {
            return None;
        }
        let tab = self.tabs.remove(from_idx);
        self.tabs.insert(clamped_to, tab);
        Some((from_idx, clamped_to))
    }

    /// Enforces `max_live_tabs` by unloading least-recently-active tabs when `unload_policy.enabled` is `true`.
    /// Returns IDs of tabs transitioned to `Unloaded`.
    pub fn enforce_live_limit(&mut self) -> Vec<TabId> {
        if !self.unload_policy.enabled {
            return Vec::new();
        }
        let limit = self.unload_policy.max_live_tabs.max(1);
        let mut live_candidates: Vec<(TabId, Instant)> = self
            .tabs
            .iter()
            .filter(|t| {
                !t.is_internal()
                    && matches!(t.lifecycle, TabLifecycle::Active | TabLifecycle::Loaded)
            })
            .map(|t| (t.id, t.last_active_at))
            .collect();

        if live_candidates.len() <= limit {
            return Vec::new();
        }

        // Oldest first, skipping active and (optionally) pinned tabs.
        live_candidates.sort_by_key(|(_, ts)| *ts);
        let excess = live_candidates.len() - limit;
        let mut unloaded = Vec::new();

        for (id, _) in live_candidates {
            if unloaded.len() >= excess {
                break;
            }
            if Some(id) == self.active_tab {
                continue;
            }
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                if self.unload_policy.protect_pinned && tab.pinned {
                    continue;
                }
                tab.lifecycle = TabLifecycle::Unloaded;
                tab.is_loading = false;
                unloaded.push(id);
            }
        }
        unloaded
    }

    /// Unloads all inactive tabs immediately (manual trigger or memory pressure).
    pub fn unload_all_inactive(&mut self) -> Vec<TabId> {
        let active = self.active_tab;
        let protect_pinned = self.unload_policy.protect_pinned;
        let mut unloaded = Vec::new();
        for tab in &mut self.tabs {
            if Some(tab.id) == active || tab.is_internal() {
                continue;
            }
            if protect_pinned && tab.pinned {
                continue;
            }
            if tab.lifecycle != TabLifecycle::Unloaded {
                tab.lifecycle = TabLifecycle::Unloaded;
                tab.is_loading = false;
                unloaded.push(tab.id);
            }
        }
        unloaded
    }

    /// Unloads inactive tabs that have been idle longer than `idle_unload_after` when `unload_policy.enabled` is `true`.
    pub fn sweep_idle_tabs(&mut self, now: Instant) -> Vec<TabId> {
        if !self.unload_policy.enabled {
            return Vec::new();
        }
        let active = self.active_tab;
        let protect_pinned = self.unload_policy.protect_pinned;
        let timeout = self.unload_policy.idle_unload_after;
        let mut unloaded = Vec::new();

        for tab in &mut self.tabs {
            if Some(tab.id) == active
                || tab.is_internal()
                || tab.lifecycle == TabLifecycle::Unloaded
            {
                continue;
            }
            if protect_pinned && tab.pinned {
                continue;
            }
            if now.saturating_duration_since(tab.last_active_at) >= timeout {
                tab.lifecycle = TabLifecycle::Unloaded;
                tab.is_loading = false;
                unloaded.push(tab.id);
            }
        }
        unloaded
    }

    pub fn set_panel_visible(&mut self, panel: &str, visible: bool) {
        if visible {
            self.hidden_panels.remove(panel);
        } else {
            self.hidden_panels.insert(panel.to_string());
        }
    }

    pub fn is_panel_visible(&self, panel: &str) -> bool {
        !self.hidden_panels.contains(panel)
    }

    pub fn set_language(&mut self, language: Language) {
        self.language = language;
        for tab in &mut self.tabs {
            if let Some(page) = tab.internal_page() {
                tab.title = page.title_in(language).to_string();
            } else if tab.url.is_empty()
                && Language::ALL
                    .iter()
                    .any(|l| tab.title == l.strings().new_tab)
            {
                tab.title = language.strings().new_tab.to_string();
            }
        }
    }

    pub fn live_tab_count(&self) -> usize {
        self.tabs
            .iter()
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .count()
    }

    pub fn adjacent_tab_id(&self, step: isize) -> Option<TabId> {
        if self.tabs.len() <= 1 || step == 0 {
            return None;
        }
        let cur_idx = self
            .active_tab
            .and_then(|active| self.tabs.iter().position(|t| t.id == active))
            .unwrap_or(0);
        let next_idx = (cur_idx as isize + step).rem_euclid(self.tabs.len() as isize) as usize;
        let candidate = self.tabs[next_idx].id;
        (Some(candidate) != self.active_tab).then_some(candidate)
    }

    pub fn tab_id_for_position(&self, zero_based_or_last: Option<usize>) -> Option<TabId> {
        match zero_based_or_last {
            Some(idx) => self.tabs.get(idx).map(|t| t.id),
            None => self.tabs.last().map(|t| t.id),
        }
    }

    pub fn restore_session(&mut self, session: &SavedSession) -> bool {
        if session.tabs.is_empty() {
            return false;
        }
        self.tabs.clear();
        self.active_tab = None;

        let target_idx = session.active_index.min(session.tabs.len() - 1);
        let mut target_id = None;

        for (idx, saved) in session.tabs.iter().enumerate() {
            let id = self.alloc_tab_id();
            let mut tab = Tab::new_localized(id, saved.url.clone(), self.language);
            tab.pinned = saved.pinned;
            if tab.internal_page().is_none() {
                let is_blank_default = tab.url.is_empty()
                    && (saved.title.is_empty()
                        || Language::ALL
                            .iter()
                            .any(|l| saved.title == l.strings().new_tab));
                if !is_blank_default && !saved.title.is_empty() {
                    tab.title = saved.title.clone();
                }
            }
            tab.lifecycle = if tab.is_internal() {
                TabLifecycle::Loaded
            } else {
                TabLifecycle::Unloaded
            };
            if idx == target_idx {
                target_id = Some(id);
            }
            self.tabs.push(tab);
        }

        if let Some(active_id) = target_id {
            self.activate_tab(active_id);
        }
        true
    }
}

pub fn normalize_url(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "about:blank".to_string();
    }
    if let Some(page) = InternalPage::parse(trimmed) {
        return page.url().to_string();
    }
    if trimmed.contains("://") || trimmed.starts_with("about:") || trimmed.starts_with("data:") {
        return trimmed.to_string();
    }
    if !trimmed.contains(' ') && trimmed.contains('.') {
        return format!("https://{trimmed}");
    }
    let encoded = trimmed.replace(' ', "+");
    format!("https://duckduckgo.com/?q={encoded}")
}

/// Extracts a normalized `scheme://authority` key for `http://` and `https://` URLs so
/// same-site SPA / fragment navigations preserve the tab's favicon while cross-origin
/// or internal (`vetra://`, `about:`, `data:`) navigations clear stale favicons.
pub fn url_origin_key(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let (scheme, rest) = trimmed.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest[..authority_end].trim();
    if authority.is_empty() {
        return None;
    }
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if host_port.is_empty() {
        return None;
    }
    Some(format!(
        "{}://{}",
        scheme.to_ascii_lowercase(),
        host_port.to_ascii_lowercase()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_keeps_tabs_loaded_across_tab_count_and_idle_sweeps_while_preserving_manual_unload()
     {
        let mut state = BrowserState::default();
        assert!(!state.unload_policy.enabled);

        let mut opened = Vec::new();
        for idx in 0..6 {
            opened.push(state.open_tab(format!("https://tab-{idx}.test"), true));
        }

        assert_eq!(state.live_tab_count(), 6);
        for &id in &opened[..5] {
            assert_eq!(state.tab_mut(id).unwrap().lifecycle, TabLifecycle::Loaded);
        }
        assert_eq!(
            state.tab_mut(opened[5]).unwrap().lifecycle,
            TabLifecycle::Active
        );

        let swept = state.sweep_idle_tabs(Instant::now() + Duration::from_secs(60 * 60));
        assert!(swept.is_empty());
        assert_eq!(state.live_tab_count(), 6);

        // Manual/scripted unload mechanism remains operational.
        let unloaded = state.unload_all_inactive();
        assert_eq!(unloaded.len(), 5);
        assert_eq!(state.live_tab_count(), 1);
    }

    #[test]
    fn enforces_max_live_tabs_lru() {
        let mut state = BrowserState::new(UnloadPolicy {
            enabled: true,
            max_live_tabs: 2,
            idle_unload_after: Duration::from_secs(60),
            protect_pinned: true,
        });

        let t1 = state.open_tab("https://a.test", true);
        let t2 = state.open_tab("https://b.test", true);
        let t3 = state.open_tab("https://c.test", true);

        assert_eq!(state.active_tab, Some(t3));
        assert_eq!(state.live_tab_count(), 2);
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Loaded);
        assert_eq!(state.tab_mut(t3).unwrap().lifecycle, TabLifecycle::Active);

        let swept = state.sweep_idle_tabs(Instant::now() + Duration::from_secs(61));
        assert_eq!(swept, vec![t2]);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(state.live_tab_count(), 1);
    }

    #[test]
    fn unload_all_inactive_respects_pinned() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://pinned.test", true);
        state.tab_mut(t1).unwrap().pinned = true;
        let t2 = state.open_tab("https://normal.test", true);
        let t3 = state.open_tab("https://active.test", true);

        let unloaded = state.unload_all_inactive();
        assert_eq!(unloaded, vec![t2]);
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Loaded);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(state.tab_mut(t3).unwrap().lifecycle, TabLifecycle::Active);
    }

    #[test]
    fn normalizes_urls_and_queries() {
        assert_eq!(normalize_url("example.com"), "https://example.com");
        assert_eq!(
            normalize_url("http://localhost:8080"),
            "http://localhost:8080"
        );
        assert_eq!(
            normalize_url("rust gpui browser"),
            "https://duckduckgo.com/?q=rust+gpui+browser"
        );
        assert_eq!(normalize_url("VETRA://NewTab/"), "vetra://newtab");
        assert_eq!(normalize_url("VETRA://Settings/"), "vetra://settings");
        assert_eq!(normalize_url("vetra://about"), "vetra://about");
        assert_eq!(normalize_url("VETRA://Credits/"), "vetra://credits");
        assert_eq!(normalize_url("VETRA://Licenses/"), "vetra://credits");
    }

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
            max_live_tabs: 1,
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
            max_live_tabs: 1,
            idle_unload_after: Duration::from_secs(0),
            protect_pinned: true,
        });
        let credits = state.open_tab("vetra://licenses/", true);
        let web = state.open_tab("https://example.com", true);

        assert_eq!(state.tab_mut(credits).unwrap().url, "vetra://credits");
        assert_eq!(state.tab_mut(credits).unwrap().title, "Licenses");
        assert_eq!(state.live_tab_count(), 1);

        let unloaded = state.unload_all_inactive();
        assert!(unloaded.is_empty());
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
            max_live_tabs: 2,
            idle_unload_after: Duration::from_secs(0),
            protect_pinned: true,
        });

        let web1 = state.open_tab("https://a.test", true);
        let settings = state.open_tab(InternalPage::Settings.url(), true);
        let about = state.open_tab(InternalPage::About.url(), true);
        let web2 = state.open_tab("https://b.test", true);

        assert_eq!(state.tab_mut(settings).unwrap().title, "Settings");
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

        let swept = state.sweep_idle_tabs(Instant::now() + Duration::from_secs(60));
        assert!(swept.is_empty());
    }

    #[test]
    fn set_language_retitles_open_internal_and_blank_tabs_without_touching_web_tabs() {
        let mut state = BrowserState::default();
        let blank = state.open_tab("", true);
        let settings = state.open_tab(InternalPage::Settings.url(), true);
        let about = state.open_tab(InternalPage::About.url(), true);
        let web = state.open_tab("https://example.com", true);
        state.tab_mut(web).unwrap().title = "Example Domain".to_string();

        assert_eq!(state.tab_mut(blank).unwrap().title, "New Tab");
        assert_eq!(state.tab_mut(settings).unwrap().title, "Settings");
        assert_eq!(state.tab_mut(about).unwrap().title, "About");

        state.set_language(Language::Russian);
        assert_eq!(state.tab_mut(blank).unwrap().title, "Новая вкладка");
        assert_eq!(state.tab_mut(settings).unwrap().title, "Настройки");
        assert_eq!(state.tab_mut(about).unwrap().title, "О программе");
        assert_eq!(state.tab_mut(web).unwrap().title, "Example Domain");

        let blank_ru = state.open_tab("", true);
        assert_eq!(state.tab_mut(blank_ru).unwrap().title, "Новая вкладка");

        state.set_language(Language::English);
        assert_eq!(state.tab_mut(blank).unwrap().title, "New Tab");
        assert_eq!(state.tab_mut(blank_ru).unwrap().title, "New Tab");
        assert_eq!(state.tab_mut(settings).unwrap().title, "Settings");
        assert_eq!(state.tab_mut(about).unwrap().title, "About");
        assert_eq!(state.tab_mut(web).unwrap().title, "Example Domain");
    }

    #[test]
    fn retains_favicon_across_same_origin_and_unload_but_clears_on_cross_origin() {
        let mut state = BrowserState::new(UnloadPolicy {
            enabled: true,
            max_live_tabs: 1,
            idle_unload_after: Duration::from_secs(60),
            protect_pinned: true,
        });
        let t1 = state.open_tab("https://github.com/rust-lang/rust", true);
        let sample_png: Arc<[u8]> = Arc::from([0x89, b'P', b'N', b'G'].as_slice());
        state.tab_mut(t1).unwrap().favicon_png = Some(sample_png.clone());

        // Same-origin SPA/path/hash navigation preserves favicon.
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

        // Unloading tab retains cached favicon for inactive tab strip.
        let _t2 = state.open_tab("https://example.org", true);
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(
            state.tab_mut(t1).unwrap().favicon_png.as_deref(),
            Some(sample_png.as_ref())
        );

        // Navigating to a different origin or internal page clears stale favicon.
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
    fn restore_session_preserves_order_titles_pinned_and_keeps_inactive_web_tabs_unloaded() {
        use crate::session::{SavedSession, SavedTab};

        let mut empty_state = BrowserState::default();
        assert!(!empty_state.restore_session(&SavedSession::default()));
        assert!(empty_state.tabs.is_empty());

        let saved = SavedSession {
            active_index: 1,
            window: None,
            additional_windows: Vec::new(),
            tabs: vec![
                SavedTab {
                    url: "https://rust-lang.org".to_string(),
                    title: "Rust Programming Language".to_string(),
                    pinned: true,
                },
                SavedTab {
                    url: "https://docs.rs/gpui".to_string(),
                    title: "gpui - Rust".to_string(),
                    pinned: false,
                },
                SavedTab {
                    url: "vetra://settings".to_string(),
                    title: "Settings".to_string(),
                    pinned: false,
                },
            ],
        };

        let mut state = BrowserState::default();
        state.set_language(Language::Russian);
        assert!(state.restore_session(&saved));
        assert_eq!(state.tabs.len(), 3);

        assert_eq!(state.tabs[0].url, "https://rust-lang.org");
        assert_eq!(state.tabs[0].title, "Rust Programming Language");
        assert!(state.tabs[0].pinned);
        assert_eq!(state.tabs[0].lifecycle, TabLifecycle::Unloaded);

        assert_eq!(state.tabs[1].url, "https://docs.rs/gpui");
        assert_eq!(state.tabs[1].title, "gpui - Rust");
        assert!(!state.tabs[1].pinned);
        assert_eq!(state.tabs[1].lifecycle, TabLifecycle::Active);
        assert_eq!(state.active_tab, Some(state.tabs[1].id));

        assert_eq!(state.tabs[2].url, "vetra://settings");
        assert_eq!(state.tabs[2].title, "Настройки");
        assert_eq!(state.tabs[2].lifecycle, TabLifecycle::Loaded);

        assert_eq!(state.live_tab_count(), 1);
    }

    #[test]
    fn context_menu_open_after_duplicate_unload_and_close_operations_preserve_invariants() {
        use std::sync::Arc;

        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://one.example", true);
        let t2 = state.open_tab("https://two.example", false);
        state.activate_tab(t2);
        state.activate_tab(t1);
        state.tab_mut(t1).unwrap().title = "One Title".to_string();
        let icon: Arc<[u8]> = Arc::from([1_u8, 2, 3, 4]);
        state.tab_mut(t1).unwrap().favicon_png = Some(icon.clone());

        // 1. New tab to the right of t1 inserts at index 1 without jumping to the end.
        let t_mid = state.open_tab_after(Some(t1), "https://mid.example", true);
        assert_eq!(
            state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![t1, t_mid, t2]
        );
        assert_eq!(state.active_tab, Some(t_mid));

        // 2. Duplicate t1 inserts right after t1, copying URL, title, cached favicon, and parent.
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

        // 3. Unloading a single inactive tab works; unloading the active tab keeps it selected
        //    in `Unloaded` state for the placeholder screen; internal tabs refuse unloading.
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

        // 4. Unload other tabs from background tab `t2` unloads `t1` (and active tab if live),
        //    skipping internal tabs.
        state.activate_tab(t1);
        assert!(state.can_unload_other_tabs(t2));
        let unloaded_others = state.unload_other_tabs(t2);
        assert_eq!(unloaded_others, vec![t1]);
        assert_eq!(state.active_tab, Some(t1));
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Loaded);
        assert!(!state.can_unload_other_tabs(t2));

        // 5. Close tabs to the right of `t1_dup`: closes `t_mid`, `t2`, `t_settings`;
        //    active `t1` (left of `t1_dup`) stays untouched.
        let closed_right = state.close_tabs_to_right(t1_dup, false);
        assert_eq!(closed_right, vec![t_mid, t2, t_settings]);
        assert_eq!(
            state.tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![t1, t1_dup]
        );
        assert_eq!(state.active_tab, Some(t1));

        // 6. Close other tabs keeping `t1_dup` with `auto_load_unloaded = false`:
        //    closes `t1`, moves selection to `t1_dup` while keeping `t1_dup` unloaded!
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

        // Switching to unloaded t2 with auto_load = false selects t2 without loading it,
        // while demoting previously active t1 to Loaded.
        let evicted = state.activate_tab_with_policy(t2, false);
        assert!(evicted.is_empty());
        assert_eq!(state.active_tab, Some(t2));
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Loaded);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);

        // Closing t2 with auto_load = false selects neighbor t3 without waking t3!
        let next = state.close_tab_with_policy(t2, false);
        assert_eq!(next, Some(t3));
        assert_eq!(state.active_tab, Some(t3));
        assert_eq!(state.tab_mut(t3).unwrap().lifecycle, TabLifecycle::Unloaded);

        // Explicit load of active unloaded tab transitions t3 to Active.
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

        // Move right: t1 (0) -> 2
        assert_eq!(state.move_tab(t1, 2), Some((0, 2)));
        assert_eq!(ids(&state), vec![t2, t3, t1, t4]);
        assert_eq!(state.active_tab, Some(t1));

        // Move left: t4 (3) -> 0
        assert_eq!(state.move_tab(t4, 0), Some((3, 0)));
        assert_eq!(ids(&state), vec![t4, t2, t3, t1]);
        assert_eq!(state.active_tab, Some(t1));

        // Out-of-bounds target clamps to last index
        assert_eq!(state.move_tab(t4, 99), Some((0, 3)));
        assert_eq!(ids(&state), vec![t2, t3, t1, t4]);

        // No-op when already at target or unknown id
        assert_eq!(state.move_tab(t4, 3), None);
        assert_eq!(state.move_tab(TabId(999), 0), None);
    }
}
