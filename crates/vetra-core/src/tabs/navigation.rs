use super::{Tab, TabLifecycle};
use crate::i18n::Language;
use crate::url::InternalPage;
use serde::{Deserialize, Serialize};

pub const MAX_TAB_HISTORY_ENTRIES: usize = 50;

fn is_placeholder_engine_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabHistoryItem {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabUrlNavPlan {
    ShowInternal(InternalPage),
    LoadFreshWeb { url: String },
    NavigateLiveWeb { url: String, same_url: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabHistoryDeltaPlan {
    ShowInternal(InternalPage),
    LoadFreshWeb { url: String },
    EngineDelta(isize),
    MaterializeInLiveEngine { url: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabEngineNavBridge {
    engine_to_tab: Vec<usize>,
    current_engine_idx: usize,
    pending_bind_tab_idx: Option<usize>,
}

impl Tab {
    pub fn sync_nav_flags(&mut self) {
        if self.nav_entries.is_empty() {
            self.nav_index = 0;
            self.can_go_back = false;
            self.can_go_forward = false;
        } else {
            self.nav_index = self.nav_index.min(self.nav_entries.len() - 1);
            self.can_go_back = self.nav_index > 0;
            self.can_go_forward = self.nav_index + 1 < self.nav_entries.len();
        }
    }

    pub fn push_nav_entry(&mut self, url: impl Into<String>, title: impl Into<String>) -> usize {
        let raw_url = url.into();
        let raw_title = title.into();
        let (url, resolved_title) = if let Some(page) = InternalPage::parse(&raw_url) {
            let t = if raw_title.trim().is_empty() {
                page.title().clone()
            } else {
                raw_title.clone()
            };
            (page.url().to_string(), t)
        } else {
            let t = if raw_title.trim().is_empty() {
                raw_url.clone()
            } else {
                raw_title.clone()
            };
            (raw_url, t)
        };

        if self.nav_entries.is_empty() {
            self.nav_entries.push(TabHistoryItem {
                url,
                title: resolved_title,
            });
            self.nav_index = 0;
        } else if self
            .nav_entries
            .get(self.nav_index)
            .is_some_and(|cur| cur.url == url)
        {
            if !raw_title.trim().is_empty() {
                self.nav_entries[self.nav_index].title = resolved_title;
            }
        } else {
            let keep = (self.nav_index + 1).min(self.nav_entries.len());
            self.nav_entries.truncate(keep);
            self.nav_entries.push(TabHistoryItem {
                url,
                title: resolved_title,
            });
            if self.nav_entries.len() > MAX_TAB_HISTORY_ENTRIES {
                let excess = self.nav_entries.len() - MAX_TAB_HISTORY_ENTRIES;
                self.nav_entries.drain(0..excess);
            }
            self.nav_index = self.nav_entries.len() - 1;
        }
        self.sync_nav_flags();
        self.nav_index
    }

    pub fn replace_nav_entry_at(
        &mut self,
        index: usize,
        url: impl Into<String>,
        title: impl Into<String>,
    ) {
        if index >= self.nav_entries.len() {
            return;
        }
        let raw_url = url.into();
        let raw_title = title.into();
        let prev_url = self.nav_entries[index].url.clone();
        let prev_title = self.nav_entries[index].title.clone();
        if let Some(page) = InternalPage::parse(&raw_url) {
            self.nav_entries[index].url = page.url().to_string();
            if raw_title.trim().is_empty() {
                self.nav_entries[index].title.clone_from(&page.title());
            } else {
                self.nav_entries[index].title = raw_title;
            }
        } else {
            self.nav_entries[index].url.clone_from(&raw_url);
            if !raw_title.trim().is_empty() && raw_title != raw_url {
                self.nav_entries[index].title = raw_title;
            } else if prev_title.is_empty() || prev_title == prev_url || prev_url != raw_url {
                self.nav_entries[index].title = if raw_title.trim().is_empty() {
                    raw_url
                } else {
                    raw_title
                };
            }
        }
    }

    pub fn update_current_nav_title(&mut self, title: &str) {
        let trimmed = title.trim();
        if !trimmed.is_empty()
            && !self.is_internal()
            && let Some(cur) = self.nav_entries.get_mut(self.nav_index)
        {
            cur.title = trimmed.to_string();
        }
    }

    pub fn step_nav_delta(&mut self, delta: isize) -> Option<TabHistoryItem> {
        if self.nav_entries.is_empty() || delta == 0 {
            return None;
        }
        let target = self.nav_index.cast_signed() + delta;
        if target < 0 || target.cast_unsigned() >= self.nav_entries.len() {
            return None;
        }
        self.nav_index = target.cast_unsigned();
        let item = self.nav_entries[self.nav_index].clone();
        let _ = self.set_url(item.url.clone());
        self.title.clone_from(&item.title);
        self.sync_nav_flags();
        Some(item)
    }

    #[must_use]
    pub fn back_nav_entries(&self) -> Vec<(isize, &TabHistoryItem)> {
        if self.nav_entries.is_empty() {
            return Vec::new();
        }
        let cur = self.nav_index.min(self.nav_entries.len() - 1);
        (0..cur)
            .rev()
            .map(|i| (i.cast_signed() - cur.cast_signed(), &self.nav_entries[i]))
            .collect()
    }

    #[must_use]
    pub fn forward_nav_entries(&self) -> Vec<(isize, &TabHistoryItem)> {
        if self.nav_entries.is_empty() {
            return Vec::new();
        }
        let cur = self.nav_index.min(self.nav_entries.len() - 1);
        ((cur + 1)..self.nav_entries.len())
            .map(|i| (i.cast_signed() - cur.cast_signed(), &self.nav_entries[i]))
            .collect()
    }

    pub fn restore_nav_history(
        &mut self,
        mut entries: Vec<TabHistoryItem>,
        index: usize,
        language: Language,
    ) {
        entries.retain(|e| !e.url.trim().is_empty());
        if entries.is_empty() {
            self.sync_nav_flags();
            return;
        }
        for entry in &mut entries {
            if let Some(page) = InternalPage::parse(&entry.url) {
                entry.url = page.url().to_string();
                entry.title.clone_from(&page.title_in(language));
            } else if entry.title.trim().is_empty() {
                entry.title.clone_from(&entry.url);
            }
        }
        let mut clamped_idx = index.min(entries.len() - 1);
        if entries.len() > MAX_TAB_HISTORY_ENTRIES {
            let max_start = entries.len() - MAX_TAB_HISTORY_ENTRIES;
            let start = clamped_idx
                .saturating_sub(MAX_TAB_HISTORY_ENTRIES / 2)
                .min(max_start);
            entries = entries
                .into_iter()
                .skip(start)
                .take(MAX_TAB_HISTORY_ENTRIES)
                .collect();
            clamped_idx -= start;
        }
        self.nav_entries = entries;
        self.nav_index = clamped_idx;
        self.engine_bridge = None;
        self.sync_nav_flags();
    }

    /// Returns `true` when an engine-reported URL (`""` or `about:blank`) is a transient
    /// startup placeholder that should not overwrite a real pending/saved URL or favicon.
    #[must_use]
    pub fn should_ignore_placeholder_url(&self, url: &str) -> bool {
        self.engine_bridge
            .as_ref()
            .is_some_and(|b| b.pending_bind_tab_idx.is_some())
            && is_placeholder_engine_url(url)
            && !is_placeholder_engine_url(&self.url)
    }

    pub fn clear_engine_bridge(&mut self) {
        self.engine_bridge = None;
    }

    pub fn begin_engine_session(&mut self) {
        if self.is_internal() {
            self.engine_bridge = None;
            return;
        }
        if self.nav_entries.is_empty() && !self.url.trim().is_empty() {
            let url = self.url.clone();
            let title = self.title.clone();
            self.push_nav_entry(url, title);
        }
        let cur = self.nav_index.min(self.nav_entries.len().saturating_sub(1));
        self.engine_bridge = Some(TabEngineNavBridge {
            engine_to_tab: vec![cur],
            current_engine_idx: 0,
            pending_bind_tab_idx: Some(cur),
        });
    }

    pub fn plan_user_url_navigation(
        &mut self,
        url: impl Into<String>,
        language: Language,
    ) -> TabUrlNavPlan {
        let raw_url = url.into();
        if let Some(page) = InternalPage::parse(&raw_url) {
            let canonical = page.url().to_string();
            let localized_title = page.title_in(language).clone();
            self.push_nav_entry(canonical.clone(), localized_title.clone());
            let _ = self.set_url(canonical);
            self.title = localized_title;
            self.is_loading = false;
            self.is_playing_media = false;
            self.is_audible = false;
            self.engine_bridge = None;
            self.sync_nav_flags();
            return TabUrlNavPlan::ShowInternal(page);
        }

        let was_same_url = self
            .nav_entries
            .get(self.nav_index)
            .is_some_and(|cur| cur.url == raw_url);
        let new_idx = self.push_nav_entry(raw_url.clone(), "");
        let _ = self.set_url(raw_url.clone());
        if let Some(cur) = self.nav_entries.get(new_idx) {
            self.title = cur.title.clone();
        }
        if self.lifecycle != TabLifecycle::Unloaded
            && let Some(ref mut bridge) = self.engine_bridge
        {
            if !was_same_url {
                for slot in &mut bridge.engine_to_tab {
                    if *slot >= new_idx {
                        *slot = usize::MAX;
                    }
                }
            }
            bridge.pending_bind_tab_idx = Some(new_idx);
            self.sync_nav_flags();
            TabUrlNavPlan::NavigateLiveWeb {
                url: raw_url,
                same_url: was_same_url,
            }
        } else {
            self.begin_engine_session();
            self.sync_nav_flags();
            TabUrlNavPlan::LoadFreshWeb { url: raw_url }
        }
    }

    pub fn plan_history_delta_navigation(&mut self, delta: isize) -> Option<TabHistoryDeltaPlan> {
        let item = self.step_nav_delta(delta)?;
        let target_tab_idx = self.nav_index;
        if let Some(page) = InternalPage::parse(&item.url) {
            self.is_loading = false;
            self.is_playing_media = false;
            self.is_audible = false;
            self.engine_bridge = None;
            return Some(TabHistoryDeltaPlan::ShowInternal(page));
        }
        if self.lifecycle != TabLifecycle::Unloaded
            && let Some(ref mut bridge) = self.engine_bridge
        {
            if let Some(target_engine_idx) = bridge
                .engine_to_tab
                .iter()
                .position(|&mapped| mapped == target_tab_idx)
            {
                let engine_delta =
                    target_engine_idx.cast_signed() - bridge.current_engine_idx.cast_signed();
                bridge.current_engine_idx = target_engine_idx;
                bridge.pending_bind_tab_idx = None;
                Some(TabHistoryDeltaPlan::EngineDelta(engine_delta))
            } else {
                bridge.pending_bind_tab_idx = Some(target_tab_idx);
                Some(TabHistoryDeltaPlan::MaterializeInLiveEngine { url: item.url })
            }
        } else {
            self.begin_engine_session();
            Some(TabHistoryDeltaPlan::LoadFreshWeb { url: item.url })
        }
    }

    pub fn reconcile_engine_history(
        &mut self,
        ordered_engine_entries: &[TabHistoryItem],
        current_engine_idx: usize,
    ) {
        if ordered_engine_entries.is_empty()
            || self.is_internal()
            || self.lifecycle == TabLifecycle::Unloaded
        {
            return;
        }
        let engine_cur = current_engine_idx.min(ordered_engine_entries.len() - 1);
        if self.engine_bridge.is_none() {
            self.begin_engine_session();
        }
        let Some(mut bridge) = self.engine_bridge.take() else {
            return;
        };

        if let Some(bind_tab_idx) = bridge.pending_bind_tab_idx
            && bind_tab_idx < self.nav_entries.len()
        {
            self.reconcile_pending_bind(
                &mut bridge,
                ordered_engine_entries,
                engine_cur,
                bind_tab_idx,
            );
            self.sync_nav_flags();
            self.engine_bridge = Some(bridge);
            return;
        }
        bridge.pending_bind_tab_idx = None;

        if engine_cur < bridge.engine_to_tab.len()
            && ordered_engine_entries.len() == bridge.engine_to_tab.len()
            && bridge.engine_to_tab[engine_cur] < self.nav_entries.len()
        {
            let mapped = bridge.engine_to_tab[engine_cur];
            self.nav_index = mapped;
            let cur_item = &ordered_engine_entries[engine_cur];
            self.replace_nav_entry_at(mapped, cur_item.url.clone(), cur_item.title.clone());
            bridge.current_engine_idx = engine_cur;
        } else {
            self.reconcile_from_anchor(&mut bridge, ordered_engine_entries, engine_cur);
        }

        if let Some(cur) = self.nav_entries.get(self.nav_index).cloned() {
            let _ = self.set_url(cur.url);
            self.title = cur.title;
        }
        self.sync_nav_flags();
        self.engine_bridge = Some(bridge);
    }

    fn reconcile_pending_bind(
        &mut self,
        bridge: &mut TabEngineNavBridge,
        ordered_engine_entries: &[TabHistoryItem],
        engine_cur: usize,
        bind_tab_idx: usize,
    ) {
        let engine_total = ordered_engine_entries.len();
        let is_initial_single = bridge.engine_to_tab.len() == 1
            && bridge.engine_to_tab[0] == bind_tab_idx
            && engine_cur == 0
            && engine_total == 1;
        let expected_url = &self.nav_entries[bind_tab_idx].url;
        let moved_or_matched = engine_cur != bridge.current_engine_idx
            || &ordered_engine_entries[engine_cur].url == expected_url;

        let cur_item = &ordered_engine_entries[engine_cur];
        let ignore_placeholder = is_initial_single
            && is_placeholder_engine_url(&cur_item.url)
            && !is_placeholder_engine_url(expected_url);

        if ignore_placeholder || !(is_initial_single || moved_or_matched) {
            return;
        }

        if bridge.engine_to_tab.len() > engine_cur {
            bridge.engine_to_tab.truncate(engine_cur);
        } else {
            bridge.engine_to_tab.resize(engine_cur, usize::MAX);
        }
        bridge.engine_to_tab.push(bind_tab_idx);
        bridge.engine_to_tab.resize(engine_total, usize::MAX);
        bridge.current_engine_idx = engine_cur;
        self.nav_index = bind_tab_idx;
        self.replace_nav_entry_at(bind_tab_idx, cur_item.url.clone(), cur_item.title.clone());
        if let Some(updated) = self.nav_entries.get(bind_tab_idx).cloned() {
            let _ = self.set_url(updated.url);
            self.title = updated.title;
        }
        if !self.is_loading {
            bridge.pending_bind_tab_idx = None;
        }
    }

    fn reconcile_from_anchor(
        &mut self,
        bridge: &mut TabEngineNavBridge,
        ordered_engine_entries: &[TabHistoryItem],
        engine_cur: usize,
    ) {
        let Some((anchor_engine, mut anchor_tab)) = (0..engine_cur)
            .rev()
            .find(|&k| {
                k < bridge.engine_to_tab.len() && bridge.engine_to_tab[k] < self.nav_entries.len()
            })
            .map(|k| (k, bridge.engine_to_tab[k]))
        else {
            return;
        };

        let anchor_item = &ordered_engine_entries[anchor_engine];
        self.replace_nav_entry_at(
            anchor_tab,
            anchor_item.url.clone(),
            anchor_item.title.clone(),
        );
        self.nav_entries.truncate(anchor_tab + 1);
        bridge.engine_to_tab.truncate(anchor_engine + 1);
        for slot in &mut bridge.engine_to_tab {
            if *slot > anchor_tab {
                *slot = usize::MAX;
            }
        }
        for item in ordered_engine_entries.iter().skip(anchor_engine + 1) {
            let title = if item.title.trim().is_empty() {
                item.url.clone()
            } else {
                item.title.clone()
            };
            self.nav_entries.push(TabHistoryItem {
                url: item.url.clone(),
                title,
            });
            if self.nav_entries.len() > MAX_TAB_HISTORY_ENTRIES {
                self.nav_entries.remove(0);
                anchor_tab = anchor_tab.saturating_sub(1);
                for slot in &mut bridge.engine_to_tab {
                    if *slot != usize::MAX {
                        *slot = if *slot == 0 { usize::MAX } else { *slot - 1 };
                    }
                }
            }
            bridge.engine_to_tab.push(self.nav_entries.len() - 1);
        }
        let _ = anchor_tab;
        if let Some(&mapped) = bridge.engine_to_tab.get(engine_cur)
            && mapped < self.nav_entries.len()
        {
            self.nav_index = mapped;
        }
        bridge.current_engine_idx = engine_cur;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::TabId;

    #[test]
    fn tab_engine_nav_bridge_reconciles_live_restored_redirect_and_internal_hops() {
        let item = |u: &str, t: &str| TabHistoryItem {
            url: u.to_string(),
            title: t.to_string(),
        };

        let mut tab = Tab::new_localized(TabId(1), "vetra://newtab", Language::English);
        tab.lifecycle = TabLifecycle::Active;
        assert_eq!(
            tab.plan_user_url_navigation("http://a.test", Language::English),
            TabUrlNavPlan::LoadFreshWeb {
                url: "http://a.test".to_string()
            }
        );
        tab.is_loading = false;
        tab.reconcile_engine_history(&[item("https://a.test/", "Site A")], 0);
        assert_eq!(tab.nav_entries.len(), 2);
        assert_eq!(tab.nav_entries[1].url, "https://a.test/");
        assert_eq!(tab.nav_entries[1].title, "Site A");

        tab.reconcile_engine_history(
            &[
                item("https://a.test/", "Site A"),
                item("https://b.test/", "Site B"),
                item("https://c.test/", "Site C"),
            ],
            2,
        );
        assert_eq!(tab.nav_entries.len(), 4);
        assert_eq!(tab.nav_index, 3);

        let mut restored = Tab::new_localized(TabId(2), "https://c.test/", Language::English);
        restored.restore_nav_history(tab.nav_entries.clone(), 3, Language::English);
        restored.lifecycle = TabLifecycle::Active;
        restored.begin_engine_session();
        restored.is_loading = false;
        restored.reconcile_engine_history(&[item("https://c.test/", "Site C")], 0);

        assert_eq!(
            restored.plan_history_delta_navigation(-1),
            Some(TabHistoryDeltaPlan::MaterializeInLiveEngine {
                url: "https://b.test/".to_string()
            })
        );
        assert_eq!(restored.nav_index, 2);
        assert!(restored.can_go_back);
        assert!(restored.can_go_forward);

        restored.is_loading = false;
        restored.reconcile_engine_history(
            &[
                item("https://c.test/", "Site C"),
                item("https://b.test/", "Site B"),
            ],
            1,
        );
        assert_eq!(restored.nav_entries.len(), 4);
        assert_eq!(restored.nav_index, 2);

        assert_eq!(
            restored.plan_history_delta_navigation(1),
            Some(TabHistoryDeltaPlan::EngineDelta(-1))
        );
        assert_eq!(restored.nav_index, 3);

        assert_eq!(
            restored.plan_history_delta_navigation(-3),
            Some(TabHistoryDeltaPlan::ShowInternal(InternalPage::NewTab))
        );
        assert_eq!(restored.nav_index, 0);
        assert!(!restored.can_go_back);
        assert_eq!(restored.forward_nav_entries().len(), 3);

        assert_eq!(
            restored.plan_history_delta_navigation(1),
            Some(TabHistoryDeltaPlan::LoadFreshWeb {
                url: "https://a.test/".to_string()
            })
        );
        assert_eq!(restored.nav_index, 1);
        assert_eq!(restored.forward_nav_entries().len(), 2);
        restored.is_loading = false;
        restored.reconcile_engine_history(&[item("https://a.test/", "Site A")], 0);

        restored.reconcile_engine_history(
            &[
                item("https://a.test/", "Site A"),
                item("https://d.test/", "Site D"),
            ],
            1,
        );
        assert_eq!(restored.nav_entries.len(), 3);
        assert_eq!(restored.nav_index, 2);
        assert_eq!(restored.url, "https://d.test/");
        assert!(!restored.can_go_forward);
    }

    #[test]
    fn plan_user_url_navigation_flags_same_url_re_submission_on_live_tab() {
        let mut tab = Tab::new_localized(TabId(1), "https://google.com/", Language::English);
        tab.lifecycle = TabLifecycle::Active;
        tab.begin_engine_session();

        assert_eq!(
            tab.plan_user_url_navigation("https://google.com/", Language::English),
            TabUrlNavPlan::NavigateLiveWeb {
                url: "https://google.com/".to_string(),
                same_url: true,
            }
        );
        assert_eq!(
            tab.plan_user_url_navigation("https://twitch.tv/", Language::English),
            TabUrlNavPlan::NavigateLiveWeb {
                url: "https://twitch.tv/".to_string(),
                same_url: false,
            }
        );
    }

    #[test]
    fn reconcile_engine_history_preserves_metadata_against_placeholder_urls() {
        let item = |u: &str, t: &str| TabHistoryItem {
            url: u.to_string(),
            title: t.to_string(),
        };

        let mut tab = Tab::new_localized(TabId(1), "https://www.twitch.tv/", Language::English);
        tab.title = "Twitch".to_string();
        tab.favicon_png = Some(std::sync::Arc::from(vec![1_u8, 2, 3, 4]));
        tab.nav_entries[0].title = "Twitch".to_string();
        tab.mark_unloaded();

        tab.lifecycle = TabLifecycle::Loaded;
        tab.is_loading = true;
        tab.begin_engine_session();

        assert!(tab.should_ignore_placeholder_url(""));
        assert!(tab.should_ignore_placeholder_url("about:blank"));
        assert!(!tab.should_ignore_placeholder_url("https://www.twitch.tv/"));

        tab.reconcile_engine_history(&[item("", "")], 0);
        assert_eq!(tab.url, "https://www.twitch.tv/");
        assert_eq!(tab.title, "Twitch");
        assert!(tab.favicon_png.is_some());

        tab.reconcile_engine_history(&[item("about:blank", "")], 0);
        assert_eq!(tab.url, "https://www.twitch.tv/");
        assert_eq!(tab.title, "Twitch");
        assert!(tab.favicon_png.is_some());

        tab.is_loading = false;
        tab.reconcile_engine_history(&[item("https://www.twitch.tv/", "Twitch")], 0);
        assert_eq!(tab.url, "https://www.twitch.tv/");
        assert_eq!(tab.title, "Twitch");
        assert!(tab.favicon_png.is_some());
    }

    #[test]
    fn bookmarks_folder_navigation_supports_back_and_forward_history() {
        use crate::bookmarks::BookmarkId;

        let mut tab = Tab::new_localized(TabId(1), "vetra://bookmarks", Language::English);
        assert_eq!(
            tab.internal_page(),
            Some(InternalPage::Bookmarks(BookmarkId::ROOT))
        );
        assert!(!tab.can_go_back);
        assert!(!tab.can_go_forward);

        assert_eq!(
            tab.plan_user_url_navigation("vetra://bookmarks/3", Language::English),
            TabUrlNavPlan::ShowInternal(InternalPage::Bookmarks(BookmarkId(3)))
        );
        assert!(tab.can_go_back);
        assert!(!tab.can_go_forward);

        assert_eq!(
            tab.plan_user_url_navigation("vetra://bookmarks/7", Language::English),
            TabUrlNavPlan::ShowInternal(InternalPage::Bookmarks(BookmarkId(7)))
        );
        assert!(tab.can_go_back);

        assert_eq!(
            tab.plan_history_delta_navigation(-1),
            Some(TabHistoryDeltaPlan::ShowInternal(InternalPage::Bookmarks(
                BookmarkId(3)
            )))
        );
        assert!(tab.can_go_back);
        assert!(tab.can_go_forward);

        assert_eq!(
            tab.plan_history_delta_navigation(-1),
            Some(TabHistoryDeltaPlan::ShowInternal(InternalPage::Bookmarks(
                BookmarkId::ROOT
            )))
        );
        assert!(!tab.can_go_back);
        assert!(tab.can_go_forward);

        assert_eq!(
            tab.plan_history_delta_navigation(1),
            Some(TabHistoryDeltaPlan::ShowInternal(InternalPage::Bookmarks(
                BookmarkId(3)
            )))
        );
        assert_eq!(
            tab.plan_history_delta_navigation(1),
            Some(TabHistoryDeltaPlan::ShowInternal(InternalPage::Bookmarks(
                BookmarkId(7)
            )))
        );
        assert!(!tab.can_go_forward);
    }
}
