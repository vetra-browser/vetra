use gpui::{App, MouseDownEvent, RenderImage, ScrollHandle, ShapedLine, Window};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vetra_core::{
    CloseTabActivation, FindBarPosition, HistoryRetention, IdleUnloadTimeout, Language,
    LinkClickBindings, LinkClickGesture, LinkOpenAction, PermissionDecision, SearchEngineCatalog,
    ShortcutAction, ShortcutBindings, SitePermission, SitePermissionGroup, SitePermissions,
    TabAudioIconPosition, UrlDisplaySettings, UrlPart, UrlPartDisplayMode,
};

use super::super::{
    ClearAllSitePermissionsHandler, ClosingSiteCardSnapshot, DismissSiteSelectHandler,
    HistoryRetentionSelectHandler, RemoveSitePermissionsHandler, ResetDefaultPermissionsHandler,
    SelectDismissHandler, SetDefaultPermissionHandler, SetDefaultZoomHandler,
    SetSitePermissionHandler, SetSiteZoomHandler, SiteAddInputView,
    ToggleDefaultGroupExpandedHandler, ToggleSiteExpandedHandler, ToggleSiteSelectHandler,
};
use crate::widgets::{
    ClickHandler, IconGlyph, LinkClickDisposition, SelectState, SmoothScrollHandle,
    TextInputMouseDownHandler, UiPalette,
};

pub use vetra_core::SettingsSection;

pub const SETTINGS_SIDEBAR_WIDTH_PX: f32 = 236.0;
pub const SETTINGS_CONTENT_MAX_WIDTH_PX: f32 = 760.0;

pub(super) const fn settings_section_icon(section: SettingsSection) -> IconGlyph {
    match section {
        SettingsSection::General => IconGlyph::SlidersHorizontal,
        SettingsSection::Search => IconGlyph::Search,
        SettingsSection::AddressBar => IconGlyph::Globe,
        SettingsSection::TabsAndPanels => IconGlyph::PanelTop,
        SettingsSection::Sites => IconGlyph::Shield,
        SettingsSection::Shortcuts => IconGlyph::Keyboard,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchEngineEditorField {
    Name,
    Keyword,
    Url,
}

pub type SelectSettingsSectionHandler =
    Rc<dyn Fn(&(SettingsSection, LinkClickDisposition), &mut Window, &mut App)>;
pub type LanguageSelectHandler = Rc<dyn Fn(&Language, &mut Window, &mut App)>;
pub type FindBarPositionSelectHandler = Rc<dyn Fn(&FindBarPosition, &mut Window, &mut App)>;
pub type SearchEngineIdHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type SearchEngineFieldMouseDownHandler =
    Rc<dyn Fn(&(SearchEngineEditorField, MouseDownEvent), &mut Window, &mut App)>;
pub type SearchEngineFieldClearHandler =
    Rc<dyn Fn(&SearchEngineEditorField, &mut Window, &mut App)>;
pub type IdleUnloadTimeoutSelectHandler = Rc<dyn Fn(&IdleUnloadTimeout, &mut Window, &mut App)>;
pub type CloseTabActivationSelectHandler = Rc<dyn Fn(&CloseTabActivation, &mut Window, &mut App)>;
pub type UrlPartToggleHandler = Rc<dyn Fn(&UrlPart, &mut Window, &mut App)>;
pub type UrlPartModeSelectHandler =
    Rc<dyn Fn(&(UrlPart, UrlPartDisplayMode), &mut Window, &mut App)>;
pub type ToggleLinkClickPickerHandler =
    Rc<dyn Fn(&(LinkOpenAction, Option<usize>), &mut Window, &mut App)>;
pub type LinkClickPickerDismissHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type SelectLinkClickGestureHandler =
    Rc<dyn Fn(&(LinkOpenAction, Option<usize>, LinkClickGesture), &mut Window, &mut App)>;
pub type RemoveLinkClickGestureHandler =
    Rc<dyn Fn(&(LinkOpenAction, usize), &mut Window, &mut App)>;
pub type ResetLinkClickActionHandler = Rc<dyn Fn(&LinkOpenAction, &mut Window, &mut App)>;

pub const fn find_bar_position_label(
    position: FindBarPosition,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match position {
        FindBarPosition::TopLeft => s.find_bar_position_top_left,
        FindBarPosition::TopCenter => s.find_bar_position_top_center,
        FindBarPosition::TopRight => s.find_bar_position_top_right,
    }
}

pub const fn tab_audio_icon_position_label(
    position: TabAudioIconPosition,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match position {
        TabAudioIconPosition::LeftOfCloseButton => s.tab_audio_icon_left_of_close,
        TabAudioIconPosition::RightOfSiteIcon => s.tab_audio_icon_right_of_site_icon,
    }
}

pub const fn idle_unload_timeout_label(
    timeout: IdleUnloadTimeout,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match timeout {
        IdleUnloadTimeout::Never => s.idle_unload_never,
        IdleUnloadTimeout::Minutes10 => s.idle_unload_10m,
        IdleUnloadTimeout::Minutes30 => s.idle_unload_30m,
        IdleUnloadTimeout::Hour1 => s.idle_unload_1h,
        IdleUnloadTimeout::Hours3 => s.idle_unload_3h,
        IdleUnloadTimeout::Hours6 => s.idle_unload_6h,
        IdleUnloadTimeout::Hours12 => s.idle_unload_12h,
    }
}

pub const fn close_tab_activation_label(
    mode: CloseTabActivation,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match mode {
        CloseTabActivation::Right => s.close_tab_activation_right,
        CloseTabActivation::Left => s.close_tab_activation_left,
        CloseTabActivation::RecentlyUsed => s.close_tab_activation_recently_used,
    }
}

#[must_use]
pub const fn url_part_mode_label(mode: UrlPartDisplayMode, language: Language) -> &'static str {
    let s = language.strings();
    match mode {
        UrlPartDisplayMode::Show => s.settings_url_part_mode_show,
        UrlPartDisplayMode::Dim => s.settings_url_part_mode_dim,
        UrlPartDisplayMode::Hide => s.settings_url_part_mode_hide,
    }
}

#[must_use]
pub const fn url_part_mode_label_for(
    part: UrlPart,
    mode: UrlPartDisplayMode,
    language: Language,
) -> &'static str {
    if matches!((part, mode), (UrlPart::Scheme, UrlPartDisplayMode::Hide)) {
        return language.strings().settings_url_part_scheme_mode_hide;
    }
    url_part_mode_label(mode, language)
}

#[must_use]
pub const fn url_part_example(part: UrlPart) -> &'static str {
    match part {
        UrlPart::Scheme => "https://",
        UrlPart::Www => "www.",
        UrlPart::Port => ":8080",
        UrlPart::Path => "/docs/page",
        UrlPart::Query => "?a=1",
        UrlPart::Fragment => "#section",
    }
}

#[must_use]
pub const fn url_part_label(part: UrlPart, language: Language) -> &'static str {
    let s = language.strings();
    match part {
        UrlPart::Scheme => s.settings_url_part_scheme_title,
        UrlPart::Www => s.settings_url_part_www_title,
        UrlPart::Port => s.settings_url_part_port_title,
        UrlPart::Path => s.settings_url_part_path_title,
        UrlPart::Query => s.settings_url_part_query_title,
        UrlPart::Fragment => s.settings_url_part_fragment_title,
    }
}

#[must_use]
pub fn url_part_select_id(part: UrlPart) -> &'static str {
    match part {
        UrlPart::Scheme => "setting-url-part-scheme-select",
        UrlPart::Www => "setting-url-part-www-select",
        UrlPart::Port => "setting-url-part-port-select",
        UrlPart::Path => "setting-url-part-path-select",
        UrlPart::Query => "setting-url-part-query-select",
        UrlPart::Fragment => "setting-url-part-fragment-select",
    }
}
pub type StartShortcutRecordHandler =
    Rc<dyn Fn(&(ShortcutAction, Option<usize>), &mut Window, &mut App)>;
pub type RemoveShortcutHandler = Rc<dyn Fn(&(ShortcutAction, usize), &mut Window, &mut App)>;
pub type ResetShortcutActionHandler = Rc<dyn Fn(&ShortcutAction, &mut Window, &mut App)>;
pub(super) type WindowActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingShortcutOp {
    Assign {
        replace_index: Option<usize>,
        shortcut: String,
    },
    ResetAction {
        conflicting_shortcut: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ShortcutEditState {
    #[default]
    Idle,
    Recording {
        action: ShortcutAction,
        replace_index: Option<usize>,
    },
    Conflict {
        action: ShortcutAction,
        conflicting_action: ShortcutAction,
        pending: PendingShortcutOp,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingLinkClickOp {
    Assign {
        replace_index: Option<usize>,
        gesture: LinkClickGesture,
    },
    ResetAction {
        conflicting_gesture: LinkClickGesture,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LinkClickEditState {
    #[default]
    Idle,
    Selecting {
        action: LinkOpenAction,
        replace_index: Option<usize>,
    },
    Conflict {
        action: LinkOpenAction,
        conflicting_action: LinkOpenAction,
        pending: PendingLinkClickOp,
    },
}

#[derive(Clone)]
pub struct SearchEngineFieldView {
    pub value: String,
    pub focused: bool,
    pub cursor: usize,
    pub selection: Range<usize>,
    pub caret_active_at: Instant,
    pub text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub text_origin_x: Rc<RefCell<f32>>,
}

impl SearchEngineFieldView {
    #[cfg(test)]
    pub fn empty(now: Instant) -> Self {
        Self {
            value: String::new(),
            focused: false,
            cursor: 0,
            selection: 0..0,
            caret_active_at: now,
            text_line: Rc::new(RefCell::new(None)),
            text_origin_x: Rc::new(RefCell::new(0.0)),
        }
    }
}

#[derive(Clone)]
pub struct SearchEngineItemView {
    pub id: String,
    pub title: String,
    pub keyword: String,
    pub favicon: Option<Arc<RenderImage>>,
    pub favicon_opacity: f32,
    pub transition_phase: Option<f32>,
    pub is_closing_ghost: bool,
}

#[derive(Clone)]
pub struct SearchEngineEditorView {
    pub inspected_id: String,
    pub is_adding: bool,
    pub is_dirty: bool,
    pub submit_attempted: bool,
    pub preview_favicon: Option<Arc<RenderImage>>,
    pub preview_favicon_opacity: f32,
    pub name: SearchEngineFieldView,
    pub keyword: SearchEngineFieldView,
    pub url: SearchEngineFieldView,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat settings page state and toggle flags"
)]
pub struct SettingsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub active_section: SettingsSection,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub language_select_open: bool,
    pub find_bar_position: FindBarPosition,
    pub find_bar_position_select_open: bool,
    pub find_in_page_toggle_on_shortcut: bool,
    pub history_retention_select_open: bool,
    pub idle_unload_select_open: bool,
    pub close_tab_activation_select_open: bool,
    pub search_engines: SearchEngineCatalog,
    pub search_engine_list_scroll: ScrollHandle,
    pub search_engine_list_smooth_scroll: SmoothScrollHandle,
    pub search_engine_items: Vec<SearchEngineItemView>,
    pub search_engine_editor: SearchEngineEditorView,
    pub address_bar_history_suggestions: bool,
    pub address_bar_bookmark_suggestions: bool,
    pub address_bar_inline_autocomplete: bool,
    pub address_bar_search_suggestions: bool,
    pub address_bar_search_suggestions_in_anonymous: bool,
    pub url_display: UrlDisplaySettings,
    pub open_url_part_select: Option<UrlPart>,
    pub animations: bool,
    pub system_window_frame: bool,
    pub restore_previous_tabs: bool,
    pub unload_background_tabs_on_startup: bool,
    pub defer_background_tab_media: bool,
    pub history_retention: HistoryRetention,
    pub downloads_dir_display: String,
    pub downloads_dir_is_custom: bool,
    pub ask_where_to_save_downloads: bool,
    pub auto_load_unloaded_tabs: bool,
    pub idle_unload_timeout: IdleUnloadTimeout,
    pub prefer_related_tab_on_close: bool,
    pub close_tab_activation: CloseTabActivation,
    pub alt_click_toggle_tab_load: bool,
    pub middle_click_close_tab: bool,
    pub tab_drag_reorder: bool,
    pub tab_bar_wheel_scroll: bool,
    pub link_clicks: LinkClickBindings,
    pub link_click_edit: LinkClickEditState,
    pub shortcuts: ShortcutBindings,
    pub shortcut_edit: ShortcutEditState,
    pub numbered_shortcuts_expanded: bool,
    pub restart_required: bool,
    pub settings_path: String,
    pub search_query: String,
    pub search_focused: bool,
    pub search_cursor: usize,
    pub search_selection: Range<usize>,
    pub search_caret_active_at: Instant,
    pub search_text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub search_text_origin_x: Rc<RefCell<f32>>,
    pub is_anonymous: bool,
    pub site_permissions: SitePermissions,
    pub site_favicons: HashMap<String, Arc<RenderImage>>,
    pub site_add_input: SiteAddInputView,
    pub added_empty_sites: Vec<String>,
    pub expanded_site_origins: HashSet<String>,
    pub expanded_default_groups: HashSet<SitePermissionGroup>,
    pub entering_site_origins: HashSet<String>,
    pub closing_sites: HashMap<String, ClosingSiteCardSnapshot>,
    pub settled_closed_sites: Rc<RefCell<Vec<String>>>,
    pub entering_site_perms: HashSet<(String, SitePermission)>,
    pub closing_site_perms: HashMap<(String, SitePermission), PermissionDecision>,
    pub settled_closed_site_perms: Rc<RefCell<Vec<(String, SitePermission)>>>,
    pub entering_site_zoom: HashSet<String>,
    pub closing_site_zoom: HashMap<String, u16>,
    pub settled_closed_site_zoom: Rc<RefCell<Vec<String>>>,
    pub select_state: SelectState,
}

pub struct SettingsPageActions {
    pub select_section: SelectSettingsSectionHandler,
    pub search_mouse_down: TextInputMouseDownHandler,
    pub clear_search: ClickHandler,
    pub toggle_language_select: ClickHandler,
    pub dismiss_language_select: SelectDismissHandler,
    pub select_language: LanguageSelectHandler,
    pub inspect_search_engine: SearchEngineIdHandler,
    pub set_default_search_engine: SearchEngineIdHandler,
    pub start_add_search_engine: ClickHandler,
    pub restore_default_search_engines: ClickHandler,
    pub search_engine_field_mouse_down: SearchEngineFieldMouseDownHandler,
    pub clear_search_engine_field: SearchEngineFieldClearHandler,
    pub delete_search_engine: ClickHandler,
    pub cancel_search_engine_edit: ClickHandler,
    pub save_search_engine_edit: ClickHandler,
    pub toggle_find_bar_position_select: ClickHandler,
    pub dismiss_find_bar_position_select: SelectDismissHandler,
    pub select_find_bar_position: FindBarPositionSelectHandler,
    pub toggle_find_in_page_toggle_on_shortcut: ClickHandler,
    pub reset_find_in_page: ClickHandler,
    pub toggle_address_bar_history_suggestions: ClickHandler,
    pub toggle_address_bar_bookmark_suggestions: ClickHandler,
    pub toggle_address_bar_inline_autocomplete: ClickHandler,
    pub toggle_address_bar_search_suggestions: ClickHandler,
    pub toggle_address_bar_search_suggestions_anonymous: ClickHandler,
    pub toggle_url_part_select: UrlPartToggleHandler,
    pub dismiss_url_part_select: SelectDismissHandler,
    pub select_url_part_mode: UrlPartModeSelectHandler,
    pub reset_url_parts: ClickHandler,
    pub toggle_animations: ClickHandler,
    pub toggle_system_window_frame: ClickHandler,
    pub toggle_restore_tabs: ClickHandler,
    pub toggle_unload_bg_tabs_on_startup: ClickHandler,
    pub reset_tabs_startup: ClickHandler,
    pub toggle_defer_bg_tab_media: ClickHandler,
    pub reset_tabs_background: ClickHandler,
    pub toggle_history_retention_select: ClickHandler,
    pub dismiss_history_retention_select: SelectDismissHandler,
    pub select_history_retention: HistoryRetentionSelectHandler,
    pub choose_downloads_dir: ClickHandler,
    pub reset_downloads_dir: ClickHandler,
    pub toggle_ask_where_to_save_downloads: ClickHandler,
    pub toggle_auto_load_unloaded: ClickHandler,
    pub toggle_idle_unload_select: ClickHandler,
    pub dismiss_idle_unload_select: SelectDismissHandler,
    pub select_idle_unload_timeout: IdleUnloadTimeoutSelectHandler,
    pub toggle_prefer_related_tab_on_close: ClickHandler,
    pub toggle_close_tab_activation_select: ClickHandler,
    pub dismiss_close_tab_activation_select: SelectDismissHandler,
    pub select_close_tab_activation: CloseTabActivationSelectHandler,
    pub reset_tabs_closing: ClickHandler,
    pub toggle_alt_click_toggle_tab_load: ClickHandler,
    pub toggle_middle_click_close_tab: ClickHandler,
    pub toggle_tab_drag_reorder: ClickHandler,
    pub toggle_tab_bar_wheel_scroll: ClickHandler,
    pub toggle_link_click_picker: ToggleLinkClickPickerHandler,
    pub dismiss_link_click_picker: LinkClickPickerDismissHandler,
    pub select_link_click_gesture: SelectLinkClickGestureHandler,
    pub remove_link_click_gesture: RemoveLinkClickGestureHandler,
    pub reset_link_click_action: ResetLinkClickActionHandler,
    pub confirm_link_click_conflict: ClickHandler,
    pub cancel_link_click_edit: ClickHandler,
    pub start_record_shortcut: StartShortcutRecordHandler,
    pub remove_shortcut: RemoveShortcutHandler,
    pub reset_shortcut_action: ResetShortcutActionHandler,
    pub reset_all_shortcuts: ClickHandler,
    pub confirm_shortcut_conflict: ClickHandler,
    pub cancel_shortcut_edit: ClickHandler,
    pub toggle_numbered_shortcuts: ClickHandler,
    pub restart_app: ClickHandler,
    pub open_settings_file: ClickHandler,
    pub toggle_site_select: ToggleSiteSelectHandler,
    pub dismiss_site_select: DismissSiteSelectHandler,
    pub set_site_permission: SetSitePermissionHandler,
    pub set_site_zoom: SetSiteZoomHandler,
    pub remove_site_permissions: RemoveSitePermissionsHandler,
    pub request_clear_all_site_permissions: ClearAllSitePermissionsHandler,
    pub set_default_permission: SetDefaultPermissionHandler,
    pub set_default_zoom: SetDefaultZoomHandler,
    pub reset_default_permissions: ResetDefaultPermissionsHandler,
    pub toggle_add_site_form: ClickHandler,
    pub add_site_mouse_down: TextInputMouseDownHandler,
    pub clear_add_site: ClickHandler,
    pub submit_add_site: ClickHandler,
    pub toggle_site_expanded: ToggleSiteExpandedHandler,
    pub toggle_default_group_expanded: ToggleDefaultGroupExpandedHandler,
}
