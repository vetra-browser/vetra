use crate::history::HistoryRetention;
use crate::i18n::Language;
use crate::script::{format_shortcut_display, parse_browser_shortcut};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileHostOs {
    Windows,
    MacOs,
    LinuxOrOther,
}

impl ProfileHostOs {
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::LinuxOrOther
        }
    }
}

fn non_empty_os_path(raw: Option<&OsStr>) -> Option<PathBuf> {
    let os_str = raw?;
    if os_str.is_empty() {
        return None;
    }
    if let Some(utf8) = os_str.to_str() {
        let trimmed = utf8.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(PathBuf::from(trimmed));
    }
    Some(PathBuf::from(os_str))
}

pub fn resolve_profile_dir_from_env(
    os: ProfileHostOs,
    vetra_profile_dir: Option<&OsStr>,
    local_app_data: Option<&OsStr>,
    xdg_data_home: Option<&OsStr>,
    home_or_userprofile: Option<&OsStr>,
    fallback_cwd: &Path,
) -> PathBuf {
    if let Some(custom) = non_empty_os_path(vetra_profile_dir) {
        return custom;
    }

    match os {
        ProfileHostOs::Windows => {
            if let Some(local) = non_empty_os_path(local_app_data) {
                return local.join("Vetra").join("profile");
            }
            if let Some(user_dir) = non_empty_os_path(home_or_userprofile) {
                return user_dir
                    .join("AppData")
                    .join("Local")
                    .join("Vetra")
                    .join("profile");
            }
        }
        ProfileHostOs::MacOs => {
            if let Some(home) = non_empty_os_path(home_or_userprofile) {
                return home
                    .join("Library")
                    .join("Application Support")
                    .join("Vetra")
                    .join("profile");
            }
        }
        ProfileHostOs::LinuxOrOther => {
            if let Some(xdg) = non_empty_os_path(xdg_data_home) {
                return xdg.join("vetra").join("profile");
            }
            if let Some(home) = non_empty_os_path(home_or_userprofile) {
                return home
                    .join(".local")
                    .join("share")
                    .join("vetra")
                    .join("profile");
            }
        }
    }

    fallback_cwd.join("profile")
}

pub fn default_profile_dir() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    resolve_profile_dir_from_env(
        ProfileHostOs::current(),
        std::env::var_os("VETRA_PROFILE_DIR").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        home.as_deref(),
        &cwd,
    )
}

pub const DEFAULT_TAB_MIN_WIDTH_PX: u16 = 80;
pub const DEFAULT_TAB_MAX_WIDTH_PX: u16 = 240;
pub const TAB_MIN_WIDTH_LOWER_PX: u16 = 34;
pub const TAB_MIN_WIDTH_UPPER_PX: u16 = 240;
pub const TAB_MAX_WIDTH_LOWER_PX: u16 = 34;
pub const TAB_MAX_WIDTH_UPPER_PX: u16 = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabMinWidth {
    Auto,
    Px(u16),
}

impl Default for TabMinWidth {
    fn default() -> Self {
        Self::Px(DEFAULT_TAB_MIN_WIDTH_PX)
    }
}

impl TabMinWidth {
    pub fn resolve_px(self, theme_floor_px: u16) -> u16 {
        let floor = theme_floor_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let upper = TAB_MIN_WIDTH_UPPER_PX.max(floor);
        match self {
            Self::Auto => floor,
            Self::Px(px) => px.clamp(floor, upper),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShortcutGroup {
    Tabs,
    NumberedTabs,
    NavigationAndWindow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShortcutAction {
    NewTab,
    CloseTab,
    NextTab,
    PreviousTab,
    ReloadTab,
    GoBack,
    GoForward,
    FocusAddressBar,
    ToggleFullscreen,
    OpenHistory,
    OpenSettings,
    NewWindow,
    ExitApp,
    DuplicateTab,
    UnloadTab,
    UnloadOtherTabs,
    CloseOtherTabs,
    CloseTabsToRight,
    SelectTab1,
    SelectTab2,
    SelectTab3,
    SelectTab4,
    SelectTab5,
    SelectTab6,
    SelectTab7,
    SelectTab8,
    SelectLastTab,
}

impl ShortcutAction {
    pub const ALL: &'static [Self] = &[
        Self::NewTab,
        Self::CloseTab,
        Self::NextTab,
        Self::PreviousTab,
        Self::DuplicateTab,
        Self::UnloadTab,
        Self::UnloadOtherTabs,
        Self::CloseOtherTabs,
        Self::CloseTabsToRight,
        Self::SelectTab1,
        Self::SelectTab2,
        Self::SelectTab3,
        Self::SelectTab4,
        Self::SelectTab5,
        Self::SelectTab6,
        Self::SelectTab7,
        Self::SelectTab8,
        Self::SelectLastTab,
        Self::GoBack,
        Self::GoForward,
        Self::ReloadTab,
        Self::FocusAddressBar,
        Self::ToggleFullscreen,
        Self::OpenHistory,
        Self::OpenSettings,
        Self::NewWindow,
        Self::ExitApp,
    ];

    pub const fn group(self) -> ShortcutGroup {
        match self {
            Self::NewTab
            | Self::CloseTab
            | Self::NextTab
            | Self::PreviousTab
            | Self::DuplicateTab
            | Self::UnloadTab
            | Self::UnloadOtherTabs
            | Self::CloseOtherTabs
            | Self::CloseTabsToRight => ShortcutGroup::Tabs,
            Self::GoBack
            | Self::GoForward
            | Self::ReloadTab
            | Self::FocusAddressBar
            | Self::ToggleFullscreen
            | Self::OpenHistory
            | Self::OpenSettings
            | Self::NewWindow
            | Self::ExitApp => ShortcutGroup::NavigationAndWindow,
            Self::SelectTab1
            | Self::SelectTab2
            | Self::SelectTab3
            | Self::SelectTab4
            | Self::SelectTab5
            | Self::SelectTab6
            | Self::SelectTab7
            | Self::SelectTab8
            | Self::SelectLastTab => ShortcutGroup::NumberedTabs,
        }
    }

    pub const fn config_key(self) -> &'static str {
        match self {
            Self::NewTab => "new_tab",
            Self::CloseTab => "close_tab",
            Self::NextTab => "next_tab",
            Self::PreviousTab => "previous_tab",
            Self::ReloadTab => "reload_tab",
            Self::GoBack => "go_back",
            Self::GoForward => "go_forward",
            Self::FocusAddressBar => "focus_address_bar",
            Self::ToggleFullscreen => "toggle_fullscreen",
            Self::OpenHistory => "open_history",
            Self::OpenSettings => "open_settings",
            Self::NewWindow => "new_window",
            Self::ExitApp => "exit_app",
            Self::DuplicateTab => "duplicate_tab",
            Self::UnloadTab => "unload_tab",
            Self::UnloadOtherTabs => "unload_other_tabs",
            Self::CloseOtherTabs => "close_other_tabs",
            Self::CloseTabsToRight => "close_tabs_to_right",
            Self::SelectTab1 => "select_tab_1",
            Self::SelectTab2 => "select_tab_2",
            Self::SelectTab3 => "select_tab_3",
            Self::SelectTab4 => "select_tab_4",
            Self::SelectTab5 => "select_tab_5",
            Self::SelectTab6 => "select_tab_6",
            Self::SelectTab7 => "select_tab_7",
            Self::SelectTab8 => "select_tab_8",
            Self::SelectLastTab => "select_last_tab",
        }
    }

    pub fn from_config_key(key: &str) -> Option<Self> {
        let trimmed = key.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|action| action.config_key().eq_ignore_ascii_case(trimmed))
    }

    pub const fn default_shortcuts(self) -> &'static [&'static str] {
        match self {
            Self::NewTab => &["ctrl+t"],
            Self::CloseTab => &["ctrl+w", "ctrl+f4"],
            Self::NextTab => &["ctrl+tab", "ctrl+pagedown"],
            Self::PreviousTab => &["ctrl+shift+tab", "ctrl+pageup"],
            Self::ReloadTab => &["ctrl+r", "f5"],
            Self::GoBack => &["alt+left"],
            Self::GoForward => &["alt+right"],
            Self::FocusAddressBar => &["ctrl+l", "alt+d", "f6"],
            Self::ToggleFullscreen => &["f11"],
            Self::OpenHistory => &["ctrl+h"],
            Self::OpenSettings => &["ctrl+,"],
            Self::NewWindow => &["ctrl+n"],
            Self::ExitApp => &["ctrl+shift+q"],
            Self::DuplicateTab
            | Self::UnloadTab
            | Self::UnloadOtherTabs
            | Self::CloseOtherTabs
            | Self::CloseTabsToRight => &[],
            Self::SelectTab1 => &["ctrl+1"],
            Self::SelectTab2 => &["ctrl+2"],
            Self::SelectTab3 => &["ctrl+3"],
            Self::SelectTab4 => &["ctrl+4"],
            Self::SelectTab5 => &["ctrl+5"],
            Self::SelectTab6 => &["ctrl+6"],
            Self::SelectTab7 => &["ctrl+7"],
            Self::SelectTab8 => &["ctrl+8"],
            Self::SelectLastTab => &["ctrl+9"],
        }
    }

    pub const fn title(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::NewTab => s.shortcut_new_tab,
            Self::CloseTab => s.shortcut_close_tab,
            Self::NextTab => s.shortcut_next_tab,
            Self::PreviousTab => s.shortcut_previous_tab,
            Self::ReloadTab => s.shortcut_reload_tab,
            Self::GoBack => s.shortcut_go_back,
            Self::GoForward => s.shortcut_go_forward,
            Self::FocusAddressBar => s.shortcut_focus_address_bar,
            Self::ToggleFullscreen => s.shortcut_toggle_fullscreen,
            Self::OpenHistory => s.shortcut_open_history,
            Self::OpenSettings => s.shortcut_open_settings,
            Self::NewWindow => s.shortcut_new_window,
            Self::ExitApp => s.shortcut_exit_app,
            Self::DuplicateTab => s.shortcut_duplicate_tab,
            Self::UnloadTab => s.shortcut_unload_tab,
            Self::UnloadOtherTabs => s.shortcut_unload_other_tabs,
            Self::CloseOtherTabs => s.shortcut_close_other_tabs,
            Self::CloseTabsToRight => s.shortcut_close_tabs_to_right,
            Self::SelectTab1 => s.shortcut_select_tab_1,
            Self::SelectTab2 => s.shortcut_select_tab_2,
            Self::SelectTab3 => s.shortcut_select_tab_3,
            Self::SelectTab4 => s.shortcut_select_tab_4,
            Self::SelectTab5 => s.shortcut_select_tab_5,
            Self::SelectTab6 => s.shortcut_select_tab_6,
            Self::SelectTab7 => s.shortcut_select_tab_7,
            Self::SelectTab8 => s.shortcut_select_tab_8,
            Self::SelectLastTab => s.shortcut_select_last_tab,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutBindings {
    entries: Vec<(ShortcutAction, Vec<String>)>,
}

impl Default for ShortcutBindings {
    fn default() -> Self {
        let entries = ShortcutAction::ALL
            .iter()
            .copied()
            .map(|action| {
                let defaults = action
                    .default_shortcuts()
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect();
                (action, defaults)
            })
            .collect();
        Self { entries }
    }
}

fn split_shortcut_list(raw: &str) -> Vec<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let mut parts = Vec::new();
    let mut seg_start = 0usize;
    let mut last_non_ws: Option<char> = None;

    for (byte_idx, ch) in trimmed.char_indices() {
        if (ch == '|' || ch == ',')
            && matches!(last_non_ws, Some(prev) if prev != '+' && prev != '-')
        {
            let segment = trimmed[seg_start..byte_idx].trim();
            if !segment.is_empty() {
                parts.push(segment);
            }
            seg_start = byte_idx + ch.len_utf8();
            last_non_ws = None;
        } else if !ch.is_whitespace() {
            last_non_ws = Some(ch);
        }
    }

    let tail = trimmed[seg_start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

impl ShortcutBindings {
    fn from_explicit_overrides(overrides: &[(ShortcutAction, Vec<String>)]) -> Self {
        let mut result = Self::default();
        if overrides.is_empty() {
            return result;
        }

        let mut claimed = HashSet::new();
        let mut explicit_actions = HashSet::new();
        let mut deduped_overrides: Vec<(ShortcutAction, Vec<String>)> =
            Vec::with_capacity(overrides.len());

        for (action, list) in overrides {
            explicit_actions.insert(*action);
            let mut clean = Vec::with_capacity(list.len());
            for item in list {
                if claimed.insert(item.clone()) {
                    clean.push(item.clone());
                }
            }
            deduped_overrides.push((*action, clean));
        }

        for (action, slots) in &mut result.entries {
            if let Some((_, custom)) = deduped_overrides.iter().find(|(a, _)| a == action) {
                *slots = custom.clone();
            } else if !explicit_actions.contains(action) {
                slots.retain(|s| !claimed.contains(s));
            }
        }
        result
    }

    fn slot_mut(&mut self, action: ShortcutAction) -> &mut Vec<String> {
        if let Some(pos) = self.entries.iter().position(|(a, _)| *a == action) {
            return &mut self.entries[pos].1;
        }
        self.entries.push((action, Vec::new()));
        &mut self.entries.last_mut().expect("pushed entry").1
    }

    pub fn shortcuts_for(&self, action: ShortcutAction) -> &[String] {
        self.entries
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, list)| list.as_slice())
            .unwrap_or(&[])
    }

    pub fn action_for_shortcut(&self, shortcut: &str) -> Option<ShortcutAction> {
        let canonical = parse_browser_shortcut(shortcut)?;
        self.entries
            .iter()
            .find(|(_, list)| list.iter().any(|s| s == &canonical))
            .map(|(action, _)| *action)
    }

    pub fn all_canonical_shortcuts(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (_, list) in &self.entries {
            for sc in list {
                if !out.contains(sc) {
                    out.push(sc.clone());
                }
            }
        }
        out
    }

    pub fn primary_display(&self, action: ShortcutAction) -> Option<String> {
        self.shortcuts_for(action)
            .first()
            .and_then(|sc| format_shortcut_display(sc))
    }

    pub fn is_action_default(&self, action: ShortcutAction) -> bool {
        let current = self.shortcuts_for(action);
        let defaults = action.default_shortcuts();
        current.len() == defaults.len() && current.iter().zip(defaults).all(|(a, b)| a == b)
    }

    pub fn is_all_default(&self) -> bool {
        ShortcutAction::ALL
            .iter()
            .copied()
            .all(|action| self.is_action_default(action))
    }

    pub fn find_conflict(
        &self,
        target_action: ShortcutAction,
        shortcut: &str,
    ) -> Option<ShortcutAction> {
        let canonical = parse_browser_shortcut(shortcut)?;
        self.entries
            .iter()
            .find(|(action, list)| {
                *action != target_action && list.iter().any(|existing| existing == &canonical)
            })
            .map(|(action, _)| *action)
    }

    pub fn assign_shortcut(
        &mut self,
        action: ShortcutAction,
        replace_index: Option<usize>,
        shortcut: &str,
        force_steal: bool,
    ) -> Result<(), ShortcutAction> {
        let Some(canonical) = parse_browser_shortcut(shortcut) else {
            return Ok(());
        };
        if let Some(conflicting) = self.find_conflict(action, &canonical) {
            if !force_steal {
                return Err(conflicting);
            }
            self.slot_mut(conflicting).retain(|s| s != &canonical);
        }

        let slots = self.slot_mut(action);
        if let Some(idx) = replace_index
            && idx < slots.len()
        {
            slots[idx] = canonical.clone();
            let mut i = 0;
            while i < slots.len() {
                if i != idx && slots[i] == canonical {
                    slots.remove(i);
                } else {
                    i += 1;
                }
            }
        } else if !slots.contains(&canonical) {
            slots.push(canonical);
        }
        Ok(())
    }

    pub fn remove_shortcut_at(&mut self, action: ShortcutAction, index: usize) -> bool {
        let slots = self.slot_mut(action);
        if index < slots.len() {
            slots.remove(index);
            true
        } else {
            false
        }
    }

    pub fn find_reset_conflict(&self, action: ShortcutAction) -> Option<(String, ShortcutAction)> {
        for &default_sc in action.default_shortcuts() {
            if let Some(other) = self.find_conflict(action, default_sc) {
                return Some((default_sc.to_string(), other));
            }
        }
        None
    }

    pub fn reset_action(
        &mut self,
        action: ShortcutAction,
        force_steal: bool,
    ) -> Result<(), (String, ShortcutAction)> {
        if !force_steal && let Some(conflict) = self.find_reset_conflict(action) {
            return Err(conflict);
        }
        let defaults: Vec<String> = action
            .default_shortcuts()
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        for (_, slots) in &mut self.entries {
            slots.retain(|s| !defaults.contains(s));
        }
        *self.slot_mut(action) = defaults;
        Ok(())
    }

    pub fn reset_all(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolbarItem {
    TabStrip,
    Back,
    Forward,
    Reload,
    AddressBar,
    History,
    Menu,
    Spacer,
}

impl ToolbarItem {
    pub const ALL_ITEMS: [Self; 8] = [
        Self::TabStrip,
        Self::Back,
        Self::Forward,
        Self::Reload,
        Self::AddressBar,
        Self::History,
        Self::Menu,
        Self::Spacer,
    ];

    pub const DEFAULT_TAB_BAR_ORDER: [Self; 1] = [Self::TabStrip];

    pub const DEFAULT_ORDER: [Self; 6] = [
        Self::Back,
        Self::Forward,
        Self::Reload,
        Self::AddressBar,
        Self::Menu,
        Self::Spacer,
    ];

    pub const fn is_repeatable(self) -> bool {
        matches!(self, Self::Spacer)
    }

    pub const fn config_key(self) -> &'static str {
        match self {
            Self::TabStrip => "tab_strip",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
            Self::AddressBar => "address_bar",
            Self::History => "history",
            Self::Menu => "menu",
            Self::Spacer => "spacer",
        }
    }

    pub fn from_config_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "tab_strip" | "tab-strip" | "tabs" => Some(Self::TabStrip),
            "back" => Some(Self::Back),
            "forward" => Some(Self::Forward),
            "reload" => Some(Self::Reload),
            "address_bar" | "address-bar" | "address" => Some(Self::AddressBar),
            "history" => Some(Self::History),
            "menu" => Some(Self::Menu),
            "spacer" | "space" => Some(Self::Spacer),
            _ => None,
        }
    }

    pub fn default_tab_bar_order() -> Vec<Self> {
        Self::DEFAULT_TAB_BAR_ORDER.to_vec()
    }

    pub fn default_order() -> Vec<Self> {
        Self::DEFAULT_ORDER.to_vec()
    }

    pub fn parse_raw_list(raw: &str) -> Vec<Self> {
        raw.split(',').filter_map(Self::from_config_key).collect()
    }

    /// Parses a comma-separated order list, deduplicating entries and appending
    /// any missing default url-bar items so no control can become permanently unreachable.
    pub fn parse_order(raw: &str) -> Vec<Self> {
        let mut items = Vec::with_capacity(Self::DEFAULT_ORDER.len());
        for item in Self::parse_raw_list(raw) {
            if item != Self::TabStrip && !items.contains(&item) {
                items.push(item);
            }
        }
        for &default_item in &Self::DEFAULT_ORDER {
            if !items.contains(&default_item) {
                items.push(default_item);
            }
        }
        items
    }

    /// Deduplicates non-repeatable items across both chrome panels while allowing
    /// multiple repeatable items (such as `Spacer`) and preserving intentionally
    /// removed items so they stay in the customize palette instead of reappearing.
    pub fn reconcile_panels(tab_items: &mut Vec<Self>, url_items: &mut Vec<Self>) {
        let mut seen = Vec::with_capacity(Self::ALL_ITEMS.len());
        tab_items.retain(|item| {
            if item.is_repeatable() {
                return true;
            }
            if seen.contains(item) {
                false
            } else {
                seen.push(*item);
                true
            }
        });
        url_items.retain(|item| {
            if item.is_repeatable() {
                return true;
            }
            if seen.contains(item) {
                false
            } else {
                seen.push(*item);
                true
            }
        });
    }

    pub fn format_order(items: &[Self]) -> String {
        items
            .iter()
            .map(|item| item.config_key())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WindowControlsSide {
    #[default]
    Right,
    Left,
}

impl WindowControlsSide {
    pub fn config_key(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
        }
    }

    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "right" => Some(Self::Right),
            "left" => Some(Self::Left),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub language: Language,
    pub animations: bool,
    pub system_window_frame: bool,
    pub auto_hide_tabs: bool,
    pub restore_previous_tabs: bool,
    pub history_retention: HistoryRetention,
    pub auto_load_unloaded_tabs: bool,
    pub hide_back_when_empty: bool,
    pub hide_forward_when_empty: bool,
    pub tab_bar_items: Vec<ToolbarItem>,
    pub url_bar_items: Vec<ToolbarItem>,
    pub tab_bar_above_url_bar: bool,
    pub window_controls_side: WindowControlsSide,
    pub tab_min_width: TabMinWidth,
    pub tab_max_width_px: u16,
    pub shortcuts: ShortcutBindings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            animations: true,
            system_window_frame: false,
            auto_hide_tabs: false,
            restore_previous_tabs: true,
            history_retention: HistoryRetention::default(),
            auto_load_unloaded_tabs: true,
            hide_back_when_empty: false,
            hide_forward_when_empty: false,
            tab_bar_items: ToolbarItem::default_tab_bar_order(),
            url_bar_items: ToolbarItem::default_order(),
            tab_bar_above_url_bar: true,
            window_controls_side: WindowControlsSide::default(),
            tab_min_width: TabMinWidth::default(),
            tab_max_width_px: DEFAULT_TAB_MAX_WIDTH_PX,
            shortcuts: ShortcutBindings::default(),
        }
    }
}

impl AppSettings {
    pub fn load_from_file(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, self.serialize())
    }

    /// Returns `true` when any setting that only takes effect on launch differs from `startup`.
    pub fn requires_restart_vs(&self, startup: &Self) -> bool {
        self.system_window_frame != startup.system_window_frame
    }

    pub fn parse(content: &str) -> Self {
        let mut settings = Self::default();
        let mut explicit_shortcuts: Vec<(ShortcutAction, Vec<String>)> = Vec::new();
        let mut saw_tab_bar_items = false;
        let mut saw_url_bar_items = false;
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                let value = value.trim();
                if key == "language" {
                    if let Some(lang) = Language::parse(value) {
                        settings.language = lang;
                    }
                } else if key == "animations"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.animations = parsed;
                } else if key == "system_window_frame"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.system_window_frame = parsed;
                } else if key == "auto_hide_tabs"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.auto_hide_tabs = parsed;
                } else if key == "restore_previous_tabs"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.restore_previous_tabs = parsed;
                } else if key == "history_retention"
                    && let Some(parsed) = HistoryRetention::parse_config_key(value)
                {
                    settings.history_retention = parsed;
                } else if key == "auto_load_unloaded_tabs"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.auto_load_unloaded_tabs = parsed;
                } else if key == "hide_back_when_empty"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.hide_back_when_empty = parsed;
                } else if key == "hide_forward_when_empty"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.hide_forward_when_empty = parsed;
                } else if key == "tab_bar_items" {
                    settings.tab_bar_items = ToolbarItem::parse_raw_list(value);
                    saw_tab_bar_items = true;
                } else if key == "url_bar_items" {
                    settings.url_bar_items = ToolbarItem::parse_raw_list(value);
                    saw_url_bar_items = true;
                } else if key == "tab_bar_above_url_bar"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.tab_bar_above_url_bar = parsed;
                } else if key == "window_controls_side"
                    && let Some(parsed) = WindowControlsSide::parse_config_key(value)
                {
                    settings.window_controls_side = parsed;
                } else if key == "tab_min_width" {
                    if value.eq_ignore_ascii_case("auto") {
                        settings.tab_min_width = TabMinWidth::Auto;
                    } else if let Ok(parsed) = value.parse::<i32>() {
                        settings.tab_min_width =
                            if parsed <= 0 {
                                TabMinWidth::Auto
                            } else {
                                TabMinWidth::Px(parsed.clamp(
                                    TAB_MIN_WIDTH_LOWER_PX as i32,
                                    TAB_MIN_WIDTH_UPPER_PX as i32,
                                ) as u16)
                            };
                    }
                } else if key == "tab_max_width"
                    && let Ok(parsed) = value.parse::<i32>()
                {
                    settings.tab_max_width_px = parsed
                        .clamp(TAB_MAX_WIDTH_LOWER_PX as i32, TAB_MAX_WIDTH_UPPER_PX as i32)
                        as u16;
                } else if let Some(action_key) = key.strip_prefix("shortcut.")
                    && let Some(action) = ShortcutAction::from_config_key(action_key)
                {
                    let mut parsed_list = Vec::new();
                    for part in split_shortcut_list(value) {
                        if let Some(canonical) = parse_browser_shortcut(part)
                            && !parsed_list.contains(&canonical)
                        {
                            parsed_list.push(canonical);
                        }
                    }
                    if let Some((_, existing)) =
                        explicit_shortcuts.iter_mut().find(|(a, _)| *a == action)
                    {
                        *existing = parsed_list;
                    } else {
                        explicit_shortcuts.push((action, parsed_list));
                    }
                }
            }
        }
        if saw_tab_bar_items || saw_url_bar_items {
            ToolbarItem::reconcile_panels(&mut settings.tab_bar_items, &mut settings.url_bar_items);
        }
        if let TabMinWidth::Px(min_px) = settings.tab_min_width
            && settings.tab_max_width_px < min_px
        {
            settings.tab_max_width_px = min_px;
        }
        if !explicit_shortcuts.is_empty() {
            settings.shortcuts = ShortcutBindings::from_explicit_overrides(&explicit_shortcuts);
        }
        settings
    }

    pub fn serialize(&self) -> String {
        let min_str = match self.tab_min_width {
            TabMinWidth::Auto => "auto".to_string(),
            TabMinWidth::Px(px) => px.to_string(),
        };
        let mut out = format!(
            "language = {}\nanimations = {}\nsystem_window_frame = {}\nauto_hide_tabs = {}\nrestore_previous_tabs = {}\nhistory_retention = {}\nauto_load_unloaded_tabs = {}\nhide_back_when_empty = {}\nhide_forward_when_empty = {}\ntab_bar_items = {}\nurl_bar_items = {}\ntab_bar_above_url_bar = {}\nwindow_controls_side = {}\ntab_min_width = {}\ntab_max_width = {}\n",
            self.language.code(),
            self.animations,
            self.system_window_frame,
            self.auto_hide_tabs,
            self.restore_previous_tabs,
            self.history_retention.config_key(),
            self.auto_load_unloaded_tabs,
            self.hide_back_when_empty,
            self.hide_forward_when_empty,
            ToolbarItem::format_order(&self.tab_bar_items),
            ToolbarItem::format_order(&self.url_bar_items),
            self.tab_bar_above_url_bar,
            self.window_controls_side.config_key(),
            min_str,
            self.tab_max_width_px,
        );
        for &action in ShortcutAction::ALL {
            let list = self.shortcuts.shortcuts_for(action);
            if list.is_empty() {
                out.push_str(&format!("shortcut.{} = none\n", action.config_key()));
            } else {
                let formatted: Vec<String> = list
                    .iter()
                    .map(|sc| format_shortcut_display(sc).unwrap_or_else(|| sc.clone()))
                    .collect();
                out.push_str(&format!(
                    "shortcut.{} = {}\n",
                    action.config_key(),
                    formatted.join(" | ")
                ));
            }
        }
        out
    }

    pub fn set_tab_min_width_px(&mut self, width_px: u16) {
        let clamped = width_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX);
        self.tab_min_width = TabMinWidth::Px(clamped);
        if self.tab_max_width_px < clamped {
            self.tab_max_width_px = clamped.clamp(TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        }
    }

    pub fn set_tab_min_width_with_floor_px(&mut self, width_px: u16, min_floor_px: u16) {
        let floor = min_floor_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let upper = TAB_MIN_WIDTH_UPPER_PX.max(floor);
        let clamped = width_px.clamp(floor, upper);
        if clamped <= floor {
            self.tab_min_width = TabMinWidth::Auto;
            if self.tab_max_width_px < floor {
                self.tab_max_width_px = floor;
            }
        } else {
            self.tab_min_width = TabMinWidth::Px(clamped);
            if self.tab_max_width_px < clamped {
                self.tab_max_width_px = clamped.clamp(floor, TAB_MAX_WIDTH_UPPER_PX);
            }
        }
    }

    pub fn set_tab_max_width_px(&mut self, width_px: u16) {
        let clamped = width_px.clamp(TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        self.tab_max_width_px = clamped;
        if let TabMinWidth::Px(cur_min) = self.tab_min_width
            && cur_min > clamped
        {
            self.tab_min_width =
                TabMinWidth::Px(clamped.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX));
        }
    }

    pub fn set_tab_max_width_with_floor_px(&mut self, width_px: u16, min_floor_px: u16) {
        let floor = min_floor_px.clamp(TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let clamped = width_px.clamp(floor, TAB_MAX_WIDTH_UPPER_PX);
        self.tab_max_width_px = clamped;
        let min_upper = TAB_MIN_WIDTH_UPPER_PX.max(floor);
        if let TabMinWidth::Px(cur_min) = self.tab_min_width {
            if cur_min > clamped {
                if clamped <= floor {
                    self.tab_min_width = TabMinWidth::Auto;
                } else {
                    self.tab_min_width = TabMinWidth::Px(clamped.clamp(floor, min_upper));
                }
            } else if cur_min <= floor {
                self.tab_min_width = TabMinWidth::Auto;
            }
        }
    }
}

fn parse_bool(value: &str) -> Result<bool, ()> {
    if value.eq_ignore_ascii_case("true") || value == "1" {
        Ok(true)
    } else if value.eq_ignore_ascii_case("false") || value == "0" {
        Ok(false)
    } else {
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AppSettings, HistoryRetention, ProfileHostOs, ShortcutAction, TabMinWidth, ToolbarItem,
        WindowControlsSide, resolve_profile_dir_from_env,
    };
    use crate::i18n::Language;
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    #[test]
    fn defaults_to_english_animations_enabled_auto_hide_disabled_and_restore_tabs_enabled() {
        let settings = AppSettings::default();
        assert_eq!(settings.language, Language::English);
        assert!(settings.animations);
        assert!(!settings.system_window_frame);
        assert!(!settings.auto_hide_tabs);
        assert!(settings.restore_previous_tabs);
        assert!(settings.auto_load_unloaded_tabs);
        assert_eq!(settings.tab_min_width, TabMinWidth::Px(80));
        assert_eq!(settings.tab_max_width_px, 240);
    }

    #[test]
    fn round_trips_auto_load_unloaded_tabs_and_defaults_true_on_legacy_files() {
        let legacy = "language = ru\nrestore_previous_tabs = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(parsed_legacy.auto_load_unloaded_tabs);

        let mut custom = AppSettings::default();
        custom.auto_load_unloaded_tabs = false;
        let serialized = custom.serialize();
        assert!(serialized.contains("auto_load_unloaded_tabs = false\n"));
        assert_eq!(AppSettings::parse(&serialized), custom);
    }

    #[test]
    fn round_trips_system_window_frame_and_defaults_false_on_legacy_files() {
        let legacy = "language = ru\nanimations = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(!parsed_legacy.system_window_frame);

        let startup = AppSettings::default();
        assert!(!startup.requires_restart_vs(&startup));

        let mut custom = AppSettings::default();
        custom.system_window_frame = true;
        assert!(custom.requires_restart_vs(&startup));
        let serialized = custom.serialize();
        assert!(serialized.contains("system_window_frame = true\n"));
        assert_eq!(AppSettings::parse(&serialized), custom);

        custom.system_window_frame = false;
        assert!(!custom.requires_restart_vs(&startup));
    }

    #[test]
    fn round_trips_settings_text() {
        let en_enabled = AppSettings {
            language: Language::English,
            animations: true,
            system_window_frame: true,
            auto_hide_tabs: true,
            restore_previous_tabs: true,
            history_retention: HistoryRetention::Month1,
            auto_load_unloaded_tabs: true,
            hide_back_when_empty: true,
            hide_forward_when_empty: false,
            tab_bar_items: ToolbarItem::default_tab_bar_order(),
            url_bar_items: ToolbarItem::default_order(),
            tab_bar_above_url_bar: true,
            window_controls_side: WindowControlsSide::Right,
            tab_min_width: TabMinWidth::Auto,
            tab_max_width_px: 280,
            shortcuts: super::ShortcutBindings::default(),
        };
        let en_text = en_enabled.serialize();
        assert!(en_text.contains("tab_min_width = auto\n"));
        assert!(en_text.contains("hide_back_when_empty = true\n"));
        assert!(en_text.contains("hide_forward_when_empty = false\n"));
        assert_eq!(AppSettings::parse(&en_text), en_enabled);

        let ru_disabled = AppSettings {
            language: Language::Russian,
            animations: false,
            system_window_frame: false,
            auto_hide_tabs: false,
            restore_previous_tabs: false,
            history_retention: HistoryRetention::Never,
            auto_load_unloaded_tabs: false,
            hide_back_when_empty: false,
            hide_forward_when_empty: true,
            tab_bar_items: ToolbarItem::default_tab_bar_order(),
            url_bar_items: vec![
                ToolbarItem::Menu,
                ToolbarItem::AddressBar,
                ToolbarItem::Back,
                ToolbarItem::Forward,
                ToolbarItem::Reload,
                ToolbarItem::Spacer,
            ],
            tab_bar_above_url_bar: false,
            window_controls_side: WindowControlsSide::Left,
            tab_min_width: TabMinWidth::Px(110),
            tab_max_width_px: 200,
            shortcuts: super::ShortcutBindings::default(),
        };
        assert_eq!(AppSettings::parse(&ru_disabled.serialize()), ru_disabled);
    }

    #[test]
    fn clamps_and_couples_tab_min_and_max_widths() {
        let legacy = "language = en\nanimations = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert_eq!(parsed_legacy.tab_min_width, TabMinWidth::Px(80));
        assert_eq!(parsed_legacy.tab_max_width_px, 240);

        let auto_upper = "tab_min_width = AUTO\ntab_max_width = 180\n";
        let parsed_auto = AppSettings::parse(auto_upper);
        assert_eq!(parsed_auto.tab_min_width, TabMinWidth::Auto);
        assert_eq!(parsed_auto.tab_min_width.resolve_px(57), 57);
        assert_eq!(parsed_auto.tab_min_width.resolve_px(66), 66);

        let out_of_bounds = "tab_min_width = 12\ntab_max_width = 999\n";
        let clamped = AppSettings::parse(out_of_bounds);
        assert_eq!(clamped.tab_min_width, TabMinWidth::Px(34));
        assert_eq!(clamped.tab_max_width_px, 400);

        let inverted = "tab_min_width = 190\ntab_max_width = 120\n";
        let normalized = AppSettings::parse(inverted);
        assert_eq!(normalized.tab_min_width, TabMinWidth::Px(190));
        assert_eq!(normalized.tab_max_width_px, 190);

        let mut s = AppSettings::default();
        s.set_tab_max_width_px(120);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(80));
        assert_eq!(s.tab_max_width_px, 120);

        // Dragging min width past max width pushes max width up with it.
        s.set_tab_min_width_px(165);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(165));
        assert_eq!(s.tab_max_width_px, 165);

        // Dragging max width below min width pushes min width down with it.
        s.set_tab_max_width_px(56);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(56));
        assert_eq!(s.tab_max_width_px, 56);

        // Dragging min slider to or below the theme's adaptive floor switches into `TabMinWidth::Auto`
        // so subsequent theme edits (e.g. 74px -> 57px) follow the theme down automatically.
        s.set_tab_min_width_with_floor_px(74, 74);
        assert_eq!(s.tab_min_width, TabMinWidth::Auto);
        assert_eq!(s.tab_min_width.resolve_px(57), 57);
        assert_eq!(s.tab_max_width_px, 74);

        // Dragging 1px above the theme floor switches back to an explicit pixel width.
        s.set_tab_min_width_with_floor_px(75, 74);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(75));

        s.set_tab_max_width_with_floor_px(60, 74);
        assert_eq!(s.tab_min_width, TabMinWidth::Auto);
        assert_eq!(s.tab_max_width_px, 74);

        s.set_tab_min_width_with_floor_px(250, 270);
        assert_eq!(s.tab_min_width, TabMinWidth::Auto);
        assert_eq!(s.tab_min_width.resolve_px(270), 270);
        assert_eq!(s.tab_max_width_px, 270);
    }

    #[test]
    fn parses_legacy_files_comments_whitespace_and_ignores_unknown_keys() {
        let legacy = "\n# Vetra settings\nunknown = 123\n  auto_hide_tabs = TRUE  \n";
        let settings = AppSettings::parse(legacy);
        assert_eq!(settings.language, Language::English);
        assert!(
            settings.animations,
            "legacy settings.cfg without animations must default to true"
        );
        assert!(settings.auto_hide_tabs);
        assert!(
            settings.restore_previous_tabs,
            "legacy settings.cfg without restore_previous_tabs must default to true"
        );

        let ru_raw =
            "language = RU\nanimations = 0\nauto_hide_tabs = 0\nrestore_previous_tabs = 0\n";
        let ru_settings = AppSettings::parse(ru_raw);
        assert_eq!(ru_settings.language, Language::Russian);
        assert!(!ru_settings.animations);
        assert!(!ru_settings.auto_hide_tabs);
        assert!(!ru_settings.restore_previous_tabs);

        let invalid = "language = klingon\nanimations = maybe\nauto_hide_tabs = maybe\nrestore_previous_tabs = maybe\n";
        let fallback = AppSettings::parse(invalid);
        assert_eq!(fallback.language, Language::English);
        assert!(fallback.animations);
        assert!(!fallback.auto_hide_tabs);
        assert!(fallback.restore_previous_tabs);
    }

    #[test]
    fn resolves_os_default_profile_dirs_and_vetra_profile_dir_override() {
        let cwd = Path::new("D:\\work");

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                None,
                Some(OsStr::new("C:\\Users\\alexw\\AppData\\Local")),
                None,
                Some(OsStr::new("C:\\Users\\alexw")),
                cwd,
            ),
            PathBuf::from("C:\\Users\\alexw\\AppData\\Local")
                .join("Vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                Some(OsStr::new("   ")),
                None,
                None,
                Some(OsStr::new("C:\\Users\\alexw")),
                cwd,
            ),
            PathBuf::from("C:\\Users\\alexw")
                .join("AppData")
                .join("Local")
                .join("Vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::MacOs,
                None,
                None,
                None,
                Some(OsStr::new("/Users/alex")),
                cwd,
            ),
            PathBuf::from("/Users/alex")
                .join("Library")
                .join("Application Support")
                .join("Vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::LinuxOrOther,
                None,
                None,
                Some(OsStr::new("/home/alex/.xdg-data")),
                Some(OsStr::new("/home/alex")),
                cwd,
            ),
            PathBuf::from("/home/alex/.xdg-data")
                .join("vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::LinuxOrOther,
                None,
                None,
                None,
                Some(OsStr::new("/home/alex")),
                cwd,
            ),
            PathBuf::from("/home/alex")
                .join(".local")
                .join("share")
                .join("vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                Some(OsStr::new("D:\\portable\\my-profile")),
                Some(OsStr::new("C:\\Users\\alexw\\AppData\\Local")),
                None,
                Some(OsStr::new("C:\\Users\\alexw")),
                cwd,
            ),
            PathBuf::from("D:\\portable\\my-profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(ProfileHostOs::Windows, None, None, None, None, cwd),
            cwd.join("profile")
        );
    }

    #[test]
    fn shortcut_bindings_support_multi_keys_conflict_guard_steal_reset_and_comma_serialization() {
        use super::{ShortcutAction, ShortcutBindings};

        let mut bindings = ShortcutBindings::default();
        assert!(bindings.is_all_default());
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::ReloadTab),
            &["ctrl+r".to_string(), "f5".to_string()]
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::OpenSettings),
            &["ctrl+,".to_string()]
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::NewWindow),
            &["ctrl+n".to_string()]
        );
        assert_eq!(
            bindings
                .primary_display(ShortcutAction::NewWindow)
                .as_deref(),
            Some("Ctrl+N")
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::ExitApp),
            &["ctrl+shift+q".to_string()]
        );
        assert_eq!(
            bindings.primary_display(ShortcutAction::ExitApp).as_deref(),
            Some("Ctrl+Shift+Q")
        );
        assert_eq!(
            bindings.action_for_shortcut("Ctrl+Ц"),
            Some(ShortcutAction::CloseTab)
        );
        assert_eq!(
            bindings
                .primary_display(ShortcutAction::CloseTab)
                .as_deref(),
            Some("Ctrl+W")
        );

        // Assigning an occupied shortcut without force_steal returns Err(conflicting_action)
        // and leaves both actions untouched.
        assert_eq!(
            bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+T", false),
            Err(ShortcutAction::NewTab)
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::NewTab),
            &["ctrl+t".to_string()]
        );
        assert!(
            bindings
                .shortcuts_for(ShortcutAction::DuplicateTab)
                .is_empty()
        );

        // Confirming replacement (force_steal = true) moves Ctrl+T from NewTab to DuplicateTab.
        assert_eq!(
            bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+T", true),
            Ok(())
        );
        assert!(bindings.shortcuts_for(ShortcutAction::NewTab).is_empty());
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::DuplicateTab),
            &["ctrl+t".to_string()]
        );
        assert!(!bindings.is_action_default(ShortcutAction::NewTab));
        assert!(!bindings.is_all_default());

        // Appending a second shortcut to DuplicateTab works; replacing index 0 updates in place.
        assert_eq!(
            bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+Shift+D", false),
            Ok(())
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::DuplicateTab),
            &["ctrl+t".to_string(), "ctrl+shift+d".to_string()]
        );

        // Resetting NewTab detects conflict with DuplicateTab unless force_steal is true.
        assert_eq!(
            bindings.reset_action(ShortcutAction::NewTab, false),
            Err(("ctrl+t".to_string(), ShortcutAction::DuplicateTab))
        );
        assert_eq!(bindings.reset_action(ShortcutAction::NewTab, true), Ok(()));
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::NewTab),
            &["ctrl+t".to_string()]
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::DuplicateTab),
            &["ctrl+shift+d".to_string()]
        );

        // Removing a chip and round-tripping through settings.cfg preserves empty bindings
        // as well as comma keys (`Ctrl+,`) and multi-key bindings (`Ctrl+R | F5`).
        assert!(bindings.remove_shortcut_at(ShortcutAction::CloseTab, 0));
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::CloseTab),
            &["ctrl+f4".to_string()]
        );
        assert!(bindings.remove_shortcut_at(ShortcutAction::CloseTab, 0));
        assert!(bindings.shortcuts_for(ShortcutAction::CloseTab).is_empty());

        let settings = AppSettings {
            shortcuts: bindings.clone(),
            ..AppSettings::default()
        };
        let text = settings.serialize();
        assert!(
            text.contains("shortcut.open_settings = Ctrl+,\n"),
            "serialized text:\n{text}"
        );
        assert!(
            text.contains("shortcut.reload_tab = Ctrl+R | F5\n"),
            "serialized text:\n{text}"
        );
        let reparsed = AppSettings::parse(&text);
        assert_eq!(reparsed, settings);

        // Hand-edited comma-separated multi-shortcuts alongside `Ctrl+,` parse cleanly too,
        // and claiming a default shortcut on another action steals it from the untouched default.
        let hand_edited =
            "shortcut.open_settings = Ctrl+,, Alt+S\nshortcut.duplicate_tab = Ctrl+T\n";
        let parsed_hand = AppSettings::parse(hand_edited);
        assert_eq!(
            parsed_hand
                .shortcuts
                .shortcuts_for(ShortcutAction::OpenSettings),
            &["ctrl+,".to_string(), "alt+s".to_string()]
        );
        assert_eq!(
            parsed_hand
                .shortcuts
                .shortcuts_for(ShortcutAction::DuplicateTab),
            &["ctrl+t".to_string()]
        );
        assert!(
            parsed_hand
                .shortcuts
                .shortcuts_for(ShortcutAction::NewTab)
                .is_empty(),
            "explicitly claiming Ctrl+T in settings.cfg must unbind it from untouched NewTab default"
        );

        bindings.reset_all();
        assert!(bindings.is_all_default());
    }

    #[test]
    fn shortcut_actions_group_cleanly_into_tabs_navigation_and_numbered_tabs() {
        use super::{ShortcutAction, ShortcutGroup};
        use crate::i18n::Language;

        let tabs: Vec<ShortcutAction> = ShortcutAction::ALL
            .iter()
            .copied()
            .filter(|a| a.group() == ShortcutGroup::Tabs)
            .collect();
        assert_eq!(
            tabs,
            vec![
                ShortcutAction::NewTab,
                ShortcutAction::CloseTab,
                ShortcutAction::NextTab,
                ShortcutAction::PreviousTab,
                ShortcutAction::DuplicateTab,
                ShortcutAction::UnloadTab,
                ShortcutAction::UnloadOtherTabs,
                ShortcutAction::CloseOtherTabs,
                ShortcutAction::CloseTabsToRight,
            ]
        );

        let nav: Vec<ShortcutAction> = ShortcutAction::ALL
            .iter()
            .copied()
            .filter(|a| a.group() == ShortcutGroup::NavigationAndWindow)
            .collect();
        assert_eq!(
            nav,
            vec![
                ShortcutAction::GoBack,
                ShortcutAction::GoForward,
                ShortcutAction::ReloadTab,
                ShortcutAction::FocusAddressBar,
                ShortcutAction::ToggleFullscreen,
                ShortcutAction::OpenHistory,
                ShortcutAction::OpenSettings,
                ShortcutAction::NewWindow,
                ShortcutAction::ExitApp,
            ]
        );

        let numbered: Vec<ShortcutAction> = ShortcutAction::ALL
            .iter()
            .copied()
            .filter(|a| a.group() == ShortcutGroup::NumberedTabs)
            .collect();
        assert_eq!(numbered.len(), 9);
        assert_eq!(numbered[0], ShortcutAction::SelectTab1);
        assert_eq!(numbered[8], ShortcutAction::SelectLastTab);

        // All tab actions (`Tabs` + `NumberedTabs`) precede `NavigationAndWindow` in `ShortcutAction::ALL`.
        let group_runs: Vec<ShortcutGroup> =
            ShortcutAction::ALL
                .iter()
                .fold(Vec::new(), |mut acc, action| {
                    let g = action.group();
                    if acc.last().copied() != Some(g) {
                        acc.push(g);
                    }
                    acc
                });
        assert_eq!(
            group_runs,
            vec![
                ShortcutGroup::Tabs,
                ShortcutGroup::NumberedTabs,
                ShortcutGroup::NavigationAndWindow,
            ]
        );

        assert_eq!(
            Language::English.strings().settings_shortcuts_group_tabs,
            "Tabs"
        );
        assert_eq!(
            Language::English
                .strings()
                .settings_shortcuts_group_navigation,
            "Navigation and window"
        );
        assert_eq!(
            Language::Russian.strings().settings_shortcuts_group_tabs,
            "Вкладки"
        );
        assert_eq!(
            Language::Russian
                .strings()
                .settings_shortcuts_group_navigation,
            "Навигация и окно"
        );
    }

    #[test]
    fn round_trips_url_bar_items_and_backfills_missing_defaults() {
        let mut settings = AppSettings::default();
        assert_eq!(settings.url_bar_items, ToolbarItem::default_order());

        settings.url_bar_items = vec![
            ToolbarItem::Menu,
            ToolbarItem::Spacer,
            ToolbarItem::AddressBar,
            ToolbarItem::Reload,
            ToolbarItem::Back,
            ToolbarItem::Forward,
        ];
        let parsed = AppSettings::parse(&settings.serialize());
        assert_eq!(parsed.url_bar_items, settings.url_bar_items);

        let partial = AppSettings::parse("url_bar_items = menu, unknown, menu, address_bar\n");
        assert_eq!(
            partial.url_bar_items,
            vec![ToolbarItem::Menu, ToolbarItem::AddressBar]
        );
        assert_eq!(partial.tab_bar_items, vec![ToolbarItem::TabStrip]);
    }

    #[test]
    fn reconciles_items_allowing_multiple_spacers_and_removed_items() {
        let parsed = AppSettings::parse(
            "tab_bar_items = menu, tab_strip, spacer, menu, spacer\nurl_bar_items = tab_strip, address_bar, spacer, back\n",
        );
        assert_eq!(
            parsed.tab_bar_items,
            vec![
                ToolbarItem::Menu,
                ToolbarItem::TabStrip,
                ToolbarItem::Spacer,
                ToolbarItem::Spacer,
            ]
        );
        assert_eq!(
            parsed.url_bar_items,
            vec![
                ToolbarItem::AddressBar,
                ToolbarItem::Spacer,
                ToolbarItem::Back,
            ]
        );
        let cleared = AppSettings::parse("tab_bar_items = \nurl_bar_items = \n");
        assert!(cleared.tab_bar_items.is_empty());
        assert!(cleared.url_bar_items.is_empty());
    }

    #[test]
    fn round_trips_tab_bar_order_and_window_controls_side() {
        let mut settings = AppSettings::default();
        assert!(settings.tab_bar_above_url_bar);
        assert_eq!(settings.window_controls_side, WindowControlsSide::Right);

        settings.tab_bar_above_url_bar = false;
        settings.window_controls_side = WindowControlsSide::Left;
        let parsed = AppSettings::parse(&settings.serialize());
        assert!(!parsed.tab_bar_above_url_bar);
        assert_eq!(parsed.window_controls_side, WindowControlsSide::Left);

        let fallback = AppSettings::parse("window_controls_side = center\n");
        assert!(fallback.tab_bar_above_url_bar);
        assert_eq!(fallback.window_controls_side, WindowControlsSide::Right);
    }

    #[test]
    fn round_trips_history_retention_open_history_shortcut_and_optional_toolbar_button() {
        let defaults = AppSettings::default();
        assert_eq!(defaults.history_retention, HistoryRetention::Forever);
        assert_eq!(
            defaults
                .shortcuts
                .shortcuts_for(ShortcutAction::OpenHistory),
            &["ctrl+h".to_string()]
        );
        assert!(ToolbarItem::ALL_ITEMS.contains(&ToolbarItem::History));
        assert!(!ToolbarItem::DEFAULT_ORDER.contains(&ToolbarItem::History));

        let mut custom = defaults;
        custom.history_retention = HistoryRetention::Weeks2;
        custom.url_bar_items.push(ToolbarItem::History);
        let parsed = AppSettings::parse(&custom.serialize());
        assert_eq!(parsed.history_retention, HistoryRetention::Weeks2);
        assert!(parsed.url_bar_items.contains(&ToolbarItem::History));
    }
}
