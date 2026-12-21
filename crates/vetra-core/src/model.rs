use crate::i18n::Language;
use crate::session::SavedSession;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GroupId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InternalPage {
    Settings,
    About,
    Credits,
}

impl InternalPage {
    pub fn parse(url: &str) -> Option<Self> {
        let trimmed = url.trim().trim_end_matches('/');
        if trimmed.eq_ignore_ascii_case("vetra://settings") {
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
    /// Frozen (timers/JS throttled or suspended by engine).
    Frozen,
    /// Completely unloaded from the web engine; only metadata is retained.
    Discarded,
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
            lifecycle: TabLifecycle::Discarded,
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
pub struct DiscardPolicy {
    /// Whether automatic LRU (`max_live_tabs`) and idle (`idle_discard_after`) tab
    /// discarding are active. Manual triggers (`discard_all_inactive`) remain available.
    pub enabled: bool,
    /// Maximum number of simultaneously live (Active + Loaded) tabs when `enabled` is `true`.
    /// Any extra inactive tabs are discarded in LRU order.
    pub max_live_tabs: usize,
    /// Inactive tabs older than this duration are eligible for automatic discard when `enabled` is `true`.
    pub idle_discard_after: Duration,
    /// Never discard pinned tabs.
    pub protect_pinned: bool,
}

impl Default for DiscardPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            max_live_tabs: 4,
            idle_discard_after: Duration::from_secs(5 * 60),
            protect_pinned: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrowserState {
    next_tab_id: u64,
    next_group_id: u64,
    pub tabs: Vec<Tab>,
    pub groups: HashMap<GroupId, TabGroup>,
    pub active_tab: Option<TabId>,
    pub discard_policy: DiscardPolicy,
    pub hidden_panels: HashSet<String>,
    pub language: Language,
}

impl Default for BrowserState {
    fn default() -> Self {
        Self::new(DiscardPolicy::default())
    }
}

impl BrowserState {
    pub fn new(discard_policy: DiscardPolicy) -> Self {
        Self {
            next_tab_id: 1,
            next_group_id: 1,
            tabs: Vec::new(),
            groups: HashMap::new(),
            active_tab: None,
            discard_policy,
            hidden_panels: HashSet::new(),
            language: Language::default(),
        }
    }

    pub fn open_tab(&mut self, url: impl Into<String>, activate: bool) -> TabId {
        let id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        let mut tab = Tab::new_localized(id, url, self.language);
        if activate {
            tab.lifecycle = TabLifecycle::Active;
            tab.last_active_at = Instant::now();
        } else if tab.is_internal() {
            tab.lifecycle = TabLifecycle::Loaded;
        } else {
            tab.lifecycle = TabLifecycle::Discarded;
        }
        self.tabs.push(tab);
        if activate {
            self.activate_tab(id);
        }
        id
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

    /// Activates a tab and returns the list of tab IDs that must be discarded
    /// immediately to satisfy `discard_policy.max_live_tabs`.
    pub fn activate_tab(&mut self, id: TabId) -> Vec<TabId> {
        if !self.tabs.iter().any(|t| t.id == id) {
            return Vec::new();
        }
        let now = Instant::now();
        for tab in &mut self.tabs {
            if tab.id == id {
                tab.lifecycle = TabLifecycle::Active;
                tab.last_active_at = now;
            } else if tab.lifecycle == TabLifecycle::Active {
                tab.lifecycle = TabLifecycle::Loaded;
                tab.last_active_at = now;
            }
        }
        self.active_tab = Some(id);
        self.enforce_live_limit()
    }

    pub fn close_tab(&mut self, id: TabId) -> Option<TabId> {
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
                self.activate_tab(next_id);
            }
        }
        self.active_tab
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        let id = self.active_tab?;
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Enforces `max_live_tabs` by discarding least-recently-active tabs when `discard_policy.enabled` is `true`.
    /// Returns IDs of tabs transitioned to `Discarded`.
    pub fn enforce_live_limit(&mut self) -> Vec<TabId> {
        if !self.discard_policy.enabled {
            return Vec::new();
        }
        let limit = self.discard_policy.max_live_tabs.max(1);
        let mut live_candidates: Vec<(TabId, Instant)> = self
            .tabs
            .iter()
            .filter(|t| {
                !t.is_internal()
                    && matches!(
                        t.lifecycle,
                        TabLifecycle::Active | TabLifecycle::Loaded | TabLifecycle::Frozen
                    )
            })
            .map(|t| (t.id, t.last_active_at))
            .collect();

        if live_candidates.len() <= limit {
            return Vec::new();
        }

        // Oldest first, skipping active and (optionally) pinned tabs.
        live_candidates.sort_by_key(|(_, ts)| *ts);
        let excess = live_candidates.len() - limit;
        let mut discarded = Vec::new();

        for (id, _) in live_candidates {
            if discarded.len() >= excess {
                break;
            }
            if Some(id) == self.active_tab {
                continue;
            }
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                if self.discard_policy.protect_pinned && tab.pinned {
                    continue;
                }
                tab.lifecycle = TabLifecycle::Discarded;
                tab.is_loading = false;
                discarded.push(id);
            }
        }
        discarded
    }

    /// Discards all inactive tabs immediately (manual trigger or memory pressure).
    pub fn discard_all_inactive(&mut self) -> Vec<TabId> {
        let active = self.active_tab;
        let protect_pinned = self.discard_policy.protect_pinned;
        let mut discarded = Vec::new();
        for tab in &mut self.tabs {
            if Some(tab.id) == active || tab.is_internal() {
                continue;
            }
            if protect_pinned && tab.pinned {
                continue;
            }
            if tab.lifecycle != TabLifecycle::Discarded {
                tab.lifecycle = TabLifecycle::Discarded;
                tab.is_loading = false;
                discarded.push(tab.id);
            }
        }
        discarded
    }

    /// Discards inactive tabs that have been idle longer than `idle_discard_after` when `discard_policy.enabled` is `true`.
    pub fn sweep_idle_tabs(&mut self, now: Instant) -> Vec<TabId> {
        if !self.discard_policy.enabled {
            return Vec::new();
        }
        let active = self.active_tab;
        let protect_pinned = self.discard_policy.protect_pinned;
        let timeout = self.discard_policy.idle_discard_after;
        let mut discarded = Vec::new();

        for tab in &mut self.tabs {
            if Some(tab.id) == active
                || tab.is_internal()
                || tab.lifecycle == TabLifecycle::Discarded
            {
                continue;
            }
            if protect_pinned && tab.pinned {
                continue;
            }
            if now.saturating_duration_since(tab.last_active_at) >= timeout {
                tab.lifecycle = TabLifecycle::Discarded;
                tab.is_loading = false;
                discarded.push(tab.id);
            }
        }
        discarded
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
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Discarded)
            .count()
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
            let id = TabId(self.next_tab_id);
            self.next_tab_id += 1;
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
                TabLifecycle::Discarded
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
    fn default_policy_keeps_tabs_loaded_across_tab_count_and_idle_sweeps_while_preserving_manual_discard()
     {
        let mut state = BrowserState::default();
        assert!(!state.discard_policy.enabled);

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

        // Manual/scripted discard mechanism remains operational.
        let discarded = state.discard_all_inactive();
        assert_eq!(discarded.len(), 5);
        assert_eq!(state.live_tab_count(), 1);
    }

    #[test]
    fn enforces_max_live_tabs_lru() {
        let mut state = BrowserState::new(DiscardPolicy {
            enabled: true,
            max_live_tabs: 2,
            idle_discard_after: Duration::from_secs(60),
            protect_pinned: true,
        });

        let t1 = state.open_tab("https://a.test", true);
        let t2 = state.open_tab("https://b.test", true);
        let t3 = state.open_tab("https://c.test", true);

        assert_eq!(state.active_tab, Some(t3));
        assert_eq!(state.live_tab_count(), 2);
        assert_eq!(
            state.tab_mut(t1).unwrap().lifecycle,
            TabLifecycle::Discarded
        );
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Loaded);
        assert_eq!(state.tab_mut(t3).unwrap().lifecycle, TabLifecycle::Active);

        let swept = state.sweep_idle_tabs(Instant::now() + Duration::from_secs(61));
        assert_eq!(swept, vec![t2]);
        assert_eq!(
            state.tab_mut(t2).unwrap().lifecycle,
            TabLifecycle::Discarded
        );
        assert_eq!(state.live_tab_count(), 1);
    }

    #[test]
    fn discard_all_inactive_respects_pinned() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://pinned.test", true);
        state.tab_mut(t1).unwrap().pinned = true;
        let t2 = state.open_tab("https://normal.test", true);
        let t3 = state.open_tab("https://active.test", true);

        let discarded = state.discard_all_inactive();
        assert_eq!(discarded, vec![t2]);
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Loaded);
        assert_eq!(
            state.tab_mut(t2).unwrap().lifecycle,
            TabLifecycle::Discarded
        );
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
        assert_eq!(normalize_url("VETRA://Settings/"), "vetra://settings");
        assert_eq!(normalize_url("vetra://about"), "vetra://about");
        assert_eq!(normalize_url("VETRA://Credits/"), "vetra://credits");
        assert_eq!(normalize_url("VETRA://Licenses/"), "vetra://credits");
    }

    #[test]
    fn credits_internal_page_parses_aliases_retitles_on_language_switch_and_never_discards() {
        assert_eq!(
            InternalPage::parse("vetra://credits"),
            Some(InternalPage::Credits)
        );
        assert_eq!(
            InternalPage::parse("VETRA://Licenses/"),
            Some(InternalPage::Credits)
        );

        let mut state = BrowserState::new(DiscardPolicy {
            enabled: true,
            max_live_tabs: 1,
            idle_discard_after: Duration::from_secs(0),
            protect_pinned: true,
        });
        let credits = state.open_tab("vetra://licenses/", true);
        let web = state.open_tab("https://example.com", true);

        assert_eq!(state.tab_mut(credits).unwrap().url, "vetra://credits");
        assert_eq!(state.tab_mut(credits).unwrap().title, "Licenses");
        assert_eq!(state.live_tab_count(), 1);

        let discarded = state.discard_all_inactive();
        assert!(discarded.is_empty());
        assert_eq!(
            state.tab_mut(credits).unwrap().lifecycle,
            TabLifecycle::Loaded
        );
        assert_eq!(state.tab_mut(web).unwrap().lifecycle, TabLifecycle::Active);

        state.set_language(Language::Russian);
        assert_eq!(state.tab_mut(credits).unwrap().title, "Лицензии");
    }

    #[test]
    fn internal_tabs_default_to_english_titles_and_are_never_discarded() {
        let mut state = BrowserState::new(DiscardPolicy {
            enabled: true,
            max_live_tabs: 2,
            idle_discard_after: Duration::from_secs(0),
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

        let discarded = state.discard_all_inactive();
        assert_eq!(discarded, vec![web1]);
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
    fn retains_favicon_across_same_origin_and_discard_but_clears_on_cross_origin() {
        let mut state = BrowserState::new(DiscardPolicy {
            enabled: true,
            max_live_tabs: 1,
            idle_discard_after: Duration::from_secs(60),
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

        // Discarding tab (LRU or manual freeze) retains cached favicon for inactive tab strip.
        let _t2 = state.open_tab("https://example.org", true);
        assert_eq!(
            state.tab_mut(t1).unwrap().lifecycle,
            TabLifecycle::Discarded
        );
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
    fn restore_session_preserves_order_titles_pinned_and_keeps_inactive_web_tabs_discarded() {
        use crate::session::{SavedSession, SavedTab};

        let mut empty_state = BrowserState::default();
        assert!(!empty_state.restore_session(&SavedSession::default()));
        assert!(empty_state.tabs.is_empty());

        let saved = SavedSession {
            active_index: 1,
            window: None,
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
        assert_eq!(state.tabs[0].lifecycle, TabLifecycle::Discarded);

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
}
