use gpui::{
    Animation, AnimationExt, App, ClickEvent, IntoElement, MouseButton, MouseDownEvent,
    MouseUpEvent, RenderImage, ScrollHandle, ShapedLine, SharedString, Window, div, img,
    prelude::*, px,
};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vetra_core::{
    CivilDate, HistoryClearRange, HistoryEntryId, HistoryRetention, Language, ShortcutAction,
    ShortcutBindings, ShortcutGroup, TAB_MAX_WIDTH_LOWER_PX, TAB_MAX_WIDTH_UPPER_PX,
    TAB_MIN_WIDTH_LOWER_PX, TAB_MIN_WIDTH_UPPER_PX, TabId, TabMinWidth, format_shortcut_display,
};

use crate::credits_data::{
    FeaturedComponentSpec, STANDARD_LICENSE_TEXTS, THIRD_PARTY_CRATES, build_featured_components,
};
use crate::motion::{
    InteractiveMotion, PAGE_ENTER_DURATION, apply_press_tint, lerp_hsla, m3_emphasized_decelerate,
    spatial_fast_spring,
};
use crate::widgets::{
    ABOUT_APP_ICON_SIZE_PX, AnimatedCollapse, AnimatedHorizontalReveal, AppIcon, Button,
    ButtonSize, ButtonVariant, CaptionText, Checkbox, ClickHandler, DisclosureCard, Divider,
    FLUENT_SCROLLBAR_THICKNESS_PX, IconButton, IconGlyph, KeyValueRow, LicenseNoticeBox,
    SearchInput, SectionHeader, Select, SelectOption, SettingRow, SettingToggleRow,
    ShortcutActionRow, ShortcutAppendChipSpec, ShortcutBindingChipSpec, ShortcutConflictBanner,
    ShortcutEmptyChipSpec, SidebarNavItem, Slider, SliderChangeHandler, SmoothScrollHandle,
    TextInputMouseDownHandler, TextLink, UiLabel, UiPalette, VectorIcon, VerticalScrollbar,
};

pub const SETTINGS_SIDEBAR_WIDTH_PX: f32 = 236.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SettingsSection {
    #[default]
    General,
    TabsAndPanels,
    Shortcuts,
}

impl SettingsSection {
    pub const ALL: &'static [Self] = &[Self::General, Self::TabsAndPanels, Self::Shortcuts];

    pub const fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::TabsAndPanels => 1,
            Self::Shortcuts => 2,
        }
    }

    pub const fn id_suffix(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::TabsAndPanels => "tabs",
            Self::Shortcuts => "shortcuts",
        }
    }

    pub const fn icon(self) -> IconGlyph {
        match self {
            Self::General => IconGlyph::SlidersHorizontal,
            Self::TabsAndPanels => IconGlyph::PanelTop,
            Self::Shortcuts => IconGlyph::Keyboard,
        }
    }

    pub const fn title(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::General => s.settings_section_general,
            Self::TabsAndPanels => s.settings_section_tabs,
            Self::Shortcuts => s.settings_section_shortcuts,
        }
    }
}

pub type SelectSettingsSectionHandler = Rc<dyn Fn(&SettingsSection, &mut Window, &mut App)>;

pub type SelectDismissHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type LanguageSelectHandler = Rc<dyn Fn(&Language, &mut Window, &mut App)>;
pub type HistoryRetentionSelectHandler = Rc<dyn Fn(&HistoryRetention, &mut Window, &mut App)>;
pub type HistoryClearRangeSelectHandler = Rc<dyn Fn(&HistoryClearRange, &mut Window, &mut App)>;
pub type OpenUrlHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub const fn history_retention_label(
    retention: HistoryRetention,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match retention {
        HistoryRetention::Never => s.history_retention_never,
        HistoryRetention::Days1 => s.history_retention_1d,
        HistoryRetention::Days3 => s.history_retention_3d,
        HistoryRetention::Week1 => s.history_retention_1w,
        HistoryRetention::Weeks2 => s.history_retention_2w,
        HistoryRetention::Month1 => s.history_retention_1m,
        HistoryRetention::Months3 => s.history_retention_3m,
        HistoryRetention::Months6 => s.history_retention_6m,
        HistoryRetention::Year1 => s.history_retention_1y,
        HistoryRetention::Forever => s.history_retention_forever,
    }
}

pub const fn history_clear_range_label(
    range: HistoryClearRange,
    language: Language,
) -> &'static str {
    let s = language.strings();
    match range {
        HistoryClearRange::LastHour => s.history_clear_range_hour,
        HistoryClearRange::Today => s.history_clear_range_today,
        HistoryClearRange::Last7Days => s.history_clear_range_7d,
        HistoryClearRange::AllTime => s.history_clear_range_all,
    }
}
pub type ToggleSectionHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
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

struct PageShellConfig {
    scroll_id: &'static str,
    scrollbar_id: &'static str,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    overlay_scrollbars: bool,
    anim_id: &'static str,
    palette: UiPalette,
}

fn page_shell(cfg: PageShellConfig, content: impl IntoElement) -> impl IntoElement {
    let mut scroll_col = div()
        .id(cfg.scroll_id)
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .overflow_y_scroll()
        .track_scroll(&cfg.scroll_handle)
        .on_scroll(|_, window, _| window.refresh());
    if !cfg.overlay_scrollbars {
        scroll_col = scroll_col.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX));
    }

    div()
        .relative()
        .size_full()
        .bg(cfg.palette.window_bg)
        .text_color(cfg.palette.text_primary)
        .child(
            scroll_col.child(
                div()
                    .w_full()
                    .max_w(px(760.0))
                    .flex_shrink_0()
                    .px(px(36.0))
                    .py(px(32.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(content)
                    .with_animation(
                        cfg.anim_id,
                        Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                        |el, t| el.opacity(t).mt(px(8.0 * (1.0 - t))),
                    ),
            ),
        )
        .child(
            VerticalScrollbar::new(cfg.scrollbar_id, cfg.scroll_handle)
                .smooth_scroll(cfg.smooth_scroll)
                .overlay(cfg.overlay_scrollbars)
                .palette(cfg.palette),
        )
}

pub struct SettingsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub active_section: SettingsSection,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub language_select_open: bool,
    pub history_retention_select_open: bool,
    pub animations: bool,
    pub system_window_frame: bool,
    pub restore_previous_tabs: bool,
    pub history_retention: HistoryRetention,
    pub auto_hide_tabs: bool,
    pub auto_load_unloaded_tabs: bool,
    pub tab_min_width_lower_px: u16,
    pub tab_min_width: TabMinWidth,
    pub tab_max_width_px: u16,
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
}

pub struct SettingsPageActions {
    pub on_select_section: SelectSettingsSectionHandler,
    pub on_search_mouse_down: TextInputMouseDownHandler,
    pub on_clear_search: ClickHandler,
    pub on_toggle_language_select: ClickHandler,
    pub on_dismiss_language_select: SelectDismissHandler,
    pub on_select_language: LanguageSelectHandler,
    pub on_toggle_animations: ClickHandler,
    pub on_toggle_system_window_frame: ClickHandler,
    pub on_toggle_restore_tabs: ClickHandler,
    pub on_toggle_history_retention_select: ClickHandler,
    pub on_dismiss_history_retention_select: SelectDismissHandler,
    pub on_select_history_retention: HistoryRetentionSelectHandler,
    pub on_toggle_auto_hide: ClickHandler,
    pub on_toggle_auto_load_unloaded: ClickHandler,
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
        group: ShortcutGroup::NavigationAndWindow,
    },
];

fn shortcut_group_title(group: ShortcutGroup, s: &vetra_core::UiStrings) -> &'static str {
    match group {
        ShortcutGroup::Tabs => s.settings_shortcuts_group_tabs,
        ShortcutGroup::NumberedTabs => s.settings_shortcuts_group_numbered_tabs,
        ShortcutGroup::NavigationAndWindow => s.settings_shortcuts_group_navigation,
    }
}

pub fn normalize_settings_search_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars().flat_map(char::to_lowercase) {
        let ch = if ch == 'ё' { 'е' } else { ch };
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

pub fn settings_search_matches(query: &str, fields: &[&str]) -> bool {
    let norm_query = normalize_settings_search_text(query);
    if norm_query.is_empty() {
        return true;
    }
    let haystack = fields
        .iter()
        .map(|f| normalize_settings_search_text(f))
        .collect::<Vec<_>>()
        .join(" ");
    norm_query.split(' ').all(|term| haystack.contains(term))
}

struct SettingsSearchMatches {
    general_language: bool,
    general_animations: bool,
    general_system_frame: bool,
    general_restore_tabs: bool,
    general_history_retention: bool,
    general_file: bool,
    tabs_auto_hide: bool,
    tabs_auto_load: bool,
    tabs_min_width: bool,
    tabs_max_width: bool,
    shortcut_actions: Vec<ShortcutAction>,
}

impl SettingsSearchMatches {
    fn has_general(&self) -> bool {
        self.general_language
            || self.general_animations
            || self.general_system_frame
            || self.general_restore_tabs
            || self.general_history_retention
            || self.general_file
    }

    fn has_tabs(&self) -> bool {
        self.tabs_auto_hide || self.tabs_auto_load || self.tabs_min_width || self.tabs_max_width
    }

    fn is_empty(&self) -> bool {
        !self.has_general() && !self.has_tabs() && self.shortcut_actions.is_empty()
    }
}

fn collect_settings_search_matches(
    query: &str,
    language: Language,
    settings_path: &str,
    shortcuts: &ShortcutBindings,
) -> SettingsSearchMatches {
    let s = language.strings();
    let general_title = s.settings_section_general;
    let tabs_title = s.settings_section_tabs;
    let shortcuts_title = s.settings_section_shortcuts;

    let mut shortcut_actions = Vec::new();
    for &action in ShortcutAction::ALL {
        let group_title = shortcut_group_title(action.group(), s);
        let action_title = action.title(language);
        let mut fields: Vec<String> = vec![
            shortcuts_title.to_string(),
            group_title.to_string(),
            action_title.to_string(),
        ];
        for raw in shortcuts.shortcuts_for(action) {
            fields.push(raw.clone());
            if let Some(display) = format_shortcut_display(raw) {
                fields.push(display);
            }
        }
        let field_refs: Vec<&str> = fields.iter().map(String::as_str).collect();
        if settings_search_matches(query, &field_refs) {
            shortcut_actions.push(action);
        }
    }

    SettingsSearchMatches {
        general_language: settings_search_matches(
            query,
            &[
                general_title,
                s.settings_language_title,
                s.settings_language_description,
                language.autonym(),
            ],
        ),
        general_animations: settings_search_matches(
            query,
            &[
                general_title,
                s.settings_animations_title,
                s.settings_animations_description,
            ],
        ),
        general_system_frame: settings_search_matches(
            query,
            &[
                general_title,
                s.settings_system_window_frame_title,
                s.settings_system_window_frame_description,
            ],
        ),
        general_restore_tabs: settings_search_matches(
            query,
            &[
                general_title,
                s.settings_restore_tabs_title,
                s.settings_restore_tabs_description,
            ],
        ),
        general_history_retention: {
            let mut fields = vec![
                general_title,
                s.settings_history_retention_title,
                s.settings_history_retention_description,
            ];
            for r in HistoryRetention::ALL {
                fields.push(history_retention_label(r, language));
            }
            settings_search_matches(query, &fields)
        },
        general_file: settings_search_matches(
            query,
            &[general_title, s.settings_file_label, settings_path],
        ),
        tabs_auto_hide: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_auto_hide_tabs_title,
                s.settings_auto_hide_tabs_description,
            ],
        ),
        tabs_auto_load: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_auto_load_unloaded_tabs_title,
                s.settings_auto_load_unloaded_tabs_description,
            ],
        ),
        tabs_min_width: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tab_min_width_title,
                s.settings_tab_min_width_description,
                s.settings_tab_min_width_auto,
            ],
        ),
        tabs_max_width: settings_search_matches(
            query,
            &[
                tabs_title,
                s.settings_tab_max_width_title,
                s.settings_tab_max_width_description,
            ],
        ),
        shortcut_actions,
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
        history_retention_select_open,
        animations,
        system_window_frame,
        restore_previous_tabs,
        history_retention,
        auto_hide_tabs,
        auto_load_unloaded_tabs,
        tab_min_width_lower_px,
        tab_min_width,
        tab_max_width_px,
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
    } = data;
    let SettingsPageActions {
        on_select_section,
        on_search_mouse_down,
        on_clear_search,
        on_toggle_language_select,
        on_dismiss_language_select,
        on_select_language,
        on_toggle_animations,
        on_toggle_system_window_frame,
        on_toggle_restore_tabs,
        on_toggle_history_retention_select,
        on_dismiss_history_retention_select,
        on_select_history_retention,
        on_toggle_auto_hide,
        on_toggle_auto_load_unloaded,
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
            .icon(section.icon())
            .palette(palette)
            .on_click(move |_, window, cx| cb(&section, window, cx)),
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
            collect_settings_search_matches(&search_query, language, &settings_path, &shortcuts)
        } else {
            SettingsSearchMatches {
                general_language: active_section == SettingsSection::General,
                general_animations: active_section == SettingsSection::General,
                general_system_frame: active_section == SettingsSection::General,
                general_restore_tabs: active_section == SettingsSection::General,
                general_history_retention: active_section == SettingsSection::General,
                general_file: active_section == SettingsSection::General,
                tabs_auto_hide: active_section == SettingsSection::TabsAndPanels,
                tabs_auto_load: active_section == SettingsSection::TabsAndPanels,
                tabs_min_width: active_section == SettingsSection::TabsAndPanels,
                tabs_max_width: active_section == SettingsSection::TabsAndPanels,
                shortcut_actions: if active_section == SettingsSection::Shortcuts {
                    ShortcutAction::ALL.to_vec()
                } else {
                    Vec::new()
                },
            }
        };
        let has_general = matches.has_general();
        let has_tabs = matches.has_tabs();
        let has_shortcuts = !matches.shortcut_actions.is_empty();
        let is_empty = is_searching && matches.is_empty();

        let confirm_rc: WindowActionCallback = Rc::new(move |window, cx| {
            let dummy = gpui::ClickEvent::default();
            on_confirm_shortcut_conflict(&dummy, window, cx);
        });
        let cancel_rc: WindowActionCallback = Rc::new(move |window, cx| {
            let dummy = gpui::ClickEvent::default();
            on_cancel_shortcut_edit(&dummy, window, cx);
        });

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
                            "search-row-restore-tabs",
                            matches.general_restore_tabs,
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
                        "search-row-auto-hide",
                        matches.tabs_auto_hide,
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
                        "search-row-auto-load",
                        matches.tabs_auto_load,
                        move || {
                            div().w_full().pb(px(16.0)).child(
                                SettingToggleRow::new(
                                    "setting-auto-load-unloaded-tabs",
                                    s.settings_auto_load_unloaded_tabs_title,
                                    auto_load_unloaded_tabs,
                                )
                                .description(s.settings_auto_load_unloaded_tabs_description)
                                .palette(palette)
                                .on_click(on_toggle_auto_load_unloaded),
                            )
                        },
                    )
                    .fast(true),
                )
                .child(
                    AnimatedCollapse::new(
                        "search-row-tab-min-width",
                        matches.tabs_min_width,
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
                        matches.tabs_max_width,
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
        })
        .fast(true);

        let matched_set: HashSet<ShortcutAction> = matches.shortcut_actions.into_iter().collect();
        let all_shortcuts_default = shortcuts.is_all_default();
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

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(empty_state)
            .child(general_section)
            .child(tabs_section)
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
                    .max_w(px(760.0))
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

pub struct UnloadedTabPageData {
    pub tab_id: TabId,
    pub palette: UiPalette,
    pub language: Language,
    pub title: String,
    pub url: String,
    pub favicon: Option<Arc<RenderImage>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnloadedTabCardSpec {
    display_title: String,
    url_subtitle: Option<String>,
    description: &'static str,
    load_button_label: &'static str,
}

fn unloaded_tab_card_spec(data: &UnloadedTabPageData) -> UnloadedTabCardSpec {
    let s = data.language.strings();
    let trimmed_title = data.title.trim();
    let trimmed_url = data.url.trim();
    let display_title = if !trimmed_title.is_empty() {
        trimmed_title.to_string()
    } else if !trimmed_url.is_empty() {
        trimmed_url.to_string()
    } else {
        s.new_tab.to_string()
    };
    let url_subtitle =
        (!trimmed_url.is_empty() && trimmed_url != display_title).then(|| trimmed_url.to_string());

    UnloadedTabCardSpec {
        display_title,
        url_subtitle,
        description: s.unloaded_tab_description,
        load_button_label: s.unloaded_tab_load_button,
    }
}

pub fn render_unloaded_tab_page(
    data: UnloadedTabPageData,
    on_load: ClickHandler,
) -> impl IntoElement {
    let spec = unloaded_tab_card_spec(&data);
    let UnloadedTabPageData {
        tab_id,
        palette,
        favicon,
        ..
    } = data;

    let leading_icon = if let Some(fav_img) = favicon {
        div()
            .w(px(20.0))
            .h(px(20.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(img(fav_img).w(px(18.0)).h(px(18.0)).opacity(0.82))
    } else {
        div()
            .w(px(20.0))
            .h(px(20.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_color(palette.text_muted)
            .child(VectorIcon::new(IconGlyph::Globe).size(18.0))
    };

    let mut title_block = div()
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(leading_icon)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(20.0))
                        .line_height(px(28.0))
                        .text_color(palette.text_strong)
                        .child(UiLabel::new(SharedString::from(spec.display_title))),
                ),
        );
    if let Some(url_text) = spec.url_subtitle {
        title_block = title_block.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_subtle)
                .child(UiLabel::new(SharedString::from(url_text))),
        );
    }

    let card = div()
        .w_full()
        .max_w(px(460.0))
        .px(px(28.0))
        .py(px(24.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(palette.card_border)
        .rounded(px(12.0))
        .child(title_block)
        .child(
            div()
                .w_full()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_muted)
                .child(spec.description),
        )
        .child(
            div().pt(px(4.0)).flex().flex_row().items_center().child(
                Button::new(("unloaded-tab-load-btn", tab_id.0), spec.load_button_label)
                    .primary()
                    .icon(IconGlyph::RotateCw)
                    .palette(palette)
                    .on_click(on_load),
            ),
        )
        .with_animation(
            ("unloaded-tab-card-enter", tab_id.0),
            Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
            |el, t| el.opacity(t).mt(px(8.0 * (1.0 - t))),
        );

    div()
        .id(("unloaded-tab-page", tab_id.0))
        .size_full()
        .px(px(24.0))
        .py(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(palette.window_bg)
        .text_color(palette.text_primary)
        .child(card)
}

pub struct NewTabPageData {
    pub palette: UiPalette,
    pub app_name: String,
}

pub fn render_new_tab_page(data: NewTabPageData) -> impl IntoElement {
    let NewTabPageData { palette, app_name } = data;

    let center_content = div()
        .pb(px(48.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .when_some(about_header_app_icon(), |row, icon| row.child(icon))
        .child(
            div()
                .text_size(px(30.0))
                .line_height(px(38.0))
                .text_color(palette.text_strong)
                .child(app_name),
        )
        .with_animation(
            "page-enter-newtab",
            Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
            |el, t| el.opacity(t).mt(px(10.0 * (1.0 - t))),
        );

    div()
        .relative()
        .size_full()
        .bg(palette.window_bg)
        .text_color(palette.text_primary)
        .flex()
        .items_center()
        .justify_center()
        .child(center_content)
}

pub const APP_AUTHOR_LABEL: &str = "Alexander Popov (AlexWayfer)";
pub const APP_AUTHOR_URL: &str = "https://github.com/AlexWayfer";
pub const ABOUT_KEY_VALUE_LABEL_WIDTH_PX: f32 = 132.0;

pub struct AboutPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub app_name: String,
    pub version: String,
    pub author_label: String,
    pub engine_display: String,
    pub profile_dir: String,
}

pub struct AboutPageActions {
    pub on_open_author_url: ClickHandler,
    pub on_open_profile_dir: ClickHandler,
    pub on_open_credits: ClickHandler,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AboutRowAction {
    None,
    AuthorUrl,
    ProfileDir,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AboutRowSpec {
    label: &'static str,
    value: String,
    action: AboutRowAction,
}

fn about_page_row_specs(data: &AboutPageData) -> Vec<AboutRowSpec> {
    let s = data.language.strings();
    vec![
        AboutRowSpec {
            label: s.about_version_label,
            value: data.version.clone(),
            action: AboutRowAction::None,
        },
        AboutRowSpec {
            label: s.about_author_label,
            value: data.author_label.clone(),
            action: AboutRowAction::AuthorUrl,
        },
        AboutRowSpec {
            label: s.about_engine_label,
            value: data.engine_display.clone(),
            action: AboutRowAction::None,
        },
        AboutRowSpec {
            label: s.about_license_label,
            value: "MIT OR Apache-2.0".to_string(),
            action: AboutRowAction::None,
        },
        AboutRowSpec {
            label: s.about_profile_label,
            value: data.profile_dir.clone(),
            action: AboutRowAction::ProfileDir,
        },
    ]
}

pub fn render_about_page(data: AboutPageData, actions: AboutPageActions) -> impl IntoElement {
    let row_specs = about_page_row_specs(&data);
    let AboutPageData {
        palette,
        language,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        app_name,
        ..
    } = data;
    let AboutPageActions {
        on_open_author_url,
        on_open_profile_dir,
        on_open_credits,
    } = actions;
    let mut on_author = Some(on_open_author_url);
    let mut on_profile = Some(on_open_profile_dir);
    let s = language.strings();

    let mut rows_col = div().w_full().flex().flex_col().gap(px(10.0));
    for spec in row_specs {
        let base_row = KeyValueRow::new(spec.label, spec.value)
            .label_width(ABOUT_KEY_VALUE_LABEL_WIDTH_PX)
            .palette(palette);
        let row = match spec.action {
            AboutRowAction::None => base_row,
            AboutRowAction::AuthorUrl => {
                if let Some(cb) = on_author.take() {
                    base_row.link("about-author-link", cb)
                } else {
                    base_row
                }
            }
            AboutRowAction::ProfileDir => {
                if let Some(cb) = on_profile.take() {
                    base_row.link("about-profile-dir-link", cb)
                } else {
                    base_row
                }
            }
        };
        rows_col = rows_col.child(row);
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .when_some(about_header_app_icon(), |row, icon| row.child(icon))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .line_height(px(36.0))
                                .text_color(palette.text_strong)
                                .child(app_name),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .line_height(px(22.0))
                                .text_color(palette.text_secondary)
                                .child(s.about_subtitle),
                        ),
                ),
        )
        .child(Divider::dialog().palette(palette))
        .child(rows_col)
        .child(Divider::dialog().palette(palette))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .text_size(px(15.0))
                .line_height(px(22.0))
                .child(
                    TextLink::new("about-credits-link", s.about_credits_link)
                        .palette(palette)
                        .on_click(on_open_credits),
                ),
        );

    page_shell(
        PageShellConfig {
            scroll_id: "page-scroll-about",
            scrollbar_id: "page-scrollbar-about",
            scroll_handle,
            smooth_scroll,
            overlay_scrollbars,
            anim_id: "page-enter-about",
            palette,
        },
        body,
    )
}

fn about_header_app_icon() -> Option<AppIcon> {
    Some(AppIcon::new(ABOUT_APP_ICON_SIZE_PX))
}

pub struct CreditsPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub engine_display: String,
    pub engine_source_label: Option<String>,
    pub engine_source_url: Option<String>,
    pub has_live_cef_pages: bool,
    pub expanded_ids: HashSet<String>,
}

pub struct CreditsPageActions {
    pub on_open_url: OpenUrlHandler,
    pub on_toggle_section: ToggleSectionHandler,
}

fn render_featured_component_card(
    spec: FeaturedComponentSpec,
    expanded: bool,
    show_license_label: &'static str,
    palette: UiPalette,
    on_open_url: &OpenUrlHandler,
    on_toggle_section: &ToggleSectionHandler,
) -> impl IntoElement {
    let toggle_key = format!("featured-{}", spec.id);
    let toggle_btn_id = SharedString::from(format!("credits-toggle-{}", spec.id));
    let reveal_anim_id = SharedString::from(format!("credits-reveal-{}", spec.id));

    let mut links_row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x(px(16.0))
        .gap_y(px(6.0))
        .text_size(px(14.0))
        .line_height(px(20.0));

    for link in spec.links {
        let target_url = link.target_url;
        let open_cb = on_open_url.clone();
        let link_el = TextLink::new(link.id, link.label)
            .palette(palette)
            .on_click(move |_, window, cx| open_cb(&target_url, window, cx));

        if let Some(prefix) = link.prefix {
            links_row = links_row.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(palette.text_muted)
                            .child(prefix),
                    )
                    .child(link_el),
            );
        } else {
            links_row = links_row.child(link_el);
        }
    }

    let toggle_cb = on_toggle_section.clone();
    let toggle_key_for_click = toggle_key;
    let toggle_btn_id_inner = toggle_btn_id.clone();
    let license_toggle = InteractiveMotion::new(toggle_btn_id, move |frame| {
        let cur_bg = apply_press_tint(
            lerp_hsla(palette.control_bg, palette.control_hover_bg, frame.hover),
            frame.press,
        );
        let cur_border = lerp_hsla(
            palette.control_border,
            palette.card_hover_border,
            frame.hover.max(frame.active * 0.5),
        );
        let cur_fg = lerp_hsla(palette.text_secondary, palette.text_strong, frame.hover);
        let chevron_angle = frame.active * std::f32::consts::PI;

        div()
            .id(toggle_btn_id_inner)
            .px(px(10.0))
            .py(px(4.0))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .rounded(px(6.0))
            .bg(cur_bg)
            .border_1()
            .border_color(cur_border)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(cur_fg)
            .child(show_license_label)
            .child(
                VectorIcon::new(IconGlyph::ChevronDown)
                    .size(14.0)
                    .color(cur_fg)
                    .rotate(chevron_angle),
            )
            .on_click(move |_, window, cx| toggle_cb(&toggle_key_for_click, window, cx))
    })
    .active(expanded)
    .active_spring(Some(spatial_fast_spring()));

    let mut upper = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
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
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .text_color(palette.text_strong)
                        .child(spec.title),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(9.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .bg(palette.control_bg)
                        .border_1()
                        .border_color(palette.control_border)
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(palette.text_secondary)
                        .child(spec.license_badge),
                ),
        )
        .child(
            div()
                .w_full()
                .min_w(px(0.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_secondary)
                .child(spec.description),
        )
        .child(links_row);

    if let Some(note) = spec.note {
        upper = upper.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_muted)
                .child(note),
        );
    }

    upper = upper.child(div().w_full().flex().flex_row().child(license_toggle));

    let lic_text = spec.license_text;
    div()
        .w_full()
        .px(px(16.0))
        .py(px(14.0))
        .flex()
        .flex_col()
        .rounded(px(10.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(if expanded {
            palette.card_hover_border
        } else {
            palette.card_border
        })
        .child(upper)
        .child(
            AnimatedCollapse::new(reveal_anim_id, expanded, move || {
                LicenseNoticeBox::new(lic_text).palette(palette)
            })
            .top_gap_px(10.0),
        )
}

pub fn render_credits_page(data: CreditsPageData, actions: CreditsPageActions) -> impl IntoElement {
    let CreditsPageData {
        palette,
        language,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        engine_display,
        engine_source_label,
        engine_source_url,
        has_live_cef_pages,
        expanded_ids,
    } = data;
    let CreditsPageActions {
        on_open_url,
        on_toggle_section,
    } = actions;
    let s = language.strings();

    let featured = build_featured_components(
        language,
        &engine_display,
        engine_source_label.as_deref(),
        engine_source_url.as_deref(),
        has_live_cef_pages,
    );

    let mut featured_col = div().w_full().flex().flex_col().gap(px(12.0));
    for spec in featured {
        let is_open = expanded_ids.contains(&format!("featured-{}", spec.id));
        featured_col = featured_col.child(render_featured_component_card(
            spec,
            is_open,
            s.credits_show_license,
            palette,
            &on_open_url,
            &on_toggle_section,
        ));
    }

    let all_crates_open = expanded_ids.contains("spoiler-all-crates");
    let toggle_crates_cb = on_toggle_section.clone();
    let open_url_crates = on_open_url.clone();
    let all_crates_badge = THIRD_PARTY_CRATES.len().to_string();
    let all_crates_card = DisclosureCard::new(
        "credits-spoiler-all-crates",
        s.credits_all_rust_crates_prefix,
        all_crates_open,
    )
    .badge(all_crates_badge)
    .palette(palette)
    .on_toggle(move |_, window, cx| toggle_crates_cb("spoiler-all-crates", window, cx))
    .body_fn(move || {
        let mut crates_list = div().w_full().flex().flex_col().gap(px(10.0));
        for (idx, pkg) in THIRD_PARTY_CRATES.iter().enumerate() {
            if idx > 0 {
                crates_list = crates_list.child(Divider::dialog().palette(palette));
            }
            let open_cb = open_url_crates.clone();
            let pkg_url = pkg.url;
            let link_id = SharedString::from(format!("crate-link-{idx}"));
            let label = format!("{} {}", pkg.name, pkg.version);

            let mut item = div().w_full().flex().flex_col().gap(px(4.0)).child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .child(
                        TextLink::new(link_id, label)
                            .palette(palette)
                            .on_click(move |_, window, cx| open_cb(pkg_url, window, cx)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(palette.text_secondary)
                            .child(pkg.license),
                    ),
            );

            if !pkg.notice.is_empty() {
                item = item.child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(palette.text_muted)
                        .child(pkg.notice),
                );
            }
            crates_list = crates_list.child(item);
        }
        crates_list
    });

    let std_licenses_open = expanded_ids.contains("spoiler-standard-licenses");
    let toggle_std_cb = on_toggle_section.clone();
    let toggle_sub_root = on_toggle_section.clone();
    let expanded_sub = expanded_ids.clone();
    let std_licenses_card = DisclosureCard::new(
        "credits-spoiler-standard-licenses",
        s.credits_standard_licenses_title,
        std_licenses_open,
    )
    .badge(STANDARD_LICENSE_TEXTS.len().to_string())
    .palette(palette)
    .on_toggle(move |_, window, cx| toggle_std_cb("spoiler-standard-licenses", window, cx))
    .body_fn(move || {
        let mut std_col = div().w_full().flex().flex_col().gap(px(10.0));
        for lic in STANDARD_LICENSE_TEXTS {
            let section_key = format!("std-lic-{}", lic.id);
            let sub_open = expanded_sub.contains(&section_key);
            let sub_toggle = toggle_sub_root.clone();
            let card_id = SharedString::from(format!("credits-std-lic-{}", lic.id));
            let lic_text = lic.text;
            let sub_card = DisclosureCard::new(card_id, lic.title, sub_open)
                .palette(palette)
                .on_toggle(move |_, window, cx| sub_toggle(&section_key, window, cx))
                .body_fn(move || LicenseNoticeBox::new(lic_text).palette(palette));
            std_col = std_col.child(sub_card);
        }
        std_col
    });

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(28.0))
                        .line_height(px(36.0))
                        .text_color(palette.text_strong)
                        .child(s.credits_title),
                )
                .child(
                    div()
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(palette.text_secondary)
                        .child(s.credits_subtitle),
                ),
        )
        .child(Divider::dialog().palette(palette))
        .child(SectionHeader::new(s.credits_section_core).palette(palette))
        .child(featured_col)
        .child(SectionHeader::new(s.credits_section_all_libraries).palette(palette))
        .child(all_crates_card)
        .child(std_licenses_card);

    page_shell(
        PageShellConfig {
            scroll_id: "page-scroll-credits",
            scrollbar_id: "page-scrollbar-credits",
            scroll_handle,
            smooth_scroll,
            overlay_scrollbars,
            anim_id: "page-enter-credits",
            palette,
        },
        body,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupCheckState {
    Unchecked,
    Indeterminate,
    Checked,
}

pub fn resolve_group_check_state(
    group_ids: &[HistoryEntryId],
    selected: &HashSet<HistoryEntryId>,
) -> GroupCheckState {
    if group_ids.is_empty() {
        return GroupCheckState::Unchecked;
    }
    let count = group_ids.iter().filter(|id| selected.contains(id)).count();
    if count == 0 {
        GroupCheckState::Unchecked
    } else if count == group_ids.len() {
        GroupCheckState::Checked
    } else {
        GroupCheckState::Indeterminate
    }
}

pub fn apply_history_item_toggle(
    selected: &mut HashSet<HistoryEntryId>,
    anchor: &mut Option<HistoryEntryId>,
    visible_ordered_ids: &[HistoryEntryId],
    clicked_id: HistoryEntryId,
    shift_range: bool,
) {
    if shift_range
        && let Some(anchor_id) = *anchor
        && let (Some(pos_a), Some(pos_b)) = (
            visible_ordered_ids.iter().position(|&id| id == anchor_id),
            visible_ordered_ids.iter().position(|&id| id == clicked_id),
        )
    {
        let should_select = !selected.contains(&clicked_id);
        let (lo, hi) = if pos_a <= pos_b {
            (pos_a, pos_b)
        } else {
            (pos_b, pos_a)
        };
        for &id in &visible_ordered_ids[lo..=hi] {
            if should_select {
                selected.insert(id);
            } else {
                selected.remove(&id);
            }
        }
        *anchor = Some(clicked_id);
        return;
    }

    if !selected.remove(&clicked_id) {
        selected.insert(clicked_id);
    }
    *anchor = Some(clicked_id);
}

pub fn apply_history_day_group_toggle(
    selected: &mut HashSet<HistoryEntryId>,
    group_ids: &[HistoryEntryId],
) {
    if group_ids.is_empty() {
        return;
    }
    let all_selected = group_ids.iter().all(|id| selected.contains(id));
    if all_selected {
        for &id in group_ids {
            selected.remove(&id);
        }
    } else {
        for &id in group_ids {
            selected.insert(id);
        }
    }
}

#[derive(Clone)]
pub struct HistoryEntryRowView {
    pub id: HistoryEntryId,
    pub time_text: String,
    pub title: String,
    pub url: String,
    pub favicon: Option<Arc<RenderImage>>,
    pub selected: bool,
}

#[derive(Clone)]
pub struct HistoryDayGroupView {
    pub date: CivilDate,
    pub heading: String,
    pub all_matching_ids: Vec<HistoryEntryId>,
    pub check_state: GroupCheckState,
    pub rows: Vec<HistoryEntryRowView>,
}

pub struct HistoryPageData {
    pub palette: UiPalette,
    pub language: Language,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub retention: HistoryRetention,
    pub clear_range: HistoryClearRange,
    pub clear_range_select_open: bool,
    pub total_entries_count: usize,
    pub selected_count: usize,
    pub remaining_hidden_count: usize,
    pub groups: Vec<HistoryDayGroupView>,
    pub search_query: String,
    pub search_focused: bool,
    pub search_cursor: usize,
    pub search_selection: Range<usize>,
    pub search_caret_active_at: Instant,
    pub search_text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub search_text_origin_x: Rc<RefCell<f32>>,
}

pub type OpenHistoryEntryHandler = Rc<dyn Fn(&(String, bool), &mut Window, &mut App)>;
pub type ToggleHistoryEntryHandler = Rc<dyn Fn(&(HistoryEntryId, bool), &mut Window, &mut App)>;
pub type ToggleHistoryDayGroupHandler = Rc<dyn Fn(&Vec<HistoryEntryId>, &mut Window, &mut App)>;

pub struct HistoryPageActions {
    pub on_search_mouse_down: TextInputMouseDownHandler,
    pub on_clear_search: ClickHandler,
    pub on_toggle_clear_range_select: ClickHandler,
    pub on_dismiss_clear_range_select: SelectDismissHandler,
    pub on_select_clear_range: HistoryClearRangeSelectHandler,
    pub on_request_clear_range: ClickHandler,
    pub on_open_settings: ClickHandler,
    pub on_open_entry: OpenHistoryEntryHandler,
    pub on_toggle_entry: ToggleHistoryEntryHandler,
    pub on_toggle_day_group: ToggleHistoryDayGroupHandler,
    pub on_delete_selected: ClickHandler,
    pub on_clear_selection: ClickHandler,
    pub on_show_more: ClickHandler,
}

pub fn render_history_page(data: HistoryPageData, actions: HistoryPageActions) -> impl IntoElement {
    let HistoryPageData {
        palette,
        language,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        retention,
        clear_range,
        clear_range_select_open,
        total_entries_count,
        selected_count,
        remaining_hidden_count,
        groups,
        search_query,
        search_focused,
        search_cursor,
        search_selection,
        search_caret_active_at,
        search_text_line,
        search_text_origin_x,
    } = data;
    let HistoryPageActions {
        on_search_mouse_down,
        on_clear_search,
        on_toggle_clear_range_select,
        on_dismiss_clear_range_select,
        on_select_clear_range,
        on_request_clear_range,
        on_open_settings,
        on_open_entry,
        on_toggle_entry,
        on_toggle_day_group,
        on_delete_selected,
        on_clear_selection,
        on_show_more,
    } = actions;
    let s = language.strings();

    let mut range_select = Select::new("history-clear-range-select", clear_range_select_open)
        .palette(palette)
        .on_toggle(on_toggle_clear_range_select)
        .on_dismiss(on_dismiss_clear_range_select);
    for candidate in HistoryClearRange::ALL {
        let opt_id = match candidate {
            HistoryClearRange::LastHour => "history-range-1h",
            HistoryClearRange::Today => "history-range-today",
            HistoryClearRange::Last7Days => "history-range-7d",
            HistoryClearRange::AllTime => "history-range-all",
        };
        let cb = on_select_clear_range.clone();
        range_select = range_select.option(
            SelectOption::new(
                opt_id,
                history_clear_range_label(candidate, language),
                candidate == clear_range,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }

    let clear_controls = div()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(range_select)
        .child(
            Button::new("history-clear-range-btn", s.history_clear_button)
                .size(ButtonSize::Lg)
                .icon(IconGlyph::Trash2)
                .disabled(total_entries_count == 0)
                .palette(palette)
                .on_click(on_request_clear_range),
        );

    let header = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(28.0))
                .line_height(px(36.0))
                .text_color(palette.text_strong)
                .child(s.history_title),
        )
        .child(clear_controls);

    let disabled_banner = AnimatedCollapse::new(
        "history-disabled-banner-collapse",
        retention == HistoryRetention::Never,
        move || {
            div()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(palette.card_border)
                .bg(palette.card_bg)
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(palette.text_muted)
                        .child(VectorIcon::new(IconGlyph::Info).size(15.0)),
                )
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(s.history_disabled_notice),
                )
                .child(
                    TextLink::new("history-open-settings-link", s.history_open_settings_link)
                        .palette(palette)
                        .on_click(on_open_settings),
                )
        },
    )
    .fast(true);

    let search_input = SearchInput::new("history-search-input", search_query.clone())
        .placeholder(s.history_search_placeholder)
        .focused(search_focused)
        .cursor(search_cursor)
        .selection(search_selection)
        .caret_active_at(search_caret_active_at)
        .text_metrics(search_text_line, search_text_origin_x)
        .palette(palette)
        .on_mouse_down(on_search_mouse_down)
        .on_clear(on_clear_search);

    let selected_label = language.format_history_selected_count(selected_count);
    let selection_bar = AnimatedCollapse::new(
        "history-selection-bar-collapse",
        selected_count > 0,
        move || {
            div()
                .w_full()
                .pl(px(14.0))
                .pr(px(8.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(palette.accent_border)
                .bg(lerp_hsla(palette.card_bg, palette.accent_bg, 0.22))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(palette.text_strong)
                        .child(selected_label),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            Button::new("history-clear-selection-btn", s.history_clear_selection)
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Md)
                                .palette(palette)
                                .on_click(on_clear_selection),
                        )
                        .child(
                            Button::new("history-delete-selected-btn", s.history_delete_selected)
                                .variant(ButtonVariant::Danger)
                                .size(ButtonSize::Md)
                                .icon(IconGlyph::Trash2)
                                .palette(palette)
                                .on_click(on_delete_selected),
                        ),
                )
        },
    )
    .fast(true);

    let mut content_col = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(header)
        .child(disabled_banner)
        .child(search_input)
        .child(selection_bar);

    if groups.is_empty() {
        let empty_msg = if search_query.trim().is_empty() {
            s.history_empty
        } else {
            s.history_search_empty
        };
        content_col = content_col.child(
            div()
                .w_full()
                .py(px(36.0))
                .px(px(20.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(palette.card_border)
                .bg(palette.card_bg)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(VectorIcon::new(IconGlyph::History).size(24.0)),
                )
                .child(
                    div()
                        .text_size(px(15.0))
                        .text_color(palette.text_muted)
                        .child(empty_msg),
                ),
        );
    } else {
        let mut groups_col = div().w_full().flex().flex_col().gap(px(14.0));
        for group in groups {
            let day_key = format!(
                "{:04}-{:02}-{:02}",
                group.date.year, group.date.month, group.date.day
            );
            let group_ids = group.all_matching_ids;
            let day_count_label = language.format_history_entries_count(group_ids.len());
            let group_cb_id = SharedString::from(format!("history-day-cb-{day_key}"));
            let on_day_toggle = on_toggle_day_group.clone();
            let group_checkbox =
                Checkbox::new(group_cb_id, group.check_state == GroupCheckState::Checked)
                    .indeterminate(group.check_state == GroupCheckState::Indeterminate)
                    .palette(palette)
                    .on_click(move |_, window, cx| on_day_toggle(&group_ids, window, cx));

            let day_header = div()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .border_b_1()
                .border_color(palette.divider)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_shrink_0()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(group_checkbox),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(palette.text_strong)
                                .truncate()
                                .child(group.heading),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(13.5))
                        .text_color(palette.text_muted)
                        .child(day_count_label),
                );

            let mut rows_col = div().w_full().p(px(4.0)).flex().flex_col().gap(px(2.0));
            for row in group.rows {
                let entry_id = row.id;
                let row_id = SharedString::from(format!("history-row-{}", entry_id.0));
                let cb_id = SharedString::from(format!("history-cb-{}", entry_id.0));
                let is_selected = row.selected;
                let time_text = row.time_text;
                let title = row.title;
                let url = row.url;
                let url_for_click = url.clone();
                let url_for_middle = url.clone();
                let favicon = row.favicon;

                let on_toggle_item = on_toggle_entry.clone();
                let on_open_click = on_open_entry.clone();
                let on_open_middle = on_open_entry.clone();

                let row_el = InteractiveMotion::new(row_id.clone(), move |frame| {
                    let selected_bg = lerp_hsla(palette.card_bg, palette.accent_bg, 0.24);
                    let base_bg = lerp_hsla(palette.card_bg, selected_bg, frame.active);
                    let hover_target = if is_selected {
                        lerp_hsla(selected_bg, palette.accent_hover_bg, 0.28)
                    } else {
                        palette.control_hover_bg
                    };
                    let blended = apply_press_tint(
                        lerp_hsla(base_bg, hover_target, frame.hover),
                        frame.press,
                    );
                    let paint_bg =
                        frame.active > 0.002 || frame.hover > 0.002 || frame.press > 0.002;

                    let leading_visual = if let Some(ref fav) = favicon {
                        img(fav.clone())
                            .w(px(16.0))
                            .h(px(16.0))
                            .flex_shrink_0()
                            .into_any_element()
                    } else {
                        div()
                            .w(px(16.0))
                            .h(px(16.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(palette.text_muted)
                            .child(VectorIcon::new(IconGlyph::Globe).size(15.0))
                            .into_any_element()
                    };

                    let toggle_cb = on_toggle_item.clone();
                    let open_cb = on_open_click.clone();
                    let open_mid_cb = on_open_middle.clone();
                    let click_url = url_for_click.clone();
                    let mid_url = url_for_middle.clone();

                    let mut row_div = div()
                        .id(row_id.clone())
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .on_mouse_down(MouseButton::Middle, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_mouse_up(MouseButton::Middle, move |_: &MouseUpEvent, window, cx| {
                            cx.stop_propagation();
                            open_mid_cb(&(mid_url.clone(), true), window, cx);
                        })
                        .on_click(move |event: &ClickEvent, window, cx| {
                            let mods = event.modifiers();
                            let in_new_tab = mods.control || mods.platform;
                            open_cb(&(click_url.clone(), in_new_tab), window, cx);
                        });

                    if paint_bg {
                        row_div = row_div.bg(blended);
                    }

                    row_div
                        .child(
                            div()
                                .flex_shrink_0()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_mouse_down(MouseButton::Middle, |_, _, cx| {
                                    cx.stop_propagation()
                                })
                                .child(
                                    Checkbox::new(cb_id.clone(), is_selected)
                                        .palette(palette)
                                        .on_click(move |ev: &ClickEvent, window, cx| {
                                            toggle_cb(
                                                &(entry_id, ev.modifiers().shift),
                                                window,
                                                cx,
                                            );
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .w(px(44.0))
                                .flex_shrink_0()
                                .text_size(px(13.5))
                                .line_height(px(20.0))
                                .text_color(palette.text_muted)
                                .child(time_text.clone()),
                        )
                        .child(leading_visual)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    div()
                                        .w_full()
                                        .text_size(px(15.0))
                                        .line_height(px(20.0))
                                        .text_color(palette.text_primary)
                                        .truncate()
                                        .child(title.clone()),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .text_size(px(13.5))
                                        .line_height(px(18.0))
                                        .text_color(palette.text_muted)
                                        .truncate()
                                        .child(url.clone()),
                                ),
                        )
                })
                .active(is_selected)
                .active_spring(Some(spatial_fast_spring()));

                rows_col = rows_col.child(row_el);
            }

            let card = div()
                .w_full()
                .rounded(px(10.0))
                .border_1()
                .border_color(palette.card_border)
                .bg(palette.card_bg)
                .flex()
                .flex_col()
                .child(day_header)
                .child(rows_col);
            groups_col = groups_col.child(card);
        }
        content_col = content_col.child(groups_col);

        if remaining_hidden_count > 0 {
            content_col = content_col.child(
                div().w_full().pt(px(4.0)).flex().justify_center().child(
                    Button::new(
                        "history-show-more-btn",
                        language.format_history_show_more(remaining_hidden_count),
                    )
                    .size(ButtonSize::Lg)
                    .palette(palette)
                    .on_click(on_show_more),
                ),
            );
        }
    }

    page_shell(
        PageShellConfig {
            scroll_id: "page-scroll-history",
            scrollbar_id: "page-scrollbar-history",
            scroll_handle,
            smooth_scroll,
            overlay_scrollbars,
            anim_id: "page-enter-history",
            palette,
        },
        content_col,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::new_smooth_scroll_handle;
    use gpui::SvgRenderer;
    use std::sync::Arc;

    #[test]
    fn about_page_header_includes_app_icon_matched_to_heading_block() {
        let icon = about_header_app_icon()
            .expect("expected About page header to include the application icon");
        // Heading block height is 36px title + 4px gap + 22px subtitle = 62px, paired with a 64px icon slot.
        assert_eq!(icon.size_px(), 64.0);

        let renderer = SvgRenderer::new(Arc::new(()));
        let image = icon
            .rasterize(1.0, &renderer)
            .expect("expected About page header icon to rasterize cleanly");
        assert_eq!(i32::from(image.size(0).width), 64);
        assert_eq!(i32::from(image.size(0).height), 64);

        for lang in Language::ALL {
            let _element = render_about_page(
                AboutPageData {
                    palette: UiPalette::dark(),
                    language: *lang,
                    scroll_handle: ScrollHandle::new(),
                    smooth_scroll: new_smooth_scroll_handle(),
                    overlay_scrollbars: false,
                    app_name: "Vetra".to_string(),
                    version: "0.1.0".to_string(),
                    author_label: APP_AUTHOR_LABEL.to_string(),
                    engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
                    profile_dir: "D:\\Projects\\Vetra\\profile".to_string(),
                },
                AboutPageActions {
                    on_open_author_url: Box::new(|_, _, _| {}),
                    on_open_profile_dir: Box::new(|_, _, _| {}),
                    on_open_credits: Box::new(|_, _, _| {}),
                },
            )
            .into_any_element();
        }
    }

    #[test]
    fn about_page_rows_include_version_author_engine_license_profile_and_move_cef_source_to_credits()
     {
        let ru_data = AboutPageData {
            palette: UiPalette::dark(),
            language: Language::Russian,
            scroll_handle: ScrollHandle::new(),
            smooth_scroll: new_smooth_scroll_handle(),
            overlay_scrollbars: false,
            app_name: "Vetra".to_string(),
            version: "0.1.0".to_string(),
            author_label: APP_AUTHOR_LABEL.to_string(),
            engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
            profile_dir: "D:\\Projects\\Vetra\\profile".to_string(),
        };
        let ru_rows = about_page_row_specs(&ru_data);
        assert_eq!(
            ru_rows,
            vec![
                AboutRowSpec {
                    label: "Версия:",
                    value: "0.1.0".to_string(),
                    action: AboutRowAction::None,
                },
                AboutRowSpec {
                    label: "Автор:",
                    value: "Alexander Popov (AlexWayfer)".to_string(),
                    action: AboutRowAction::AuthorUrl,
                },
                AboutRowSpec {
                    label: "Движок:",
                    value: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
                    action: AboutRowAction::None,
                },
                AboutRowSpec {
                    label: "Лицензия:",
                    value: "MIT OR Apache-2.0".to_string(),
                    action: AboutRowAction::None,
                },
                AboutRowSpec {
                    label: "Профиль:",
                    value: "D:\\Projects\\Vetra\\profile".to_string(),
                    action: AboutRowAction::ProfileDir,
                },
            ]
        );
    }

    #[test]
    fn credits_page_renders_collapsed_and_expanded_sections_across_all_languages() {
        let mut expanded = HashSet::new();
        expanded.insert("featured-cef".to_string());
        expanded.insert("featured-lucide".to_string());
        expanded.insert("spoiler-all-crates".to_string());
        expanded.insert("spoiler-standard-licenses".to_string());
        expanded.insert("std-lic-mit".to_string());

        for lang in Language::ALL {
            for current_expanded in [HashSet::new(), expanded.clone()] {
                let _element = render_credits_page(
                    CreditsPageData {
                        palette: UiPalette::dark(),
                        language: *lang,
                        scroll_handle: ScrollHandle::new(),
                        smooth_scroll: new_smooth_scroll_handle(),
                        overlay_scrollbars: false,
                        engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)"
                            .to_string(),
                        engine_source_label: Some(
                            "github.com/vetra-browser/cef-builds".to_string(),
                        ),
                        engine_source_url: Some(
                            "https://github.com/vetra-browser/cef-builds".to_string(),
                        ),
                        has_live_cef_pages: true,
                        expanded_ids: current_expanded,
                    },
                    CreditsPageActions {
                        on_open_url: Rc::new(|_, _, _| {}),
                        on_toggle_section: Rc::new(|_, _, _| {}),
                    },
                )
                .into_any_element();
            }
        }
    }

    #[test]
    fn unloaded_tab_placeholder_pairs_favicon_with_site_title_without_redundant_heading() {
        use super::{
            UnloadedTabCardSpec, UnloadedTabPageData, render_unloaded_tab_page,
            unloaded_tab_card_spec,
        };

        let ru_with_url = UnloadedTabPageData {
            tab_id: TabId(7),
            palette: UiPalette::dark(),
            language: Language::Russian,
            title: "Rust Programming Language".to_string(),
            url: "https://www.rust-lang.org".to_string(),
            favicon: None,
        };
        assert_eq!(
            unloaded_tab_card_spec(&ru_with_url),
            UnloadedTabCardSpec {
                display_title: "Rust Programming Language".to_string(),
                url_subtitle: Some("https://www.rust-lang.org".to_string()),
                description: "Страница выгружена из памяти. Загрузите её снова, когда она понадобится.",
                load_button_label: "Загрузить",
            }
        );

        let en_same_title_and_url = UnloadedTabPageData {
            tab_id: TabId(8),
            palette: UiPalette::dark(),
            language: Language::English,
            title: "https://example.com".to_string(),
            url: "https://example.com".to_string(),
            favicon: None,
        };
        assert_eq!(
            unloaded_tab_card_spec(&en_same_title_and_url),
            UnloadedTabCardSpec {
                display_title: "https://example.com".to_string(),
                url_subtitle: None,
                description: "This page was unloaded from memory. Load it again whenever you need it.",
                load_button_label: "Load",
            }
        );

        for lang in Language::ALL {
            for (title, url) in [
                ("Rust Programming Language", "https://www.rust-lang.org"),
                ("https://example.com", "https://example.com"),
                ("", ""),
            ] {
                let _el = render_unloaded_tab_page(
                    UnloadedTabPageData {
                        tab_id: TabId(7),
                        palette: UiPalette::dark(),
                        language: *lang,
                        title: title.to_string(),
                        url: url.to_string(),
                        favicon: None,
                    },
                    Box::new(|_, _, _| {}),
                )
                .into_any_element();
            }
        }
    }

    #[test]
    fn settings_page_renders_shortcuts_recording_and_conflict_states_across_all_languages() {
        let mut custom = ShortcutBindings::default();
        let _ = custom.assign_shortcut(ShortcutAction::DuplicateTab, None, "Ctrl+Shift+D", false);

        let edit_states = [
            ShortcutEditState::Idle,
            ShortcutEditState::Recording {
                action: ShortcutAction::CloseTab,
                replace_index: Some(0),
            },
            ShortcutEditState::Recording {
                action: ShortcutAction::SelectTab3,
                replace_index: None,
            },
            ShortcutEditState::Conflict {
                action: ShortcutAction::UnloadTab,
                conflicting_action: ShortcutAction::CloseTab,
                pending: PendingShortcutOp::Assign {
                    replace_index: None,
                    shortcut: "ctrl+w".to_string(),
                },
            },
        ];

        for lang in Language::ALL {
            for &section in SettingsSection::ALL {
                for state in &edit_states {
                    let _el = render_settings_page(
                        SettingsPageData {
                            palette: UiPalette::dark(),
                            language: *lang,
                            active_section: section,
                            scroll_handle: ScrollHandle::new(),
                            smooth_scroll: new_smooth_scroll_handle(),
                            overlay_scrollbars: false,
                            language_select_open: false,
                            history_retention_select_open: false,
                            animations: true,
                            system_window_frame: false,
                            restore_previous_tabs: true,
                            history_retention: HistoryRetention::Forever,
                            auto_hide_tabs: false,
                            auto_load_unloaded_tabs: true,
                            tab_min_width_lower_px: 34,
                            tab_min_width: TabMinWidth::Px(80),
                            tab_max_width_px: 240,
                            shortcuts: custom.clone(),
                            shortcut_edit: state.clone(),
                            numbered_shortcuts_expanded: false,
                            restart_required: section == SettingsSection::General,
                            settings_path: "D:\\Projects\\Vetra\\profile\\settings.cfg".to_string(),
                            search_query: String::new(),
                            search_focused: false,
                            search_cursor: 0,
                            search_selection: 0..0,
                            search_caret_active_at: Instant::now(),
                            search_text_line: Rc::new(RefCell::new(None)),
                            search_text_origin_x: Rc::new(RefCell::new(0.0)),
                        },
                        SettingsPageActions {
                            on_select_section: Rc::new(|_, _, _| {}),
                            on_search_mouse_down: Box::new(|_, _, _| {}),
                            on_clear_search: Box::new(|_, _, _| {}),
                            on_toggle_language_select: Box::new(|_, _, _| {}),
                            on_dismiss_language_select: Box::new(|_, _, _| {}),
                            on_select_language: Rc::new(|_, _, _| {}),
                            on_toggle_animations: Box::new(|_, _, _| {}),
                            on_toggle_system_window_frame: Box::new(|_, _, _| {}),
                            on_toggle_restore_tabs: Box::new(|_, _, _| {}),
                            on_toggle_history_retention_select: Box::new(|_, _, _| {}),
                            on_dismiss_history_retention_select: Box::new(|_, _, _| {}),
                            on_select_history_retention: Rc::new(|_, _, _| {}),
                            on_toggle_auto_hide: Box::new(|_, _, _| {}),
                            on_toggle_auto_load_unloaded: Box::new(|_, _, _| {}),
                            on_change_tab_min_width: Rc::new(|_, _, _| {}),
                            on_change_tab_max_width: Rc::new(|_, _, _| {}),
                            on_start_record_shortcut: Rc::new(|_, _, _| {}),
                            on_remove_shortcut: Rc::new(|_, _, _| {}),
                            on_reset_shortcut_action: Rc::new(|_, _, _| {}),
                            on_reset_all_shortcuts: Box::new(|_, _, _| {}),
                            on_confirm_shortcut_conflict: Box::new(|_, _, _| {}),
                            on_cancel_shortcut_edit: Box::new(|_, _, _| {}),
                            on_toggle_numbered_shortcuts: Box::new(|_, _, _| {}),
                            on_restart_app: Box::new(|_, _, _| {}),
                            on_open_settings_file: Box::new(|_, _, _| {}),
                        },
                    )
                    .into_any_element();
                }
            }
        }
    }

    #[test]
    fn settings_search_normalizes_case_yo_and_matches_across_titles_and_shortcuts() {
        use super::{
            Language, ShortcutAction, ShortcutBindings, collect_settings_search_matches,
            normalize_settings_search_text,
        };

        assert_eq!(
            normalize_settings_search_text("  Вперёд   по  Вкладкам "),
            "вперед по вкладкам"
        );

        let bindings = ShortcutBindings::default();
        let ru_yo =
            collect_settings_search_matches("вперед", Language::Russian, "settings.cfg", &bindings);
        assert!(ru_yo.shortcut_actions.contains(&ShortcutAction::GoForward));

        let by_combo =
            collect_settings_search_matches("ctrl+w", Language::English, "settings.cfg", &bindings);
        assert!(
            by_combo
                .shortcut_actions
                .contains(&ShortcutAction::CloseTab)
        );

        let numbered =
            collect_settings_search_matches("tab 3", Language::English, "settings.cfg", &bindings);
        assert!(
            numbered
                .shortcut_actions
                .contains(&ShortcutAction::SelectTab3)
        );

        let width_ru = collect_settings_search_matches(
            "ширина вкладки",
            Language::Russian,
            "settings.cfg",
            &bindings,
        );
        assert!(width_ru.tabs_min_width);
        assert!(width_ru.tabs_max_width);
        assert!(!width_ru.general_language);

        let retention_ru = collect_settings_search_matches(
            "бессрочно",
            Language::Russian,
            "settings.cfg",
            &bindings,
        );
        assert!(retention_ru.general_history_retention);
        let hist_shortcut =
            collect_settings_search_matches("ctrl+h", Language::English, "settings.cfg", &bindings);
        assert!(
            hist_shortcut
                .shortcut_actions
                .contains(&ShortcutAction::OpenHistory)
        );

        let empty = collect_settings_search_matches(
            "zzzznotfound123",
            Language::English,
            "settings.cfg",
            &bindings,
        );
        assert!(empty.is_empty());
    }

    #[test]
    fn history_page_selection_supports_single_shift_range_and_day_group_toggles() {
        let ids = [
            HistoryEntryId(10),
            HistoryEntryId(9),
            HistoryEntryId(8),
            HistoryEntryId(7),
            HistoryEntryId(6),
        ];
        let mut selected = HashSet::new();
        let mut anchor = None;

        // Single click on index 1 (id 9)
        apply_history_item_toggle(&mut selected, &mut anchor, &ids, HistoryEntryId(9), false);
        assert_eq!(selected.len(), 1);
        assert!(selected.contains(&HistoryEntryId(9)));

        // Shift+Click on index 3 (id 7) checks range [9, 8, 7]
        apply_history_item_toggle(&mut selected, &mut anchor, &ids, HistoryEntryId(7), true);
        assert_eq!(
            selected,
            [HistoryEntryId(9), HistoryEntryId(8), HistoryEntryId(7)]
                .into_iter()
                .collect()
        );
        assert_eq!(
            resolve_group_check_state(&ids, &selected),
            GroupCheckState::Indeterminate
        );

        // Shift+Click on an already-selected item (id 8) unchecks range [7, 8]
        apply_history_item_toggle(&mut selected, &mut anchor, &ids, HistoryEntryId(8), true);
        assert_eq!(selected, [HistoryEntryId(9)].into_iter().collect());

        // Day group toggle: selects all when partially selected, then clears all when fully selected
        apply_history_day_group_toggle(&mut selected, &ids[..3]);
        assert_eq!(
            resolve_group_check_state(&ids[..3], &selected),
            GroupCheckState::Checked
        );
        apply_history_day_group_toggle(&mut selected, &ids[..3]);
        assert_eq!(
            resolve_group_check_state(&ids[..3], &selected),
            GroupCheckState::Unchecked
        );
    }

    #[test]
    fn history_page_renders_empty_and_grouped_states_in_all_languages() {
        for &lang in Language::ALL {
            for retention in [HistoryRetention::Forever, HistoryRetention::Never] {
                let _empty = render_history_page(
                    HistoryPageData {
                        palette: UiPalette::dark(),
                        language: lang,
                        scroll_handle: ScrollHandle::new(),
                        smooth_scroll: new_smooth_scroll_handle(),
                        overlay_scrollbars: false,
                        retention,
                        clear_range: HistoryClearRange::AllTime,
                        clear_range_select_open: false,
                        total_entries_count: 0,
                        selected_count: 0,
                        remaining_hidden_count: 0,
                        groups: Vec::new(),
                        search_query: String::new(),
                        search_focused: false,
                        search_cursor: 0,
                        search_selection: 0..0,
                        search_caret_active_at: Instant::now(),
                        search_text_line: Rc::new(RefCell::new(None)),
                        search_text_origin_x: Rc::new(RefCell::new(0.0)),
                    },
                    HistoryPageActions {
                        on_search_mouse_down: Box::new(|_, _, _| {}),
                        on_clear_search: Box::new(|_, _, _| {}),
                        on_toggle_clear_range_select: Box::new(|_, _, _| {}),
                        on_dismiss_clear_range_select: Box::new(|_, _, _| {}),
                        on_select_clear_range: Rc::new(|_, _, _| {}),
                        on_request_clear_range: Box::new(|_, _, _| {}),
                        on_open_settings: Box::new(|_, _, _| {}),
                        on_open_entry: Rc::new(|_, _, _| {}),
                        on_toggle_entry: Rc::new(|_, _, _| {}),
                        on_toggle_day_group: Rc::new(|_, _, _| {}),
                        on_delete_selected: Box::new(|_, _, _| {}),
                        on_clear_selection: Box::new(|_, _, _| {}),
                        on_show_more: Box::new(|_, _, _| {}),
                    },
                )
                .into_any_element();

                let _populated = render_history_page(
                    HistoryPageData {
                        palette: UiPalette::dark(),
                        language: lang,
                        scroll_handle: ScrollHandle::new(),
                        smooth_scroll: new_smooth_scroll_handle(),
                        overlay_scrollbars: false,
                        retention,
                        clear_range: HistoryClearRange::Today,
                        clear_range_select_open: true,
                        total_entries_count: 25,
                        selected_count: 1,
                        remaining_hidden_count: 24,
                        groups: vec![HistoryDayGroupView {
                            date: CivilDate {
                                year: 2026,
                                month: 12,
                                day: 22,
                            },
                            heading: "Today".to_string(),
                            all_matching_ids: vec![HistoryEntryId(1), HistoryEntryId(2)],
                            check_state: GroupCheckState::Indeterminate,
                            rows: vec![HistoryEntryRowView {
                                id: HistoryEntryId(1),
                                time_text: "22:30".to_string(),
                                title: "Rust Programming Language".to_string(),
                                url: "https://www.rust-lang.org/".to_string(),
                                favicon: None,
                                selected: true,
                            }],
                        }],
                        search_query: String::new(),
                        search_focused: false,
                        search_cursor: 0,
                        search_selection: 0..0,
                        search_caret_active_at: Instant::now(),
                        search_text_line: Rc::new(RefCell::new(None)),
                        search_text_origin_x: Rc::new(RefCell::new(0.0)),
                    },
                    HistoryPageActions {
                        on_search_mouse_down: Box::new(|_, _, _| {}),
                        on_clear_search: Box::new(|_, _, _| {}),
                        on_toggle_clear_range_select: Box::new(|_, _, _| {}),
                        on_dismiss_clear_range_select: Box::new(|_, _, _| {}),
                        on_select_clear_range: Rc::new(|_, _, _| {}),
                        on_request_clear_range: Box::new(|_, _, _| {}),
                        on_open_settings: Box::new(|_, _, _| {}),
                        on_open_entry: Rc::new(|_, _, _| {}),
                        on_toggle_entry: Rc::new(|_, _, _| {}),
                        on_toggle_day_group: Rc::new(|_, _, _| {}),
                        on_delete_selected: Box::new(|_, _, _| {}),
                        on_clear_selection: Box::new(|_, _, _| {}),
                        on_show_more: Box::new(|_, _, _| {}),
                    },
                )
                .into_any_element();
            }
        }
    }

    #[test]
    fn new_tab_page_renders_cleanly() {
        let _el = render_new_tab_page(NewTabPageData {
            palette: UiPalette::dark(),
            app_name: "Vetra".to_string(),
        })
        .into_any_element();
    }

    #[test]
    fn shortcuts_settings_places_numbered_tabs_disclosure_inside_tabs_before_navigation() {
        assert_eq!(
            SHORTCUT_SETTINGS_BLOCKS,
            &[
                ShortcutSettingsBlockSpec::Tabs {
                    direct_group: ShortcutGroup::Tabs,
                    collapsible_group: Some(ShortcutGroup::NumberedTabs),
                },
                ShortcutSettingsBlockSpec::Flat {
                    group: ShortcutGroup::NavigationAndWindow,
                },
            ]
        );
    }
}
