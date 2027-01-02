use crate::i18n::Language;
use crate::storage::{escape_field, unescape_field, write_atomic};
use crate::tabs::{BrowserState, Tab, TabHistoryItem, TabLifecycle};
use crate::url::InternalPage;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    #[serde(default)]
    pub pinned_show_title: bool,
    #[serde(default)]
    pub unloaded: bool,
    #[serde(default)]
    pub history: Vec<TabHistoryItem>,
    #[serde(default)]
    pub history_index: usize,
}

impl SavedTab {
    pub fn new(url: impl Into<String>, title: impl Into<String>, pinned: bool) -> Self {
        Self {
            url: url.into(),
            title: title.into(),
            pinned,
            pinned_show_title: false,
            unloaded: false,
            history: Vec::new(),
            history_index: 0,
        }
    }

    #[must_use]
    pub fn has_history(&self) -> bool {
        !self.history.is_empty() || self.history_index != 0
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.history_index = 0;
    }

    #[must_use]
    pub fn without_history(mut self) -> Self {
        self.clear_history();
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWindowPlacement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
    #[serde(default)]
    pub minimized: bool,
    #[serde(default)]
    pub z_order: Option<usize>,
    pub display_uuid: Option<String>,
}

impl Eq for SavedWindowPlacement {}

impl SavedWindowPlacement {
    #[must_use]
    pub fn new(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        maximized: bool,
        display_uuid: Option<String>,
    ) -> Option<Self> {
        if !x.is_finite()
            || !y.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return None;
        }
        let norm = |v: f32| if v == 0.0 { 0.0 } else { v };
        let display_uuid = display_uuid
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Some(Self {
            x: norm(x),
            y: norm(y),
            width: norm(width),
            height: norm(height),
            maximized,
            minimized: false,
            z_order: None,
            display_uuid,
        })
    }

    #[must_use]
    pub fn with_minimized(mut self, minimized: bool) -> Self {
        self.minimized = minimized;
        self
    }

    #[must_use]
    pub fn with_z_order(mut self, z_order: Option<usize>) -> Self {
        self.z_order = z_order;
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWindowSession {
    pub tabs: Vec<SavedTab>,
    pub active_index: usize,
    pub window: Option<SavedWindowPlacement>,
}

impl SavedWindowSession {
    #[must_use]
    pub fn from_browser_state_and_window(
        state: &BrowserState,
        window: Option<SavedWindowPlacement>,
    ) -> Self {
        let tabs: Vec<SavedTab> = state
            .tabs
            .iter()
            .map(|tab| {
                let (history, history_index) = if tab.nav_entries.len() > 1 {
                    let idx = tab.nav_index.min(tab.nav_entries.len() - 1);
                    (tab.nav_entries.clone(), idx)
                } else {
                    (Vec::new(), 0)
                };
                SavedTab {
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    pinned: tab.pinned,
                    pinned_show_title: tab.pinned && tab.pinned_show_title,
                    unloaded: !tab.is_internal()
                        && !tab.url.is_empty()
                        && tab.lifecycle == TabLifecycle::Unloaded,
                    history,
                    history_index,
                }
            })
            .collect();
        let active_index = state
            .active_tab
            .and_then(|active_id| state.tabs.iter().position(|t| t.id == active_id))
            .unwrap_or(0)
            .min(tabs.len().saturating_sub(1));
        Self {
            tabs,
            active_index,
            window,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty() && self.window.is_none()
    }

    pub fn has_tab_history(&self) -> bool {
        self.tabs.iter().any(SavedTab::has_history)
    }

    pub fn clear_tab_history(&mut self) {
        for tab in &mut self.tabs {
            tab.clear_history();
        }
    }

    #[must_use]
    pub fn without_tab_history(mut self) -> Self {
        self.clear_tab_history();
        self
    }

    fn parse_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let mut parser = SessionParser::default();
        for raw_line in lines {
            parser.parse_line(raw_line);
        }
        parser.finish()
    }

    fn serialize_into(&self, out: &mut String) {
        use std::fmt::Write as _;
        let clamped_active = self.active_index.min(self.tabs.len().saturating_sub(1));
        let _ = writeln!(out, "active_index = {clamped_active}");
        if let Some(ref win) = self.window {
            let _ = writeln!(
                out,
                "window_x = {}\nwindow_y = {}\nwindow_width = {}\nwindow_height = {}\nwindow_maximized = {}",
                win.x, win.y, win.width, win.height, win.maximized
            );
            if win.minimized {
                out.push_str("window_minimized = true\n");
            }
            if let Some(z_order) = win.z_order {
                let _ = writeln!(out, "window_z_order = {z_order}");
            }
            if let Some(ref display_uuid) = win.display_uuid
                && !display_uuid.is_empty()
            {
                let _ = writeln!(out, "window_display = {}", escape_field(display_uuid));
            }
        }
        for tab in &self.tabs {
            let pinned = u8::from(tab.pinned);
            let url = escape_field(&tab.url);
            let title = escape_field(&tab.title);
            let _ = writeln!(out, "tab = {pinned}\t{url}\t{title}");
            if tab.pinned && tab.pinned_show_title {
                out.push_str("tab_pinned_show_title = 1\n");
            }
            if tab.unloaded {
                out.push_str("tab_unloaded = 1\n");
            }
            if tab.history.len() > 1 {
                let clamped_idx = tab.history_index.min(tab.history.len() - 1);
                let _ = writeln!(out, "tab_nav_index = {clamped_idx}");
                for nav in &tab.history {
                    let nav_url = escape_field(&nav.url);
                    let nav_title = escape_field(&nav.title);
                    let _ = writeln!(out, "tab_nav = {nav_url}\t{nav_title}");
                }
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSession {
    pub tabs: Vec<SavedTab>,
    pub active_index: usize,
    pub window: Option<SavedWindowPlacement>,
    #[serde(default)]
    pub additional_windows: Vec<SavedWindowSession>,
}

#[derive(Default)]
struct SessionParser {
    tabs: Vec<SavedTab>,
    active_index: usize,
    window_x: Option<f32>,
    window_y: Option<f32>,
    window_width: Option<f32>,
    window_height: Option<f32>,
    window_maximized: bool,
    window_minimized: bool,
    window_z_order: Option<usize>,
    window_display: Option<String>,
}

impl SessionParser {
    fn parse_bool_flag(raw: &str) -> Option<bool> {
        let val = raw.trim();
        if val == "1" || val.eq_ignore_ascii_case("true") {
            Some(true)
        } else if val == "0" || val.eq_ignore_ascii_case("false") {
            Some(false)
        } else {
            None
        }
    }

    fn parse_line(&mut self, raw_line: &str) {
        let trimmed_start = raw_line.trim_start();
        if trimmed_start.is_empty() || trimmed_start.starts_with('#') {
            return;
        }
        let Some((raw_key, raw_val)) = trimmed_start.split_once('=') else {
            return;
        };
        match raw_key.trim() {
            "active_index" => {
                if let Ok(parsed) = raw_val.trim().parse::<usize>() {
                    self.active_index = parsed;
                }
            }
            "window_x" => self.window_x = raw_val.trim().parse::<f32>().ok(),
            "window_y" => self.window_y = raw_val.trim().parse::<f32>().ok(),
            "window_width" => self.window_width = raw_val.trim().parse::<f32>().ok(),
            "window_height" => self.window_height = raw_val.trim().parse::<f32>().ok(),
            "window_maximized" => {
                if let Some(flag) = Self::parse_bool_flag(raw_val) {
                    self.window_maximized = flag;
                }
            }
            "window_minimized" => {
                if let Some(flag) = Self::parse_bool_flag(raw_val) {
                    self.window_minimized = flag;
                }
            }
            "window_z_order" => self.window_z_order = raw_val.trim().parse::<usize>().ok(),
            "window_display" => {
                let unescaped = unescape_field(raw_val.trim());
                if !unescaped.trim().is_empty() {
                    self.window_display = Some(unescaped);
                }
            }
            "tab" => self.parse_tab_line(raw_val),
            "tab_pinned_show_title" => {
                if let Some(last_tab) = self.tabs.last_mut()
                    && let Some(flag) = Self::parse_bool_flag(raw_val)
                {
                    last_tab.pinned_show_title = last_tab.pinned && flag;
                }
            }
            "tab_unloaded" => {
                if let Some(last_tab) = self.tabs.last_mut()
                    && let Some(flag) = Self::parse_bool_flag(raw_val)
                {
                    last_tab.unloaded = flag;
                }
            }
            "tab_nav_index" => {
                if let Some(last_tab) = self.tabs.last_mut()
                    && let Ok(parsed_idx) = raw_val.trim().parse::<usize>()
                {
                    last_tab.history_index = parsed_idx;
                }
            }
            "tab_nav" => self.parse_tab_nav_line(raw_val),
            _ => {}
        }
    }

    fn parse_tab_line(&mut self, raw_val: &str) {
        let rest = raw_val.strip_prefix(' ').unwrap_or(raw_val);
        let mut parts = rest.splitn(3, '\t');
        let (Some(pinned_raw), Some(url_raw), Some(title_raw)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return;
        };
        let pinned_trimmed = pinned_raw.trim();
        let pinned = pinned_trimmed == "1" || pinned_trimmed.eq_ignore_ascii_case("true");
        self.tabs.push(SavedTab {
            url: unescape_field(url_raw),
            title: unescape_field(title_raw),
            pinned,
            pinned_show_title: false,
            unloaded: false,
            history: Vec::new(),
            history_index: 0,
        });
    }

    fn parse_tab_nav_line(&mut self, raw_val: &str) {
        let Some(last_tab) = self.tabs.last_mut() else {
            return;
        };
        let rest = raw_val.strip_prefix(' ').unwrap_or(raw_val);
        let mut parts = rest.splitn(2, '\t');
        if let (Some(url_raw), Some(title_raw)) = (parts.next(), parts.next()) {
            let nav_url = unescape_field(url_raw);
            if !nav_url.trim().is_empty() {
                last_tab.history.push(TabHistoryItem {
                    url: nav_url,
                    title: unescape_field(title_raw),
                });
            }
        }
    }

    fn finish(mut self) -> SavedWindowSession {
        for tab in &mut self.tabs {
            if tab.history.len() <= 1 {
                tab.history.clear();
                tab.history_index = 0;
            } else {
                tab.history_index = tab.history_index.min(tab.history.len() - 1);
            }
        }
        let window = match (
            self.window_x,
            self.window_y,
            self.window_width,
            self.window_height,
        ) {
            (Some(x), Some(y), Some(w), Some(h)) => {
                SavedWindowPlacement::new(x, y, w, h, self.window_maximized, self.window_display)
                    .map(|p| {
                        p.with_minimized(self.window_minimized)
                            .with_z_order(self.window_z_order)
                    })
            }
            _ => None,
        };
        let active_index = self.active_index.min(self.tabs.len().saturating_sub(1));
        SavedWindowSession {
            tabs: self.tabs,
            active_index,
            window,
        }
    }
}

impl SavedSession {
    #[must_use]
    pub fn from_browser_state(state: &BrowserState) -> Self {
        Self::from_browser_state_and_window(state, None)
    }

    #[must_use]
    pub fn from_browser_state_and_window(
        state: &BrowserState,
        window: Option<SavedWindowPlacement>,
    ) -> Self {
        let primary = SavedWindowSession::from_browser_state_and_window(state, window);
        Self {
            tabs: primary.tabs,
            active_index: primary.active_index,
            window: primary.window,
            additional_windows: Vec::new(),
        }
    }

    #[must_use]
    pub fn from_windows(windows: Vec<SavedWindowSession>) -> Self {
        let mut iter = windows.into_iter().filter(|w| !w.is_empty());
        let Some(first) = iter.next() else {
            return Self::default();
        };
        Self {
            tabs: first.tabs,
            active_index: first.active_index,
            window: first.window,
            additional_windows: iter.collect(),
        }
    }

    #[must_use]
    pub fn all_windows(&self) -> Vec<SavedWindowSession> {
        let mut windows = Vec::with_capacity(1 + self.additional_windows.len());
        let first = SavedWindowSession {
            tabs: self.tabs.clone(),
            active_index: self.active_index,
            window: self.window.clone(),
        };
        if !first.is_empty() {
            windows.push(first);
        }
        for win in &self.additional_windows {
            if !win.is_empty() {
                windows.push(win.clone());
            }
        }
        windows
    }

    pub fn has_tab_history(&self) -> bool {
        self.tabs.iter().any(SavedTab::has_history)
            || self
                .additional_windows
                .iter()
                .any(SavedWindowSession::has_tab_history)
    }

    pub fn clear_tab_history(&mut self) {
        for tab in &mut self.tabs {
            tab.clear_history();
        }
        for win in &mut self.additional_windows {
            win.clear_tab_history();
        }
    }

    #[must_use]
    pub fn without_tab_history(mut self) -> Self {
        self.clear_tab_history();
        self
    }

    #[must_use]
    pub fn load_from_file(path: &Path) -> Option<Self> {
        let content = std::fs::read_to_string(path).ok()?;
        let parsed = Self::parse(&content);
        if parsed.all_windows().is_empty() {
            None
        } else {
            Some(parsed)
        }
    }

    #[must_use]
    pub fn load_window_from_file(path: &Path) -> Option<SavedWindowPlacement> {
        let content = std::fs::read_to_string(path).ok()?;
        Self::parse(&content).window
    }

    /// Persists the saved browser session atomically to `path`.
    ///
    /// # Errors
    ///
    /// Returns an error if writing the session file to `path` fails.
    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, self.serialize(), "session.cfg.tmp")
    }

    pub fn restore_into(&self, state: &mut BrowserState) -> bool {
        self.restore_into_with_options(state, true)
    }

    pub fn restore_into_with_options(
        &self,
        state: &mut BrowserState,
        unload_background_tabs: bool,
    ) -> bool {
        if self.tabs.is_empty() {
            return false;
        }
        state.tabs.clear();
        state.active_tab = None;

        let target_idx = self.active_index.min(self.tabs.len() - 1);
        let mut target_id = None;

        for (idx, saved) in self.tabs.iter().enumerate() {
            let id = state.alloc_tab_id();
            let restored_url = if saved.url.trim().is_empty() && saved.history.is_empty() {
                InternalPage::NewTab.url().to_string()
            } else {
                saved.url.clone()
            };
            let mut tab = Tab::new_localized(id, restored_url, state.language);
            tab.pinned = saved.pinned;
            tab.pinned_show_title = saved.pinned && saved.pinned_show_title;
            if tab.internal_page().is_none() {
                let is_blank_default = tab.url.is_empty()
                    && (saved.title.is_empty()
                        || Language::ALL
                            .iter()
                            .any(|l| saved.title == l.strings().new_tab));
                if !is_blank_default && !saved.title.is_empty() {
                    tab.title.clone_from(&saved.title);
                    if tab.nav_entries.len() == 1 {
                        tab.nav_entries[0].title.clone_from(&saved.title);
                    }
                }
            }
            if !saved.history.is_empty() {
                tab.restore_nav_history(saved.history.clone(), saved.history_index, state.language);
            }
            tab.lifecycle = if tab.is_internal() {
                TabLifecycle::Loaded
            } else if saved.unloaded || (unload_background_tabs && idx != target_idx) {
                TabLifecycle::Unloaded
            } else {
                TabLifecycle::Loaded
            };
            if idx == target_idx {
                target_id = Some(id);
            }
            state.tabs.push(tab);
        }

        // Ensure pinned tabs always precede unpinned tabs in stable relative order.
        let (mut pinned_tabs, unpinned_tabs): (Vec<Tab>, Vec<Tab>) =
            state.tabs.drain(..).partition(|t| t.pinned);
        pinned_tabs.extend(unpinned_tabs);
        state.tabs = pinned_tabs;

        if let Some(active_id) = target_id {
            state.activate_tab_with_policy(active_id, false);
        }
        true
    }

    pub fn parse(content: &str) -> Self {
        let mut sections: Vec<Vec<&str>> = vec![Vec::new()];
        for raw_line in content.lines() {
            let trimmed = raw_line.trim();
            if trimmed == "[window]" {
                if !sections.last().is_some_and(Vec::is_empty) {
                    sections.push(Vec::new());
                }
                continue;
            }
            if let Some(section) = sections.last_mut() {
                section.push(raw_line);
            }
        }
        let windows: Vec<SavedWindowSession> = sections
            .into_iter()
            .map(SavedWindowSession::parse_lines)
            .filter(|w| !w.is_empty())
            .collect();
        Self::from_windows(windows)
    }

    #[must_use]
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        let primary = SavedWindowSession {
            tabs: self.tabs.clone(),
            active_index: self.active_index,
            window: self.window.clone(),
        };
        primary.serialize_into(&mut out);
        for extra in &self.additional_windows {
            if extra.is_empty() {
                continue;
            }
            out.push_str("\n[window]\n");
            extra.serialize_into(&mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{SavedSession, SavedTab};
    use crate::i18n::Language;
    use crate::tabs::{BrowserState, TabLifecycle};
    use crate::url::InternalPage;

    #[test]
    fn captures_browser_state_and_round_trips_escaped_session_text() {
        let mut state = BrowserState::default();
        let t1 = state.open_tab("https://example.com/a?x=1&y=2", true);
        state.tab_mut(t1).unwrap().title = "Title\twith\ttabs\nand\\slashes = #1".to_string();
        state.tab_mut(t1).unwrap().pinned = true;

        let t2 = state.open_tab(InternalPage::SETTINGS_DEFAULT.url(), true);
        let _t3 = state.open_tab("", false);
        state.activate_tab(t2);

        let snapshot = SavedSession::from_browser_state(&state);
        assert_eq!(snapshot.active_index, 1);
        assert_eq!(
            snapshot.tabs,
            vec![
                SavedTab::new(
                    "https://example.com/a?x=1&y=2",
                    "Title\twith\ttabs\nand\\slashes = #1",
                    true,
                ),
                SavedTab::new(
                    "vetra://settings/general",
                    "Settings \u{2014} General",
                    false
                ),
                SavedTab::new("", "New Tab", false),
            ]
        );

        let serialized = snapshot.serialize();
        let parsed = SavedSession::parse(&serialized);
        assert_eq!(parsed, snapshot);
    }

    #[test]
    fn clamps_out_of_range_active_index_and_persists_to_disk() {
        let parsed = SavedSession::parse(
            "# comment\nactive_index = 99\ntab = 0\thttps://a.test\tAlpha\ntab = 1\thttps://b.test\tBeta\n",
        );
        assert_eq!(parsed.active_index, 1);
        assert_eq!(parsed.tabs.len(), 2);
        assert!(!parsed.tabs[0].pinned);
        assert!(parsed.tabs[1].pinned);

        let unique = format!(
            "vetra-session-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let session_path = dir.join("session.cfg");
        assert!(SavedSession::load_from_file(&session_path).is_none());

        parsed
            .save_to_file(&session_path)
            .expect("save session.cfg");
        let loaded = SavedSession::load_from_file(&session_path).expect("load session.cfg");
        assert_eq!(loaded, parsed);
        assert!(!dir.join("session.cfg.tmp").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn round_trips_window_placement_fractional_dpi_and_window_only_sessions() {
        use super::SavedWindowPlacement;

        let mut state = BrowserState::default();
        state.open_tab("https://example.com", true);
        let win = SavedWindowPlacement::new(
            66.666_664,
            133.333_33,
            1440.5,
            900.25,
            true,
            Some("display-uuid-2".to_string()),
        )
        .expect("valid window placement");

        let session = SavedSession::from_browser_state_and_window(&state, Some(win.clone()));
        let serialized = session.serialize();
        assert!(!serialized.contains("window_minimized"));
        let parsed = SavedSession::parse(&serialized);
        assert_eq!(parsed, session);
        assert_eq!(parsed.window, Some(win.clone()));

        let minimized_win = win.clone().with_minimized(true).with_z_order(Some(2));
        let minimized_session =
            SavedSession::from_browser_state_and_window(&state, Some(minimized_win.clone()));
        let minimized_raw = minimized_session.serialize();
        assert!(minimized_raw.contains("window_minimized = true\n"));
        assert!(minimized_raw.contains("window_z_order = 2\n"));
        assert_eq!(SavedSession::parse(&minimized_raw), minimized_session);
        assert_eq!(
            SavedSession::parse(&minimized_raw).window,
            Some(minimized_win)
        );

        // Window-only session (no tabs) must still round-trip `load_window_from_file`
        let window_only = SavedSession {
            tabs: Vec::new(),
            active_index: 0,
            window: Some(
                SavedWindowPlacement::new(-1600.0, 40.0, 1200.0, 780.0, false, None)
                    .expect("valid negative-x placement"),
            ),
            additional_windows: Vec::new(),
        };
        let unique = format!(
            "vetra-session-win-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let path = dir.join("session.cfg");
        window_only
            .save_to_file(&path)
            .expect("save window-only session");
        assert_eq!(
            SavedSession::load_window_from_file(&path),
            window_only.window
        );
        let _ = std::fs::remove_dir_all(&dir);

        // Corrupt or incomplete window fields must safely resolve to `window: None`
        let corrupt = SavedSession::parse(
            "active_index = 0\nwindow_x = 100\nwindow_y = 100\nwindow_width = -50\nwindow_height = 600\ntab = 0\thttps://a.test\tA\n",
        );
        assert_eq!(corrupt.window, None);
        assert_eq!(corrupt.tabs.len(), 1);
    }

    #[test]
    fn round_trips_multiple_windows_in_session_file() {
        use super::{SavedWindowPlacement, SavedWindowSession};

        let mut s1 = BrowserState::default();
        s1.open_tab("https://one.test", true);
        let w1 = SavedWindowSession::from_browser_state_and_window(
            &s1,
            SavedWindowPlacement::new(10.0, 20.0, 1000.0, 700.0, false, None),
        );

        let mut s2 = BrowserState::default();
        s2.open_tab("https://two-a.test", true);
        let t2b = s2.open_tab("https://two-b.test", false);
        s2.activate_tab(t2b);
        let w2 = SavedWindowSession::from_browser_state_and_window(
            &s2,
            SavedWindowPlacement::new(40.0, 50.0, 1100.0, 750.0, true, None),
        );

        let mut s3 = BrowserState::default();
        s3.open_tab("https://three.test", true);
        let w3 = SavedWindowSession::from_browser_state_and_window(
            &s3,
            SavedWindowPlacement::new(70.0, 80.0, 1200.0, 800.0, false, None),
        );

        let multi = SavedSession::from_windows(vec![w1.clone(), w2.clone(), w3.clone()]);
        let serialized = multi.serialize();
        let parsed = SavedSession::parse(&serialized);
        assert_eq!(parsed, multi);
        assert_eq!(parsed.all_windows(), vec![w1, w2, w3]);
    }

    #[test]
    fn clearing_tab_history_strips_nav_chains_across_all_windows_without_losing_tabs() {
        use super::{SavedWindowPlacement, SavedWindowSession};
        use crate::i18n::Language;

        let mut s1 = BrowserState::default();
        let t1 = s1.open_tab("https://one-a.test", true);
        s1.tab_mut(t1).unwrap().pinned = true;
        let _ = s1
            .tab_mut(t1)
            .unwrap()
            .plan_user_url_navigation("https://one-b.test".to_string(), Language::English);
        let w1 = SavedWindowSession::from_browser_state_and_window(
            &s1,
            SavedWindowPlacement::new(10.0, 20.0, 1000.0, 700.0, false, None),
        );

        let mut s2 = BrowserState::default();
        let t2 = s2.open_tab("https://two-a.test", true);
        let _ = s2
            .tab_mut(t2)
            .unwrap()
            .plan_user_url_navigation("https://two-b.test".to_string(), Language::English);
        let _ = s2
            .tab_mut(t2)
            .unwrap()
            .plan_user_url_navigation("https://two-c.test".to_string(), Language::English);
        let _ = s2.tab_mut(t2).unwrap().plan_history_delta_navigation(-1);
        let w2 = SavedWindowSession::from_browser_state_and_window(
            &s2,
            SavedWindowPlacement::new(40.0, 50.0, 1100.0, 750.0, false, None),
        );

        let multi = SavedSession::from_windows(vec![w1, w2]);
        assert!(multi.has_tab_history());
        assert!(multi.serialize().contains("tab_nav = "));

        let stripped = multi.without_tab_history();
        assert!(!stripped.has_tab_history());
        let raw = stripped.serialize();
        assert!(!raw.contains("tab_nav"));

        let reparsed = SavedSession::parse(&raw);
        let wins = reparsed.all_windows();
        assert_eq!(wins.len(), 2);
        assert_eq!(wins[0].tabs[0].url, "https://one-b.test");
        assert!(wins[0].tabs[0].pinned);
        assert_eq!(wins[0].tabs[0].history, []);
        assert_eq!(wins[1].tabs[0].url, "https://two-b.test");
        assert_eq!(wins[1].tabs[0].history, []);
    }

    #[test]
    fn restore_session_preserves_order_titles_pinned_and_keeps_inactive_web_tabs_unloaded() {
        let mut empty_state = BrowserState::default();
        assert!(!SavedSession::default().restore_into(&mut empty_state));
        assert!(empty_state.tabs.is_empty());

        let saved = SavedSession {
            active_index: 1,
            window: None,
            additional_windows: Vec::new(),
            tabs: vec![
                SavedTab::new("https://rust-lang.org", "Rust Programming Language", true),
                SavedTab::new("https://docs.rs/gpui", "gpui - Rust", false),
                SavedTab::new("vetra://settings", "Settings", false),
            ],
        };

        let mut state = BrowserState::default();
        state.set_language(Language::Russian);
        assert!(saved.restore_into(&mut state));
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

        assert_eq!(state.tabs[2].url, "vetra://settings/general");
        assert_eq!(state.tabs[2].title, "Настройки \u{2014} Общие");
        assert_eq!(state.tabs[2].lifecycle, TabLifecycle::Loaded);

        assert_eq!(state.live_tab_count(), 1);
    }

    #[test]
    fn tab_navigation_stack_branches_steps_caps_duplicates_and_survives_session_restore() {
        let mut state = BrowserState::default();
        let tid = state.open_tab("vetra://newtab", true);
        {
            let tab = state.tab_mut(tid).unwrap();
            assert!(!tab.can_go_back);
            assert!(!tab.can_go_forward);

            tab.push_nav_entry("https://a.example", "Site A");
            tab.push_nav_entry("https://b.example", "Site B");
            tab.push_nav_entry("vetra://history", "History");
            assert_eq!(tab.nav_index, 3);
            assert!(tab.can_go_back);
            assert!(!tab.can_go_forward);
            assert_eq!(tab.back_nav_entries().len(), 3);
            assert_eq!(tab.back_nav_entries()[0].0, -1);
            assert_eq!(tab.back_nav_entries()[0].1.url, "https://b.example");

            let stepped = tab.step_nav_delta(-2).expect("step -2");
            assert_eq!(stepped.url, "https://a.example");
            assert_eq!(tab.url, "https://a.example");
            assert_eq!(tab.title, "Site A");
            assert!(tab.can_go_back);
            assert!(tab.can_go_forward);
            assert_eq!(tab.forward_nav_entries().len(), 2);
            assert_eq!(tab.forward_nav_entries()[0].0, 1);
            assert_eq!(tab.forward_nav_entries()[0].1.url, "https://b.example");
        }

        let dup_id = state.duplicate_tab(tid, false).expect("duplicate");
        assert!(state.unload_tab(tid));
        {
            let unloaded = state.tab_mut(tid).unwrap();
            assert_eq!(unloaded.lifecycle, TabLifecycle::Unloaded);
            assert!(unloaded.can_go_back);
            assert!(unloaded.can_go_forward);
        }
        {
            let dup = state.tab_mut(dup_id).unwrap();
            assert_eq!(dup.nav_index, 1);
            assert!(dup.can_go_back);
            assert!(dup.can_go_forward);
        }

        let saved = SavedSession::from_browser_state(&state);
        let reparsed = SavedSession::parse(&saved.serialize());
        assert_eq!(reparsed, saved);

        let mut restored = BrowserState::default();
        restored.set_language(Language::Russian);
        assert!(reparsed.restore_into(&mut restored));
        assert_eq!(restored.tabs[0].nav_index, 1);
        assert!(restored.tabs[0].can_go_back);
        assert!(restored.tabs[0].can_go_forward);
        assert_eq!(restored.tabs[0].nav_entries[0].title, "Новая вкладка");
        assert_eq!(restored.tabs[0].nav_entries[3].title, "История");

        let rtab = &mut restored.tabs[0];
        rtab.push_nav_entry("https://c.example", "Site C");
        assert_eq!(rtab.nav_entries.len(), 3);
        assert_eq!(rtab.nav_index, 2);
        assert!(!rtab.can_go_forward);
    }

    #[test]
    fn restore_session_persists_unloaded_flag_and_respects_background_unload_option() {
        let mut live_tab = SavedTab::new("https://one.example", "One", false);
        live_tab.unloaded = false;
        let mut unloaded_bg = SavedTab::new("https://two.example", "Two", false);
        unloaded_bg.unloaded = true;
        let mut unloaded_active = SavedTab::new("https://three.example", "Three", false);
        unloaded_active.unloaded = true;

        let saved = SavedSession {
            active_index: 2,
            window: None,
            additional_windows: Vec::new(),
            tabs: vec![live_tab, unloaded_bg, unloaded_active],
        };
        let serialized = saved.serialize();
        assert_eq!(serialized.matches("tab_unloaded = 1\n").count(), 2);
        let reparsed = SavedSession::parse(&serialized);
        assert_eq!(reparsed, saved);

        // 1. Default restore mode (unload_background_tabs = false):
        //    live background tab stays loaded; saved-unloaded background AND active tabs stay unloaded.
        let mut restored_keep = BrowserState::default();
        assert!(reparsed.restore_into_with_options(&mut restored_keep, false));
        assert_eq!(restored_keep.tabs[0].lifecycle, TabLifecycle::Loaded);
        assert_eq!(restored_keep.tabs[1].lifecycle, TabLifecycle::Unloaded);
        assert_eq!(restored_keep.tabs[2].lifecycle, TabLifecycle::Unloaded);
        assert_eq!(restored_keep.active_tab, Some(restored_keep.tabs[2].id));

        // 2. Forced background unload mode (unload_background_tabs = true):
        //    live background tab is forced unloaded; saved-unloaded active tab stays unloaded.
        let mut restored_unload = BrowserState::default();
        assert!(reparsed.restore_into_with_options(&mut restored_unload, true));
        assert_eq!(restored_unload.tabs[0].lifecycle, TabLifecycle::Unloaded);
        assert_eq!(restored_unload.tabs[1].lifecycle, TabLifecycle::Unloaded);
        assert_eq!(restored_unload.tabs[2].lifecycle, TabLifecycle::Unloaded);
        assert_eq!(restored_unload.active_tab, Some(restored_unload.tabs[2].id));

        // 3. Legacy session without tab_unloaded lines: all tabs default to unloaded = false.
        let legacy = "active_index = 1\ntab = 0\thttps://bg.example\tBG\ntab = 0\thttps://act.example\tAct\n";
        let parsed_legacy = SavedSession::parse(legacy);
        assert!(!parsed_legacy.tabs[0].unloaded);
        assert!(!parsed_legacy.tabs[1].unloaded);
        let mut restored_legacy = BrowserState::default();
        assert!(parsed_legacy.restore_into_with_options(&mut restored_legacy, false));
        assert_eq!(restored_legacy.tabs[0].lifecycle, TabLifecycle::Loaded);
        assert_eq!(restored_legacy.tabs[1].lifecycle, TabLifecycle::Active);
    }

    #[test]
    fn restore_session_normalizes_legacy_blank_tab_to_newtab_internal_page() {
        let saved = SavedSession {
            active_index: 0,
            window: None,
            additional_windows: Vec::new(),
            tabs: vec![SavedTab::new("", "New Tab", false)],
        };
        let mut restored = BrowserState::default();
        assert!(saved.restore_into_with_options(&mut restored, false));
        assert_eq!(restored.tabs[0].url, InternalPage::NewTab.url());
        assert_eq!(restored.tabs[0].internal_page(), Some(InternalPage::NewTab));
        assert_eq!(restored.tabs[0].lifecycle, TabLifecycle::Active);
    }

    #[test]
    fn settings_section_history_and_active_section_survive_session_restore() {
        use crate::url::SettingsSection;

        let mut state = BrowserState::default();
        state.set_language(Language::Russian);
        let tid = state.open_tab("vetra://settings", true);
        {
            let tab = state.tab_mut(tid).unwrap();
            assert_eq!(tab.url, "vetra://settings/general");
            assert_eq!(tab.title, "Настройки \u{2014} Общие");
            assert_eq!(
                tab.internal_page(),
                Some(InternalPage::Settings(SettingsSection::General))
            );
            assert!(!tab.can_go_back);

            let _ = tab.plan_user_url_navigation("vetra://settings/tabs", Language::Russian);
            assert_eq!(tab.url, "vetra://settings/tabs");
            assert_eq!(tab.title, "Настройки \u{2014} Вкладки");
            assert!(tab.can_go_back);

            let _ = tab.plan_user_url_navigation("vetra://settings/sites", Language::Russian);
            assert_eq!(tab.url, "vetra://settings/sites");
            assert_eq!(tab.title, "Настройки \u{2014} Сайты");
            assert_eq!(tab.nav_entries.len(), 3);

            // Step back once to `/tabs` before saving session.
            let _ = tab.plan_history_delta_navigation(-1);
            assert_eq!(tab.url, "vetra://settings/tabs");
            assert_eq!(tab.title, "Настройки \u{2014} Вкладки");
            assert!(tab.can_go_back);
            assert!(tab.can_go_forward);
        }

        let serialized = SavedSession::from_browser_state(&state).serialize();
        let parsed = SavedSession::parse(&serialized);
        let mut restored = BrowserState::default();
        restored.set_language(Language::Russian);
        assert!(parsed.restore_into(&mut restored));

        let rtab = &mut restored.tabs[0];
        assert_eq!(rtab.url, "vetra://settings/tabs");
        assert_eq!(rtab.title, "Настройки \u{2014} Вкладки");
        assert_eq!(
            rtab.internal_page(),
            Some(InternalPage::Settings(SettingsSection::TabsAndPanels))
        );
        assert!(rtab.can_go_back);
        assert!(rtab.can_go_forward);

        let _ = rtab.plan_history_delta_navigation(-1);
        assert_eq!(rtab.url, "vetra://settings/general");
        assert_eq!(rtab.title, "Настройки \u{2014} Общие");

        let _ = rtab.plan_history_delta_navigation(2);
        assert_eq!(rtab.url, "vetra://settings/sites");
        assert_eq!(rtab.title, "Настройки \u{2014} Сайты");
    }

    #[test]
    fn session_restore_normalizes_out_of_order_pinned_tabs_first_preserving_active() {
        let parsed = SavedSession::parse(
            "active_index = 2\n\
             tab = 0\thttps://u1.test\tU1\n\
             tab = 1\thttps://p1.test\tP1\n\
             tab = 0\thttps://u2.test\tU2\n\
             tab = 1\thttps://p2.test\tP2\n",
        );
        let mut restored = BrowserState::default();
        assert!(parsed.restore_into(&mut restored));

        let urls: Vec<&str> = restored.tabs.iter().map(|t| t.url.as_str()).collect();
        let pinned: Vec<bool> = restored.tabs.iter().map(|t| t.pinned).collect();
        assert_eq!(
            urls,
            vec![
                "https://p1.test",
                "https://p2.test",
                "https://u1.test",
                "https://u2.test"
            ]
        );
        assert_eq!(pinned, vec![true, true, false, false]);
        assert_eq!(
            restored.active_tab().map(|t| t.url.as_str()),
            Some("https://u2.test")
        );
    }

    #[test]
    fn session_roundtrips_pinned_show_title_and_ignores_it_for_unpinned_tabs() {
        let mut state = BrowserState::default();
        let p_icon = state.open_tab("https://icon.test", true);
        let p_title = state.open_tab("https://title.test", false);
        let u_tab = state.open_tab("https://normal.test", false);
        state.set_tab_pinned(p_icon, true);
        state.set_tab_pinned(p_title, true);
        assert!(state.set_tab_pinned_show_title(p_title, true));
        assert!(state.tab_mut(u_tab).is_some());

        let saved = SavedSession::from_browser_state(&state);
        let serialized = saved.serialize();
        assert!(serialized.contains("tab_pinned_show_title = 1"));
        let parsed = SavedSession::parse(&serialized);
        assert_eq!(parsed, saved);

        let mut restored = BrowserState::default();
        assert!(parsed.restore_into(&mut restored));
        assert!(restored.tabs[0].is_pinned_icon_only());
        assert!(restored.tabs[1].pinned && restored.tabs[1].pinned_show_title);
        assert!(!restored.tabs[1].is_pinned_icon_only());
        assert!(!restored.tabs[2].pinned && !restored.tabs[2].pinned_show_title);

        // Stray `tab_pinned_show_title = 1` on an unpinned tab is ignored on parse.
        let malformed = SavedSession::parse(
            "active_index = 0\n\
             tab = 0\thttps://u.test\tU\n\
             tab_pinned_show_title = 1\n",
        );
        assert!(!malformed.tabs[0].pinned_show_title);
    }
}
