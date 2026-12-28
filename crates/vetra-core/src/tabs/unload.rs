use super::{BrowserState, TabId, TabLifecycle};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Maximum gap between consecutive UI pump ticks still counted as active awake time.
/// Larger single-tick jumps indicate OS sleep, hibernate, or process suspension and are excluded.
pub const SLEEP_GAP_THRESHOLD: Duration = Duration::from_secs(15);

/// Monotonic duration accumulator that counts only active awake time while the app is running,
/// excluding OS sleep and hibernation gaps.
#[derive(Debug, Clone, Copy)]
pub struct AwakeClock {
    last_sample: Instant,
    awake_elapsed: Duration,
}

impl AwakeClock {
    #[must_use]
    pub fn new(now: Instant) -> Self {
        Self {
            last_sample: now,
            awake_elapsed: Duration::ZERO,
        }
    }

    #[must_use]
    pub const fn elapsed(&self) -> Duration {
        self.awake_elapsed
    }

    pub fn tick(&mut self, now: Instant) -> Duration {
        let raw_dt = now.saturating_duration_since(self.last_sample);
        self.last_sample = self.last_sample.max(now);
        if raw_dt <= SLEEP_GAP_THRESHOLD {
            self.awake_elapsed += raw_dt;
        }
        self.awake_elapsed
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IdleUnloadTimeout {
    Never,
    Minutes10,
    #[default]
    Minutes30,
    Hour1,
    Hours3,
    Hours6,
    Hours12,
}

impl IdleUnloadTimeout {
    pub const ALL: [Self; 7] = [
        Self::Never,
        Self::Minutes10,
        Self::Minutes30,
        Self::Hour1,
        Self::Hours3,
        Self::Hours6,
        Self::Hours12,
    ];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Minutes10 => "10m",
            Self::Minutes30 => "30m",
            Self::Hour1 => "1h",
            Self::Hours3 => "3h",
            Self::Hours6 => "6h",
            Self::Hours12 => "12h",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "never" | "none" | "off" | "false" | "0" | "0m" => Some(Self::Never),
            "10" | "10m" => Some(Self::Minutes10),
            "30" | "30m" => Some(Self::Minutes30),
            "60" | "60m" | "1h" => Some(Self::Hour1),
            "180" | "180m" | "3h" => Some(Self::Hours3),
            "360" | "360m" | "6h" => Some(Self::Hours6),
            "720" | "720m" | "12h" => Some(Self::Hours12),
            _ => None,
        }
    }

    #[must_use]
    pub const fn duration(self) -> Option<Duration> {
        match self {
            Self::Never => None,
            Self::Minutes10 => Some(Duration::from_mins(10)),
            Self::Minutes30 => Some(Duration::from_mins(30)),
            Self::Hour1 => Some(Duration::from_hours(1)),
            Self::Hours3 => Some(Duration::from_hours(3)),
            Self::Hours6 => Some(Duration::from_hours(6)),
            Self::Hours12 => Some(Duration::from_hours(12)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnloadPolicy {
    /// Whether automatic idle (`idle_unload_after`) tab unloading is active.
    /// Manual triggers (`unload_all_inactive`, `unload_tab`, `unload_other_tabs`) remain available.
    pub enabled: bool,
    /// Inactive tabs older than this duration are eligible for automatic unload when `enabled` is `true`.
    pub idle_unload_after: Duration,
    /// Never unload pinned tabs.
    pub protect_pinned: bool,
}

impl UnloadPolicy {
    #[must_use]
    pub const fn from_timeout(timeout: IdleUnloadTimeout) -> Self {
        match timeout.duration() {
            Some(idle_unload_after) => Self {
                enabled: true,
                idle_unload_after,
                protect_pinned: true,
            },
            None => Self {
                enabled: false,
                idle_unload_after: Duration::ZERO,
                protect_pinned: true,
            },
        }
    }
}

impl Default for UnloadPolicy {
    fn default() -> Self {
        Self::from_timeout(IdleUnloadTimeout::default())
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

    #[must_use]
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

    /// Unloads all inactive tabs immediately (manual trigger or memory pressure),
    /// skipping active, internal, pinned (when `protect_pinned`), and playing-media tabs.
    #[must_use]
    pub fn collect_auto_unload_inactive_candidates(&self) -> Vec<TabId> {
        let active = self.active_tab;
        let protect_pinned = self.unload_policy.protect_pinned;
        self.tabs
            .iter()
            .filter(|tab| {
                Some(tab.id) != active
                    && !tab.is_internal()
                    && tab.lifecycle != TabLifecycle::Unloaded
                    && !(protect_pinned && tab.pinned)
                    && !tab.is_playing_media
            })
            .map(|tab| tab.id)
            .collect()
    }

    pub fn unload_all_inactive(&mut self) -> Vec<TabId> {
        let candidates = self.collect_auto_unload_inactive_candidates();
        for &id in &candidates {
            self.unload_tab(id);
        }
        candidates
    }

    #[must_use]
    pub fn awake_elapsed(&self) -> Duration {
        self.awake_elapsed
    }

    pub fn set_awake_elapsed(&mut self, awake: Duration) {
        self.awake_elapsed = awake;
    }

    pub fn advance_awake_time(&mut self, delta: Duration) -> Duration {
        self.awake_elapsed += delta;
        self.awake_elapsed
    }

    /// Updates whether `id` is actively playing non-paused media (or capturing mic/camera).
    /// When playback stops (`true -> false`), resets the tab's awake idle timestamp so it gets
    /// a full idle window after playback ends instead of unloading immediately.
    pub fn set_tab_playing_media(&mut self, id: TabId, playing: bool) -> bool {
        self.set_tab_media_state(id, playing, playing)
    }

    pub fn set_tab_media_state(&mut self, id: TabId, playing: bool, audible: bool) -> bool {
        let awake_now = self.awake_elapsed;
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if tab.is_internal() || tab.lifecycle == TabLifecycle::Unloaded {
            tab.is_playing_media = false;
            tab.is_audible = false;
            return false;
        }
        let effective_audible = playing && audible;
        let playing_changed = tab.is_playing_media != playing;
        let audible_changed = tab.is_audible != effective_audible;
        if !playing_changed && !audible_changed {
            return false;
        }
        tab.is_playing_media = playing;
        tab.is_audible = effective_audible;
        if playing_changed {
            tab.last_active_awake = awake_now;
            tab.last_active_at = Instant::now();
        }
        true
    }

    pub fn set_tab_audio_muted(&mut self, id: TabId, muted: bool) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if tab.is_internal() {
            tab.is_audio_muted = false;
            return false;
        }
        if tab.is_audio_muted == muted {
            return false;
        }
        tab.is_audio_muted = muted;
        true
    }

    pub fn toggle_tab_audio_muted(&mut self, id: TabId) -> Option<bool> {
        let tab = self.tabs.iter_mut().find(|t| t.id == id)?;
        if tab.is_internal() {
            tab.is_audio_muted = false;
            return None;
        }
        tab.is_audio_muted = !tab.is_audio_muted;
        Some(tab.is_audio_muted)
    }

    /// Returns background web tabs eligible for automatic idle unloading at `self.awake_elapsed`
    /// without mutating tab state yet (so the engine can run a silent `beforeunload` check first).
    #[must_use]
    pub fn collect_idle_unload_candidates(&self) -> Vec<TabId> {
        if !self.unload_policy.enabled {
            return Vec::new();
        }
        let timeout = self.unload_policy.idle_unload_after;
        let awake_now = self.awake_elapsed;
        self.collect_auto_unload_inactive_candidates()
            .into_iter()
            .filter(|&id| {
                self.tabs
                    .iter()
                    .find(|t| t.id == id)
                    .is_some_and(|tab| awake_now.saturating_sub(tab.last_active_awake) >= timeout)
            })
            .collect()
    }

    /// Unloads inactive tabs that have been idle longer than `idle_unload_after` in awake time
    /// when `unload_policy.enabled` is `true`.
    pub fn sweep_idle_tabs(&mut self) -> Vec<TabId> {
        let candidates = self.collect_idle_unload_candidates();
        for &id in &candidates {
            self.unload_tab(id);
        }
        candidates
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_uses_30m_idle_timeout_without_tab_count_limit() {
        let mut state = BrowserState::default();
        assert!(state.unload_policy.enabled);
        assert_eq!(
            state.unload_policy.idle_unload_after,
            Duration::from_mins(30)
        );

        let mut opened = Vec::new();
        for idx in 0..8 {
            opened.push(state.open_tab(format!("https://tab-{idx}.test"), true));
        }

        assert_eq!(state.live_tab_count(), 8);
        for &id in &opened[..7] {
            assert_eq!(state.tab_mut(id).unwrap().lifecycle, TabLifecycle::Loaded);
        }
        assert_eq!(
            state.tab_mut(opened[7]).unwrap().lifecycle,
            TabLifecycle::Active
        );

        state.advance_awake_time(Duration::from_mins(29));
        let too_early = state.sweep_idle_tabs();
        assert_eq!(too_early, []);
        assert_eq!(state.live_tab_count(), 8);

        state.advance_awake_time(Duration::from_mins(2));
        let swept = state.sweep_idle_tabs();
        assert_eq!(swept.len(), 7);
        assert_eq!(state.live_tab_count(), 1);
    }

    #[test]
    fn disabled_policy_never_sweeps_idle_tabs_while_preserving_manual_unload() {
        let mut state = BrowserState::new(UnloadPolicy::from_timeout(IdleUnloadTimeout::Never));
        assert!(!state.unload_policy.enabled);

        for idx in 0..6 {
            state.open_tab(format!("https://tab-{idx}.test"), true);
        }

        state.advance_awake_time(Duration::from_hours(24));
        let swept = state.sweep_idle_tabs();
        assert_eq!(swept, []);
        assert_eq!(state.live_tab_count(), 6);

        let unloaded = state.unload_all_inactive();
        assert_eq!(unloaded.len(), 5);
        assert_eq!(state.live_tab_count(), 1);
    }

    #[test]
    fn idle_timeout_round_trips_config_keys() {
        for timeout in IdleUnloadTimeout::ALL {
            assert_eq!(
                IdleUnloadTimeout::parse_config_key(timeout.config_key()),
                Some(timeout)
            );
        }
        assert_eq!(
            IdleUnloadTimeout::parse_config_key("off"),
            Some(IdleUnloadTimeout::Never)
        );
        assert_eq!(
            IdleUnloadTimeout::parse_config_key("720m"),
            Some(IdleUnloadTimeout::Hours12)
        );
    }

    #[test]
    fn sweep_idle_tabs_respects_pinned() {
        let mut state = BrowserState::new(UnloadPolicy::from_timeout(IdleUnloadTimeout::Minutes10));
        let t1 = state.open_tab("https://pinned.test", true);
        state.tab_mut(t1).unwrap().pinned = true;
        let t2 = state.open_tab("https://normal.test", true);
        let t3 = state.open_tab("https://active.test", true);

        state.advance_awake_time(Duration::from_mins(11));
        let swept = state.sweep_idle_tabs();
        assert_eq!(swept, vec![t2]);
        assert_eq!(state.tab_mut(t1).unwrap().lifecycle, TabLifecycle::Loaded);
        assert_eq!(state.tab_mut(t2).unwrap().lifecycle, TabLifecycle::Unloaded);
        assert_eq!(state.tab_mut(t3).unwrap().lifecycle, TabLifecycle::Active);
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
    fn awake_clock_excludes_os_sleep_gaps_and_preserves_remaining_idle_budget() {
        let t0 = Instant::now();
        let mut clock = AwakeClock::new(t0);
        let mut state = BrowserState::default(); // 30m default

        let bg = state.open_tab("https://bg.test", true);
        let _fg = state.open_tab("https://fg.test", true);

        // 20 minutes of awake ticks (1s steps).
        let mut cur = t0;
        for _ in 0..(20 * 60) {
            cur += Duration::from_secs(1);
            state.set_awake_elapsed(clock.tick(cur));
        }
        assert_eq!(clock.elapsed(), Duration::from_mins(20));
        assert_eq!(state.collect_idle_unload_candidates(), []);

        // Laptop sleeps for 3 hours in a single jump -> sleep must NOT count!
        cur += Duration::from_hours(3);
        state.set_awake_elapsed(clock.tick(cur));
        assert_eq!(clock.elapsed(), Duration::from_mins(20));
        assert!(
            state.collect_idle_unload_candidates().is_empty(),
            "tab idle for 20m before 3h sleep must still have 10m awake budget remaining"
        );

        // 10 more minutes of awake ticks -> reaches 30m total awake idle time -> eligible!
        for _ in 0..(10 * 60) {
            cur += Duration::from_secs(1);
            state.set_awake_elapsed(clock.tick(cur));
        }
        assert_eq!(state.collect_idle_unload_candidates(), vec![bg]);
    }

    #[test]
    fn playing_media_protects_background_tab_and_resets_idle_countdown_on_pause() {
        let mut state = BrowserState::default(); // 30m default
        let media_tab = state.open_tab("https://music.test", true);
        let normal_tab = state.open_tab("https://docs.test", true);
        let _active_tab = state.open_tab("https://active.test", true);

        assert!(state.set_tab_playing_media(media_tab, true));

        // 45 minutes of awake browsing pass: normal_tab is eligible, media_tab is protected!
        state.advance_awake_time(Duration::from_mins(45));
        assert_eq!(state.collect_idle_unload_candidates(), vec![normal_tab]);
        assert!(state.unload_tab(normal_tab));

        // Music pauses at t = 45m -> idle timer for media_tab resets from 45m!
        assert!(state.set_tab_playing_media(media_tab, false));
        state.advance_awake_time(Duration::from_mins(29));
        assert!(
            state.collect_idle_unload_candidates().is_empty(),
            "paused media tab must get a fresh 30m idle window after playback stops"
        );

        state.advance_awake_time(Duration::from_secs(60));
        assert_eq!(state.collect_idle_unload_candidates(), vec![media_tab]);
    }

    #[test]
    fn presets_expose_10m_30m_1h_3h_6h_12h_and_never() {
        let keys: Vec<&str> = IdleUnloadTimeout::ALL
            .iter()
            .map(|t| t.config_key())
            .collect();
        assert_eq!(keys, vec!["never", "10m", "30m", "1h", "3h", "6h", "12h"]);
        assert_eq!(
            IdleUnloadTimeout::parse_config_key("3h").and_then(IdleUnloadTimeout::duration),
            Some(Duration::from_hours(3))
        );
        assert_eq!(IdleUnloadTimeout::parse_config_key("2h"), None);
    }

    #[test]
    fn audible_state_and_session_mute_persist_across_pause_unload_duplicate_reopen_without_disk_persistence()
     {
        use crate::session::SavedSession;

        let mut state = BrowserState::default();
        let music = state.open_tab("https://music.test", true);
        let silent_video = state.open_tab("https://banner.test", true);
        let _active = state.open_tab("https://active.test", true);

        // Silent video blocks idle unload (`is_playing_media = true`), without becoming `is_audible`.
        assert!(state.set_tab_media_state(silent_video, true, false));
        let sv = state.tabs.iter().find(|t| t.id == silent_video).unwrap();
        assert!(sv.is_playing_media && !sv.is_audible);

        // Audible playback marks both `is_playing_media` and `is_audible`.
        assert!(state.set_tab_media_state(music, true, true));
        assert!(
            state
                .tabs
                .iter()
                .find(|t| t.id == music)
                .unwrap()
                .is_audible
        );

        // Muting does not clear `is_audible`, and persists across pause, unload, duplicate, and session reopen.
        assert_eq!(state.toggle_tab_audio_muted(music), Some(true));
        let m = state.tabs.iter().find(|t| t.id == music).unwrap();
        assert!(m.is_audio_muted && m.is_audible);

        let dup = state
            .duplicate_tab(music, false)
            .expect("duplicate muted tab");
        assert!(
            state
                .tabs
                .iter()
                .find(|t| t.id == dup)
                .unwrap()
                .is_audio_muted
        );

        // Pause clears `is_audible`, keeps `is_audio_muted`.
        assert!(state.set_tab_media_state(music, false, false));
        let m_paused = state.tabs.iter().find(|t| t.id == music).unwrap();
        assert!(!m_paused.is_audible && m_paused.is_audio_muted);

        // Unload clears `is_audible`, keeps `is_audio_muted`.
        assert!(state.set_tab_media_state(music, true, true));
        assert!(state.unload_tab(music));
        let m_unloaded = state.tabs.iter().find(|t| t.id == music).unwrap();
        assert!(!m_unloaded.is_audible && m_unloaded.is_audio_muted);

        // Session serialization (`session.cfg`) must NOT persist `is_audio_muted` across browser restarts.
        let saved = SavedSession::from_browser_state(&state);
        assert!(!saved.serialize().contains("muted"));

        // Closing and reopening within the current session retains `is_audio_muted`.
        state.close_tab(music);
        let reopened = state.reopen_closed_tab(true).expect("reopen muted tab");
        assert!(
            state
                .tabs
                .iter()
                .find(|t| t.id == reopened)
                .unwrap()
                .is_audio_muted
        );
    }
}
