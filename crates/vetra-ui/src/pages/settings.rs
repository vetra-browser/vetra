use gpui::{
    Animation, AnimationExt, App, IntoElement, MouseDownEvent, RenderImage, ScrollHandle,
    ShapedLine, SharedString, Window, div, prelude::*, px,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vetra_core::{
    HistoryRetention, IdleUnloadTimeout, Language, LinkClickBindings, LinkClickGesture,
    LinkOpenAction, PageDialogPosition, PermissionDecision, SearchEngineCatalog, SearchEngineDraft,
    SearchEngineValidationError, ShortcutAction, ShortcutBindings, ShortcutGroup, SitePermission,
    SitePermissionGroup, SitePermissions, TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX,
    TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX, TabAudioIconPosition, TabMinWidth,
    format_shortcut_display,
};

use super::{
    ClearAllSitePermissionsHandler, DismissSiteSelectHandler, HistoryRetentionSelectHandler,
    RemoveSitePermissionsHandler, ResetDefaultPermissionsHandler, SelectDismissHandler,
    SetDefaultPermissionHandler, SetDefaultZoomHandler, SetSitePermissionHandler,
    SetSiteZoomHandler, SettingsSearchMatches, SiteAddInputView, SitesSettingsSectionActions,
    SitesSettingsSectionData, ToggleDefaultGroupExpandedHandler, ToggleSiteExpandedHandler,
    ToggleSiteSelectHandler, collect_settings_search_matches_full, history_retention_label,
    normalize_settings_search_text, render_sites_settings_section,
};
use crate::motion::{PAGE_ENTER_DURATION, lerp_hsla, m3_emphasized_decelerate};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, Button, ButtonSize, CaptionText, ClickHandler,
    DisclosureCard, Divider, FLUENT_SCROLLBAR_THICKNESS_PX, IconButton, IconGlyph,
    LinkClickDisposition, SELECT_DEFAULT_WIDTH_PX, SearchEngineEditorSpec,
    SearchEngineFieldBinding, SearchEngineListCard, SearchEngineListRowSpec, SearchInput,
    SectionHeader, Select, SelectOption, SelectState, SettingRow, SettingToggleRow,
    ShortcutActionRow, ShortcutAppendChipSpec, ShortcutBindingChipSpec, ShortcutConflictBanner,
    ShortcutDropdownSpec, ShortcutEmptyChipSpec, SidebarNavItem, Slider, SliderChangeHandler,
    SmoothScrollHandle, TextInputMouseDownHandler, TextLink, UiPalette, VectorIcon,
    VerticalScrollbar, build_anchored_select_menu,
};

pub use vetra_core::SettingsSection;

pub const SETTINGS_SIDEBAR_WIDTH_PX: f32 = 236.0;
pub const SETTINGS_CONTENT_MAX_WIDTH_PX: f32 = 760.0;

const fn settings_section_icon(section: SettingsSection) -> IconGlyph {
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
pub type SearchEngineIdHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type SearchEngineFieldMouseDownHandler =
    Rc<dyn Fn(&(SearchEngineEditorField, MouseDownEvent), &mut Window, &mut App)>;
pub type SearchEngineFieldClearHandler =
    Rc<dyn Fn(&SearchEngineEditorField, &mut Window, &mut App)>;
pub type IdleUnloadTimeoutSelectHandler = Rc<dyn Fn(&IdleUnloadTimeout, &mut Window, &mut App)>;
pub type PageDialogPositionSelectHandler = Rc<dyn Fn(&PageDialogPosition, &mut Window, &mut App)>;
pub type TabAudioIconPositionSelectHandler =
    Rc<dyn Fn(&TabAudioIconPosition, &mut Window, &mut App)>;
pub type ToggleLinkClickPickerHandler =
    Rc<dyn Fn(&(LinkOpenAction, Option<usize>), &mut Window, &mut App)>;
pub type LinkClickPickerDismissHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type SelectLinkClickGestureHandler =
    Rc<dyn Fn(&(LinkOpenAction, Option<usize>, LinkClickGesture), &mut Window, &mut App)>;
pub type RemoveLinkClickGestureHandler =
    Rc<dyn Fn(&(LinkOpenAction, usize), &mut Window, &mut App)>;
pub type ResetLinkClickActionHandler = Rc<dyn Fn(&LinkOpenAction, &mut Window, &mut App)>;

pub const fn page_dialog_position_label(
    position: PageDialogPosition,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match position {
        PageDialogPosition::Top => s.page_dialog_position_top,
        PageDialogPosition::Center => s.page_dialog_position_center,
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
pub type StartShortcutRecordHandler =
    Rc<dyn Fn(&(ShortcutAction, Option<usize>), &mut Window, &mut App)>;
pub type RemoveShortcutHandler = Rc<dyn Fn(&(ShortcutAction, usize), &mut Window, &mut App)>;
pub type ResetShortcutActionHandler = Rc<dyn Fn(&ShortcutAction, &mut Window, &mut App)>;
type WindowActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;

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

pub struct SettingsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub active_section: SettingsSection,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub language_select_open: bool,
    pub page_dialog_position_select_open: bool,
    pub history_retention_select_open: bool,
    pub idle_unload_select_open: bool,
    pub tab_audio_icon_select_open: bool,
    pub search_engines: SearchEngineCatalog,
    pub search_engine_list_scroll: ScrollHandle,
    pub search_engine_list_smooth_scroll: SmoothScrollHandle,
    pub search_engine_items: Vec<SearchEngineItemView>,
    pub search_engine_editor: SearchEngineEditorView,
    pub address_bar_history_suggestions: bool,
    pub address_bar_inline_autocomplete: bool,
    pub address_bar_search_suggestions: bool,
    pub address_bar_search_suggestions_in_anonymous: bool,
    pub animations: bool,
    pub system_window_frame: bool,
    pub page_dialog_position: PageDialogPosition,
    pub restore_previous_tabs: bool,
    pub unload_background_tabs_on_startup: bool,
    pub defer_background_tab_media: bool,
    pub history_retention: HistoryRetention,
    pub auto_hide_tabs: bool,
    pub auto_load_unloaded_tabs: bool,
    pub idle_unload_timeout: IdleUnloadTimeout,
    pub alt_click_toggle_tab_load: bool,
    pub middle_click_close_tab: bool,
    pub tab_drag_reorder: bool,
    pub tab_bar_wheel_scroll: bool,
    pub link_clicks: LinkClickBindings,
    pub link_click_edit: LinkClickEditState,
    pub tab_min_width_lower_px: u16,
    pub tab_min_width: TabMinWidth,
    pub tab_max_width_px: u16,
    pub tab_audio_icon_position: TabAudioIconPosition,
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
    pub closing_sites: HashMap<String, super::ClosingSiteCardSnapshot>,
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
    pub on_select_section: SelectSettingsSectionHandler,
    pub on_search_mouse_down: TextInputMouseDownHandler,
    pub on_clear_search: ClickHandler,
    pub on_toggle_language_select: ClickHandler,
    pub on_dismiss_language_select: SelectDismissHandler,
    pub on_select_language: LanguageSelectHandler,
    pub on_inspect_search_engine: SearchEngineIdHandler,
    pub on_set_default_search_engine: SearchEngineIdHandler,
    pub on_start_add_search_engine: ClickHandler,
    pub on_restore_default_search_engines: ClickHandler,
    pub on_search_engine_field_mouse_down: SearchEngineFieldMouseDownHandler,
    pub on_clear_search_engine_field: SearchEngineFieldClearHandler,
    pub on_delete_search_engine: ClickHandler,
    pub on_cancel_search_engine_edit: ClickHandler,
    pub on_save_search_engine_edit: ClickHandler,
    pub on_toggle_address_bar_history_suggestions: ClickHandler,
    pub on_toggle_address_bar_inline_autocomplete: ClickHandler,
    pub on_toggle_address_bar_search_suggestions: ClickHandler,
    pub on_toggle_address_bar_search_suggestions_anonymous: ClickHandler,
    pub on_toggle_animations: ClickHandler,
    pub on_toggle_system_window_frame: ClickHandler,
    pub on_toggle_page_dialog_position_select: ClickHandler,
    pub on_dismiss_page_dialog_position_select: SelectDismissHandler,
    pub on_select_page_dialog_position: PageDialogPositionSelectHandler,
    pub on_toggle_restore_tabs: ClickHandler,
    pub on_toggle_unload_bg_tabs_on_startup: ClickHandler,
    pub on_toggle_defer_bg_tab_media: ClickHandler,
    pub on_toggle_history_retention_select: ClickHandler,
    pub on_dismiss_history_retention_select: SelectDismissHandler,
    pub on_select_history_retention: HistoryRetentionSelectHandler,
    pub on_toggle_auto_hide: ClickHandler,
    pub on_toggle_tab_audio_icon_select: ClickHandler,
    pub on_dismiss_tab_audio_icon_select: SelectDismissHandler,
    pub on_select_tab_audio_icon_position: TabAudioIconPositionSelectHandler,
    pub on_toggle_auto_load_unloaded: ClickHandler,
    pub on_toggle_idle_unload_select: ClickHandler,
    pub on_dismiss_idle_unload_select: SelectDismissHandler,
    pub on_select_idle_unload_timeout: IdleUnloadTimeoutSelectHandler,
    pub on_toggle_alt_click_toggle_tab_load: ClickHandler,
    pub on_toggle_middle_click_close_tab: ClickHandler,
    pub on_toggle_tab_drag_reorder: ClickHandler,
    pub on_toggle_tab_bar_wheel_scroll: ClickHandler,
    pub on_toggle_link_click_picker: ToggleLinkClickPickerHandler,
    pub on_dismiss_link_click_picker: LinkClickPickerDismissHandler,
    pub on_select_link_click_gesture: SelectLinkClickGestureHandler,
    pub on_remove_link_click_gesture: RemoveLinkClickGestureHandler,
    pub on_reset_link_click_action: ResetLinkClickActionHandler,
    pub on_confirm_link_click_conflict: ClickHandler,
    pub on_cancel_link_click_edit: ClickHandler,
    pub on_change_tab_min_width: SliderChangeHandler,
    pub on_change_tab_max_width: SliderChangeHandler,
    pub on_start_record_shortcut: StartShortcutRecordHandler,
    pub on_remove_shortcut: RemoveShortcutHandler,
    pub on_reset_shortcut_action: ResetShortcutActionHandler,
    pub on_reset_all_shortcuts: ClickHandler,
    pub on_confirm_shortcut_conflict: ClickHandler,
    pub on_cancel_shortcut_edit: ClickHandler,
    pub on_toggle_numbered_shortcuts: ClickHandler,
    pub on_restart_app: ClickHandler,
    pub on_open_settings_file: ClickHandler,
    pub on_toggle_site_select: ToggleSiteSelectHandler,
    pub on_dismiss_site_select: DismissSiteSelectHandler,
    pub on_set_site_permission: SetSitePermissionHandler,
    pub on_set_site_zoom: SetSiteZoomHandler,
    pub on_remove_site_permissions: RemoveSitePermissionsHandler,
    pub on_request_clear_all_site_permissions: ClearAllSitePermissionsHandler,
    pub on_set_default_permission: SetDefaultPermissionHandler,
    pub on_set_default_zoom: SetDefaultZoomHandler,
    pub on_reset_default_permissions: ResetDefaultPermissionsHandler,
    pub on_toggle_add_site_form: ClickHandler,
    pub on_add_site_mouse_down: TextInputMouseDownHandler,
    pub on_clear_add_site: ClickHandler,
    pub on_submit_add_site: ClickHandler,
    pub on_toggle_site_expanded: ToggleSiteExpandedHandler,
    pub on_toggle_default_group_expanded: ToggleDefaultGroupExpandedHandler,
}

#[allow(clippy::too_many_arguments)]
fn build_shortcut_action_row(
    action: ShortcutAction,
    bindings: &ShortcutBindings,
    shortcut_edit: &ShortcutEditState,
    language: Language,
    palette: UiPalette,
    on_start_record: &StartShortcutRecordHandler,
    on_remove: &RemoveShortcutHandler,
    on_reset_action: &ResetShortcutActionHandler,
    on_confirm_conflict: &WindowActionCallback,
    on_cancel_edit: &WindowActionCallback,
) -> ShortcutActionRow {
    let s = language.strings();
    let key_id = action.config_key();
    let assigned = bindings.shortcuts_for(action);
    let is_default = bindings.is_action_default(action);

    let (is_recording_row, recording_replace_idx) = match shortcut_edit {
        ShortcutEditState::Recording {
            action: rec_action,
            replace_index,
        } if *rec_action == action => (true, *replace_index),
        _ => (false, None),
    };

    let is_recording_append =
        is_recording_row && recording_replace_idx.is_none() && !assigned.is_empty();

    let mut row = ShortcutActionRow::new(
        SharedString::from(format!("shortcut-row-{key_id}")),
        action.title(language),
    )
    .recording_active(is_recording_row)
    .palette(palette);

    if assigned.is_empty() {
        let is_empty_recording = is_recording_row && recording_replace_idx.is_none();
        let label = if is_empty_recording {
            s.settings_shortcut_recording
        } else {
            s.settings_shortcut_not_set
        };
        let cb_start = on_start_record.clone();
        let cb_cancel = on_cancel_edit.clone();
        row = row.empty_chip(ShortcutEmptyChipSpec {
            label: label.into(),
            muted: !is_empty_recording,
            recording: is_empty_recording,
            dropdown: None,
            on_click: Box::new(move |_, window, cx| {
                if is_empty_recording {
                    cb_cancel(window, cx);
                } else {
                    cb_start(&(action, None), window, cx);
                }
            }),
        });
    } else {
        for (idx, canonical) in assigned.iter().enumerate() {
            let is_chip_recording = is_recording_row && recording_replace_idx == Some(idx);
            let label = if is_chip_recording {
                SharedString::from(s.settings_shortcut_recording)
            } else {
                SharedString::from(
                    format_shortcut_display(canonical).unwrap_or_else(|| canonical.clone()),
                )
            };
            let cb_click = on_start_record.clone();
            let cb_cancel = on_cancel_edit.clone();
            let cb_remove = on_remove.clone();

            row = row.binding_chip(ShortcutBindingChipSpec {
                canonical: canonical.clone(),
                label,
                recording: is_chip_recording,
                dropdown: None,
                on_click: Box::new(move |_, window, cx| {
                    if is_chip_recording {
                        cb_cancel(window, cx);
                    } else {
                        cb_click(&(action, Some(idx)), window, cx);
                    }
                }),
                on_remove: Box::new(move |_, window, cx| cb_remove(&(action, idx), window, cx)),
            });
        }
    }

    if is_recording_append {
        let cb_cancel_append = on_cancel_edit.clone();
        row = row.append_chip(ShortcutAppendChipSpec {
            label: s.settings_shortcut_recording.into(),
            on_click: Box::new(move |_, window, cx| cb_cancel_append(window, cx)),
        });
    }

    let is_recording_any_append = is_recording_row && recording_replace_idx.is_none();
    let cb_add = on_start_record.clone();
    let cb_cancel_add = on_cancel_edit.clone();
    row = row.control(
        AnimatedHorizontalReveal::new(
            SharedString::from(format!("shortcut-add-rev-{key_id}")),
            !assigned.is_empty(),
            move || {
                IconButton::new(
                    SharedString::from(format!("shortcut-add-{key_id}")),
                    IconGlyph::Plus,
                )
                .box_size(28.0)
                .icon_size(13.0)
                .palette(palette)
                .on_click(move |_, window, cx| {
                    if is_recording_any_append {
                        cb_cancel_add(window, cx);
                    } else {
                        cb_add(&(action, None), window, cx);
                    }
                })
            },
        )
        .leading_gap_px(6.0),
    );

    let cb_reset = on_reset_action.clone();
    let reset_btn_id = SharedString::from(format!("shortcut-reset-{key_id}"));
    row = row.end_control(
        AnimatedHorizontalReveal::new(
            SharedString::from(format!("shortcut-reset-rev-{key_id}")),
            !is_default,
            move || {
                IconButton::new(reset_btn_id, IconGlyph::RotateCw)
                    .ghost()
                    .box_size(28.0)
                    .icon_size(13.0)
                    .palette(palette)
                    .on_click(move |_, window, cx| cb_reset(&action, window, cx))
            },
        )
        .leading_gap_px(6.0),
    );

    if let ShortcutEditState::Conflict {
        action: conflict_target,
        conflicting_action,
        pending,
    } = shortcut_edit
        && *conflict_target == action
    {
        let raw_sc = match pending {
            PendingShortcutOp::Assign { shortcut, .. } => shortcut.as_str(),
            PendingShortcutOp::ResetAction {
                conflicting_shortcut,
            } => conflicting_shortcut.as_str(),
        };
        let sc_display = format_shortcut_display(raw_sc).unwrap_or_else(|| raw_sc.to_string());
        let message =
            language.format_shortcut_conflict(&sc_display, conflicting_action.title(language));
        let cb_confirm = on_confirm_conflict.clone();
        let cb_cancel_conflict = on_cancel_edit.clone();
        row = row.conflict(ShortcutConflictBanner {
            message: SharedString::from(message),
            replace_id: SharedString::from(format!("shortcut-conflict-replace-{key_id}")).into(),
            replace_label: s.settings_shortcut_replace.into(),
            on_replace: Box::new(move |_, window, cx| cb_confirm(window, cx)),
            cancel_id: SharedString::from(format!("shortcut-conflict-cancel-{key_id}")).into(),
            cancel_label: s.settings_shortcut_cancel.into(),
            on_cancel: Box::new(move |_, window, cx| cb_cancel_conflict(window, cx)),
        });
    }

    row
}

fn build_link_click_gesture_dropdown(
    action: LinkOpenAction,
    replace_index: Option<usize>,
    assigned: &[LinkClickGesture],
    language: Language,
    on_select: &SelectLinkClickGestureHandler,
    on_dismiss: &LinkClickPickerDismissHandler,
) -> ShortcutDropdownSpec {
    let key_id = action.config_key();
    let slot_tag = match replace_index {
        Some(idx) => format!("chip-{idx}"),
        None => "add".to_string(),
    };
    let current_at_slot = replace_index.and_then(|idx| assigned.get(idx).copied());
    let mut options = Vec::with_capacity(LinkClickGesture::ALL.len());
    for &gesture in LinkClickGesture::ALL {
        let (selected, disabled) = match replace_index {
            Some(_) => {
                let is_current = current_at_slot == Some(gesture);
                let on_other_chip_in_row = !is_current && assigned.contains(&gesture);
                (is_current, on_other_chip_in_row)
            }
            None => {
                let already_on_row = assigned.contains(&gesture);
                (already_on_row, already_on_row)
            }
        };
        let opt_id = SharedString::from(format!(
            "link-open-opt-{key_id}-{slot_tag}-{}",
            gesture.short_key()
        ));
        let cb_select = on_select.clone();
        options.push(
            SelectOption::new(opt_id, gesture.display_label(language), selected)
                .disabled(disabled)
                .on_click(move |_, window, cx| {
                    cb_select(&(action, replace_index, gesture), window, cx)
                }),
        );
    }
    let cb_dismiss = on_dismiss.clone();
    ShortcutDropdownSpec {
        width_px: SELECT_DEFAULT_WIDTH_PX,
        options,
        on_dismiss: Some(Box::new(move |ev, window, cx| cb_dismiss(ev, window, cx))),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_link_click_action_row(
    action: LinkOpenAction,
    bindings: &LinkClickBindings,
    link_click_edit: &LinkClickEditState,
    language: Language,
    palette: UiPalette,
    on_toggle_picker: &ToggleLinkClickPickerHandler,
    on_dismiss_picker: &LinkClickPickerDismissHandler,
    on_select_gesture: &SelectLinkClickGestureHandler,
    on_remove: &RemoveLinkClickGestureHandler,
    on_reset_action: &ResetLinkClickActionHandler,
    on_confirm_conflict: &WindowActionCallback,
    on_cancel_edit: &WindowActionCallback,
) -> ShortcutActionRow {
    let s = language.strings();
    let key_id = action.config_key();
    let assigned = bindings.gestures_for(action);
    let is_default = bindings.is_action_default(action);

    let (is_selecting_row, selecting_replace_idx) = match link_click_edit {
        LinkClickEditState::Selecting {
            action: sel_action,
            replace_index,
        } if *sel_action == action => (true, *replace_index),
        _ => (false, None),
    };

    let mut row = ShortcutActionRow::new(
        SharedString::from(format!("link-open-row-{key_id}")),
        action.title(language),
    )
    .recording_active(is_selecting_row)
    .palette(palette);

    if assigned.is_empty() {
        let is_empty_open = is_selecting_row && selecting_replace_idx.is_none();
        let dropdown = is_empty_open.then(|| {
            build_link_click_gesture_dropdown(
                action,
                None,
                assigned,
                language,
                on_select_gesture,
                on_dismiss_picker,
            )
        });
        let cb_toggle = on_toggle_picker.clone();
        row = row.empty_chip(ShortcutEmptyChipSpec {
            label: s.settings_shortcut_not_set.into(),
            muted: !is_empty_open,
            recording: false,
            dropdown,
            on_click: Box::new(move |_, window, cx| cb_toggle(&(action, None), window, cx)),
        });
    } else {
        for (idx, &gesture) in assigned.iter().enumerate() {
            let is_chip_open = is_selecting_row && selecting_replace_idx == Some(idx);
            let dropdown = is_chip_open.then(|| {
                build_link_click_gesture_dropdown(
                    action,
                    Some(idx),
                    assigned,
                    language,
                    on_select_gesture,
                    on_dismiss_picker,
                )
            });
            let cb_toggle = on_toggle_picker.clone();
            let cb_remove = on_remove.clone();
            row = row.binding_chip(ShortcutBindingChipSpec {
                canonical: gesture.short_key().to_string(),
                label: gesture.display_label(language).into(),
                recording: false,
                dropdown,
                on_click: Box::new(move |_, window, cx| {
                    cb_toggle(&(action, Some(idx)), window, cx)
                }),
                on_remove: Box::new(move |_, window, cx| cb_remove(&(action, idx), window, cx)),
            });
        }
    }

    let can_append = !assigned.is_empty() && assigned.len() < LinkClickGesture::ALL.len();
    let is_add_open = is_selecting_row && selecting_replace_idx.is_none() && can_append;
    let add_dropdown = is_add_open.then(|| {
        build_link_click_gesture_dropdown(
            action,
            None,
            assigned,
            language,
            on_select_gesture,
            on_dismiss_picker,
        )
    });
    let cb_add = on_toggle_picker.clone();
    let add_btn_id = gpui::ElementId::from(SharedString::from(format!("link-open-add-{key_id}")));
    row = row.control(
        AnimatedHorizontalReveal::new(
            SharedString::from(format!("link-open-add-rev-{key_id}")),
            can_append,
            move || {
                let btn = IconButton::new(add_btn_id.clone(), IconGlyph::Plus)
                    .box_size(28.0)
                    .icon_size(13.0)
                    .active(is_add_open)
                    .palette(palette)
                    .on_click(move |_, window, cx| cb_add(&(action, None), window, cx));
                if let Some(dd) = add_dropdown {
                    div()
                        .relative()
                        .flex_shrink_0()
                        .child(btn)
                        .child(build_anchored_select_menu(
                            &add_btn_id,
                            dd.width_px,
                            palette,
                            dd.options,
                            dd.on_dismiss,
                        ))
                        .into_any_element()
                } else {
                    btn.into_any_element()
                }
            },
        )
        .leading_gap_px(6.0),
    );

    let cb_reset = on_reset_action.clone();
    let reset_btn_id = SharedString::from(format!("link-open-reset-{key_id}"));
    row = row.end_control(
        AnimatedHorizontalReveal::new(
            SharedString::from(format!("link-open-reset-rev-{key_id}")),
            !is_default,
            move || {
                IconButton::new(reset_btn_id, IconGlyph::RotateCw)
                    .ghost()
                    .box_size(28.0)
                    .icon_size(13.0)
                    .palette(palette)
                    .on_click(move |_, window, cx| cb_reset(&action, window, cx))
            },
        )
        .leading_gap_px(6.0),
    );

    if let LinkClickEditState::Conflict {
        action: conflict_target,
        conflicting_action,
        pending,
    } = link_click_edit
        && *conflict_target == action
    {
        let gesture = match pending {
            PendingLinkClickOp::Assign { gesture, .. } => *gesture,
            PendingLinkClickOp::ResetAction {
                conflicting_gesture,
            } => *conflicting_gesture,
        };
        let message = language.format_shortcut_conflict(
            gesture.display_label(language),
            conflicting_action.title(language),
        );
        let cb_confirm = on_confirm_conflict.clone();
        let cb_cancel = on_cancel_edit.clone();
        row = row.conflict(ShortcutConflictBanner {
            message: SharedString::from(message),
            replace_id: SharedString::from(format!("link-open-conflict-replace-{key_id}")).into(),
            replace_label: s.settings_shortcut_replace.into(),
            on_replace: Box::new(move |_, window, cx| cb_confirm(window, cx)),
            cancel_id: SharedString::from(format!("link-open-conflict-cancel-{key_id}")).into(),
            cancel_label: s.settings_shortcut_cancel.into(),
            on_cancel: Box::new(move |_, window, cx| cb_cancel(window, cx)),
        });
    }

    row
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShortcutSettingsBlockSpec {
    Tabs {
        direct_group: ShortcutGroup,
        collapsible_group: Option<ShortcutGroup>,
    },
    Flat {
        group: ShortcutGroup,
    },
}

pub(crate) const SHORTCUT_SETTINGS_BLOCKS: &[ShortcutSettingsBlockSpec] = &[
    ShortcutSettingsBlockSpec::Tabs {
        direct_group: ShortcutGroup::Tabs,
        collapsible_group: Some(ShortcutGroup::NumberedTabs),
    },
    ShortcutSettingsBlockSpec::Flat {
        group: ShortcutGroup::Pages,
    },
    ShortcutSettingsBlockSpec::Flat {
        group: ShortcutGroup::Navigation,
    },
    ShortcutSettingsBlockSpec::Flat {
        group: ShortcutGroup::Window,
    },
];

pub(super) fn shortcut_group_title(
    group: ShortcutGroup,
    s: &vetra_core::UiStrings,
) -> &'static str {
    match group {
        ShortcutGroup::Tabs => s.settings_shortcuts_group_tabs,
        ShortcutGroup::NumberedTabs => s.settings_shortcuts_group_numbered_tabs,
        ShortcutGroup::Pages => s.settings_shortcuts_group_pages,
        ShortcutGroup::Navigation => s.settings_shortcuts_group_navigation,
        ShortcutGroup::Window => s.settings_shortcuts_group_window,
    }
}

pub fn render_settings_page(
    data: SettingsPageData,
    actions: SettingsPageActions,
) -> impl IntoElement {
    let SettingsPageData {
        palette,
        language,
        active_section,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        language_select_open,
        page_dialog_position_select_open,
        history_retention_select_open,
        idle_unload_select_open,
        tab_audio_icon_select_open,
        search_engines,
        search_engine_list_scroll,
        search_engine_list_smooth_scroll,
        search_engine_items,
        search_engine_editor,
        address_bar_history_suggestions,
        address_bar_inline_autocomplete,
        address_bar_search_suggestions,
        address_bar_search_suggestions_in_anonymous,
        animations,
        system_window_frame,
        page_dialog_position,
        restore_previous_tabs,
        unload_background_tabs_on_startup,
        defer_background_tab_media,
        history_retention,
        auto_hide_tabs,
        auto_load_unloaded_tabs,
        idle_unload_timeout,
        alt_click_toggle_tab_load,
        middle_click_close_tab,
        tab_drag_reorder,
        tab_bar_wheel_scroll,
        link_clicks,
        link_click_edit,
        tab_min_width_lower_px,
        tab_min_width,
        tab_max_width_px,
        tab_audio_icon_position,
        shortcuts,
        shortcut_edit,
        numbered_shortcuts_expanded,
        restart_required,
        settings_path,
        search_query,
        search_focused,
        search_cursor,
        search_selection,
        search_caret_active_at,
        search_text_line,
        search_text_origin_x,
        is_anonymous,
        site_permissions,
        site_favicons,
        site_add_input,
        added_empty_sites,
        expanded_site_origins,
        expanded_default_groups,
        entering_site_origins,
        closing_sites,
        settled_closed_sites,
        entering_site_perms,
        closing_site_perms,
        settled_closed_site_perms,
        entering_site_zoom,
        closing_site_zoom,
        settled_closed_site_zoom,
        select_state,
    } = data;
    let SettingsPageActions {
        on_select_section,
        on_search_mouse_down,
        on_clear_search,
        on_toggle_language_select,
        on_dismiss_language_select,
        on_select_language,
        on_inspect_search_engine,
        on_set_default_search_engine,
        on_start_add_search_engine,
        on_restore_default_search_engines,
        on_search_engine_field_mouse_down,
        on_clear_search_engine_field,
        on_delete_search_engine,
        on_cancel_search_engine_edit,
        on_save_search_engine_edit,
        on_toggle_address_bar_history_suggestions,
        on_toggle_address_bar_inline_autocomplete,
        on_toggle_address_bar_search_suggestions,
        on_toggle_address_bar_search_suggestions_anonymous,
        on_toggle_animations,
        on_toggle_system_window_frame,
        on_toggle_page_dialog_position_select,
        on_dismiss_page_dialog_position_select,
        on_select_page_dialog_position,
        on_toggle_restore_tabs,
        on_toggle_unload_bg_tabs_on_startup,
        on_toggle_defer_bg_tab_media,
        on_toggle_history_retention_select,
        on_dismiss_history_retention_select,
        on_select_history_retention,
        on_toggle_auto_hide,
        on_toggle_tab_audio_icon_select,
        on_dismiss_tab_audio_icon_select,
        on_select_tab_audio_icon_position,
        on_toggle_auto_load_unloaded,
        on_toggle_idle_unload_select,
        on_dismiss_idle_unload_select,
        on_select_idle_unload_timeout,
        on_toggle_alt_click_toggle_tab_load,
        on_toggle_middle_click_close_tab,
        on_toggle_tab_drag_reorder,
        on_toggle_tab_bar_wheel_scroll,
        on_toggle_link_click_picker,
        on_dismiss_link_click_picker,
        on_select_link_click_gesture,
        on_remove_link_click_gesture,
        on_reset_link_click_action,
        on_confirm_link_click_conflict,
        on_cancel_link_click_edit,
        on_change_tab_min_width,
        on_change_tab_max_width,
        on_start_record_shortcut,
        on_remove_shortcut,
        on_reset_shortcut_action,
        on_reset_all_shortcuts,
        on_confirm_shortcut_conflict,
        on_cancel_shortcut_edit,
        on_toggle_numbered_shortcuts,
        on_restart_app,
        on_open_settings_file,
        on_toggle_site_select,
        on_dismiss_site_select,
        on_set_site_permission,
        on_set_site_zoom,
        on_remove_site_permissions,
        on_request_clear_all_site_permissions,
        on_set_default_permission,
        on_set_default_zoom,
        on_reset_default_permissions,
        on_toggle_add_site_form,
        on_add_site_mouse_down,
        on_clear_add_site,
        on_submit_add_site,
        on_toggle_site_expanded,
        on_toggle_default_group_expanded,
    } = actions;
    let s = language.strings();

    let mut language_control = Select::new("setting-language-select", language_select_open)
        .palette(palette)
        .on_toggle(on_toggle_language_select)
        .on_dismiss(on_dismiss_language_select);
    for &candidate in Language::ALL {
        let opt_id = match candidate {
            Language::English => "setting-lang-en",
            Language::Russian => "setting-lang-ru",
        };
        let cb = on_select_language.clone();
        language_control = language_control.option(
            SelectOption::new(opt_id, candidate.autonym(), candidate == language)
                .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }

    let mut page_dialog_position_control = Select::new(
        "setting-page-dialog-position-select",
        page_dialog_position_select_open,
    )
    .width(220.0)
    .palette(palette)
    .on_toggle(on_toggle_page_dialog_position_select)
    .on_dismiss(on_dismiss_page_dialog_position_select);
    for candidate in PageDialogPosition::ALL {
        let opt_id = SharedString::from(format!(
            "setting-page-dialog-position-{}",
            candidate.config_key()
        ));
        let cb = on_select_page_dialog_position.clone();
        page_dialog_position_control = page_dialog_position_control.option(
            SelectOption::new(
                opt_id,
                page_dialog_position_label(candidate, language),
                candidate == page_dialog_position,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }

    let mut retention_control = Select::new(
        "setting-history-retention-select",
        history_retention_select_open,
    )
    .palette(palette)
    .on_toggle(on_toggle_history_retention_select)
    .on_dismiss(on_dismiss_history_retention_select);
    for candidate in HistoryRetention::ALL {
        let opt_id = SharedString::from(format!(
            "setting-history-retention-{}",
            candidate.config_key()
        ));
        let cb = on_select_history_retention.clone();
        retention_control = retention_control.option(
            SelectOption::new(
                opt_id,
                history_retention_label(candidate, language),
                candidate == history_retention,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }

    let mut idle_unload_control =
        Select::new("setting-idle-unload-select", idle_unload_select_open)
            .palette(palette)
            .on_toggle(on_toggle_idle_unload_select)
            .on_dismiss(on_dismiss_idle_unload_select);
    for candidate in IdleUnloadTimeout::ALL {
        let opt_id = SharedString::from(format!("setting-idle-unload-{}", candidate.config_key()));
        let cb = on_select_idle_unload_timeout.clone();
        idle_unload_control = idle_unload_control.option(
            SelectOption::new(
                opt_id,
                idle_unload_timeout_label(candidate, language),
                candidate == idle_unload_timeout,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }

    let mut tab_audio_icon_control =
        Select::new("setting-tab-audio-icon-select", tab_audio_icon_select_open)
            .width(248.0)
            .palette(palette)
            .on_toggle(on_toggle_tab_audio_icon_select)
            .on_dismiss(on_dismiss_tab_audio_icon_select);
    for candidate in TabAudioIconPosition::ALL {
        let opt_id =
            SharedString::from(format!("setting-tab-audio-icon-{}", candidate.config_key()));
        let cb = on_select_tab_audio_icon_position.clone();
        tab_audio_icon_control = tab_audio_icon_control.option(
            SelectOption::new(
                opt_id,
                tab_audio_icon_position_label(candidate, language),
                candidate == tab_audio_icon_position,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }

    let min_lower = tab_min_width_lower_px.clamp(TAB_MIN_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX);
    let min_upper = TAB_MIN_WIDTH_UPPER_PX.max(min_lower);
    let max_lower = min_lower.max(TAB_MAX_WIDTH_LOWER_PX);
    let shown_min_width_px = tab_min_width
        .resolve_px(min_lower)
        .clamp(min_lower, min_upper);
    let shown_max_width_px = tab_max_width_px
        .max(shown_min_width_px)
        .clamp(max_lower, TAB_MAX_WIDTH_UPPER_PX);

    let is_searching = !normalize_settings_search_text(&search_query).is_empty();
    let sidebar_bg = lerp_hsla(palette.window_bg, palette.card_bg, 0.38);
    let mut nav_list = div().w_full().flex().flex_col().gap(px(4.0));
    for &section in SettingsSection::ALL {
        let cb = on_select_section.clone();
        nav_list = nav_list.child(
            SidebarNavItem::new(
                SharedString::from(format!("settings-nav-{}", section.id_suffix())),
                section.title(language),
                !is_searching && section == active_section,
            )
            .icon(settings_section_icon(section))
            .palette(palette)
            .on_link_click(move |&disp, window, cx| cb(&(section, disp), window, cx)),
        );
    }

    let search_input = SearchInput::new("settings-search-input", search_query.clone())
        .placeholder(s.settings_search_placeholder)
        .focused(search_focused)
        .cursor(search_cursor)
        .selection(search_selection)
        .caret_active_at(search_caret_active_at)
        .text_metrics(search_text_line, search_text_origin_x)
        .palette(palette)
        .on_mouse_down(on_search_mouse_down)
        .on_clear(on_clear_search);

    let sidebar_content = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .px(px(10.0))
                .text_size(px(22.0))
                .line_height(px(28.0))
                .text_color(palette.text_strong)
                .child(s.settings_title),
        )
        .child(search_input)
        .child(nav_list)
        .with_animation(
            "page-enter-settings-sidebar",
            Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
            |el, t| el.opacity(t),
        );

    let sidebar = div()
        .id("settings-sidebar")
        .w(px(SETTINGS_SIDEBAR_WIDTH_PX))
        .h_full()
        .flex_shrink_0()
        .px(px(14.0))
        .py(px(28.0))
        .flex()
        .flex_col()
        .bg(sidebar_bg)
        .border_r_1()
        .border_color(palette.divider)
        .child(sidebar_content);

    let section_body = {
        let matches = if is_searching {
            collect_settings_search_matches_full(
                &search_query,
                language,
                &settings_path,
                &shortcuts,
                &link_clicks,
                &search_engines,
                &site_permissions,
            )
        } else {
            SettingsSearchMatches {
                general_language: active_section == SettingsSection::General,
                general_animations: active_section == SettingsSection::General,
                general_system_frame: active_section == SettingsSection::General,
                general_page_dialog_position: active_section == SettingsSection::General,
                general_history_retention: active_section == SettingsSection::General,
                general_file: active_section == SettingsSection::General,
                search_engine_ids: if active_section == SettingsSection::Search {
                    search_engines
                        .entries()
                        .iter()
                        .map(|e| e.id.clone())
                        .collect()
                } else {
                    Vec::new()
                },
                address_bar_history_suggestions: active_section == SettingsSection::AddressBar,
                address_bar_inline_autocomplete: active_section == SettingsSection::AddressBar
                    && address_bar_history_suggestions,
                address_bar_search_suggestions: active_section == SettingsSection::AddressBar,
                address_bar_search_suggestions_anonymous: active_section
                    == SettingsSection::AddressBar
                    && address_bar_search_suggestions,
                tabs_auto_hide: active_section == SettingsSection::TabsAndPanels,
                tabs_min_width: active_section == SettingsSection::TabsAndPanels,
                tabs_max_width: active_section == SettingsSection::TabsAndPanels,
                tabs_audio_icon_position: active_section == SettingsSection::TabsAndPanels,
                tabs_restore_on_startup: active_section == SettingsSection::TabsAndPanels,
                tabs_unload_bg_on_startup: active_section == SettingsSection::TabsAndPanels
                    && restore_previous_tabs,
                tabs_defer_bg_media: active_section == SettingsSection::TabsAndPanels,
                tabs_idle_unload: active_section == SettingsSection::TabsAndPanels,
                tabs_auto_load: active_section == SettingsSection::TabsAndPanels,
                shortcut_actions: if active_section == SettingsSection::Shortcuts {
                    ShortcutAction::ALL.to_vec()
                } else {
                    Vec::new()
                },
                mouse_link_actions: if active_section == SettingsSection::Shortcuts {
                    LinkOpenAction::ALL.to_vec()
                } else {
                    Vec::new()
                },
                mouse_alt_click: active_section == SettingsSection::Shortcuts,
                mouse_close_tab: active_section == SettingsSection::Shortcuts,
                mouse_tab_menu: active_section == SettingsSection::Shortcuts,
                mouse_tab_drag: active_section == SettingsSection::Shortcuts,
                mouse_nav_history: active_section == SettingsSection::Shortcuts,
                mouse_bar_double_click: active_section == SettingsSection::Shortcuts,
                mouse_bar_drag_move: active_section == SettingsSection::Shortcuts,
                mouse_page_zoom_wheel: active_section == SettingsSection::Shortcuts,
                mouse_tab_bar_wheel: active_section == SettingsSection::Shortcuts,
                builtin_key_escape: active_section == SettingsSection::Shortcuts,
                builtin_key_scroll: active_section == SettingsSection::Shortcuts,
                sites_show_overrides: active_section == SettingsSection::Sites,
                sites_show_default_zoom: active_section == SettingsSection::Sites,
                sites_matched_origins: if active_section == SettingsSection::Sites {
                    site_permissions.all_site_origins().into_iter().collect()
                } else {
                    Vec::new()
                },
                sites_matched_defaults: if active_section == SettingsSection::Sites {
                    SitePermission::ALL.to_vec()
                } else {
                    Vec::new()
                },
            }
        };
        let has_general = matches.has_general();
        let has_search = matches.has_search();
        let has_address_bar = matches.has_address_bar();
        let show_address_bar_history_suggestions_row = matches.address_bar_history_suggestions
            || (is_searching && matches.address_bar_inline_autocomplete);
        let show_address_bar_inline_autocomplete_row = matches.address_bar_inline_autocomplete;
        let show_address_bar_search_suggestions_row = matches.address_bar_search_suggestions
            || (is_searching && matches.address_bar_search_suggestions_anonymous);
        let show_address_bar_search_suggestions_anonymous_row =
            matches.address_bar_search_suggestions_anonymous;
        let matched_search_engine_ids = matches.search_engine_ids.clone();
        let has_tabs = matches.has_tabs();
        let has_tabs_appearance = matches.has_tabs_appearance();
        let has_tabs_behavior = matches.has_tabs_behavior();
        let tabs_auto_hide_match = matches.tabs_auto_hide;
        let tabs_min_width_match = matches.tabs_min_width;
        let tabs_max_width_match = matches.tabs_max_width;
        let tabs_audio_icon_match = matches.tabs_audio_icon_position;
        let tabs_defer_bg_media_match = matches.tabs_defer_bg_media;
        let tabs_idle_unload_match = matches.tabs_idle_unload;
        let tabs_auto_load_match = matches.tabs_auto_load;
        let has_shortcuts = matches.has_shortcuts();
        let has_mouse = matches.has_mouse();
        let has_builtin_keys = matches.has_builtin_keys();
        let mouse_link_action_matches = matches.mouse_link_actions.clone();
        let mouse_alt_click_match = matches.mouse_alt_click;
        let mouse_close_tab_match = matches.mouse_close_tab;
        let mouse_tab_menu_match = matches.mouse_tab_menu;
        let mouse_tab_drag_match = matches.mouse_tab_drag;
        let mouse_nav_history_match = matches.mouse_nav_history;
        let mouse_bar_double_click_match = matches.mouse_bar_double_click;
        let mouse_bar_drag_move_match = matches.mouse_bar_drag_move;
        let mouse_page_zoom_wheel_match = matches.mouse_page_zoom_wheel;
        let mouse_tab_bar_wheel_match = matches.mouse_tab_bar_wheel;
        let builtin_key_escape_match = matches.builtin_key_escape;
        let builtin_key_scroll_match = matches.builtin_key_scroll;
        let is_empty = is_searching && matches.is_empty();

        let confirm_rc: WindowActionCallback = Rc::new(move |window, cx| {
            let dummy = gpui::ClickEvent::default();
            on_confirm_shortcut_conflict(&dummy, window, cx);
        });
        let cancel_rc: WindowActionCallback = Rc::new(move |window, cx| {
            let dummy = gpui::ClickEvent::default();
            on_cancel_shortcut_edit(&dummy, window, cx);
        });
        let confirm_link_rc: WindowActionCallback = Rc::new(move |window, cx| {
            let dummy = gpui::ClickEvent::default();
            on_confirm_link_click_conflict(&dummy, window, cx);
        });
        let cancel_link_rc: WindowActionCallback = Rc::new(move |window, cx| {
            let dummy = gpui::ClickEvent::default();
            on_cancel_link_click_edit(&dummy, window, cx);
        });

        let show_restore_tabs_row =
            matches.tabs_restore_on_startup || (is_searching && matches.tabs_unload_bg_on_startup);
        let show_unload_bg_tabs_row = matches.tabs_unload_bg_on_startup;

        let general_section =
            AnimatedCollapse::new("search-section-general", has_general, move || {
                div()
                    .w_full()
                    .pb(px(12.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .pb(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .text_size(px(26.0))
                                    .line_height(px(34.0))
                                    .text_color(palette.text_strong)
                                    .child(s.settings_section_general),
                            )
                            .child(Divider::dialog().palette(palette)),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-language",
                            matches.general_language,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    SettingRow::new(
                                        "setting-language",
                                        s.settings_language_title,
                                        language_control,
                                    )
                                    .description(s.settings_language_description)
                                    .palette(palette),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-animations",
                            matches.general_animations,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    SettingToggleRow::new(
                                        "setting-animations",
                                        s.settings_animations_title,
                                        animations,
                                    )
                                    .description(s.settings_animations_description)
                                    .palette(palette)
                                    .on_click(on_toggle_animations),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-system-frame",
                            matches.general_system_frame,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    SettingToggleRow::new(
                                        "setting-system-window-frame",
                                        s.settings_system_window_frame_title,
                                        system_window_frame,
                                    )
                                    .description(s.settings_system_window_frame_description)
                                    .palette(palette)
                                    .on_click(on_toggle_system_window_frame),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-page-dialog-position",
                            matches.general_page_dialog_position,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    SettingRow::new(
                                        "setting-page-dialog-position",
                                        s.settings_page_dialog_position_title,
                                        page_dialog_position_control,
                                    )
                                    .description(s.settings_page_dialog_position_description)
                                    .palette(palette),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-history-retention",
                            matches.general_history_retention,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    SettingRow::new(
                                        "setting-history-retention",
                                        s.settings_history_retention_title,
                                        retention_control,
                                    )
                                    .description(s.settings_history_retention_description)
                                    .palette(palette),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-settings-file",
                            matches.general_file,
                            move || {
                                div()
                                    .w_full()
                                    .pt(px(6.0))
                                    .pb(px(16.0))
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_size(px(14.0))
                                    .line_height(px(20.0))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_color(palette.text_muted)
                                            .child(s.settings_file_label),
                                    )
                                    .child(
                                        TextLink::new("settings-file-link", settings_path)
                                            .palette(palette)
                                            .on_click(on_open_settings_file),
                                    )
                            },
                        )
                        .fast(true),
                    )
            })
            .fast(true);

        let default_engine_id = search_engines.default_id().to_string();
        let editor = search_engine_editor;
        let editing_id_opt = (!editor.is_adding).then_some(editor.inspected_id.as_str());
        let draft = SearchEngineDraft {
            name: editor.name.value.clone(),
            keyword: editor.keyword.value.clone(),
            url_template: editor.url.value.clone(),
        };
        let validation = search_engines.validate_draft(editing_id_opt, &draft, language);
        let can_save_engine = (editor.is_adding || editor.is_dirty) && validation.is_ok();
        let can_cancel_engine = editor.is_adding || editor.is_dirty;
        let can_delete_engine = !editor.is_adding && search_engines.can_remove();
        let can_restore_engines = search_engines.has_modified_or_missing_builtins();

        let (helper_text, helper_is_error, name_invalid, keyword_invalid, url_invalid) =
            match validation {
                Ok(_) => (
                    SharedString::from(s.settings_search_engine_url_hint),
                    false,
                    false,
                    false,
                    false,
                ),
                Err(SearchEngineValidationError::EmptyName) => {
                    if !editor.is_adding || editor.submit_attempted {
                        (
                            SharedString::from(s.settings_search_engine_err_empty_name),
                            true,
                            !editor.name.focused || editor.submit_attempted,
                            false,
                            false,
                        )
                    } else {
                        (
                            SharedString::from(s.settings_search_engine_url_hint),
                            false,
                            false,
                            false,
                            false,
                        )
                    }
                }
                Err(SearchEngineValidationError::KeywordContainsWhitespace) => (
                    SharedString::from(s.settings_search_engine_err_keyword_spaces),
                    true,
                    false,
                    true,
                    false,
                ),
                Err(SearchEngineValidationError::DuplicateKeyword {
                    keyword,
                    conflicting_name,
                }) => (
                    SharedString::from(
                        language
                            .format_search_engine_duplicate_keyword(&keyword, &conflicting_name),
                    ),
                    true,
                    false,
                    true,
                    false,
                ),
                Err(SearchEngineValidationError::EmptyUrl) => {
                    if !editor.is_adding || editor.submit_attempted {
                        (
                            SharedString::from(s.settings_search_engine_err_empty_url),
                            true,
                            false,
                            false,
                            !editor.url.focused || editor.submit_attempted,
                        )
                    } else {
                        (
                            SharedString::from(s.settings_search_engine_url_hint),
                            false,
                            false,
                            false,
                            false,
                        )
                    }
                }
                Err(SearchEngineValidationError::InvalidUrlScheme) => (
                    SharedString::from(s.settings_search_engine_err_invalid_url),
                    true,
                    false,
                    false,
                    !editor.url.focused || editor.submit_attempted,
                ),
                Err(SearchEngineValidationError::MissingQueryPlaceholder) => (
                    SharedString::from(s.settings_search_engine_err_missing_placeholder),
                    true,
                    false,
                    false,
                    !editor.url.focused || editor.submit_attempted,
                ),
            };

        let editor_header_title: SharedString = if editor.is_adding {
            let trimmed_name = editor.name.value.trim();
            if trimmed_name.is_empty() {
                SharedString::from(s.settings_search_engine_new_title)
            } else {
                SharedString::from(trimmed_name.to_string())
            }
        } else {
            SharedString::from(
                search_engines
                    .get(&editor.inspected_id)
                    .map(|e| e.display_name(language).to_string())
                    .unwrap_or_else(|| s.settings_search_engine_title.to_string()),
            )
        };
        let inspected_is_default = !editor.is_adding && editor.inspected_id == default_engine_id;
        let inspected_id_for_default = editor.inspected_id.clone();
        let on_set_default_from_editor = on_set_default_search_engine.clone();

        let make_field_binding = |field_kind: SearchEngineEditorField,
                                  view: SearchEngineFieldView,
                                  placeholder: &'static str,
                                  invalid: bool| {
            let down_cb = on_search_engine_field_mouse_down.clone();
            let clear_cb = on_clear_search_engine_field.clone();
            SearchEngineFieldBinding {
                value: SharedString::from(view.value),
                placeholder: SharedString::from(placeholder),
                focused: view.focused,
                invalid,
                cursor: view.cursor,
                selection: view.selection,
                caret_active_at: view.caret_active_at,
                text_line: view.text_line,
                text_origin_x: view.text_origin_x,
                on_mouse_down: Box::new(move |ev, window, cx| {
                    down_cb(&(field_kind, ev.clone()), window, cx)
                }),
                on_clear: Some(Box::new(move |_, window, cx| {
                    clear_cb(&field_kind, window, cx)
                })),
            }
        };

        let editor_spec = SearchEngineEditorSpec {
            is_adding: editor.is_adding,
            header_title: editor_header_title,
            preview_favicon: editor.preview_favicon,
            preview_favicon_opacity: editor.preview_favicon_opacity,
            is_default: inspected_is_default,
            default_badge_label: SharedString::from(s.settings_search_engine_default_badge),
            set_default_label: SharedString::from(s.settings_search_engine_set_default),
            name_label: SharedString::from(s.settings_search_engine_name_label),
            name_field: make_field_binding(
                SearchEngineEditorField::Name,
                editor.name,
                s.settings_search_engine_name_placeholder,
                name_invalid,
            ),
            keyword_label: SharedString::from(s.settings_search_engine_keyword_label),
            keyword_field: make_field_binding(
                SearchEngineEditorField::Keyword,
                editor.keyword,
                s.settings_search_engine_keyword_placeholder,
                keyword_invalid,
            ),
            url_label: SharedString::from(s.settings_search_engine_url_label),
            url_field: make_field_binding(
                SearchEngineEditorField::Url,
                editor.url,
                s.settings_search_engine_url_placeholder,
                url_invalid,
            ),
            helper_text,
            helper_is_error,
            delete_label: SharedString::from(s.settings_search_engine_delete),
            can_delete: can_delete_engine,
            cancel_label: SharedString::from(s.settings_search_engine_cancel),
            can_cancel: can_cancel_engine,
            save_label: SharedString::from(if editor.is_adding {
                s.settings_search_engine_add
            } else {
                s.settings_search_engine_save
            }),
            can_save: can_save_engine,
            on_set_default: Box::new(move |_, window, cx| {
                on_set_default_from_editor(&inspected_id_for_default, window, cx)
            }),
            on_delete: on_delete_search_engine,
            on_cancel: on_cancel_search_engine_edit,
            on_save: on_save_search_engine_edit,
        };

        let mut search_engine_list = SearchEngineListCard::new(
            "setting-search-engine",
            s.settings_search_engine_title,
            s.settings_search_engine_restore_defaults,
            can_restore_engines,
            s.settings_search_engine_add,
            editor.is_adding,
            search_engine_list_scroll,
            search_engine_list_smooth_scroll,
            editor_spec,
        )
        .description(s.settings_search_engine_description)
        .on_restore_defaults(on_restore_default_search_engines)
        .on_start_add(on_start_add_search_engine)
        .overlay_scrollbars(overlay_scrollbars)
        .palette(palette);

        for item in search_engine_items {
            let entry_id = item.id;
            let row_visible = !has_search
                || item.is_closing_ghost
                || matched_search_engine_ids.contains(&entry_id);
            let is_inspected =
                !editor.is_adding && !item.is_closing_ghost && entry_id == editor.inspected_id;
            let is_default_row = !item.is_closing_ghost && entry_id == default_engine_id;
            let (on_inspect_cb, on_default_cb): (Option<ClickHandler>, Option<ClickHandler>) =
                if item.is_closing_ghost {
                    (None, None)
                } else {
                    let inspect_rc = on_inspect_search_engine.clone();
                    let inspect_id = entry_id.clone();
                    let def_rc = on_set_default_search_engine.clone();
                    let def_id = entry_id.clone();
                    (
                        Some(Box::new(move |_, window, cx| {
                            inspect_rc(&inspect_id, window, cx)
                        })),
                        Some(Box::new(move |_, window, cx| def_rc(&def_id, window, cx))),
                    )
                };

            search_engine_list = search_engine_list.row(SearchEngineListRowSpec {
                id: SharedString::from(entry_id),
                title: SharedString::from(item.title),
                keyword: SharedString::from(item.keyword),
                favicon: item.favicon,
                favicon_opacity: item.favicon_opacity,
                inspected: is_inspected,
                is_default: is_default_row,
                visible: row_visible,
                transition_phase: item.transition_phase,
                on_inspect: on_inspect_cb,
                on_set_default: on_default_cb,
            });
        }

        let search_section =
            AnimatedCollapse::new("search-section-search", has_search, move || {
                div()
                    .w_full()
                    .pb(px(12.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .pb(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .text_size(px(26.0))
                                    .line_height(px(34.0))
                                    .text_color(palette.text_strong)
                                    .child(s.settings_section_search),
                            )
                            .child(Divider::dialog().palette(palette)),
                    )
                    .child(div().w_full().pb(px(16.0)).child(search_engine_list))
            })
            .fast(true);

        let address_bar_section =
            AnimatedCollapse::new("search-section-address-bar", has_address_bar, move || {
                div()
                    .w_full()
                    .pb(px(12.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .pb(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .text_size(px(26.0))
                                    .line_height(px(34.0))
                                    .text_color(palette.text_strong)
                                    .child(s.settings_section_address_bar),
                            )
                            .child(Divider::dialog().palette(palette)),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-address-bar-history-suggestions",
                            show_address_bar_history_suggestions_row,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    SettingToggleRow::new(
                                        "setting-address-bar-history-suggestions",
                                        s.settings_address_bar_history_suggestions_title,
                                        address_bar_history_suggestions,
                                    )
                                    .description(
                                        s.settings_address_bar_history_suggestions_description,
                                    )
                                    .palette(palette)
                                    .on_click(on_toggle_address_bar_history_suggestions),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-address-bar-inline-autocomplete",
                            show_address_bar_inline_autocomplete_row,
                            move || {
                                div().w_full().pl(px(20.0)).pb(px(16.0)).child(
                                    SettingToggleRow::new(
                                        "setting-address-bar-inline-autocomplete",
                                        s.settings_address_bar_inline_autocomplete_title,
                                        address_bar_inline_autocomplete,
                                    )
                                    .description(
                                        s.settings_address_bar_inline_autocomplete_description,
                                    )
                                    .disabled(!address_bar_history_suggestions)
                                    .palette(palette)
                                    .on_click(on_toggle_address_bar_inline_autocomplete),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-address-bar-search-suggestions",
                            show_address_bar_search_suggestions_row,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    SettingToggleRow::new(
                                        "setting-address-bar-search-suggestions",
                                        s.settings_address_bar_search_suggestions_title,
                                        address_bar_search_suggestions,
                                    )
                                    .description(
                                        s.settings_address_bar_search_suggestions_description,
                                    )
                                    .palette(palette)
                                    .on_click(on_toggle_address_bar_search_suggestions),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-address-bar-search-suggestions-anonymous",
                            show_address_bar_search_suggestions_anonymous_row,
                            move || {
                                div().w_full().pl(px(20.0)).pb(px(16.0)).child(
                                    SettingToggleRow::new(
                                        "setting-address-bar-search-suggestions-anonymous",
                                        s.settings_address_bar_search_suggestions_anonymous_title,
                                        address_bar_search_suggestions_in_anonymous,
                                    )
                                    .description(
                                        s.settings_address_bar_search_suggestions_anonymous_description,
                                    )
                                    .disabled(!address_bar_search_suggestions)
                                    .palette(palette)
                                    .on_click(on_toggle_address_bar_search_suggestions_anonymous),
                                )
                            },
                        )
                        .fast(true),
                    )
            })
            .fast(true);

        let tabs_section = AnimatedCollapse::new("search-section-tabs", has_tabs, move || {
            div()
                .w_full()
                .pb(px(12.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .pb(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .child(
                            div()
                                .text_size(px(26.0))
                                .line_height(px(34.0))
                                .text_color(palette.text_strong)
                                .child(s.settings_section_tabs),
                        )
                        .child(Divider::dialog().palette(palette)),
                )
                .child(
                    AnimatedCollapse::new(
                        "search-tabs-appearance-group",
                        has_tabs_appearance,
                        move || {
                            div()
                                .w_full()
                                .pb(px(12.0))
                                .flex()
                                .flex_col()
                                .child(
                                    div().pb(px(12.0)).child(
                                        SectionHeader::new(s.settings_tabs_group_appearance)
                                            .palette(palette),
                                    ),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-auto-hide",
                                        tabs_auto_hide_match,
                                        move || {
                                            div().w_full().pb(px(16.0)).child(
                                                SettingToggleRow::new(
                                                    "setting-auto-hide-tabs",
                                                    s.settings_auto_hide_tabs_title,
                                                    auto_hide_tabs,
                                                )
                                                .description(s.settings_auto_hide_tabs_description)
                                                .palette(palette)
                                                .on_click(on_toggle_auto_hide),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-tab-min-width",
                                        tabs_min_width_match,
                                        move || {
                                            div().w_full().pb(px(16.0)).child(
                                                SettingRow::new(
                                                    "setting-tab-min-width",
                                                    s.settings_tab_min_width_title,
                                                    Slider::new(
                                                        "setting-tab-min-width-slider",
                                                        shown_min_width_px,
                                                        min_lower,
                                                        min_upper,
                                                    )
                                                    .unit(s.settings_px_unit)
                                                    .min_label(s.settings_tab_min_width_auto)
                                                    .palette(palette)
                                                    .on_change(on_change_tab_min_width),
                                                )
                                                .description(s.settings_tab_min_width_description)
                                                .palette(palette),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-tab-max-width",
                                        tabs_max_width_match,
                                        move || {
                                            div().w_full().pb(px(16.0)).child(
                                                SettingRow::new(
                                                    "setting-tab-max-width",
                                                    s.settings_tab_max_width_title,
                                                    Slider::new(
                                                        "setting-tab-max-width-slider",
                                                        shown_max_width_px,
                                                        max_lower,
                                                        TAB_MAX_WIDTH_UPPER_PX,
                                                    )
                                                    .unit(s.settings_px_unit)
                                                    .palette(palette)
                                                    .on_change(on_change_tab_max_width),
                                                )
                                                .description(s.settings_tab_max_width_description)
                                                .palette(palette),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-tab-audio-icon-pos",
                                        tabs_audio_icon_match,
                                        move || {
                                            div().w_full().pb(px(16.0)).child(
                                                SettingRow::new(
                                                    "setting-tab-audio-icon-position",
                                                    s.settings_tab_audio_icon_position_title,
                                                    tab_audio_icon_control,
                                                )
                                                .description(
                                                    s.settings_tab_audio_icon_position_description,
                                                )
                                                .palette(palette),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                        },
                    )
                    .fast(true),
                )
                .child(
                    AnimatedCollapse::new(
                        "search-tabs-behavior-group",
                        has_tabs_behavior,
                        move || {
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .child(
                                    div().pb(px(12.0)).child(
                                        SectionHeader::new(s.settings_tabs_group_behavior)
                                            .palette(palette),
                                    ),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-restore-tabs",
                                        show_restore_tabs_row,
                                        move || {
                                            div().w_full().pb(px(16.0)).child(
                                                SettingToggleRow::new(
                                                    "setting-restore-previous-tabs",
                                                    s.settings_restore_tabs_title,
                                                    restore_previous_tabs,
                                                )
                                                .description(s.settings_restore_tabs_description)
                                                .palette(palette)
                                                .on_click(on_toggle_restore_tabs),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-unload-bg-tabs-on-startup",
                                        show_unload_bg_tabs_row,
                                        move || {
                                            div().w_full().pl(px(20.0)).pb(px(16.0)).child(
                                                SettingToggleRow::new(
                                                    "setting-unload-bg-tabs-on-startup",
                                                    s.settings_unload_bg_tabs_on_startup_title,
                                                    unload_background_tabs_on_startup,
                                                )
                                                .description(
                                                    s.settings_unload_bg_tabs_on_startup_description,
                                                )
                                                .disabled(!restore_previous_tabs)
                                                .palette(palette)
                                                .on_click(on_toggle_unload_bg_tabs_on_startup),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-defer-bg-tab-media",
                                        tabs_defer_bg_media_match,
                                        move || {
                                            div().w_full().pb(px(16.0)).child(
                                                SettingToggleRow::new(
                                                    "setting-defer-bg-tab-media",
                                                    s.settings_defer_bg_tab_media_title,
                                                    defer_background_tab_media,
                                                )
                                                .description(
                                                    s.settings_defer_bg_tab_media_description,
                                                )
                                                .palette(palette)
                                                .on_click(on_toggle_defer_bg_tab_media),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-idle-unload",
                                        tabs_idle_unload_match,
                                        move || {
                                            div().w_full().pb(px(16.0)).child(
                                                SettingRow::new(
                                                    "setting-idle-unload",
                                                    s.settings_idle_unload_title,
                                                    idle_unload_control,
                                                )
                                                .description(s.settings_idle_unload_description)
                                                .palette(palette),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-row-auto-load",
                                        tabs_auto_load_match,
                                        move || {
                                            div().w_full().pb(px(16.0)).child(
                                                SettingToggleRow::new(
                                                    "setting-auto-load-unloaded-tabs",
                                                    s.settings_auto_load_unloaded_tabs_title,
                                                    auto_load_unloaded_tabs,
                                                )
                                                .description(
                                                    s.settings_auto_load_unloaded_tabs_description,
                                                )
                                                .palette(palette)
                                                .on_click(on_toggle_auto_load_unloaded),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                        },
                    )
                    .fast(true),
                )
        })
        .fast(true);

        let matched_set: HashSet<ShortcutAction> =
            matches.shortcut_actions.clone().into_iter().collect();
        let all_shortcuts_default = shortcuts.is_all_default() && link_clicks.is_all_default();
        let shortcuts_section =
            AnimatedCollapse::new("search-section-shortcuts", has_shortcuts, move || {
                let mut header_row = div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(26.0))
                            .line_height(px(34.0))
                            .text_color(palette.text_strong)
                            .child(s.settings_section_shortcuts),
                    );
                if !is_searching {
                    header_row = header_row.child(
                        div()
                            .flex_shrink_0()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(
                                Button::new(
                                    "setting-shortcuts-reset-all",
                                    s.settings_shortcuts_reset_all,
                                )
                                .size(ButtonSize::Sm)
                                .icon(IconGlyph::RotateCw)
                                .disabled(all_shortcuts_default)
                                .palette(palette)
                                .on_click(on_reset_all_shortcuts),
                            ),
                    );
                }

                let mut col = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .pb(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(header_row)
                            .child(Divider::dialog().palette(palette)),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "shortcuts-caption-collapse",
                            !is_searching,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    CaptionText::new(s.settings_shortcuts_description)
                                        .palette(palette),
                                )
                            },
                        )
                        .fast(true),
                    );

                let mut on_toggle_numbered_opt = Some(on_toggle_numbered_shortcuts);
                for (block_idx, &block) in SHORTCUT_SETTINGS_BLOCKS.iter().enumerate() {
                    let (direct_group, collapsible_group) = match block {
                        ShortcutSettingsBlockSpec::Tabs {
                            direct_group,
                            collapsible_group,
                        } => (direct_group, collapsible_group),
                        ShortcutSettingsBlockSpec::Flat { group } => (group, None),
                    };

                    let direct_actions: Vec<ShortcutAction> = ShortcutAction::ALL
                        .iter()
                        .copied()
                        .filter(|a| a.group() == direct_group)
                        .collect();
                    let direct_has_match = direct_actions.iter().any(|a| matched_set.contains(a));
                    let sub_has_match = collapsible_group.is_some_and(|sg| {
                        ShortcutAction::ALL
                            .iter()
                            .any(|a| a.group() == sg && matched_set.contains(a))
                    });
                    let group_open = direct_has_match || sub_has_match;

                    let matched_in_group = matched_set.clone();
                    let shortcuts_g = shortcuts.clone();
                    let edit_g = shortcut_edit.clone();
                    let start_g = on_start_record_shortcut.clone();
                    let rem_g = on_remove_shortcut.clone();
                    let reset_g = on_reset_shortcut_action.clone();
                    let conf_g = confirm_rc.clone();
                    let can_g = cancel_rc.clone();
                    let toggle_numbered =
                        collapsible_group.and_then(|_| on_toggle_numbered_opt.take());

                    col = col.child(
                        AnimatedCollapse::new(
                            SharedString::from(format!("search-shortcut-group-{block_idx}")),
                            group_open,
                            move || {
                                let mut group_col = div().w_full().pb(px(10.0)).flex().flex_col();
                                if block_idx > 0 {
                                    group_col = group_col.pt(px(6.0));
                                }
                                group_col = group_col.child(
                                    div().pb(px(10.0)).child(
                                        SectionHeader::new(shortcut_group_title(direct_group, s))
                                            .palette(palette),
                                    ),
                                );
                                for action in direct_actions {
                                    let action_open = matched_in_group.contains(&action);
                                    let key_id = action.config_key();
                                    let sc = shortcuts_g.clone();
                                    let ed = edit_g.clone();
                                    let st = start_g.clone();
                                    let rm = rem_g.clone();
                                    let rs = reset_g.clone();
                                    let cf = conf_g.clone();
                                    let cn = can_g.clone();
                                    group_col = group_col.child(
                                        AnimatedCollapse::new(
                                            SharedString::from(format!(
                                                "search-shortcut-row-{key_id}"
                                            )),
                                            action_open,
                                            move || {
                                                div().w_full().pb(px(10.0)).child(
                                                    build_shortcut_action_row(
                                                        action, &sc, &ed, language, palette, &st,
                                                        &rm, &rs, &cf, &cn,
                                                    ),
                                                )
                                            },
                                        )
                                        .fast(true),
                                    );
                                }

                                if let Some(sub_group) = collapsible_group {
                                    if is_searching {
                                        for &action in ShortcutAction::ALL {
                                            if action.group() != sub_group {
                                                continue;
                                            }
                                            let action_open = matched_in_group.contains(&action);
                                            let key_id = action.config_key();
                                            let sc = shortcuts_g.clone();
                                            let ed = edit_g.clone();
                                            let st = start_g.clone();
                                            let rm = rem_g.clone();
                                            let rs = reset_g.clone();
                                            let cf = conf_g.clone();
                                            let cn = can_g.clone();
                                            group_col = group_col.child(
                                                AnimatedCollapse::new(
                                                    SharedString::from(format!(
                                                        "search-shortcut-row-{key_id}"
                                                    )),
                                                    action_open,
                                                    move || {
                                                        div().w_full().pb(px(10.0)).child(
                                                            build_shortcut_action_row(
                                                                action, &sc, &ed, language,
                                                                palette, &st, &rm, &rs, &cf, &cn,
                                                            ),
                                                        )
                                                    },
                                                )
                                                .fast(true),
                                            );
                                        }
                                    } else {
                                        let active_in_sub = match &edit_g {
                                            ShortcutEditState::Recording { action, .. }
                                            | ShortcutEditState::Conflict { action, .. } => {
                                                action.group() == sub_group
                                            }
                                            ShortcutEditState::Idle => false,
                                        };
                                        let show_sub = numbered_shortcuts_expanded || active_in_sub;
                                        let sub_count = ShortcutAction::ALL
                                            .iter()
                                            .filter(|a| a.group() == sub_group)
                                            .count();
                                        let sc_sub = shortcuts_g.clone();
                                        let ed_sub = edit_g.clone();
                                        let st_sub = start_g.clone();
                                        let rm_sub = rem_g.clone();
                                        let rs_sub = reset_g.clone();
                                        let cf_sub = conf_g.clone();
                                        let cn_sub = can_g.clone();
                                        let mut disc = DisclosureCard::new(
                                            "setting-shortcuts-numbered-tabs",
                                            shortcut_group_title(sub_group, s),
                                            show_sub,
                                        )
                                        .badge(sub_count.to_string())
                                        .palette(palette)
                                        .body_fn(move || {
                                            let mut sub_list =
                                                div().w_full().flex().flex_col().gap(px(10.0));
                                            for &action in ShortcutAction::ALL {
                                                if action.group() == sub_group {
                                                    sub_list =
                                                        sub_list.child(build_shortcut_action_row(
                                                            action, &sc_sub, &ed_sub, language,
                                                            palette, &st_sub, &rm_sub, &rs_sub,
                                                            &cf_sub, &cn_sub,
                                                        ));
                                                }
                                            }
                                            sub_list
                                        });
                                        if let Some(toggle_cb) = toggle_numbered {
                                            disc = disc.on_toggle(toggle_cb);
                                        }
                                        group_col = group_col.child(
                                            div()
                                                .w_full()
                                                .on_mouse_down(
                                                    gpui::MouseButton::Left,
                                                    |_, _, cx| cx.stop_propagation(),
                                                )
                                                .child(disc),
                                        );
                                    }
                                }

                                group_col
                            },
                        )
                        .fast(true),
                    );
                }

                col = col.child(
                    AnimatedCollapse::new("search-shortcuts-mouse-group", has_mouse, move || {
                        let badge = move |label: &'static str| {
                            div()
                                .flex_shrink_0()
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(palette.card_bg)
                                .border_1()
                                .border_color(palette.card_border)
                                .text_size(px(12.5))
                                .line_height(px(16.0))
                                .text_color(palette.text_strong)
                                .child(label)
                        };
                        let mut mouse_col = div()
                            .w_full()
                            .pt(px(6.0))
                            .pb(px(10.0))
                            .flex()
                            .flex_col()
                            .child(
                                div().pb(px(10.0)).child(
                                    SectionHeader::new(s.settings_shortcuts_group_mouse)
                                        .palette(palette),
                                ),
                            );

                        for &action in LinkOpenAction::ALL {
                            let row_visible = mouse_link_action_matches.contains(&action);
                            let lc = link_clicks.clone();
                            let le = link_click_edit.clone();
                            let tog_cb = on_toggle_link_click_picker.clone();
                            let dis_cb = on_dismiss_link_click_picker.clone();
                            let sel_cb = on_select_link_click_gesture.clone();
                            let rem_cb = on_remove_link_click_gesture.clone();
                            let res_cb = on_reset_link_click_action.clone();
                            let cfm_cb = confirm_link_rc.clone();
                            let can_cb = cancel_link_rc.clone();
                            let collapse_id = SharedString::from(format!(
                                "search-mouse-link-action-{}",
                                action.config_key()
                            ));
                            mouse_col = mouse_col.child(
                                AnimatedCollapse::new(collapse_id, row_visible, move || {
                                    div()
                                        .w_full()
                                        .pb(px(10.0))
                                        .child(build_link_click_action_row(
                                            action, &lc, &le, language, palette, &tog_cb, &dis_cb,
                                            &sel_cb, &rem_cb, &res_cb, &cfm_cb, &can_cb,
                                        ))
                                })
                                .fast(true),
                            );
                        }

                        mouse_col
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-alt-click",
                                    mouse_alt_click_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingToggleRow::new(
                                                "setting-alt-click-toggle-tab-load",
                                                s.settings_alt_click_toggle_tab_load_title,
                                                alt_click_toggle_tab_load,
                                            )
                                            .as_switch()
                                            .description(
                                                s.settings_alt_click_toggle_tab_load_description,
                                            )
                                            .palette(palette)
                                            .on_click(on_toggle_alt_click_toggle_tab_load),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-close-tab",
                                    mouse_close_tab_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingToggleRow::new(
                                                "setting-middle-click-close-tab",
                                                s.gesture_close_tab_title,
                                                middle_click_close_tab,
                                            )
                                            .as_switch()
                                            .palette(palette)
                                            .on_click(on_toggle_middle_click_close_tab),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-tab-menu",
                                    mouse_tab_menu_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingRow::new(
                                                "gesture-tab-context-menu",
                                                s.gesture_tab_menu_title,
                                                badge(s.gesture_tab_menu_badge),
                                            )
                                            .palette(palette),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-tab-drag",
                                    mouse_tab_drag_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingToggleRow::new(
                                                "setting-tab-drag-reorder",
                                                s.gesture_tab_drag_title,
                                                tab_drag_reorder,
                                            )
                                            .as_switch()
                                            .palette(palette)
                                            .on_click(on_toggle_tab_drag_reorder),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-nav-history",
                                    mouse_nav_history_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingRow::new(
                                                "gesture-nav-history-menu",
                                                s.gesture_nav_history_title,
                                                badge(s.gesture_nav_history_badge),
                                            )
                                            .palette(palette),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-bar-double-click",
                                    mouse_bar_double_click_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingRow::new(
                                                "gesture-bar-double-click",
                                                s.gesture_bar_double_click_title,
                                                badge(s.gesture_bar_double_click_badge),
                                            )
                                            .palette(palette),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-bar-drag-move",
                                    mouse_bar_drag_move_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingRow::new(
                                                "gesture-bar-drag-move",
                                                s.gesture_bar_drag_move_title,
                                                badge(s.gesture_bar_drag_move_badge),
                                            )
                                            .palette(palette),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-page-zoom-wheel",
                                    mouse_page_zoom_wheel_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingRow::new(
                                                "gesture-page-zoom-wheel",
                                                s.gesture_page_zoom_wheel_title,
                                                badge(s.gesture_page_zoom_wheel_badge),
                                            )
                                            .palette(palette),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                            .child(
                                AnimatedCollapse::new(
                                    "search-mouse-row-tab-bar-wheel",
                                    mouse_tab_bar_wheel_match,
                                    move || {
                                        div().w_full().pb(px(10.0)).child(
                                            SettingToggleRow::new(
                                                "setting-tab-bar-wheel-scroll",
                                                s.gesture_tab_bar_wheel_title,
                                                tab_bar_wheel_scroll,
                                            )
                                            .as_switch()
                                            .palette(palette)
                                            .on_click(on_toggle_tab_bar_wheel_scroll),
                                        )
                                    },
                                )
                                .fast(true),
                            )
                    })
                    .fast(true),
                );

                col = col.child(
                    AnimatedCollapse::new(
                        "search-shortcuts-builtin-keys-group",
                        has_builtin_keys,
                        move || {
                            let badge = move |label: &'static str| {
                                div()
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(palette.card_bg)
                                    .border_1()
                                    .border_color(palette.card_border)
                                    .text_size(px(12.5))
                                    .line_height(px(16.0))
                                    .text_color(palette.text_strong)
                                    .child(label)
                            };
                            div()
                                .w_full()
                                .pt(px(6.0))
                                .pb(px(10.0))
                                .flex()
                                .flex_col()
                                .child(
                                    div().pb(px(10.0)).child(
                                        SectionHeader::new(s.settings_shortcuts_group_builtin_keys)
                                            .palette(palette),
                                    ),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-builtin-key-row-escape",
                                        builtin_key_escape_match,
                                        move || {
                                            div().w_full().pb(px(10.0)).child(
                                                SettingRow::new(
                                                    "builtin-key-escape",
                                                    s.builtin_key_escape_title,
                                                    badge(s.builtin_key_escape_badge),
                                                )
                                                .palette(palette),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                                .child(
                                    AnimatedCollapse::new(
                                        "search-builtin-key-row-scroll",
                                        builtin_key_scroll_match,
                                        move || {
                                            div().w_full().pb(px(10.0)).child(
                                                SettingRow::new(
                                                    "builtin-key-scroll",
                                                    s.builtin_key_scroll_title,
                                                    badge(s.builtin_key_scroll_badge),
                                                )
                                                .palette(palette),
                                            )
                                        },
                                    )
                                    .fast(true),
                                )
                        },
                    )
                    .fast(true),
                );

                col
            })
            .fast(true);

        let empty_state = AnimatedCollapse::new("search-empty-state", is_empty, move || {
            div()
                .w_full()
                .py(px(72.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .child(
                    VectorIcon::new(IconGlyph::Search)
                        .size(28.0)
                        .color(palette.text_muted),
                )
                .child(
                    div()
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(palette.text_muted)
                        .child(s.settings_search_empty),
                )
        })
        .fast(true);

        let has_sites = matches.has_sites();
        let sites_section = render_sites_settings_section(
            SitesSettingsSectionData {
                palette,
                language,
                is_anonymous,
                is_searching,
                site_permissions,
                site_favicons,
                select_state,
                add_site: site_add_input,
                added_empty_sites,
                expanded_site_origins,
                expanded_default_groups,
                entering_site_origins,
                closing_sites,
                settled_closed_sites,
                entering_site_perms,
                closing_site_perms,
                settled_closed_site_perms,
                entering_site_zoom,
                closing_site_zoom,
                settled_closed_site_zoom,
                visible: has_sites,
                show_sites_group: matches.sites_show_overrides,
                show_default_zoom: matches.sites_show_default_zoom,
                matched_site_origins: matches.sites_matched_origins.clone(),
                matched_default_permissions: matches.sites_matched_defaults.clone(),
            },
            SitesSettingsSectionActions {
                on_toggle_select: on_toggle_site_select,
                on_dismiss_select: on_dismiss_site_select,
                on_set_site_permission,
                on_set_site_zoom,
                on_remove_site_permissions,
                on_request_clear_all_site_permissions,
                on_set_default_permission,
                on_set_default_zoom,
                on_reset_default_permissions,
                on_toggle_add_site_form,
                on_add_site_mouse_down,
                on_clear_add_site,
                on_submit_add_site,
                on_toggle_site_expanded,
                on_toggle_default_group_expanded,
            },
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(empty_state)
            .child(general_section)
            .child(search_section)
            .child(address_bar_section)
            .child(tabs_section)
            .child(sites_section)
            .child(shortcuts_section)
    };

    let mut scroll_col = div()
        .id("page-scroll-settings")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .overflow_y_scroll()
        .track_scroll(&scroll_handle)
        .on_scroll(|_, window, _| window.refresh());
    if !overlay_scrollbars {
        scroll_col = scroll_col.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX));
    }

    let scroll_pane = div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .child(
            scroll_col.child(
                div()
                    .w_full()
                    .max_w(px(SETTINGS_CONTENT_MAX_WIDTH_PX))
                    .flex_shrink_0()
                    .px(px(36.0))
                    .py(px(32.0))
                    .flex()
                    .flex_col()
                    .child(section_body)
                    .with_animation(
                        ("settings-section-enter", active_section.index()),
                        Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                        |el, t| el.opacity(t).mt(px(6.0 * (1.0 - t))),
                    ),
            ),
        )
        .child(
            VerticalScrollbar::new("page-scrollbar-settings", scroll_handle)
                .smooth_scroll(smooth_scroll)
                .overlay(overlay_scrollbars)
                .palette(palette),
        );

    let restart_msg = s.settings_restart_required_message;
    let restart_label = s.settings_restart_button;
    let restart_bar = AnimatedCollapse::new("settings-restart-bar", restart_required, move || {
        div()
            .w_full()
            .flex_shrink_0()
            .pt(px(8.0))
            .pb(px(16.0))
            .px(px(16.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .bg(palette.card_bg)
                    .border_1()
                    .border_color(palette.card_border)
                    .rounded(px(12.0))
                    .pl(px(16.0))
                    .pr(px(8.0))
                    .py(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .line_height(px(20.0))
                            .text_color(palette.text_primary)
                            .child(restart_msg),
                    )
                    .child(
                        div().flex_shrink_0().child(
                            Button::new("settings-restart-btn", restart_label)
                                .primary()
                                .icon(IconGlyph::RotateCw)
                                .size(ButtonSize::Md)
                                .palette(palette)
                                .on_click(on_restart_app),
                        ),
                    ),
            )
    });

    let right_pane = div()
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex()
        .flex_col()
        .child(scroll_pane)
        .child(restart_bar);

    div()
        .size_full()
        .flex()
        .flex_row()
        .bg(palette.window_bg)
        .text_color(palette.text_primary)
        .child(sidebar)
        .child(right_pane)
}
