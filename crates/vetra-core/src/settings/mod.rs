mod parser;
#[cfg(test)]
mod tests;
mod types;

pub use types::{
    BookmarksBarDisplayMode, ChromePanelConfig, CloseTabActivation, DEFAULT_TAB_MAX_WIDTH_PX,
    DEFAULT_TAB_MIN_WIDTH_PX, FindBarPosition, MAX_PANELS_PER_EDGE, MenuButtonIcon, PanelEdge,
    SIDE_PANEL_DEFAULT_WIDTH_PX, SIDE_PANEL_MAX_WIDTH_PX, SIDE_PANEL_MIN_WIDTH_PX,
    TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX, TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX,
    TabAudioIconPosition, TabMinWidth, ToolbarItem, WindowControlsSide,
};

use crate::bookmarks::BookmarkId;
use crate::history::HistoryRetention;
use crate::i18n::Language;
use crate::search_engines::SearchEngineCatalog;
use crate::shortcuts::{ShortcutAction, ShortcutBindings, format_shortcut_display};
use crate::storage::write_atomic;
use crate::tabs::IdleUnloadTimeout;
use crate::url::UrlDisplaySettings;
use parser::AppSettingsParser;
use serde::{Deserialize, Serialize};
use std::path::Path;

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
    pub address_bar_bookmark_suggestions: bool,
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
    pub pinned_extensions: Vec<String>,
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
            address_bar_bookmark_suggestions: true,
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
            pinned_extensions: Vec::new(),
            link_clicks: crate::LinkClickBindings::default(),
            shortcuts: ShortcutBindings::default(),
        }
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
            "language = {}\nsearch_engine = {}\nfind_bar_position = {}\nfind_in_page_toggle_on_shortcut = {}\naddress_bar_history_suggestions = {}\naddress_bar_bookmark_suggestions = {}\naddress_bar_inline_autocomplete = {}\naddress_bar_search_suggestions = {}\naddress_bar_search_suggestions_in_anonymous = {}\nurl_part_scheme = {}\nurl_part_www = {}\nurl_part_port = {}\nurl_part_path = {}\nurl_part_query = {}\nurl_part_fragment = {}\nanimations = {}\nsystem_window_frame = {}\nrestore_previous_tabs = {}\nunload_background_tabs_on_startup = {}\ndefer_background_tab_media = {}\nhistory_retention = {}\nauto_load_unloaded_tabs = {}\nidle_unload_timeout = {}\nprefer_related_tab_on_close = {}\nclose_tab_activation = {}\nalt_click_toggle_tab_load = {}\nmiddle_click_close_tab = {}\ntab_drag_reorder = {}\ntab_bar_wheel_scroll = {}\nhide_back_when_empty = {}\nhide_forward_when_empty = {}\nhide_downloads_when_empty = {}\nbookmarks_bar_visible = {}\nhide_bookmarks_bar_when_empty = {}\nbookmarks_bar_folder_id = {}\nbookmarks_bar_display = {}\ndownloads_dir = {}\nask_where_to_save_downloads = {}\ntab_min_width = {}\ntab_max_width = {}\ntab_audio_icon_position = {}\nvertical_new_tab_show_label = {}\nmenu_button_icon = {}\nmenu_button_logo_color = {}\nmenu_button_logo_chevron = {}\n",
            self.language.code(),
            self.search_engines.default_id(),
            self.find_bar_position.config_key(),
            self.find_in_page_toggle_on_shortcut,
            self.address_bar_history_suggestions,
            self.address_bar_bookmark_suggestions,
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
        self.append_serialized_collections(&mut out);
        out
    }

    fn append_serialized_collections(&self, out: &mut String) {
        use std::fmt::Write as _;
        for (idx, panel) in self.panels.iter().enumerate() {
            let _ = writeln!(out, "panel.{idx} = {}", panel.serialize_line());
        }
        let _ = writeln!(
            out,
            "pinned_extensions = {}",
            crate::serialize_pinned_extensions_csv(&self.pinned_extensions)
        );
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
