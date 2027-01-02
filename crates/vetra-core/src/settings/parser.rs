use super::{
    AppSettings, BookmarksBarDisplayMode, ChromePanelConfig, CloseTabActivation, FindBarPosition,
    MenuButtonIcon, PanelEdge, TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX,
    TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX, TabAudioIconPosition, TabMinWidth, ToolbarItem,
    WindowControlsSide,
};
use crate::bookmarks::BookmarkId;
use crate::history::HistoryRetention;
use crate::i18n::Language;
use crate::search_engines::{SearchEngineCatalog, SearchEngineEntry};
use crate::shortcuts::{
    ShortcutAction, ShortcutBindings, parse_browser_shortcut, split_shortcut_list,
};
use crate::tabs::IdleUnloadTimeout;
use crate::url::{SearchEngine, UrlPartDisplayMode};

#[derive(Default)]
pub(super) struct AppSettingsParser {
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
    saw_pinned_extensions_setting: bool,
}

impl AppSettingsParser {
    pub(super) fn apply_entry(&mut self, key: &str, value: &str) {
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
            "address_bar_bookmark_suggestions" => {
                &mut self.settings.address_bar_bookmark_suggestions
            }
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
            "pinned_extensions" => {
                self.saw_pinned_extensions_setting = true;
                self.settings.pinned_extensions = crate::parse_pinned_extensions_csv(value);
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

    fn migrate_explicit_default_panels(&mut self) {
        const PRE_EXTENSIONS_DEFAULT_URL_BAR: [ToolbarItem; 7] = [
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Reload,
            ToolbarItem::AddressBar,
            ToolbarItem::Downloads,
            ToolbarItem::Menu,
            ToolbarItem::Spacer,
        ];
        if !self.saw_pinned_extensions_setting
            && !self
                .settings
                .panels
                .iter()
                .any(|p| p.items.contains(&ToolbarItem::Extensions))
        {
            for panel in &mut self.settings.panels {
                if panel.id == "url-bar" && panel.items == PRE_EXTENSIONS_DEFAULT_URL_BAR {
                    panel.items = ToolbarItem::default_order();
                    break;
                }
            }
        }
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
            self.migrate_explicit_default_panels();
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

    pub(super) fn finish(mut self) -> AppSettings {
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

fn parse_bool(value: &str) -> Result<bool, ()> {
    if value.eq_ignore_ascii_case("true") || value == "1" {
        Ok(true)
    } else if value.eq_ignore_ascii_case("false") || value == "0" {
        Ok(false)
    } else {
        Err(())
    }
}
