use super::{BrowserState, TabId, TabLifecycle};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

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

impl BrowserState {
    /// Manually unloads a single web tab (whether background `Loaded` or currently `Active`),
    /// returning `true` if its lifecycle changed to `Unloaded`.
    pub fn unload_tab(&mut self, id: TabId) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if tab.is_internal() || tab.lifecycle == TabLifecycle::Unloaded {
            return false;
        }
        tab.mark_unloaded();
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
                tab.mark_unloaded();
                unloaded.push(tab.id);
            }
        }
        unloaded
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
                tab.mark_unloaded();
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
                tab.mark_unloaded();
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
                tab.mark_unloaded();
                unloaded.push(tab.id);
            }
        }
        unloaded
    }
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
}
