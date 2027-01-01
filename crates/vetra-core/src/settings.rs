use crate::bookmarks::BookmarkId;
use crate::history::HistoryRetention;
use crate::i18n::Language;
use crate::search_engines::{SearchEngineCatalog, SearchEngineEntry};
use crate::shortcuts::{
    ShortcutAction, ShortcutBindings, format_shortcut_display, parse_browser_shortcut,
    split_shortcut_list,
};
use crate::storage::write_atomic;
use crate::tabs::IdleUnloadTimeout;
use crate::url::{SearchEngine, UrlDisplaySettings, UrlPartDisplayMode};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const DEFAULT_TAB_MIN_WIDTH_PX: u16 = 80;
pub const DEFAULT_TAB_MAX_WIDTH_PX: u16 = 240;
pub const TAB_MIN_WIDTH_LOWER_PX: u16 = 34;
pub const TAB_MIN_WIDTH_UPPER_PX: u16 = TAB_MAX_WIDTH_UPPER_PX;
pub const TAB_MAX_WIDTH_LOWER_PX: u16 = 34;
pub const TAB_MAX_WIDTH_UPPER_PX: u16 = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabMinWidth {
    Auto,
    Fixed,
    Px(u16),
}

impl Default for TabMinWidth {
    fn default() -> Self {
        Self::Px(DEFAULT_TAB_MIN_WIDTH_PX)
    }
}

impl TabMinWidth {
    #[must_use]
    pub fn resolve_px(self, theme_floor_px: u16, max_width_px: u16) -> u16 {
        let floor = theme_floor_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
        let upper = max_width_px.clamp(floor, TAB_MIN_WIDTH_UPPER_PX.max(floor));
        match self {
            Self::Auto => floor,
            Self::Fixed => upper,
            Self::Px(px) => px.clamp(floor, upper),
        }
    }
}

pub const MAX_PANELS_PER_EDGE: usize = 4;
pub const SIDE_PANEL_DEFAULT_WIDTH_PX: u16 = 240;
pub const SIDE_PANEL_MIN_WIDTH_PX: u16 = 180;
pub const SIDE_PANEL_MAX_WIDTH_PX: u16 = 420;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PanelEdge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl PanelEdge {
    pub const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top" => Some(Self::Top),
            "bottom" => Some(Self::Bottom),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    #[must_use]
    pub const fn is_vertical(self) -> bool {
        !self.is_horizontal()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolbarItem {
    TabStrip,
    Back,
    Forward,
    Reload,
    AddressBar,
    BookmarksBar,
    History,
    Downloads,
    Menu,
    WindowControls,
    Separator,
    Spacer,
    FlexibleSpacer,
}

impl ToolbarItem {
    pub const ALL_ITEMS: [Self; 13] = [
        Self::TabStrip,
        Self::Back,
        Self::Forward,
        Self::Reload,
        Self::AddressBar,
        Self::BookmarksBar,
        Self::History,
        Self::Downloads,
        Self::Menu,
        Self::WindowControls,
        Self::Separator,
        Self::Spacer,
        Self::FlexibleSpacer,
    ];

    pub const DEFAULT_TAB_BAR_ORDER: [Self; 2] = [Self::TabStrip, Self::WindowControls];

    pub const DEFAULT_ORDER: [Self; 7] = [
        Self::Back,
        Self::Forward,
        Self::Reload,
        Self::AddressBar,
        Self::Downloads,
        Self::Menu,
        Self::Spacer,
    ];

    #[must_use]
    pub const fn is_repeatable(self) -> bool {
        matches!(self, Self::Spacer | Self::FlexibleSpacer | Self::Separator)
    }

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::TabStrip => "tab_strip",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
            Self::AddressBar => "address_bar",
            Self::BookmarksBar => "bookmarks_bar",
            Self::History => "history",
            Self::Downloads => "downloads",
            Self::Menu => "menu",
            Self::WindowControls => "window_controls",
            Self::Separator => "separator",
            Self::Spacer => "spacer",
            Self::FlexibleSpacer => "flexible_spacer",
        }
    }

    #[must_use]
    pub fn from_config_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "tab_strip" | "tab-strip" | "tabs" => Some(Self::TabStrip),
            "back" => Some(Self::Back),
            "forward" => Some(Self::Forward),
            "reload" => Some(Self::Reload),
            "address_bar" | "address-bar" | "address" => Some(Self::AddressBar),
            "bookmarks_bar" | "bookmarks-bar" | "bookmarks" => Some(Self::BookmarksBar),
            "history" => Some(Self::History),
            "downloads" | "download" => Some(Self::Downloads),
            "menu" => Some(Self::Menu),
            "window_controls" | "window-controls" => Some(Self::WindowControls),
            "separator" | "divider" => Some(Self::Separator),
            "spacer" | "space" => Some(Self::Spacer),
            "flexible_spacer" | "flexible-spacer" | "flex_spacer" | "flex-spacer" => {
                Some(Self::FlexibleSpacer)
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn default_tab_bar_order() -> Vec<Self> {
        Self::DEFAULT_TAB_BAR_ORDER.to_vec()
    }

    #[must_use]
    pub fn default_order() -> Vec<Self> {
        Self::DEFAULT_ORDER.to_vec()
    }

    pub fn parse_raw_list(raw: &str) -> Vec<Self> {
        raw.split(',').filter_map(Self::from_config_key).collect()
    }

    /// Parses a comma-separated order list, deduplicating entries and appending
    /// any missing default url-bar items so no control can become permanently unreachable.
    #[must_use]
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

    #[must_use]
    pub fn format_order(items: &[Self]) -> String {
        items
            .iter()
            .map(|item| item.config_key())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChromePanelConfig {
    pub id: String,
    pub edge: PanelEdge,
    pub auto_hide: bool,
    pub items: Vec<ToolbarItem>,
    #[serde(default)]
    pub width_px: Option<u16>,
    #[serde(default)]
    pub full_height: bool,
}

impl ChromePanelConfig {
    #[must_use]
    pub fn resolved_width_px(&self) -> u16 {
        self.width_px
            .unwrap_or(SIDE_PANEL_DEFAULT_WIDTH_PX)
            .clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX)
    }

    pub fn set_width_px(&mut self, width: u16) {
        self.width_px = Some(width.clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX));
    }

    #[must_use]
    pub fn default_panels() -> Vec<Self> {
        vec![
            Self {
                id: "tab-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: false,
                items: ToolbarItem::default_tab_bar_order(),
                width_px: None,
                full_height: false,
            },
            Self {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: false,
                items: ToolbarItem::default_order(),
                width_px: None,
                full_height: false,
            },
            Self {
                id: "bookmarks-bar".to_string(),
                edge: PanelEdge::Top,
                auto_hide: false,
                items: vec![ToolbarItem::BookmarksBar],
                width_px: None,
                full_height: false,
            },
        ]
    }

    #[must_use]
    pub fn sanitize_id(raw: &str) -> String {
        raw.trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .map(|c| c.to_ascii_lowercase())
            .collect()
    }

    #[must_use]
    pub fn serialize_line(&self) -> String {
        let mode = if self.auto_hide { "auto_hide" } else { "fixed" };
        let base = format!(
            "{} | {} | {} | {}",
            self.edge.config_key(),
            self.id,
            mode,
            ToolbarItem::format_order(&self.items)
        );
        if self.edge.is_vertical() {
            let mut extras: Vec<String> = Vec::new();
            if let Some(w) = self.width_px {
                let clamped = w.clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX);
                extras.push(format!("width={clamped}"));
            }
            if self.full_height {
                extras.push("full_height".to_string());
            }
            if !extras.is_empty() {
                return format!("{base} | {}", extras.join(", "));
            }
        }
        base
    }

    #[must_use]
    pub fn parse_line(raw: &str) -> Option<Self> {
        let mut parts = raw.splitn(5, '|').map(str::trim);
        let edge = PanelEdge::parse_config_key(parts.next()?)?;
        let id = Self::sanitize_id(parts.next()?);
        let mode_raw = parts.next()?;
        let items_raw = parts.next().unwrap_or("");
        let extra_raw = parts.next().unwrap_or("");
        let auto_hide = matches!(
            mode_raw.to_ascii_lowercase().as_str(),
            "auto_hide" | "auto-hide" | "true" | "1"
        );
        let items = ToolbarItem::parse_raw_list(items_raw);
        let mut width_px = None;
        let mut full_height = false;
        if edge.is_vertical() {
            for token in extra_raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Some(w_raw) = token
                    .strip_prefix("width=")
                    .or_else(|| token.strip_prefix("width:"))
                {
                    if let Ok(w) = w_raw.trim().parse::<u16>() {
                        width_px = Some(w.clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX));
                    }
                } else if matches!(
                    token.to_ascii_lowercase().as_str(),
                    "full_height" | "full-height" | "full_height=true" | "full_height=1"
                ) {
                    full_height = true;
                }
            }
        }
        Some(Self {
            id,
            edge,
            auto_hide,
            items,
            width_px,
            full_height,
        })
    }

    /// Reconciles a panel list: enforces per-edge limits (`MAX_PANELS_PER_EDGE`),
    /// guarantees unique non-empty panel IDs, deduplicates non-repeatable toolbar
    /// items across all panels, and ensures at least one panel exists.
    pub fn reconcile_panel_list(panels: &mut Vec<Self>) {
        let mut edge_counts = [0usize; 4];
        panels.retain(|panel| {
            let slot = match panel.edge {
                PanelEdge::Top => 0,
                PanelEdge::Bottom => 1,
                PanelEdge::Left => 2,
                PanelEdge::Right => 3,
            };
            if edge_counts[slot] >= MAX_PANELS_PER_EDGE {
                false
            } else {
                edge_counts[slot] += 1;
                true
            }
        });

        let mut used_ids: Vec<String> = Vec::with_capacity(panels.len());
        let mut next_num: usize = 1;
        for panel in panels.iter_mut() {
            let clean = Self::sanitize_id(&panel.id);
            if clean.is_empty() || used_ids.contains(&clean) {
                loop {
                    let candidate = format!("panel-{next_num}");
                    next_num += 1;
                    if !used_ids.contains(&candidate) {
                        panel.id = candidate;
                        break;
                    }
                }
            } else {
                panel.id = clean;
            }
            used_ids.push(panel.id.clone());
        }

        let mut seen_items = Vec::with_capacity(ToolbarItem::ALL_ITEMS.len());
        for panel in panels.iter_mut() {
            if panel.edge.is_horizontal() {
                panel.width_px = None;
            } else if let Some(w) = panel.width_px {
                panel.width_px = Some(w.clamp(SIDE_PANEL_MIN_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX));
            }
            panel.items.retain(|item| {
                if item.is_repeatable() {
                    return true;
                }
                if seen_items.contains(item) {
                    false
                } else {
                    seen_items.push(*item);
                    true
                }
            });
        }

        if panels.is_empty() {
            *panels = Self::default_panels();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WindowControlsSide {
    #[default]
    Right,
    Left,
}

impl WindowControlsSide {
    #[must_use]
    pub fn config_key(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "right" => Some(Self::Right),
            "left" => Some(Self::Left),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CloseTabActivation {
    #[default]
    Right,
    Left,
    RecentlyUsed,
}

impl CloseTabActivation {
    pub const ALL: [Self; 3] = [Self::Right, Self::Left, Self::RecentlyUsed];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
            Self::RecentlyUsed => "recently_used",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "right" | "next" | "below" => Some(Self::Right),
            "left" | "prev" | "previous" | "above" => Some(Self::Left),
            "recently_used" | "recently-used" | "mru" | "last_active" | "last-active" => {
                Some(Self::RecentlyUsed)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TabAudioIconPosition {
    #[default]
    LeftOfCloseButton,
    RightOfSiteIcon,
}

impl TabAudioIconPosition {
    pub const ALL: [Self; 2] = [Self::LeftOfCloseButton, Self::RightOfSiteIcon];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::LeftOfCloseButton => "left_of_close",
            Self::RightOfSiteIcon => "right_of_icon",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left_of_close" | "left-of-close" | "before_close" | "before-close" => {
                Some(Self::LeftOfCloseButton)
            }
            "right_of_icon" | "right-of-icon" | "after_icon" | "after-icon" => {
                Some(Self::RightOfSiteIcon)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FindBarPosition {
    TopLeft,
    TopCenter,
    #[default]
    TopRight,
}

impl FindBarPosition {
    pub const ALL: [Self; 3] = [Self::TopLeft, Self::TopCenter, Self::TopRight];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopCenter => "top_center",
            Self::TopRight => "top_right",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top_left" | "top-left" | "left" => Some(Self::TopLeft),
            "top_center" | "top-center" | "center" => Some(Self::TopCenter),
            "top_right" | "top-right" | "right" => Some(Self::TopRight),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BookmarksBarDisplayMode {
    #[default]
    IconAndTitle,
    IconOnly,
}

impl BookmarksBarDisplayMode {
    pub const ALL: [Self; 2] = [Self::IconAndTitle, Self::IconOnly];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::IconAndTitle => "icon_and_title",
            Self::IconOnly => "icon_only",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "icon_and_title" | "icon-and-title" | "full" | "text" => Some(Self::IconAndTitle),
            "icon_only" | "icon-only" | "icons" | "compact" => Some(Self::IconOnly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MenuButtonIcon {
    #[default]
    Bars,
    VerticalDots,
    HorizontalDots,
    Logo,
}

impl MenuButtonIcon {
    pub const ALL: [Self; 4] = [
        Self::Bars,
        Self::VerticalDots,
        Self::HorizontalDots,
        Self::Logo,
    ];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Bars => "bars",
            Self::VerticalDots => "vertical_dots",
            Self::HorizontalDots => "horizontal_dots",
            Self::Logo => "logo",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bars" | "hamburger" | "lines" | "menu" => Some(Self::Bars),
            "vertical_dots" | "vertical-dots" | "dots_vertical" | "dots-vertical" | "kebab" => {
                Some(Self::VerticalDots)
            }
            "horizontal_dots" | "horizontal-dots" | "dots_horizontal" | "dots-horizontal"
            | "ellipsis" => Some(Self::HorizontalDots),
            "logo" | "brand" | "vetra" => Some(Self::Logo),
            _ => None,
        }
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat bag of independent user-configurable browser settings"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub language: Language,
    pub search_engines: SearchEngineCatalog,
    pub find_bar_position: FindBarPosition,
    pub find_in_page_toggle_on_shortcut: bool,
    pub address_bar_history_suggestions: bool,
    pub address_bar_inline_autocomplete: bool,
    pub address_bar_search_suggestions: bool,
    pub address_bar_search_suggestions_in_anonymous: bool,
    pub url_display: UrlDisplaySettings,
    pub animations: bool,
    pub system_window_frame: bool,
    pub restore_previous_tabs: bool,
    pub unload_background_tabs_on_startup: bool,
    pub defer_background_tab_media: bool,
    pub history_retention: HistoryRetention,
    pub auto_load_unloaded_tabs: bool,
    pub idle_unload_timeout: IdleUnloadTimeout,
    pub prefer_related_tab_on_close: bool,
    pub close_tab_activation: CloseTabActivation,
    pub alt_click_toggle_tab_load: bool,
    pub middle_click_close_tab: bool,
    pub tab_drag_reorder: bool,
    pub tab_bar_wheel_scroll: bool,
    pub hide_back_when_empty: bool,
    pub hide_forward_when_empty: bool,
    pub hide_downloads_when_empty: bool,
    pub bookmarks_bar_visible: bool,
    pub hide_bookmarks_bar_when_empty: bool,
    pub bookmarks_bar_folder_id: BookmarkId,
    pub bookmarks_bar_display: BookmarksBarDisplayMode,
    pub downloads_dir: Option<std::path::PathBuf>,
    pub ask_where_to_save_downloads: bool,
    pub panels: Vec<ChromePanelConfig>,
    pub tab_min_width: TabMinWidth,
    pub tab_max_width_px: u16,
    pub tab_audio_icon_position: TabAudioIconPosition,
    pub vertical_new_tab_show_label: bool,
    pub menu_button_icon: MenuButtonIcon,
    pub menu_button_logo_color: bool,
    pub menu_button_logo_chevron: bool,
    pub link_clicks: crate::LinkClickBindings,
    pub shortcuts: ShortcutBindings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            search_engines: SearchEngineCatalog::default(),
            find_bar_position: FindBarPosition::default(),
            find_in_page_toggle_on_shortcut: false,
            address_bar_history_suggestions: true,
            address_bar_inline_autocomplete: true,
            address_bar_search_suggestions: true,
            address_bar_search_suggestions_in_anonymous: false,
            url_display: UrlDisplaySettings::default(),
            animations: true,
            system_window_frame: false,
            restore_previous_tabs: true,
            unload_background_tabs_on_startup: false,
            defer_background_tab_media: true,
            history_retention: HistoryRetention::default(),
            auto_load_unloaded_tabs: true,
            idle_unload_timeout: IdleUnloadTimeout::default(),
            prefer_related_tab_on_close: true,
            close_tab_activation: CloseTabActivation::default(),
            alt_click_toggle_tab_load: true,
            middle_click_close_tab: true,
            tab_drag_reorder: true,
            tab_bar_wheel_scroll: true,
            hide_back_when_empty: false,
            hide_forward_when_empty: false,
            hide_downloads_when_empty: true,
            bookmarks_bar_visible: true,
            hide_bookmarks_bar_when_empty: true,
            bookmarks_bar_folder_id: BookmarkId::ROOT,
            bookmarks_bar_display: BookmarksBarDisplayMode::default(),
            downloads_dir: None,
            ask_where_to_save_downloads: true,
            panels: ChromePanelConfig::default_panels(),
            tab_min_width: TabMinWidth::default(),
            tab_max_width_px: DEFAULT_TAB_MAX_WIDTH_PX,
            tab_audio_icon_position: TabAudioIconPosition::default(),
            vertical_new_tab_show_label: true,
            menu_button_icon: MenuButtonIcon::default(),
            menu_button_logo_color: false,
            menu_button_logo_chevron: true,
            link_clicks: crate::LinkClickBindings::default(),
            shortcuts: ShortcutBindings::default(),
        }
    }
}

#[derive(Default)]
struct AppSettingsParser {
    settings: AppSettings,
    explicit_link_opens: Vec<(crate::LinkOpenAction, Vec<crate::LinkClickGesture>)>,
    legacy_link_gestures: Vec<(crate::LinkClickGesture, Option<crate::LinkOpenAction>)>,
    explicit_shortcuts: Vec<(ShortcutAction, Vec<String>)>,
    raw_default_search_engine: Option<String>,
    explicit_search_items: Vec<SearchEngineEntry>,
    explicit_panels: Vec<(usize, ChromePanelConfig)>,
    legacy_tab_bar_items: Option<Vec<ToolbarItem>>,
    legacy_url_bar_items: Option<Vec<ToolbarItem>>,
    legacy_tab_bar_above_url_bar: Option<bool>,
    legacy_window_controls_side: Option<WindowControlsSide>,
    legacy_auto_hide_tabs: Option<bool>,
    saw_hide_downloads_when_empty: bool,
    saw_bookmarks_bar_setting: bool,
}

impl AppSettingsParser {
    fn apply_entry(&mut self, key: &str, value: &str) {
        if self.apply_bool_entry(key, value) || self.apply_value_entry(key, value) {
            return;
        }
        if let Some(panel_idx_raw) = key.strip_prefix("panel.")
            && let Ok(idx) = panel_idx_raw.parse::<usize>()
            && let Some(panel) = ChromePanelConfig::parse_line(value)
        {
            self.explicit_panels.push((idx, panel));
        } else if let Some(action_key) = key.strip_prefix("link_open.")
            && let Some(action) = crate::LinkOpenAction::parse_config_key(action_key)
        {
            self.apply_link_open_override(action, value);
        } else if let Some(gesture) = crate::LinkClickGesture::parse_config_key(key)
            && let Some(opt_action) = crate::LinkOpenAction::parse_optional_config_key(value)
        {
            self.legacy_link_gestures.push((gesture, opt_action));
        } else if let Some(action_key) = key.strip_prefix("shortcut.")
            && let Some(action) = ShortcutAction::from_config_key(action_key)
        {
            self.apply_shortcut_override(action, value);
        }
    }

    fn apply_bool_entry(&mut self, key: &str, value: &str) -> bool {
        let Ok(parsed) = parse_bool(value) else {
            return false;
        };
        match key {
            "auto_hide_tabs" => {
                self.legacy_auto_hide_tabs = Some(parsed);
                return true;
            }
            "tab_bar_above_url_bar" => {
                self.legacy_tab_bar_above_url_bar = Some(parsed);
                return true;
            }
            _ => {}
        }
        let target = match key {
            "find_in_page_toggle_on_shortcut" => &mut self.settings.find_in_page_toggle_on_shortcut,
            "address_bar_history_suggestions" => &mut self.settings.address_bar_history_suggestions,
            "address_bar_inline_autocomplete" => &mut self.settings.address_bar_inline_autocomplete,
            "address_bar_search_suggestions" => &mut self.settings.address_bar_search_suggestions,
            "address_bar_search_suggestions_in_anonymous" => {
                &mut self.settings.address_bar_search_suggestions_in_anonymous
            }
            "animations" => &mut self.settings.animations,
            "system_window_frame" => &mut self.settings.system_window_frame,
            "restore_previous_tabs" => &mut self.settings.restore_previous_tabs,
            "unload_background_tabs_on_startup" => {
                &mut self.settings.unload_background_tabs_on_startup
            }
            "defer_background_tab_media" => &mut self.settings.defer_background_tab_media,
            "auto_load_unloaded_tabs" => &mut self.settings.auto_load_unloaded_tabs,
            "prefer_related_tab_on_close" => &mut self.settings.prefer_related_tab_on_close,
            "alt_click_toggle_tab_load" => &mut self.settings.alt_click_toggle_tab_load,
            "middle_click_close_tab" => &mut self.settings.middle_click_close_tab,
            "tab_drag_reorder" => &mut self.settings.tab_drag_reorder,
            "tab_bar_wheel_scroll" => &mut self.settings.tab_bar_wheel_scroll,
            "hide_back_when_empty" => &mut self.settings.hide_back_when_empty,
            "hide_forward_when_empty" => &mut self.settings.hide_forward_when_empty,
            "hide_downloads_when_empty" => {
                self.saw_hide_downloads_when_empty = true;
                &mut self.settings.hide_downloads_when_empty
            }
            "bookmarks_bar_visible" => {
                self.saw_bookmarks_bar_setting = true;
                &mut self.settings.bookmarks_bar_visible
            }
            "hide_bookmarks_bar_when_empty" => {
                self.saw_bookmarks_bar_setting = true;
                &mut self.settings.hide_bookmarks_bar_when_empty
            }
            "ask_where_to_save_downloads" => &mut self.settings.ask_where_to_save_downloads,
            "menu_button_logo_color" => &mut self.settings.menu_button_logo_color,
            "menu_button_logo_chevron" => &mut self.settings.menu_button_logo_chevron,
            "vertical_new_tab_show_label" => &mut self.settings.vertical_new_tab_show_label,
            _ => return false,
        };
        *target = parsed;
        true
    }

    fn apply_url_part_entry(&mut self, key: &str, value: &str) -> bool {
        let Some(mode) = UrlPartDisplayMode::parse_config_key(value) else {
            return false;
        };
        let target = match key {
            "url_part_scheme" => &mut self.settings.url_display.scheme,
            "url_part_www" => &mut self.settings.url_display.www,
            "url_part_port" => &mut self.settings.url_display.port,
            "url_part_path" => &mut self.settings.url_display.path,
            "url_part_query" => &mut self.settings.url_display.query,
            "url_part_fragment" => &mut self.settings.url_display.fragment,
            _ => return false,
        };
        *target = mode;
        true
    }

    fn apply_value_entry(&mut self, key: &str, value: &str) -> bool {
        if self.apply_url_part_entry(key, value) {
            return true;
        }
        match key {
            "language" => {
                if let Some(lang) = Language::parse(value) {
                    self.settings.language = lang;
                }
            }
            "search_engine" => {
                if !value.is_empty() {
                    self.raw_default_search_engine = Some(value.to_string());
                }
            }
            "search_engine.item" => {
                if let Some(entry) = SearchEngineCatalog::parse_item_line(value) {
                    self.explicit_search_items.push(entry);
                }
            }
            "history_retention" => {
                if let Some(parsed) = HistoryRetention::parse_config_key(value) {
                    self.settings.history_retention = parsed;
                }
            }
            "idle_unload_timeout" => {
                if let Some(parsed) = IdleUnloadTimeout::parse_config_key(value) {
                    self.settings.idle_unload_timeout = parsed;
                }
            }
            "downloads_dir" => {
                let trimmed = value.trim();
                self.settings.downloads_dir =
                    (!trimmed.is_empty()).then(|| std::path::PathBuf::from(trimmed));
            }
            "tab_bar_items" => {
                self.legacy_tab_bar_items = Some(ToolbarItem::parse_raw_list(value));
            }
            "url_bar_items" => {
                self.legacy_url_bar_items = Some(ToolbarItem::parse_raw_list(value));
            }
            "window_controls_side" => {
                if let Some(parsed) = WindowControlsSide::parse_config_key(value) {
                    self.legacy_window_controls_side = Some(parsed);
                }
            }
            "tab_min_width" => self.parse_tab_min_width(value),
            "tab_max_width" => {
                if let Ok(parsed) = value.parse::<i32>() {
                    self.settings.tab_max_width_px = crate::num::i32_to_u16(parsed.clamp(
                        i32::from(TAB_MAX_WIDTH_LOWER_PX),
                        i32::from(TAB_MAX_WIDTH_UPPER_PX),
                    ));
                }
            }
            "tab_audio_icon_position" => {
                if let Some(parsed) = TabAudioIconPosition::parse_config_key(value) {
                    self.settings.tab_audio_icon_position = parsed;
                }
            }
            "close_tab_activation" => {
                if let Some(parsed) = CloseTabActivation::parse_config_key(value) {
                    self.settings.close_tab_activation = parsed;
                }
            }
            "menu_button_icon" => {
                if let Some(parsed) = MenuButtonIcon::parse_config_key(value) {
                    self.settings.menu_button_icon = parsed;
                }
            }
            "find_bar_position" => {
                if let Some(parsed) = FindBarPosition::parse_config_key(value) {
                    self.settings.find_bar_position = parsed;
                }
            }
            "bookmarks_bar_folder_id" => {
                self.saw_bookmarks_bar_setting = true;
                if let Ok(parsed) = value.parse::<u64>() {
                    self.settings.bookmarks_bar_folder_id = BookmarkId(parsed);
                }
            }
            "bookmarks_bar_display" => {
                self.saw_bookmarks_bar_setting = true;
                if let Some(parsed) = BookmarksBarDisplayMode::parse_config_key(value) {
                    self.settings.bookmarks_bar_display = parsed;
                }
            }
            _ => return false,
        }
        true
    }

    fn parse_tab_min_width(&mut self, value: &str) {
        if value.eq_ignore_ascii_case("auto") {
            self.settings.tab_min_width = TabMinWidth::Auto;
        } else if value.eq_ignore_ascii_case("fixed")
            || value.eq_ignore_ascii_case("max")
            || value.eq_ignore_ascii_case("no_shrink")
        {
            self.settings.tab_min_width = TabMinWidth::Fixed;
        } else if let Ok(parsed) = value.parse::<i32>() {
            self.settings.tab_min_width = if parsed <= 0 {
                TabMinWidth::Auto
            } else {
                TabMinWidth::Px(crate::num::i32_to_u16(parsed.clamp(
                    i32::from(TAB_MIN_WIDTH_LOWER_PX),
                    i32::from(TAB_MIN_WIDTH_UPPER_PX),
                )))
            };
        }
    }

    fn apply_link_open_override(&mut self, action: crate::LinkOpenAction, value: &str) {
        let mut parsed_list = Vec::new();
        let trimmed_val = value.trim();
        if !trimmed_val.is_empty() && !trimmed_val.eq_ignore_ascii_case("none") {
            for part in trimmed_val.split('|') {
                if let Some(gesture) = crate::LinkClickGesture::parse_token(part)
                    && !parsed_list.contains(&gesture)
                {
                    parsed_list.push(gesture);
                }
            }
        }
        if let Some((_, existing)) = self
            .explicit_link_opens
            .iter_mut()
            .find(|(a, _)| *a == action)
        {
            *existing = parsed_list;
        } else {
            self.explicit_link_opens.push((action, parsed_list));
        }
    }

    fn apply_shortcut_override(&mut self, action: ShortcutAction, value: &str) {
        let mut parsed_list = Vec::new();
        for part in split_shortcut_list(value) {
            if let Some(canonical) = parse_browser_shortcut(part)
                && !parsed_list.contains(&canonical)
            {
                parsed_list.push(canonical);
            }
        }
        if let Some((_, existing)) = self
            .explicit_shortcuts
            .iter_mut()
            .find(|(a, _)| *a == action)
        {
            *existing = parsed_list;
        } else {
            self.explicit_shortcuts.push((action, parsed_list));
        }
    }

    fn resolve_panels(&mut self) {
        const LEGACY_DEFAULT_URL_BAR: [ToolbarItem; 6] = [
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Reload,
            ToolbarItem::AddressBar,
            ToolbarItem::Menu,
            ToolbarItem::Spacer,
        ];
        if !self.explicit_panels.is_empty() {
            let mut explicit = std::mem::take(&mut self.explicit_panels);
            explicit.sort_by_key(|(idx, _)| *idx);
            self.settings.panels = explicit.into_iter().map(|(_, panel)| panel).collect();
            ChromePanelConfig::reconcile_panel_list(&mut self.settings.panels);
            if !self.saw_bookmarks_bar_setting
                && self.settings.panels.len() == 2
                && self.settings.panels[0].id == "tab-bar"
                && self.settings.panels[0].edge == PanelEdge::Top
                && self.settings.panels[0].items == ToolbarItem::default_tab_bar_order()
                && self.settings.panels[1].id == "url-bar"
                && self.settings.panels[1].edge == PanelEdge::Top
                && self.settings.panels[1].items == ToolbarItem::default_order()
            {
                self.settings.panels.push(ChromePanelConfig {
                    id: "bookmarks-bar".to_string(),
                    edge: PanelEdge::Top,
                    auto_hide: false,
                    items: vec![ToolbarItem::BookmarksBar],
                    width_px: None,
                    full_height: false,
                });
            }
            return;
        }
        if self.legacy_tab_bar_items.is_none()
            && self.legacy_url_bar_items.is_none()
            && self.legacy_tab_bar_above_url_bar.is_none()
            && self.legacy_window_controls_side.is_none()
            && self.legacy_auto_hide_tabs.is_none()
        {
            return;
        }
        let tab_items = self
            .legacy_tab_bar_items
            .take()
            .unwrap_or_else(|| vec![ToolbarItem::TabStrip]);
        let mut url_items = self
            .legacy_url_bar_items
            .take()
            .unwrap_or_else(ToolbarItem::default_order);
        if !self.saw_hide_downloads_when_empty
            && url_items == LEGACY_DEFAULT_URL_BAR
            && !tab_items.contains(&ToolbarItem::Downloads)
        {
            url_items = ToolbarItem::default_order();
        }
        let tab_above = self.legacy_tab_bar_above_url_bar.unwrap_or(true);
        let controls_side = self.legacy_window_controls_side.unwrap_or_default();
        let auto_hide_tabs = self.legacy_auto_hide_tabs.unwrap_or(false);

        let tab_panel = ChromePanelConfig {
            id: "tab-bar".to_string(),
            edge: PanelEdge::Top,
            auto_hide: auto_hide_tabs,
            items: tab_items,
            width_px: None,
            full_height: false,
        };
        let url_panel = ChromePanelConfig {
            id: "url-bar".to_string(),
            edge: PanelEdge::Top,
            auto_hide: false,
            items: url_items,
            width_px: None,
            full_height: false,
        };
        let mut panels = if tab_above {
            vec![tab_panel, url_panel]
        } else {
            vec![url_panel, tab_panel]
        };
        let has_controls = panels
            .iter()
            .any(|p| p.items.contains(&ToolbarItem::WindowControls));
        if !has_controls && let Some(target) = panels.iter_mut().find(|p| !p.items.is_empty()) {
            match controls_side {
                WindowControlsSide::Left => target.items.insert(0, ToolbarItem::WindowControls),
                WindowControlsSide::Right => target.items.push(ToolbarItem::WindowControls),
            }
        }
        ChromePanelConfig::reconcile_panel_list(&mut panels);
        self.settings.panels = panels;
    }

    fn finish(mut self) -> AppSettings {
        self.resolve_panels();
        if let TabMinWidth::Px(min_px) = self.settings.tab_min_width
            && self.settings.tab_max_width_px < min_px
        {
            self.settings.tab_max_width_px = min_px;
        }
        if !self.explicit_link_opens.is_empty() {
            self.settings.link_clicks =
                crate::LinkClickBindings::from_explicit_overrides(&self.explicit_link_opens);
        } else if !self.legacy_link_gestures.is_empty() {
            for (gesture, opt_action) in self.legacy_link_gestures {
                self.settings.link_clicks.set_action(gesture, opt_action);
            }
        }
        if !self.explicit_shortcuts.is_empty() {
            self.settings.shortcuts =
                ShortcutBindings::from_explicit_overrides(&self.explicit_shortcuts);
        }
        if !self.explicit_search_items.is_empty() {
            self.settings.search_engines = SearchEngineCatalog::from_serialized_items(
                self.explicit_search_items,
                self.raw_default_search_engine.as_deref(),
            );
        } else if let Some(ref raw_key) = self.raw_default_search_engine
            && let Some(preset) = SearchEngine::parse_config_key(raw_key)
        {
            self.settings.search_engines = SearchEngineCatalog::with_builtin_default(preset);
        }
        self.settings
    }
}

impl AppSettings {
    #[must_use]
    pub fn next_panel_id(&self) -> String {
        let mut num = 1usize;
        loop {
            let candidate = format!("panel-{num}");
            if self.panels.iter().all(|p| p.id != candidate) {
                return candidate;
            }
            num += 1;
        }
    }

    #[must_use]
    pub fn panel_count_on_edge(&self, edge: PanelEdge) -> usize {
        self.panels.iter().filter(|p| p.edge == edge).count()
    }

    #[must_use]
    pub fn has_full_height_panel_on_edge(&self, edge: PanelEdge) -> bool {
        edge.is_vertical() && self.panels.iter().any(|p| p.edge == edge && p.full_height)
    }

    pub fn panels_on_edge(
        &self,
        edge: PanelEdge,
    ) -> impl Iterator<Item = (usize, &ChromePanelConfig)> {
        self.panels
            .iter()
            .enumerate()
            .filter(move |(_, p)| p.edge == edge)
    }

    #[must_use]
    pub fn panel_by_id(&self, id: &str) -> Option<(usize, &ChromePanelConfig)> {
        self.panels.iter().enumerate().find(|(_, p)| p.id == id)
    }

    pub fn panel_by_id_mut(&mut self, id: &str) -> Option<&mut ChromePanelConfig> {
        self.panels.iter_mut().find(|p| p.id == id)
    }

    #[must_use]
    pub fn contains_toolbar_item(&self, item: ToolbarItem) -> bool {
        self.panels.iter().any(|p| p.items.contains(&item))
    }

    #[must_use]
    pub fn find_toolbar_item(&self, item: ToolbarItem) -> Option<(usize, usize)> {
        self.panels
            .iter()
            .enumerate()
            .find_map(|(pi, p)| p.items.iter().position(|&i| i == item).map(|ii| (pi, ii)))
    }

    #[must_use]
    pub fn load_from_file(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::default(),
        }
    }

    /// Persists the application settings atomically to `path`.
    ///
    /// # Errors
    ///
    /// Returns an error if writing the settings file to `path` fails.
    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, self.serialize(), "settings.cfg.tmp")
    }

    /// Returns `true` when any setting that only takes effect on launch differs from `startup`.
    #[must_use]
    pub fn requires_restart_vs(&self, startup: &Self) -> bool {
        self.system_window_frame != startup.system_window_frame
    }

    #[must_use]
    pub fn parse(content: &str) -> Self {
        let mut parser = AppSettingsParser::default();
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                parser.apply_entry(key.trim(), value.trim());
            }
        }
        parser.finish()
    }

    #[must_use]
    pub fn serialize(&self) -> String {
        use std::fmt::Write as _;

        let min_str = match self.tab_min_width {
            TabMinWidth::Auto => "auto".to_string(),
            TabMinWidth::Fixed => "fixed".to_string(),
            TabMinWidth::Px(px) => px.to_string(),
        };
        let downloads_dir_str = self
            .downloads_dir
            .as_ref()
            .map_or_default(|p| p.to_string_lossy().into_owned());
        let mut out = format!(
            "language = {}\nsearch_engine = {}\nfind_bar_position = {}\nfind_in_page_toggle_on_shortcut = {}\naddress_bar_history_suggestions = {}\naddress_bar_inline_autocomplete = {}\naddress_bar_search_suggestions = {}\naddress_bar_search_suggestions_in_anonymous = {}\nurl_part_scheme = {}\nurl_part_www = {}\nurl_part_port = {}\nurl_part_path = {}\nurl_part_query = {}\nurl_part_fragment = {}\nanimations = {}\nsystem_window_frame = {}\nrestore_previous_tabs = {}\nunload_background_tabs_on_startup = {}\ndefer_background_tab_media = {}\nhistory_retention = {}\nauto_load_unloaded_tabs = {}\nidle_unload_timeout = {}\nprefer_related_tab_on_close = {}\nclose_tab_activation = {}\nalt_click_toggle_tab_load = {}\nmiddle_click_close_tab = {}\ntab_drag_reorder = {}\ntab_bar_wheel_scroll = {}\nhide_back_when_empty = {}\nhide_forward_when_empty = {}\nhide_downloads_when_empty = {}\nbookmarks_bar_visible = {}\nhide_bookmarks_bar_when_empty = {}\nbookmarks_bar_folder_id = {}\nbookmarks_bar_display = {}\ndownloads_dir = {}\nask_where_to_save_downloads = {}\ntab_min_width = {}\ntab_max_width = {}\ntab_audio_icon_position = {}\nvertical_new_tab_show_label = {}\nmenu_button_icon = {}\nmenu_button_logo_color = {}\nmenu_button_logo_chevron = {}\n",
            self.language.code(),
            self.search_engines.default_id(),
            self.find_bar_position.config_key(),
            self.find_in_page_toggle_on_shortcut,
            self.address_bar_history_suggestions,
            self.address_bar_inline_autocomplete,
            self.address_bar_search_suggestions,
            self.address_bar_search_suggestions_in_anonymous,
            self.url_display.scheme.config_key(),
            self.url_display.www.config_key(),
            self.url_display.port.config_key(),
            self.url_display.path.config_key(),
            self.url_display.query.config_key(),
            self.url_display.fragment.config_key(),
            self.animations,
            self.system_window_frame,
            self.restore_previous_tabs,
            self.unload_background_tabs_on_startup,
            self.defer_background_tab_media,
            self.history_retention.config_key(),
            self.auto_load_unloaded_tabs,
            self.idle_unload_timeout.config_key(),
            self.prefer_related_tab_on_close,
            self.close_tab_activation.config_key(),
            self.alt_click_toggle_tab_load,
            self.middle_click_close_tab,
            self.tab_drag_reorder,
            self.tab_bar_wheel_scroll,
            self.hide_back_when_empty,
            self.hide_forward_when_empty,
            self.hide_downloads_when_empty,
            self.bookmarks_bar_visible,
            self.hide_bookmarks_bar_when_empty,
            self.bookmarks_bar_folder_id.0,
            self.bookmarks_bar_display.config_key(),
            downloads_dir_str,
            self.ask_where_to_save_downloads,
            min_str,
            self.tab_max_width_px,
            self.tab_audio_icon_position.config_key(),
            self.vertical_new_tab_show_label,
            self.menu_button_icon.config_key(),
            self.menu_button_logo_color,
            self.menu_button_logo_chevron,
        );
        for (idx, panel) in self.panels.iter().enumerate() {
            let _ = writeln!(out, "panel.{idx} = {}", panel.serialize_line());
        }
        for entry in self.search_engines.entries() {
            let _ = writeln!(
                out,
                "search_engine.item = {}",
                SearchEngineCatalog::serialize_item_line(entry)
            );
        }
        for &action in crate::LinkOpenAction::ALL {
            let list = self.link_clicks.gestures_for(action);
            if list.is_empty() {
                let _ = writeln!(out, "link_open.{} = none", action.config_key());
            } else {
                let formatted: Vec<&'static str> = list.iter().map(|g| g.short_key()).collect();
                let _ = writeln!(
                    out,
                    "link_open.{} = {}",
                    action.config_key(),
                    formatted.join(" | ")
                );
            }
        }
        for &action in ShortcutAction::ALL {
            let list = self.shortcuts.shortcuts_for(action);
            if list.is_empty() {
                let _ = writeln!(out, "shortcut.{} = none", action.config_key());
            } else {
                let formatted: Vec<String> = list
                    .iter()
                    .map(|sc| format_shortcut_display(sc).unwrap_or_else(|| sc.clone()))
                    .collect();
                let _ = writeln!(
                    out,
                    "shortcut.{} = {}",
                    action.config_key(),
                    formatted.join(" | ")
                );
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
        let max_width = self.tab_max_width_px.clamp(floor, TAB_MAX_WIDTH_UPPER_PX);
        let upper = TAB_MIN_WIDTH_UPPER_PX.max(floor);
        let clamped = width_px.clamp(floor, upper);
        if clamped <= floor {
            self.tab_min_width = TabMinWidth::Auto;
            if self.tab_max_width_px < floor {
                self.tab_max_width_px = floor;
            }
        } else if clamped == max_width {
            self.tab_min_width = TabMinWidth::Fixed;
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
        AppSettings, BookmarksBarDisplayMode, ChromePanelConfig, FindBarPosition, HistoryRetention,
        MAX_PANELS_PER_EDGE, MenuButtonIcon, PanelEdge, ShortcutAction, TabAudioIconPosition,
        TabMinWidth, ToolbarItem,
    };
    use super::{UrlDisplaySettings, UrlPartDisplayMode};
    use crate::bookmarks::BookmarkId;
    use crate::i18n::Language;
    use crate::paths::{ProfileHostOs, resolve_profile_dir_from_env};
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    #[test]
    fn defaults_to_english_animations_enabled_auto_hide_disabled_and_restore_tabs_enabled() {
        let settings = AppSettings::default();
        assert_eq!(settings.language, Language::English);
        assert!(settings.address_bar_history_suggestions);
        assert!(settings.address_bar_inline_autocomplete);
        assert!(settings.address_bar_search_suggestions);
        assert!(!settings.address_bar_search_suggestions_in_anonymous);
        assert_eq!(settings.url_display, UrlDisplaySettings::default());
        assert!(settings.animations);
        assert!(!settings.system_window_frame);
        assert_eq!(settings.panels, ChromePanelConfig::default_panels());
        assert!(settings.panels.iter().all(|p| !p.auto_hide));
        assert!(settings.restore_previous_tabs);
        assert!(!settings.unload_background_tabs_on_startup);
        assert!(settings.defer_background_tab_media);
        assert!(settings.auto_load_unloaded_tabs);
        assert_eq!(settings.tab_min_width, TabMinWidth::Px(80));
        assert_eq!(settings.tab_max_width_px, 240);
    }

    #[test]
    fn round_trips_search_engine_and_defaults_to_google_on_legacy_files() {
        let default_settings = AppSettings::default();
        assert_eq!(default_settings.search_engines.default_id(), "google");
        assert_eq!(default_settings.search_engines.entries().len(), 7);

        let legacy = "language = ru\nanimations = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert_eq!(parsed_legacy.search_engines.default_id(), "google");
        assert_eq!(parsed_legacy.search_engines.entries().len(), 7);

        let legacy_ddg = "language = en\nsearch_engine = duckduckgo\n";
        let parsed_ddg = AppSettings::parse(legacy_ddg);
        assert_eq!(parsed_ddg.search_engines.default_id(), "duckduckgo");
        assert_eq!(parsed_ddg.search_engines.entries().len(), 7);

        for engine in super::SearchEngine::ALL {
            let custom = AppSettings {
                search_engines: super::SearchEngineCatalog::with_builtin_default(engine),
                ..Default::default()
            };
            let serialized = custom.serialize();
            assert!(
                serialized.contains(&format!("search_engine = {}\n", engine.config_key())),
                "missing search_engine key in:\n{serialized}"
            );
            assert_eq!(AppSettings::parse(&serialized), custom);
        }

        // Custom added + edited + deleted engines round-trip losslessly (including `|` in names/URLs).
        let mut catalog = super::SearchEngineCatalog::default();
        catalog.remove_entry("bing");
        let custom_id = catalog
            .add_custom(
                &crate::SearchEngineDraft {
                    name: "YouTube | Video".to_string(),
                    keyword: "yt".to_string(),
                    url_template: "https://www.youtube.com/results?search_query=%s&sp=a|b"
                        .to_string(),
                },
                Language::Russian,
            )
            .expect("add custom engine");
        assert!(catalog.set_default(&custom_id));
        let with_custom = AppSettings {
            search_engines: catalog,
            ..Default::default()
        };
        let serialized_custom = with_custom.serialize();
        assert_eq!(AppSettings::parse(&serialized_custom), with_custom);
    }

    #[test]
    fn round_trips_unload_background_tabs_on_startup_and_defaults_false_on_legacy_files() {
        let legacy = "language = ru\nrestore_previous_tabs = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(!parsed_legacy.unload_background_tabs_on_startup);

        let custom = AppSettings {
            unload_background_tabs_on_startup: true,
            ..Default::default()
        };
        let serialized = custom.serialize();
        assert!(serialized.contains("unload_background_tabs_on_startup = true\n"));
        assert_eq!(AppSettings::parse(&serialized), custom);
    }

    #[test]
    fn round_trips_defer_background_tab_media_and_defaults_true_on_legacy_files() {
        let legacy = "language = ru\nrestore_previous_tabs = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(parsed_legacy.defer_background_tab_media);

        let custom = AppSettings {
            defer_background_tab_media: false,
            ..Default::default()
        };
        let serialized = custom.serialize();
        assert!(serialized.contains("defer_background_tab_media = false\n"));
        assert_eq!(AppSettings::parse(&serialized), custom);
    }

    #[test]
    fn round_trips_auto_load_unloaded_tabs_and_defaults_true_on_legacy_files() {
        let legacy = "language = ru\nrestore_previous_tabs = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(parsed_legacy.auto_load_unloaded_tabs);

        let custom = AppSettings {
            auto_load_unloaded_tabs: false,
            ..Default::default()
        };
        let serialized = custom.serialize();
        assert!(serialized.contains("auto_load_unloaded_tabs = false\n"));
        assert_eq!(AppSettings::parse(&serialized), custom);
    }

    #[test]
    fn round_trips_close_tab_activation_and_defaults_chrome_on_legacy_files() {
        let legacy = "language = ru\nrestore_previous_tabs = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(parsed_legacy.prefer_related_tab_on_close);
        assert_eq!(
            parsed_legacy.close_tab_activation,
            super::CloseTabActivation::Right
        );

        for mode in super::CloseTabActivation::ALL {
            let custom = AppSettings {
                prefer_related_tab_on_close: false,
                close_tab_activation: mode,
                ..Default::default()
            };
            let serialized = custom.serialize();
            assert!(serialized.contains("prefer_related_tab_on_close = false\n"));
            assert!(
                serialized.contains(&format!("close_tab_activation = {}\n", mode.config_key()))
            );
            assert_eq!(AppSettings::parse(&serialized), custom);
        }
    }

    #[test]
    fn round_trips_alt_click_toggle_tab_load_and_defaults_true_on_legacy_files() {
        let legacy = "language = ru\nrestore_previous_tabs = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(parsed_legacy.alt_click_toggle_tab_load);
        assert!(parsed_legacy.middle_click_close_tab);
        assert!(parsed_legacy.tab_drag_reorder);
        assert!(parsed_legacy.tab_bar_wheel_scroll);

        let custom = AppSettings {
            alt_click_toggle_tab_load: false,
            middle_click_close_tab: false,
            tab_drag_reorder: false,
            tab_bar_wheel_scroll: false,
            ..Default::default()
        };
        let serialized = custom.serialize();
        assert!(serialized.contains("alt_click_toggle_tab_load = false\n"));
        assert!(serialized.contains("middle_click_close_tab = false\n"));
        assert!(serialized.contains("tab_drag_reorder = false\n"));
        assert!(serialized.contains("tab_bar_wheel_scroll = false\n"));
        assert_eq!(AppSettings::parse(&serialized), custom);
    }

    #[test]
    fn round_trips_system_window_frame_and_defaults_false_on_legacy_files() {
        let legacy = "language = ru\nanimations = true\n";
        let parsed_legacy = AppSettings::parse(legacy);
        assert!(!parsed_legacy.system_window_frame);

        let startup = AppSettings::default();
        assert!(!startup.requires_restart_vs(&startup));

        let mut custom = AppSettings {
            system_window_frame: true,
            ..Default::default()
        };
        assert!(custom.requires_restart_vs(&startup));
        let serialized = custom.serialize();
        assert!(serialized.contains("system_window_frame = true\n"));
        assert_eq!(AppSettings::parse(&serialized), custom);

        custom.system_window_frame = false;
        assert!(!custom.requires_restart_vs(&startup));
    }

    #[test]
    fn round_trips_english_enabled_settings_text() {
        let en_enabled = AppSettings {
            language: Language::English,
            search_engines: super::SearchEngineCatalog::with_builtin_default(
                super::SearchEngine::Google,
            ),
            find_bar_position: FindBarPosition::TopRight,
            find_in_page_toggle_on_shortcut: false,
            address_bar_history_suggestions: true,
            address_bar_inline_autocomplete: true,
            address_bar_search_suggestions: true,
            address_bar_search_suggestions_in_anonymous: true,
            url_display: UrlDisplaySettings {
                scheme: UrlPartDisplayMode::Hide,
                www: UrlPartDisplayMode::Show,
                port: UrlPartDisplayMode::Dim,
                path: UrlPartDisplayMode::Show,
                query: UrlPartDisplayMode::Hide,
                fragment: UrlPartDisplayMode::Show,
            },
            animations: true,
            system_window_frame: true,
            restore_previous_tabs: true,
            unload_background_tabs_on_startup: true,
            defer_background_tab_media: true,
            history_retention: HistoryRetention::Month1,
            auto_load_unloaded_tabs: true,
            prefer_related_tab_on_close: true,
            close_tab_activation: super::CloseTabActivation::Left,
            idle_unload_timeout: super::IdleUnloadTimeout::Hour1,
            alt_click_toggle_tab_load: true,
            middle_click_close_tab: true,
            tab_drag_reorder: true,
            tab_bar_wheel_scroll: true,
            hide_back_when_empty: true,
            hide_forward_when_empty: false,
            hide_downloads_when_empty: true,
            bookmarks_bar_visible: true,
            hide_bookmarks_bar_when_empty: true,
            bookmarks_bar_folder_id: BookmarkId::ROOT,
            bookmarks_bar_display: BookmarksBarDisplayMode::IconAndTitle,
            downloads_dir: None,
            ask_where_to_save_downloads: true,
            panels: vec![
                ChromePanelConfig {
                    id: "tab-bar".to_string(),
                    edge: PanelEdge::Top,
                    auto_hide: true,
                    items: ToolbarItem::default_tab_bar_order(),
                    width_px: None,
                    full_height: false,
                },
                ChromePanelConfig {
                    id: "url-bar".to_string(),
                    edge: PanelEdge::Top,
                    auto_hide: false,
                    items: ToolbarItem::default_order(),
                    width_px: None,
                    full_height: false,
                },
            ],
            tab_min_width: TabMinWidth::Auto,
            tab_max_width_px: 280,
            tab_audio_icon_position: TabAudioIconPosition::LeftOfCloseButton,
            vertical_new_tab_show_label: true,
            menu_button_icon: MenuButtonIcon::Bars,
            menu_button_logo_color: false,
            menu_button_logo_chevron: true,
            link_clicks: crate::LinkClickBindings::default(),
            shortcuts: super::ShortcutBindings::default(),
        };
        let en_text = en_enabled.serialize();
        assert!(en_text.contains("address_bar_history_suggestions = true\n"));
        assert!(en_text.contains("address_bar_inline_autocomplete = true\n"));
        assert!(en_text.contains("address_bar_search_suggestions = true\n"));
        assert!(en_text.contains("address_bar_search_suggestions_in_anonymous = true\n"));
        assert!(en_text.contains("url_part_scheme = hide\n"));
        assert!(en_text.contains("url_part_www = show\n"));
        assert!(en_text.contains("url_part_port = dim\n"));
        assert!(en_text.contains("url_part_path = show\n"));
        assert!(en_text.contains("url_part_query = hide\n"));
        assert!(en_text.contains("url_part_fragment = show\n"));
        assert!(en_text.contains("tab_min_width = auto\n"));
        assert!(en_text.contains("hide_back_when_empty = true\n"));
        assert!(en_text.contains("hide_forward_when_empty = false\n"));
        assert_eq!(AppSettings::parse(&en_text), en_enabled);
    }

    #[test]
    fn round_trips_russian_disabled_settings_text() {
        let ru_disabled = AppSettings {
            language: Language::Russian,
            search_engines: super::SearchEngineCatalog::with_builtin_default(
                super::SearchEngine::Yandex,
            ),
            find_bar_position: FindBarPosition::TopLeft,
            find_in_page_toggle_on_shortcut: true,
            address_bar_history_suggestions: false,
            address_bar_inline_autocomplete: false,
            address_bar_search_suggestions: false,
            address_bar_search_suggestions_in_anonymous: false,
            url_display: UrlDisplaySettings {
                scheme: UrlPartDisplayMode::Show,
                www: UrlPartDisplayMode::Dim,
                port: UrlPartDisplayMode::Show,
                path: UrlPartDisplayMode::Dim,
                query: UrlPartDisplayMode::Show,
                fragment: UrlPartDisplayMode::Dim,
            },
            animations: false,
            system_window_frame: false,
            restore_previous_tabs: false,
            unload_background_tabs_on_startup: false,
            defer_background_tab_media: false,
            history_retention: HistoryRetention::Never,
            auto_load_unloaded_tabs: false,
            prefer_related_tab_on_close: false,
            close_tab_activation: super::CloseTabActivation::RecentlyUsed,
            idle_unload_timeout: super::IdleUnloadTimeout::Never,
            alt_click_toggle_tab_load: false,
            middle_click_close_tab: false,
            tab_drag_reorder: false,
            tab_bar_wheel_scroll: false,
            hide_back_when_empty: false,
            hide_forward_when_empty: true,
            hide_downloads_when_empty: false,
            bookmarks_bar_visible: false,
            hide_bookmarks_bar_when_empty: false,
            bookmarks_bar_folder_id: BookmarkId(7),
            bookmarks_bar_display: BookmarksBarDisplayMode::IconOnly,
            downloads_dir: Some(std::path::PathBuf::from("D:\\Downloads")),
            ask_where_to_save_downloads: false,
            panels: vec![
                ChromePanelConfig {
                    id: "url-bar".to_string(),
                    edge: PanelEdge::Top,
                    auto_hide: false,
                    items: vec![
                        ToolbarItem::WindowControls,
                        ToolbarItem::Menu,
                        ToolbarItem::AddressBar,
                        ToolbarItem::Back,
                        ToolbarItem::Forward,
                        ToolbarItem::Reload,
                        ToolbarItem::Separator,
                        ToolbarItem::Spacer,
                    ],
                    width_px: None,
                    full_height: false,
                },
                ChromePanelConfig {
                    id: "tab-bar".to_string(),
                    edge: PanelEdge::Bottom,
                    auto_hide: true,
                    items: vec![ToolbarItem::TabStrip],
                    width_px: None,
                    full_height: false,
                },
            ],
            tab_min_width: TabMinWidth::Px(110),
            tab_max_width_px: 200,
            tab_audio_icon_position: TabAudioIconPosition::RightOfSiteIcon,
            vertical_new_tab_show_label: false,
            menu_button_icon: MenuButtonIcon::Logo,
            menu_button_logo_color: true,
            menu_button_logo_chevron: false,
            link_clicks: {
                let mut lc = crate::LinkClickBindings::default();
                lc.set_action(
                    crate::LinkClickGesture::MiddleClick,
                    Some(crate::LinkOpenAction::ForegroundTab),
                );
                lc.set_action(crate::LinkClickGesture::ShiftClick, None);
                lc
            },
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
        assert_eq!(parsed_auto.tab_min_width.resolve_px(57, 180), 57);
        assert_eq!(parsed_auto.tab_min_width.resolve_px(66, 180), 66);

        let fixed_raw = "tab_min_width = fixed\ntab_max_width = 220\n";
        let parsed_fixed = AppSettings::parse(fixed_raw);
        assert_eq!(parsed_fixed.tab_min_width, TabMinWidth::Fixed);
        assert_eq!(parsed_fixed.tab_min_width.resolve_px(34, 220), 220);
        assert_eq!(parsed_fixed.tab_min_width.resolve_px(34, 300), 300);
        assert!(parsed_fixed.serialize().contains("tab_min_width = fixed\n"));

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
        assert_eq!(s.tab_min_width.resolve_px(57, 74), 57);
        assert_eq!(s.tab_max_width_px, 74);

        // Dragging 1px above the theme floor switches back to an explicit pixel width.
        s.set_tab_min_width_with_floor_px(75, 74);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(75));

        s.set_tab_max_width_with_floor_px(60, 74);
        assert_eq!(s.tab_min_width, TabMinWidth::Auto);
        assert_eq!(s.tab_max_width_px, 74);

        // Dragging min slider to the current max width switches into `TabMinWidth::Fixed`,
        // which stays pinned to the max width when max width grows or shrinks.
        s.set_tab_max_width_with_floor_px(200, 34);
        s.set_tab_min_width_with_floor_px(200, 34);
        assert_eq!(s.tab_min_width, TabMinWidth::Fixed);
        s.set_tab_max_width_with_floor_px(320, 34);
        assert_eq!(s.tab_min_width, TabMinWidth::Fixed);
        assert_eq!(s.tab_min_width.resolve_px(34, s.tab_max_width_px), 320);
        s.set_tab_max_width_with_floor_px(140, 34);
        assert_eq!(s.tab_min_width, TabMinWidth::Fixed);
        assert_eq!(s.tab_min_width.resolve_px(34, s.tab_max_width_px), 140);

        // Numeric min width clamped by shrinking max width stays numeric when max grows back.
        s.set_tab_min_width_with_floor_px(120, 34);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(120));
        s.set_tab_max_width_with_floor_px(120, 34);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(120));
        s.set_tab_max_width_with_floor_px(240, 34);
        assert_eq!(s.tab_min_width, TabMinWidth::Px(120));

        s.set_tab_min_width_with_floor_px(250, 270);
        assert_eq!(s.tab_min_width, TabMinWidth::Auto);
        assert_eq!(s.tab_min_width.resolve_px(270, 270), 270);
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
        assert!(
            settings.panels[0].auto_hide,
            "legacy auto_hide_tabs = TRUE must migrate onto the tab-bar panel"
        );
        assert!(
            settings.restore_previous_tabs,
            "legacy settings.cfg without restore_previous_tabs must default to true"
        );

        let ru_raw =
            "language = RU\nanimations = 0\nauto_hide_tabs = 0\nrestore_previous_tabs = 0\n";
        let ru_settings = AppSettings::parse(ru_raw);
        assert_eq!(ru_settings.language, Language::Russian);
        assert!(!ru_settings.animations);
        assert!(!ru_settings.panels[0].auto_hide);
        assert!(!ru_settings.restore_previous_tabs);

        let invalid = "language = klingon\nanimations = maybe\nauto_hide_tabs = maybe\nrestore_previous_tabs = maybe\n";
        let fallback = AppSettings::parse(invalid);
        assert_eq!(fallback.language, Language::English);
        assert!(fallback.animations);
        assert!(!fallback.panels[0].auto_hide);
        assert!(fallback.restore_previous_tabs);
    }

    #[test]
    fn resolves_os_default_profile_dirs_and_vetra_profile_dir_override() {
        let cwd = Path::new("D:\\work");

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                None,
                Some(OsStr::new("C:\\Users\\user\\AppData\\Local")),
                None,
                Some(OsStr::new("C:\\Users\\user")),
                cwd,
            ),
            PathBuf::from("C:\\Users\\user\\AppData\\Local")
                .join("Vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                Some(OsStr::new("   ")),
                None,
                None,
                Some(OsStr::new("C:\\Users\\user")),
                cwd,
            ),
            PathBuf::from("C:\\Users\\user")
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
                Some(OsStr::new("/Users/user")),
                cwd,
            ),
            PathBuf::from("/Users/user")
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
                Some(OsStr::new("/home/user/.xdg-data")),
                Some(OsStr::new("/home/user")),
                cwd,
            ),
            PathBuf::from("/home/user/.xdg-data")
                .join("vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::LinuxOrOther,
                None,
                None,
                None,
                Some(OsStr::new("/home/user")),
                cwd,
            ),
            PathBuf::from("/home/user")
                .join(".local")
                .join("share")
                .join("vetra")
                .join("profile")
        );

        assert_eq!(
            resolve_profile_dir_from_env(
                ProfileHostOs::Windows,
                Some(OsStr::new("D:\\portable\\my-profile")),
                Some(OsStr::new("C:\\Users\\user\\AppData\\Local")),
                None,
                Some(OsStr::new("C:\\Users\\user")),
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
    fn shortcut_bindings_support_defaults_conflict_guard_steal_and_reset() {
        use super::{ShortcutAction, ShortcutBindings};

        let mut bindings = ShortcutBindings::default();
        assert!(bindings.is_all_default());
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::ReloadTab),
            &["ctrl+r".to_string(), "f5".to_string()]
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::ReloadTabIgnoreCache),
            &["ctrl+shift+r".to_string(), "ctrl+f5".to_string()]
        );
        assert_eq!(
            bindings
                .primary_display(ShortcutAction::ReloadTabIgnoreCache)
                .as_deref(),
            Some("Ctrl+Shift+R")
        );
        assert_eq!(
            bindings.action_for_shortcut("Ctrl+Shift+К"),
            Some(ShortcutAction::ReloadTabIgnoreCache)
        );
        assert_eq!(
            bindings.action_for_shortcut("Ctrl+F5"),
            Some(ShortcutAction::ReloadTabIgnoreCache)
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
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::DuplicateTab),
            [] as [String; 0]
        );
    }

    #[test]
    fn shortcut_bindings_support_force_steal_and_action_reset() {
        use super::{ShortcutAction, ShortcutBindings};

        let mut bindings = ShortcutBindings::default();
        // Confirming replacement (force_steal = true) moves Ctrl+T from NewTab to DuplicateTab.
        assert_eq!(
            bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+T", true),
            Ok(())
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::NewTab),
            [] as [String; 0]
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::DuplicateTab),
            &["ctrl+t".to_string()]
        );
        assert!(!bindings.is_action_default(ShortcutAction::NewTab));
        assert!(!bindings.is_all_default());

        // Appending a second shortcut to DuplicateTab works; resetting NewTab detects conflict unless force_steal.
        assert_eq!(
            bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+Shift+D", false),
            Ok(())
        );
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::DuplicateTab),
            &["ctrl+t".to_string(), "ctrl+shift+d".to_string()]
        );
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

        bindings.reset_all();
        assert!(bindings.is_all_default());
    }

    #[test]
    fn shortcut_bindings_round_trip_empty_multi_key_and_comma_serialization() {
        use super::{ShortcutAction, ShortcutBindings};

        let mut bindings = ShortcutBindings::default();
        assert_eq!(
            bindings.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+Shift+D", false),
            Ok(())
        );
        assert!(bindings.remove_shortcut_at(ShortcutAction::CloseTab, 0));
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::CloseTab),
            &["ctrl+f4".to_string()]
        );
        assert!(bindings.remove_shortcut_at(ShortcutAction::CloseTab, 0));
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::CloseTab),
            [] as [String; 0]
        );

        let settings = AppSettings {
            shortcuts: bindings,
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
        assert!(
            text.contains("shortcut.reload_tab_ignore_cache = Ctrl+Shift+R | Ctrl+F5\n"),
            "serialized text:\n{text}"
        );
        assert_eq!(AppSettings::parse(&text), settings);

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
    }

    #[test]
    fn shortcut_actions_group_cleanly_into_tabs_pages_navigation_and_window() {
        use crate::shortcuts::{ShortcutAction, ShortcutGroup};

        let in_group = |group: ShortcutGroup| -> Vec<ShortcutAction> {
            ShortcutAction::ALL
                .iter()
                .copied()
                .filter(|a| a.group() == group)
                .collect()
        };

        assert_eq!(
            in_group(ShortcutGroup::Tabs),
            vec![
                ShortcutAction::NewTab,
                ShortcutAction::NewTabLeft,
                ShortcutAction::NewTabRight,
                ShortcutAction::CloseTab,
                ShortcutAction::ReopenClosedTab,
                ShortcutAction::NextTab,
                ShortcutAction::PreviousTab,
                ShortcutAction::MoveTabLeft,
                ShortcutAction::MoveTabRight,
                ShortcutAction::MoveTabToBeginning,
                ShortcutAction::MoveTabToEnd,
                ShortcutAction::MoveTabToNewWindow,
                ShortcutAction::MuteTab,
                ShortcutAction::DuplicateTab,
                ShortcutAction::CopyTabAddress,
                ShortcutAction::UnloadTab,
                ShortcutAction::UnloadOtherTabs,
                ShortcutAction::CloseOtherTabs,
                ShortcutAction::CloseTabsToRight,
            ]
        );
        assert_eq!(
            in_group(ShortcutGroup::Pages),
            vec![
                ShortcutAction::ReloadTab,
                ShortcutAction::ReloadTabIgnoreCache,
                ShortcutAction::FindInPage,
                ShortcutAction::FindNext,
                ShortcutAction::FindPrevious,
                ShortcutAction::BookmarkPage,
                ShortcutAction::ZoomIn,
                ShortcutAction::ZoomOut,
                ShortcutAction::ResetZoom,
            ]
        );
        assert_eq!(
            in_group(ShortcutGroup::Navigation),
            vec![
                ShortcutAction::GoBack,
                ShortcutAction::GoForward,
                ShortcutAction::FocusAddressBar,
                ShortcutAction::DeleteAddressSuggestion,
                ShortcutAction::OpenFile,
                ShortcutAction::OpenBookmarks,
                ShortcutAction::OpenHistory,
                ShortcutAction::OpenDownloads,
                ShortcutAction::OpenSettings,
            ]
        );
        assert_eq!(
            in_group(ShortcutGroup::Window),
            vec![
                ShortcutAction::ToggleFullscreen,
                ShortcutAction::ToggleBookmarksBar,
                ShortcutAction::ToggleSidePanels,
                ShortcutAction::ToggleLeftSidePanel,
                ShortcutAction::ToggleRightSidePanel,
                ShortcutAction::NewWindow,
                ShortcutAction::NewAnonymousWindow,
                ShortcutAction::CloseWindow,
                ShortcutAction::RestartApp,
                ShortcutAction::ExitApp,
            ]
        );
        let numbered = in_group(ShortcutGroup::NumberedTabs);
        assert_eq!(numbered.len(), 9);
        assert_eq!(numbered[0], ShortcutAction::SelectTab1);
        assert_eq!(numbered[8], ShortcutAction::SelectLastTab);

        // Each group forms one contiguous run in `ShortcutAction::ALL`.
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
                ShortcutGroup::Pages,
                ShortcutGroup::Navigation,
                ShortcutGroup::Window,
            ]
        );
    }

    #[test]
    fn shortcut_group_and_zoom_wheel_labels_are_localized() {
        use crate::i18n::Language;

        let en = Language::English.strings();
        let ru = Language::Russian.strings();
        assert_eq!(en.settings_shortcuts_group_tabs, "Tabs");
        assert_eq!(en.settings_shortcuts_group_pages, "Pages");
        assert_eq!(en.settings_shortcuts_group_navigation, "Navigation");
        assert_eq!(en.settings_shortcuts_group_window, "Window");
        assert_eq!(en.gesture_page_zoom_wheel_title, "Zoom page");
        assert_eq!(en.gesture_page_zoom_wheel_badge, "Ctrl + Mouse wheel");

        assert_eq!(ru.settings_shortcuts_group_tabs, "Вкладки");
        assert_eq!(ru.settings_shortcuts_group_pages, "Страницы");
        assert_eq!(ru.settings_shortcuts_group_navigation, "Навигация");
        assert_eq!(ru.settings_shortcuts_group_window, "Окно");
        assert_eq!(
            ru.gesture_page_zoom_wheel_title,
            "Изменить масштаб страницы"
        );
        assert_eq!(ru.gesture_page_zoom_wheel_badge, "Ctrl + колесо мыши");
    }

    #[test]
    fn round_trips_panels_and_migrates_legacy_toolbar_layout() {
        let mut settings = AppSettings::default();
        assert_eq!(settings.panels.len(), 3);
        assert_eq!(settings.panels[0].id, "tab-bar");
        assert_eq!(settings.panels[0].edge, PanelEdge::Top);
        assert_eq!(
            settings.panels[0].items,
            ToolbarItem::default_tab_bar_order()
        );
        assert_eq!(settings.panels[1].id, "url-bar");
        assert_eq!(settings.panels[1].items, ToolbarItem::default_order());
        assert_eq!(settings.panels[2].id, "bookmarks-bar");
        assert_eq!(settings.panels[2].items, vec![ToolbarItem::BookmarksBar]);

        settings.panels.push(ChromePanelConfig {
            id: "panel-3".to_string(),
            edge: PanelEdge::Bottom,
            auto_hide: true,
            items: vec![
                ToolbarItem::History,
                ToolbarItem::Separator,
                ToolbarItem::Spacer,
            ],
            width_px: None,
            full_height: false,
        });
        settings.panels.push(ChromePanelConfig {
            id: "panel-4".to_string(),
            edge: PanelEdge::Left,
            auto_hide: true,
            items: vec![ToolbarItem::Separator],
            width_px: Some(280),
            full_height: true,
        });
        let parsed = AppSettings::parse(&settings.serialize());
        assert_eq!(parsed.panels, settings.panels);
        assert_eq!(parsed.panels[4].resolved_width_px(), 280);
        assert!(parsed.panels[4].full_height);
        assert!(parsed.has_full_height_panel_on_edge(PanelEdge::Left));
        assert!(!parsed.has_full_height_panel_on_edge(PanelEdge::Right));

        let partial = AppSettings::parse("url_bar_items = menu, unknown, menu, address_bar\n");
        assert_eq!(partial.panels.len(), 2);
        assert_eq!(
            partial.panels[0].items,
            vec![ToolbarItem::TabStrip, ToolbarItem::WindowControls]
        );
        assert_eq!(
            partial.panels[1].items,
            vec![ToolbarItem::Menu, ToolbarItem::AddressBar]
        );
    }

    #[test]
    fn reconciles_panels_deduplicating_items_allowing_repeatables_and_capping_edge_count() {
        let parsed = AppSettings::parse(
            "panel.0 = top | p1 | fixed | menu, tab_strip, spacer, separator, menu, spacer, separator\n\
             panel.1 = top | p2 | auto_hide | tab_strip, address_bar, spacer, back\n\
             panel.2 = top | p3 | fixed | reload\n\
             panel.3 = top | p4 | fixed | history\n\
             panel.4 = top | p5 | fixed | downloads\n\
             panel.5 = bottom | p6 | auto_hide | downloads, window_controls\n",
        );
        assert_eq!(
            parsed.panel_count_on_edge(PanelEdge::Top),
            MAX_PANELS_PER_EDGE
        );
        assert_eq!(parsed.panel_count_on_edge(PanelEdge::Bottom), 1);
        assert_eq!(
            parsed.panels[0].items,
            vec![
                ToolbarItem::Menu,
                ToolbarItem::TabStrip,
                ToolbarItem::Spacer,
                ToolbarItem::Separator,
                ToolbarItem::Spacer,
                ToolbarItem::Separator,
            ]
        );
        assert_eq!(
            parsed.panels[1].items,
            vec![
                ToolbarItem::AddressBar,
                ToolbarItem::Spacer,
                ToolbarItem::Back,
            ]
        );
        assert!(parsed.panels[1].auto_hide);
        assert_eq!(parsed.panels[4].edge, PanelEdge::Bottom);
        assert_eq!(
            parsed.panels[4].items,
            vec![ToolbarItem::Downloads, ToolbarItem::WindowControls]
        );
    }

    #[test]
    fn flexible_spacer_is_repeatable_round_trips_and_has_distinct_labels() {
        assert!(ToolbarItem::ALL_ITEMS.contains(&ToolbarItem::FlexibleSpacer));
        assert!(ToolbarItem::Spacer.is_repeatable());
        assert!(ToolbarItem::FlexibleSpacer.is_repeatable());
        assert_eq!(ToolbarItem::FlexibleSpacer.config_key(), "flexible_spacer");
        for alias in [
            "flexible_spacer",
            "flexible-spacer",
            "flex_spacer",
            "flex-spacer",
        ] {
            assert_eq!(
                ToolbarItem::from_config_key(alias),
                Some(ToolbarItem::FlexibleSpacer)
            );
        }

        let en = Language::English.strings();
        assert_eq!(en.toolbar_item_spacer, "Fixed spacer");
        assert_eq!(en.toolbar_item_flexible_spacer, "Flexible spacer");
        let ru = Language::Russian.strings();
        assert_eq!(ru.toolbar_item_spacer, "Фиксированный отступ");
        assert_eq!(ru.toolbar_item_flexible_spacer, "Гибкий отступ");

        let parsed = AppSettings::parse(
            "panel.0 = top | url-bar | fixed | back, flexible_spacer, address_bar, spacer, flexible_spacer, menu\n",
        );
        assert_eq!(
            parsed.panels[0].items,
            vec![
                ToolbarItem::Back,
                ToolbarItem::FlexibleSpacer,
                ToolbarItem::AddressBar,
                ToolbarItem::Spacer,
                ToolbarItem::FlexibleSpacer,
                ToolbarItem::Menu,
            ]
        );
        let serialized = parsed.serialize();
        assert!(serialized.contains("flexible_spacer"));
        assert_eq!(AppSettings::parse(&serialized).panels, parsed.panels);
    }

    #[test]
    fn migrates_legacy_tab_bar_order_and_window_controls_side() {
        let migrated = AppSettings::parse(
            "tab_bar_above_url_bar = false\nwindow_controls_side = left\nauto_hide_tabs = true\n",
        );
        assert_eq!(migrated.panels.len(), 2);
        assert_eq!(migrated.panels[0].id, "url-bar");
        assert_eq!(migrated.panels[0].items[0], ToolbarItem::WindowControls);
        assert_eq!(migrated.panels[1].id, "tab-bar");
        assert!(migrated.panels[1].auto_hide);

        let fallback = AppSettings::parse("window_controls_side = center\n");
        assert_eq!(fallback.panels[0].id, "tab-bar");
        assert_eq!(
            fallback.panels[0].items.last().copied(),
            Some(ToolbarItem::WindowControls)
        );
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
        custom.panels[1].items.push(ToolbarItem::History);
        let parsed = AppSettings::parse(&custom.serialize());
        assert_eq!(parsed.history_retention, HistoryRetention::Weeks2);
        assert!(parsed.contains_toolbar_item(ToolbarItem::History));
    }

    #[test]
    fn round_trips_tab_audio_icon_position_and_default_ctrl_m_mute_shortcut() {
        let defaults = AppSettings::default();
        assert_eq!(
            defaults.tab_audio_icon_position,
            TabAudioIconPosition::LeftOfCloseButton
        );
        assert_eq!(
            defaults.shortcuts.shortcuts_for(ShortcutAction::MuteTab),
            &["ctrl+m".to_string()]
        );

        let mut custom = defaults;
        custom.tab_audio_icon_position = TabAudioIconPosition::RightOfSiteIcon;
        let serialized = custom.serialize();
        assert!(serialized.contains("tab_audio_icon_position = right_of_icon"));
        let parsed = AppSettings::parse(&serialized);
        assert_eq!(
            parsed.tab_audio_icon_position,
            TabAudioIconPosition::RightOfSiteIcon
        );
    }

    #[test]
    fn round_trips_menu_button_icon_and_logo_options() {
        let defaults = AppSettings::default();
        assert_eq!(defaults.menu_button_icon, MenuButtonIcon::Bars);
        assert!(!defaults.menu_button_logo_color);
        assert!(defaults.menu_button_logo_chevron);

        let mut custom = defaults;
        custom.menu_button_icon = MenuButtonIcon::Logo;
        custom.menu_button_logo_color = true;
        custom.menu_button_logo_chevron = false;
        let serialized = custom.serialize();
        assert!(serialized.contains("menu_button_icon = logo"));
        assert!(serialized.contains("menu_button_logo_color = true"));
        assert!(serialized.contains("menu_button_logo_chevron = false"));

        let parsed = AppSettings::parse(&serialized);
        assert_eq!(parsed.menu_button_icon, MenuButtonIcon::Logo);
        assert!(parsed.menu_button_logo_color);
        assert!(!parsed.menu_button_logo_chevron);

        let fallback = AppSettings::parse("menu_button_icon = unknown_icon\n");
        assert_eq!(fallback.menu_button_icon, MenuButtonIcon::Bars);
    }

    #[test]
    fn round_trips_link_click_bindings_and_defaults_to_chrome_standard() {
        use crate::{LinkClickBindings, LinkClickGesture, LinkOpenAction};

        let defaults = AppSettings::default();
        assert_eq!(defaults.link_clicks, LinkClickBindings::default());
        assert_eq!(
            defaults
                .link_clicks
                .action_for(LinkClickGesture::MiddleClick),
            Some(LinkOpenAction::BackgroundTab)
        );
        assert_eq!(
            defaults
                .link_clicks
                .action_for(LinkClickGesture::ShiftMiddleClick),
            Some(LinkOpenAction::ForegroundTab)
        );
        assert_eq!(
            defaults.link_clicks.action_for(LinkClickGesture::CtrlClick),
            Some(LinkOpenAction::BackgroundTab)
        );
        assert_eq!(
            defaults
                .link_clicks
                .action_for(LinkClickGesture::ShiftClick),
            Some(LinkOpenAction::NewWindow)
        );
        assert_eq!(
            defaults
                .link_clicks
                .action_for(LinkClickGesture::CtrlShiftClick),
            Some(LinkOpenAction::ForegroundTab)
        );

        let mut custom = defaults;
        assert!(custom.link_clicks.set_action(
            LinkClickGesture::MiddleClick,
            Some(LinkOpenAction::ForegroundTab),
        ));
        assert!(!custom.link_clicks.set_action(
            LinkClickGesture::MiddleClick,
            Some(LinkOpenAction::ForegroundTab),
        ));
        custom.link_clicks.set_action(
            LinkClickGesture::ShiftMiddleClick,
            Some(LinkOpenAction::BackgroundTab),
        );
        custom
            .link_clicks
            .set_action(LinkClickGesture::CtrlClick, Some(LinkOpenAction::NewWindow));
        custom.link_clicks.set_action(
            LinkClickGesture::ShiftClick,
            Some(LinkOpenAction::ForegroundTab),
        );
        custom.link_clicks.set_action(
            LinkClickGesture::CtrlShiftClick,
            Some(LinkOpenAction::NewWindow),
        );

        let serialized = custom.serialize();
        assert!(serialized.contains("link_open.background_tab = shift_middle_click\n"));
        assert!(serialized.contains("link_open.foreground_tab = middle_click | shift_click\n"));
        assert!(serialized.contains("link_open.new_window = ctrl_click | ctrl_shift_click\n"));

        let parsed = AppSettings::parse(&serialized);
        assert_eq!(parsed.link_clicks, custom.link_clicks);

        // Legacy per-gesture config keys still parse cleanly for backwards compatibility.
        let aliases = AppSettings::parse(
            "link_shift_click = active_tab\nlink_ctrl_shift_click = none\nlink_middle_click = invalid_mode\n",
        );
        assert_eq!(
            aliases.link_clicks.action_for(LinkClickGesture::ShiftClick),
            Some(LinkOpenAction::ForegroundTab)
        );
        assert_eq!(
            aliases
                .link_clicks
                .action_for(LinkClickGesture::CtrlShiftClick),
            None
        );
        assert_eq!(
            aliases
                .link_clicks
                .action_for(LinkClickGesture::MiddleClick),
            Some(LinkOpenAction::BackgroundTab)
        );
    }

    #[test]
    fn link_click_bindings_group_by_action_detect_conflicts_support_unbinding_reset_and_round_trip()
    {
        use crate::{LinkClickBindings, LinkClickGesture, LinkOpenAction};

        let mut bindings = LinkClickBindings::default();
        assert!(bindings.is_all_default());
        assert_eq!(
            bindings.gestures_for(LinkOpenAction::BackgroundTab),
            &[LinkClickGesture::MiddleClick, LinkClickGesture::CtrlClick]
        );
        assert_eq!(
            bindings.gestures_for(LinkOpenAction::ForegroundTab),
            &[
                LinkClickGesture::ShiftMiddleClick,
                LinkClickGesture::CtrlShiftClick
            ]
        );
        assert_eq!(
            bindings.gestures_for(LinkOpenAction::NewWindow),
            &[LinkClickGesture::ShiftClick]
        );

        // Selecting Shift+Click for ForegroundTab without force_steal reports conflict with NewWindow.
        assert_eq!(
            bindings.assign_gesture(
                LinkOpenAction::ForegroundTab,
                Some(0),
                LinkClickGesture::ShiftClick,
                false,
            ),
            Err(LinkOpenAction::NewWindow)
        );
        // Confirming with force_steal steals Shift+Click from NewWindow and replaces slot 0 in place.
        assert_eq!(
            bindings.assign_gesture(
                LinkOpenAction::ForegroundTab,
                Some(0),
                LinkClickGesture::ShiftClick,
                true,
            ),
            Ok(())
        );
        assert_eq!(
            bindings.gestures_for(LinkOpenAction::ForegroundTab),
            &[
                LinkClickGesture::ShiftClick,
                LinkClickGesture::CtrlShiftClick
            ]
        );
        assert_eq!(bindings.gestures_for(LinkOpenAction::NewWindow), []);
        assert_eq!(
            bindings.action_for(LinkClickGesture::ShiftMiddleClick),
            None
        );
        assert!(!bindings.is_action_default(LinkOpenAction::ForegroundTab));
        assert!(!bindings.is_action_default(LinkOpenAction::NewWindow));
        assert!(!bindings.is_all_default());

        // Resetting NewWindow detects that its default (Shift+Click) is currently held by ForegroundTab.
        assert_eq!(
            bindings.reset_action(LinkOpenAction::NewWindow, false),
            Err((LinkClickGesture::ShiftClick, LinkOpenAction::ForegroundTab))
        );
        assert_eq!(
            bindings.reset_action(LinkOpenAction::NewWindow, true),
            Ok(())
        );
        assert!(bindings.is_action_default(LinkOpenAction::NewWindow));
        assert_eq!(
            bindings.gestures_for(LinkOpenAction::ForegroundTab),
            &[LinkClickGesture::CtrlShiftClick]
        );

        // Removing the remaining gesture on ForegroundTab leaves it unbound (`none`) and round-trips.
        assert!(bindings.remove_gesture_at(LinkOpenAction::ForegroundTab, 0));
        assert_eq!(bindings.gestures_for(LinkOpenAction::ForegroundTab), []);
        assert_eq!(bindings.action_for(LinkClickGesture::CtrlShiftClick), None);

        let mut settings = AppSettings {
            link_clicks: bindings,
            ..AppSettings::default()
        };
        let serialized = settings.serialize();
        assert!(serialized.contains("link_open.foreground_tab = none\n"));
        let reparsed = AppSettings::parse(&serialized);
        assert_eq!(reparsed.link_clicks, settings.link_clicks);

        settings.link_clicks.reset_all();
        assert!(settings.link_clicks.is_all_default());
    }

    #[test]
    fn find_in_page_settings_default_parse_aliases_and_round_trip() {
        let defaults = AppSettings::default();
        assert_eq!(defaults.find_bar_position, FindBarPosition::TopRight);
        assert!(!defaults.find_in_page_toggle_on_shortcut);

        assert_eq!(
            FindBarPosition::parse_config_key("top_left"),
            Some(FindBarPosition::TopLeft)
        );
        assert_eq!(
            FindBarPosition::parse_config_key("left"),
            Some(FindBarPosition::TopLeft)
        );
        assert_eq!(
            FindBarPosition::parse_config_key("top-center"),
            Some(FindBarPosition::TopCenter)
        );
        assert_eq!(
            FindBarPosition::parse_config_key("center"),
            Some(FindBarPosition::TopCenter)
        );
        assert_eq!(
            FindBarPosition::parse_config_key("top_right"),
            Some(FindBarPosition::TopRight)
        );
        assert_eq!(FindBarPosition::parse_config_key("bottom"), None);

        let custom = AppSettings {
            find_bar_position: FindBarPosition::TopCenter,
            find_in_page_toggle_on_shortcut: true,
            ..AppSettings::default()
        };
        let serialized = custom.serialize();
        assert!(serialized.contains("find_bar_position = top_center\n"));
        assert!(serialized.contains("find_in_page_toggle_on_shortcut = true\n"));
        let reparsed = AppSettings::parse(&serialized);
        assert_eq!(reparsed.find_bar_position, FindBarPosition::TopCenter);
        assert!(reparsed.find_in_page_toggle_on_shortcut);
    }

    #[test]
    fn bookmarks_bar_settings_default_parse_migration_and_round_trip() {
        let defaults = AppSettings::default();
        assert!(defaults.bookmarks_bar_visible);
        assert!(defaults.hide_bookmarks_bar_when_empty);
        assert_eq!(defaults.bookmarks_bar_folder_id, BookmarkId::ROOT);
        assert_eq!(
            defaults.bookmarks_bar_display,
            BookmarksBarDisplayMode::IconAndTitle
        );
        assert!(defaults.contains_toolbar_item(ToolbarItem::BookmarksBar));
        assert_eq!(defaults.panels.len(), 3);
        assert_eq!(defaults.panels[2].id, "bookmarks-bar");
        assert_eq!(defaults.panels[2].edge, PanelEdge::Top);
        assert_eq!(defaults.panels[2].items, vec![ToolbarItem::BookmarksBar]);

        assert_eq!(
            ToolbarItem::from_config_key("bookmarks_bar"),
            Some(ToolbarItem::BookmarksBar)
        );
        assert_eq!(
            ToolbarItem::from_config_key("bookmarks-bar"),
            Some(ToolbarItem::BookmarksBar)
        );
        assert_eq!(
            BookmarksBarDisplayMode::parse_config_key("icon_only"),
            Some(BookmarksBarDisplayMode::IconOnly)
        );
        assert_eq!(
            BookmarksBarDisplayMode::parse_config_key("icon-and-title"),
            Some(BookmarksBarDisplayMode::IconAndTitle)
        );

        let custom = AppSettings {
            bookmarks_bar_visible: false,
            hide_bookmarks_bar_when_empty: false,
            bookmarks_bar_folder_id: BookmarkId(42),
            bookmarks_bar_display: BookmarksBarDisplayMode::IconOnly,
            ..AppSettings::default()
        };
        let serialized = custom.serialize();
        assert!(serialized.contains("bookmarks_bar_visible = false\n"));
        assert!(serialized.contains("hide_bookmarks_bar_when_empty = false\n"));
        assert!(serialized.contains("bookmarks_bar_folder_id = 42\n"));
        assert!(serialized.contains("bookmarks_bar_display = icon_only\n"));
        let reparsed = AppSettings::parse(&serialized);
        assert!(!reparsed.bookmarks_bar_visible);
        assert!(!reparsed.hide_bookmarks_bar_when_empty);
        assert_eq!(reparsed.bookmarks_bar_folder_id, BookmarkId(42));
        assert_eq!(
            reparsed.bookmarks_bar_display,
            BookmarksBarDisplayMode::IconOnly
        );

        // Existing untouched 2-panel default layout migrates to include bookmarks-bar.
        let legacy_two_panel = AppSettings::parse(
            "panel.0 = top | tab-bar | fixed | tab_strip, window_controls\n\
             panel.1 = top | url-bar | fixed | back, forward, reload, address_bar, downloads, menu, spacer\n",
        );
        assert_eq!(legacy_two_panel.panels.len(), 3);
        assert_eq!(legacy_two_panel.panels[2].id, "bookmarks-bar");
        assert_eq!(
            legacy_two_panel.panels[2].items,
            vec![ToolbarItem::BookmarksBar]
        );

        // If the user explicitly saved bookmarks_bar_visible (i.e. already migrated and removed the
        // widget to the palette), do NOT re-add bookmarks-bar.
        let removed_by_user = AppSettings::parse(
            "bookmarks_bar_visible = true\n\
             panel.0 = top | tab-bar | fixed | tab_strip, window_controls\n\
             panel.1 = top | url-bar | fixed | back, forward, reload, address_bar, downloads, menu, spacer\n",
        );
        assert_eq!(removed_by_user.panels.len(), 2);
        assert!(!removed_by_user.contains_toolbar_item(ToolbarItem::BookmarksBar));
    }
}
