use crate::history::HistoryRetention;
use crate::i18n::Language;
use crate::search_engines::{SearchEngineCatalog, SearchEngineEntry};
use crate::shortcuts::{
    ShortcutAction, ShortcutBindings, format_shortcut_display, parse_browser_shortcut,
    split_shortcut_list,
};
use crate::storage::write_atomic;
use crate::tabs::IdleUnloadTimeout;
use crate::url::SearchEngine;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolbarItem {
    TabStrip,
    Back,
    Forward,
    Reload,
    AddressBar,
    History,
    Downloads,
    Menu,
    Spacer,
}

impl ToolbarItem {
    pub const ALL_ITEMS: [Self; 9] = [
        Self::TabStrip,
        Self::Back,
        Self::Forward,
        Self::Reload,
        Self::AddressBar,
        Self::History,
        Self::Downloads,
        Self::Menu,
        Self::Spacer,
    ];

    pub const DEFAULT_TAB_BAR_ORDER: [Self; 1] = [Self::TabStrip];

    pub const DEFAULT_ORDER: [Self; 7] = [
        Self::Back,
        Self::Forward,
        Self::Reload,
        Self::AddressBar,
        Self::Downloads,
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
            Self::Downloads => "downloads",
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
            "downloads" | "download" => Some(Self::Downloads),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TabAudioIconPosition {
    #[default]
    LeftOfCloseButton,
    RightOfSiteIcon,
}

impl TabAudioIconPosition {
    pub const ALL: [Self; 2] = [Self::LeftOfCloseButton, Self::RightOfSiteIcon];

    pub const fn config_key(self) -> &'static str {
        match self {
            Self::LeftOfCloseButton => "left_of_close",
            Self::RightOfSiteIcon => "right_of_icon",
        }
    }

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

    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Bars => "bars",
            Self::VerticalDots => "vertical_dots",
            Self::HorizontalDots => "horizontal_dots",
            Self::Logo => "logo",
        }
    }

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub language: Language,
    pub search_engines: SearchEngineCatalog,
    pub address_bar_history_suggestions: bool,
    pub address_bar_inline_autocomplete: bool,
    pub address_bar_search_suggestions: bool,
    pub address_bar_search_suggestions_in_anonymous: bool,
    pub animations: bool,
    pub system_window_frame: bool,
    pub auto_hide_tabs: bool,
    pub restore_previous_tabs: bool,
    pub unload_background_tabs_on_startup: bool,
    pub defer_background_tab_media: bool,
    pub history_retention: HistoryRetention,
    pub auto_load_unloaded_tabs: bool,
    pub idle_unload_timeout: IdleUnloadTimeout,
    pub alt_click_toggle_tab_load: bool,
    pub middle_click_close_tab: bool,
    pub tab_drag_reorder: bool,
    pub tab_bar_wheel_scroll: bool,
    pub hide_back_when_empty: bool,
    pub hide_forward_when_empty: bool,
    pub hide_downloads_when_empty: bool,
    pub downloads_dir: Option<std::path::PathBuf>,
    pub ask_where_to_save_downloads: bool,
    pub tab_bar_items: Vec<ToolbarItem>,
    pub url_bar_items: Vec<ToolbarItem>,
    pub tab_bar_above_url_bar: bool,
    pub window_controls_side: WindowControlsSide,
    pub tab_min_width: TabMinWidth,
    pub tab_max_width_px: u16,
    pub tab_audio_icon_position: TabAudioIconPosition,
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
            address_bar_history_suggestions: true,
            address_bar_inline_autocomplete: true,
            address_bar_search_suggestions: true,
            address_bar_search_suggestions_in_anonymous: false,
            animations: true,
            system_window_frame: false,
            auto_hide_tabs: false,
            restore_previous_tabs: true,
            unload_background_tabs_on_startup: false,
            defer_background_tab_media: true,
            history_retention: HistoryRetention::default(),
            auto_load_unloaded_tabs: true,
            idle_unload_timeout: IdleUnloadTimeout::default(),
            alt_click_toggle_tab_load: true,
            middle_click_close_tab: true,
            tab_drag_reorder: true,
            tab_bar_wheel_scroll: true,
            hide_back_when_empty: false,
            hide_forward_when_empty: false,
            hide_downloads_when_empty: true,
            downloads_dir: None,
            ask_where_to_save_downloads: true,
            tab_bar_items: ToolbarItem::default_tab_bar_order(),
            url_bar_items: ToolbarItem::default_order(),
            tab_bar_above_url_bar: true,
            window_controls_side: WindowControlsSide::default(),
            tab_min_width: TabMinWidth::default(),
            tab_max_width_px: DEFAULT_TAB_MAX_WIDTH_PX,
            tab_audio_icon_position: TabAudioIconPosition::default(),
            menu_button_icon: MenuButtonIcon::default(),
            menu_button_logo_color: false,
            menu_button_logo_chevron: true,
            link_clicks: crate::LinkClickBindings::default(),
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
        write_atomic(path, self.serialize(), "settings.cfg.tmp")
    }

    /// Returns `true` when any setting that only takes effect on launch differs from `startup`.
    pub fn requires_restart_vs(&self, startup: &Self) -> bool {
        self.system_window_frame != startup.system_window_frame
    }

    pub fn parse(content: &str) -> Self {
        let mut settings = Self::default();
        let mut explicit_link_opens: Vec<(crate::LinkOpenAction, Vec<crate::LinkClickGesture>)> =
            Vec::new();
        let mut legacy_link_gestures: Vec<(
            crate::LinkClickGesture,
            Option<crate::LinkOpenAction>,
        )> = Vec::new();
        let mut explicit_shortcuts: Vec<(ShortcutAction, Vec<String>)> = Vec::new();
        let mut raw_default_search_engine: Option<String> = None;
        let mut explicit_search_items: Vec<SearchEngineEntry> = Vec::new();
        let mut saw_tab_bar_items = false;
        let mut saw_url_bar_items = false;
        let mut saw_hide_downloads_when_empty = false;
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
                } else if key == "search_engine" {
                    if !value.is_empty() {
                        raw_default_search_engine = Some(value.to_string());
                    }
                } else if key == "search_engine.item" {
                    if let Some(entry) = SearchEngineCatalog::parse_item_line(value) {
                        explicit_search_items.push(entry);
                    }
                } else if key == "address_bar_history_suggestions"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.address_bar_history_suggestions = parsed;
                } else if key == "address_bar_inline_autocomplete"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.address_bar_inline_autocomplete = parsed;
                } else if key == "address_bar_search_suggestions"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.address_bar_search_suggestions = parsed;
                } else if key == "address_bar_search_suggestions_in_anonymous"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.address_bar_search_suggestions_in_anonymous = parsed;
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
                } else if key == "unload_background_tabs_on_startup"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.unload_background_tabs_on_startup = parsed;
                } else if key == "defer_background_tab_media"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.defer_background_tab_media = parsed;
                } else if key == "history_retention"
                    && let Some(parsed) = HistoryRetention::parse_config_key(value)
                {
                    settings.history_retention = parsed;
                } else if key == "auto_load_unloaded_tabs"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.auto_load_unloaded_tabs = parsed;
                } else if key == "idle_unload_timeout"
                    && let Some(parsed) = IdleUnloadTimeout::parse_config_key(value)
                {
                    settings.idle_unload_timeout = parsed;
                } else if key == "alt_click_toggle_tab_load"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.alt_click_toggle_tab_load = parsed;
                } else if key == "middle_click_close_tab"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.middle_click_close_tab = parsed;
                } else if key == "tab_drag_reorder"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.tab_drag_reorder = parsed;
                } else if key == "tab_bar_wheel_scroll"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.tab_bar_wheel_scroll = parsed;
                } else if key == "hide_back_when_empty"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.hide_back_when_empty = parsed;
                } else if key == "hide_forward_when_empty"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.hide_forward_when_empty = parsed;
                } else if key == "hide_downloads_when_empty"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.hide_downloads_when_empty = parsed;
                    saw_hide_downloads_when_empty = true;
                } else if key == "downloads_dir" {
                    let trimmed = value.trim();
                    settings.downloads_dir = if trimmed.is_empty() {
                        None
                    } else {
                        Some(std::path::PathBuf::from(trimmed))
                    };
                } else if key == "ask_where_to_save_downloads"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.ask_where_to_save_downloads = parsed;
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
                    } else if value.eq_ignore_ascii_case("fixed")
                        || value.eq_ignore_ascii_case("max")
                        || value.eq_ignore_ascii_case("no_shrink")
                    {
                        settings.tab_min_width = TabMinWidth::Fixed;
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
                } else if key == "tab_audio_icon_position"
                    && let Some(parsed) = TabAudioIconPosition::parse_config_key(value)
                {
                    settings.tab_audio_icon_position = parsed;
                } else if key == "menu_button_icon"
                    && let Some(parsed) = MenuButtonIcon::parse_config_key(value)
                {
                    settings.menu_button_icon = parsed;
                } else if key == "menu_button_logo_color"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.menu_button_logo_color = parsed;
                } else if key == "menu_button_logo_chevron"
                    && let Ok(parsed) = parse_bool(value)
                {
                    settings.menu_button_logo_chevron = parsed;
                } else if let Some(action_key) = key.strip_prefix("link_open.")
                    && let Some(action) = crate::LinkOpenAction::parse_config_key(action_key)
                {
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
                    if let Some((_, existing)) =
                        explicit_link_opens.iter_mut().find(|(a, _)| *a == action)
                    {
                        *existing = parsed_list;
                    } else {
                        explicit_link_opens.push((action, parsed_list));
                    }
                } else if let Some(gesture) = crate::LinkClickGesture::parse_config_key(key)
                    && let Some(opt_action) =
                        crate::LinkOpenAction::parse_optional_config_key(value)
                {
                    legacy_link_gestures.push((gesture, opt_action));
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
            const LEGACY_DEFAULT_URL_BAR: [ToolbarItem; 6] = [
                ToolbarItem::Back,
                ToolbarItem::Forward,
                ToolbarItem::Reload,
                ToolbarItem::AddressBar,
                ToolbarItem::Menu,
                ToolbarItem::Spacer,
            ];
            if !saw_hide_downloads_when_empty
                && settings.url_bar_items == LEGACY_DEFAULT_URL_BAR
                && !settings.tab_bar_items.contains(&ToolbarItem::Downloads)
            {
                settings.url_bar_items = ToolbarItem::default_order();
            }
            ToolbarItem::reconcile_panels(&mut settings.tab_bar_items, &mut settings.url_bar_items);
        }
        if let TabMinWidth::Px(min_px) = settings.tab_min_width
            && settings.tab_max_width_px < min_px
        {
            settings.tab_max_width_px = min_px;
        }
        if !explicit_link_opens.is_empty() {
            settings.link_clicks =
                crate::LinkClickBindings::from_explicit_overrides(&explicit_link_opens);
        } else if !legacy_link_gestures.is_empty() {
            for (gesture, opt_action) in legacy_link_gestures {
                settings.link_clicks.set_action(gesture, opt_action);
            }
        }
        if !explicit_shortcuts.is_empty() {
            settings.shortcuts = ShortcutBindings::from_explicit_overrides(&explicit_shortcuts);
        }
        if !explicit_search_items.is_empty() {
            settings.search_engines = SearchEngineCatalog::from_serialized_items(
                explicit_search_items,
                raw_default_search_engine.as_deref(),
            );
        } else if let Some(ref raw_key) = raw_default_search_engine
            && let Some(preset) = SearchEngine::parse_config_key(raw_key)
        {
            settings.search_engines = SearchEngineCatalog::with_builtin_default(preset);
        }
        settings
    }

    pub fn serialize(&self) -> String {
        let min_str = match self.tab_min_width {
            TabMinWidth::Auto => "auto".to_string(),
            TabMinWidth::Fixed => "fixed".to_string(),
            TabMinWidth::Px(px) => px.to_string(),
        };
        let downloads_dir_str = self
            .downloads_dir
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut out = format!(
            "language = {}\nsearch_engine = {}\naddress_bar_history_suggestions = {}\naddress_bar_inline_autocomplete = {}\naddress_bar_search_suggestions = {}\naddress_bar_search_suggestions_in_anonymous = {}\nanimations = {}\nsystem_window_frame = {}\nauto_hide_tabs = {}\nrestore_previous_tabs = {}\nunload_background_tabs_on_startup = {}\ndefer_background_tab_media = {}\nhistory_retention = {}\nauto_load_unloaded_tabs = {}\nidle_unload_timeout = {}\nalt_click_toggle_tab_load = {}\nmiddle_click_close_tab = {}\ntab_drag_reorder = {}\ntab_bar_wheel_scroll = {}\nhide_back_when_empty = {}\nhide_forward_when_empty = {}\nhide_downloads_when_empty = {}\ndownloads_dir = {}\nask_where_to_save_downloads = {}\ntab_bar_items = {}\nurl_bar_items = {}\ntab_bar_above_url_bar = {}\nwindow_controls_side = {}\ntab_min_width = {}\ntab_max_width = {}\ntab_audio_icon_position = {}\nmenu_button_icon = {}\nmenu_button_logo_color = {}\nmenu_button_logo_chevron = {}\n",
            self.language.code(),
            self.search_engines.default_id(),
            self.address_bar_history_suggestions,
            self.address_bar_inline_autocomplete,
            self.address_bar_search_suggestions,
            self.address_bar_search_suggestions_in_anonymous,
            self.animations,
            self.system_window_frame,
            self.auto_hide_tabs,
            self.restore_previous_tabs,
            self.unload_background_tabs_on_startup,
            self.defer_background_tab_media,
            self.history_retention.config_key(),
            self.auto_load_unloaded_tabs,
            self.idle_unload_timeout.config_key(),
            self.alt_click_toggle_tab_load,
            self.middle_click_close_tab,
            self.tab_drag_reorder,
            self.tab_bar_wheel_scroll,
            self.hide_back_when_empty,
            self.hide_forward_when_empty,
            self.hide_downloads_when_empty,
            downloads_dir_str,
            self.ask_where_to_save_downloads,
            ToolbarItem::format_order(&self.tab_bar_items),
            ToolbarItem::format_order(&self.url_bar_items),
            self.tab_bar_above_url_bar,
            self.window_controls_side.config_key(),
            min_str,
            self.tab_max_width_px,
            self.tab_audio_icon_position.config_key(),
            self.menu_button_icon.config_key(),
            self.menu_button_logo_color,
            self.menu_button_logo_chevron,
        );
        use std::fmt::Write as _;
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
        AppSettings, HistoryRetention, MenuButtonIcon, ShortcutAction, TabAudioIconPosition,
        TabMinWidth, ToolbarItem, WindowControlsSide,
    };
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
        assert!(settings.animations);
        assert!(!settings.system_window_frame);
        assert!(!settings.auto_hide_tabs);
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
    fn round_trips_settings_text() {
        let en_enabled = AppSettings {
            language: Language::English,
            search_engines: super::SearchEngineCatalog::with_builtin_default(
                super::SearchEngine::Google,
            ),
            address_bar_history_suggestions: true,
            address_bar_inline_autocomplete: true,
            address_bar_search_suggestions: true,
            address_bar_search_suggestions_in_anonymous: true,
            animations: true,
            system_window_frame: true,
            auto_hide_tabs: true,
            restore_previous_tabs: true,
            unload_background_tabs_on_startup: true,
            defer_background_tab_media: true,
            history_retention: HistoryRetention::Month1,
            auto_load_unloaded_tabs: true,
            idle_unload_timeout: super::IdleUnloadTimeout::Hour1,
            alt_click_toggle_tab_load: true,
            middle_click_close_tab: true,
            tab_drag_reorder: true,
            tab_bar_wheel_scroll: true,
            hide_back_when_empty: true,
            hide_forward_when_empty: false,
            hide_downloads_when_empty: true,
            downloads_dir: None,
            ask_where_to_save_downloads: true,
            tab_bar_items: ToolbarItem::default_tab_bar_order(),
            url_bar_items: ToolbarItem::default_order(),
            tab_bar_above_url_bar: true,
            window_controls_side: WindowControlsSide::Right,
            tab_min_width: TabMinWidth::Auto,
            tab_max_width_px: 280,
            tab_audio_icon_position: TabAudioIconPosition::LeftOfCloseButton,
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
        assert!(en_text.contains("tab_min_width = auto\n"));
        assert!(en_text.contains("hide_back_when_empty = true\n"));
        assert!(en_text.contains("hide_forward_when_empty = false\n"));
        assert_eq!(AppSettings::parse(&en_text), en_enabled);

        let ru_disabled = AppSettings {
            language: Language::Russian,
            search_engines: super::SearchEngineCatalog::with_builtin_default(
                super::SearchEngine::Yandex,
            ),
            address_bar_history_suggestions: false,
            address_bar_inline_autocomplete: false,
            address_bar_search_suggestions: false,
            address_bar_search_suggestions_in_anonymous: false,
            animations: false,
            system_window_frame: false,
            auto_hide_tabs: false,
            restore_previous_tabs: false,
            unload_background_tabs_on_startup: false,
            defer_background_tab_media: false,
            history_retention: HistoryRetention::Never,
            auto_load_unloaded_tabs: false,
            idle_unload_timeout: super::IdleUnloadTimeout::Never,
            alt_click_toggle_tab_load: false,
            middle_click_close_tab: false,
            tab_drag_reorder: false,
            tab_bar_wheel_scroll: false,
            hide_back_when_empty: false,
            hide_forward_when_empty: true,
            hide_downloads_when_empty: false,
            downloads_dir: Some(std::path::PathBuf::from("D:\\Downloads")),
            ask_where_to_save_downloads: false,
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
            tab_audio_icon_position: TabAudioIconPosition::RightOfSiteIcon,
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
    fn shortcut_bindings_support_multi_keys_conflict_guard_steal_reset_and_comma_serialization() {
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
        assert_eq!(
            bindings.shortcuts_for(ShortcutAction::CloseTab),
            [] as [String; 0]
        );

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
        assert!(
            text.contains("shortcut.reload_tab_ignore_cache = Ctrl+Shift+R | Ctrl+F5\n"),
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
    fn shortcut_actions_group_cleanly_into_tabs_pages_navigation_and_window() {
        use crate::i18n::Language;
        use crate::shortcuts::{ShortcutAction, ShortcutGroup};

        let tabs: Vec<ShortcutAction> = ShortcutAction::ALL
            .iter()
            .copied()
            .filter(|a| a.group() == ShortcutGroup::Tabs)
            .collect();
        assert_eq!(
            tabs,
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

        let pages: Vec<ShortcutAction> = ShortcutAction::ALL
            .iter()
            .copied()
            .filter(|a| a.group() == ShortcutGroup::Pages)
            .collect();
        assert_eq!(
            pages,
            vec![
                ShortcutAction::ReloadTab,
                ShortcutAction::ReloadTabIgnoreCache,
                ShortcutAction::FindInPage,
                ShortcutAction::ZoomIn,
                ShortcutAction::ZoomOut,
                ShortcutAction::ResetZoom,
            ]
        );

        let nav: Vec<ShortcutAction> = ShortcutAction::ALL
            .iter()
            .copied()
            .filter(|a| a.group() == ShortcutGroup::Navigation)
            .collect();
        assert_eq!(
            nav,
            vec![
                ShortcutAction::GoBack,
                ShortcutAction::GoForward,
                ShortcutAction::FocusAddressBar,
                ShortcutAction::DeleteAddressSuggestion,
                ShortcutAction::OpenHistory,
                ShortcutAction::OpenDownloads,
                ShortcutAction::OpenSettings,
            ]
        );

        let win: Vec<ShortcutAction> = ShortcutAction::ALL
            .iter()
            .copied()
            .filter(|a| a.group() == ShortcutGroup::Window)
            .collect();
        assert_eq!(
            win,
            vec![
                ShortcutAction::ToggleFullscreen,
                ShortcutAction::NewWindow,
                ShortcutAction::NewAnonymousWindow,
                ShortcutAction::CloseWindow,
                ShortcutAction::RestartApp,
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
        assert_eq!(cleared.tab_bar_items, []);
        assert_eq!(cleared.url_bar_items, []);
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
}
