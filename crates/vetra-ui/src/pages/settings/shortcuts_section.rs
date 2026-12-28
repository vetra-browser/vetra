use gpui::{IntoElement, SharedString, div, prelude::*, px};
use std::collections::HashSet;
use std::rc::Rc;
use vetra_core::{
    Language, LinkClickBindings, LinkOpenAction, ShortcutAction, ShortcutBindings, ShortcutGroup,
};

use super::shortcuts::{
    SHORTCUT_SETTINGS_BLOCKS, ShortcutSettingsBlockSpec, build_link_click_action_row,
    build_shortcut_action_row, shortcut_group_title,
};
use super::types::{
    LinkClickEditState, LinkClickPickerDismissHandler, RemoveLinkClickGestureHandler,
    RemoveShortcutHandler, ResetLinkClickActionHandler, ResetShortcutActionHandler,
    SelectLinkClickGestureHandler, ShortcutEditState, StartShortcutRecordHandler,
    ToggleLinkClickPickerHandler, WindowActionCallback,
};
use crate::pages::SettingsSearchMatches;
use crate::widgets::{
    AnimatedCollapse, Button, ButtonSize, CaptionText, ClickHandler, DisclosureCard, Divider,
    IconGlyph, SectionHeader, SettingRow, SettingToggleRow, UiPalette,
};

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat shortcuts section search-match and toggle flags"
)]
pub(super) struct ShortcutsSectionInput {
    pub palette: UiPalette,
    pub language: Language,
    pub is_searching: bool,
    pub visible: bool,
    pub matched_shortcuts: HashSet<ShortcutAction>,
    pub has_mouse: bool,
    pub has_builtin_keys: bool,
    pub mouse_link_actions: Vec<LinkOpenAction>,
    pub mouse_alt_click: bool,
    pub mouse_close_tab: bool,
    pub mouse_tab_menu: bool,
    pub mouse_tab_drag: bool,
    pub mouse_nav_history: bool,
    pub mouse_bar_double_click: bool,
    pub mouse_bar_drag_move: bool,
    pub mouse_page_zoom_wheel: bool,
    pub mouse_tab_bar_wheel: bool,
    pub builtin_key_escape: bool,
    pub builtin_key_scroll: bool,
    pub alt_click_toggle_tab_load: bool,
    pub middle_click_close_tab: bool,
    pub tab_drag_reorder: bool,
    pub tab_bar_wheel_scroll: bool,
    pub link_clicks: LinkClickBindings,
    pub link_click_edit: LinkClickEditState,
    pub shortcuts: ShortcutBindings,
    pub shortcut_edit: ShortcutEditState,
    pub numbered_shortcuts_expanded: bool,
}

pub(super) struct ShortcutsSectionActions {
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
}

impl ShortcutsSectionInput {
    pub(super) fn from_page_data(
        matches: &SettingsSearchMatches,
        is_searching: bool,
        data: &super::types::SettingsPageData,
    ) -> Self {
        Self {
            palette: data.palette,
            language: data.language,
            is_searching,
            visible: matches.has_shortcuts(),
            matched_shortcuts: matches.shortcut_actions.iter().copied().collect(),
            has_mouse: matches.has_mouse(),
            has_builtin_keys: matches.has_builtin_keys(),
            mouse_link_actions: matches.mouse_link_actions.clone(),
            mouse_alt_click: matches.mouse_alt_click,
            mouse_close_tab: matches.mouse_close_tab,
            mouse_tab_menu: matches.mouse_tab_menu,
            mouse_tab_drag: matches.mouse_tab_drag,
            mouse_nav_history: matches.mouse_nav_history,
            mouse_bar_double_click: matches.mouse_bar_double_click,
            mouse_bar_drag_move: matches.mouse_bar_drag_move,
            mouse_page_zoom_wheel: matches.mouse_page_zoom_wheel,
            mouse_tab_bar_wheel: matches.mouse_tab_bar_wheel,
            builtin_key_escape: matches.builtin_key_escape,
            builtin_key_scroll: matches.builtin_key_scroll,
            alt_click_toggle_tab_load: data.alt_click_toggle_tab_load,
            middle_click_close_tab: data.middle_click_close_tab,
            tab_drag_reorder: data.tab_drag_reorder,
            tab_bar_wheel_scroll: data.tab_bar_wheel_scroll,
            link_clicks: data.link_clicks.clone(),
            link_click_edit: data.link_click_edit.clone(),
            shortcuts: data.shortcuts.clone(),
            shortcut_edit: data.shortcut_edit.clone(),
            numbered_shortcuts_expanded: data.numbered_shortcuts_expanded,
        }
    }
}

#[derive(Clone)]
struct ShortcutActionHandlers {
    start_record: StartShortcutRecordHandler,
    remove: RemoveShortcutHandler,
    reset_action: ResetShortcutActionHandler,
    confirm_conflict: WindowActionCallback,
    cancel_edit: WindowActionCallback,
}

fn wrap_click_as_window_cb(cb: ClickHandler) -> WindowActionCallback {
    Rc::new(move |window, cx| {
        let dummy = gpui::ClickEvent::default();
        cb(&dummy, window, cx);
    })
}

fn render_gesture_badge(label: &'static str, palette: &UiPalette) -> impl IntoElement + use<> {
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
}

fn render_gesture_badge_row(
    collapse_id: &'static str,
    visible: bool,
    row_id: &'static str,
    title: &'static str,
    badge_label: &'static str,
    palette: &UiPalette,
) -> impl IntoElement + use<> {
    let palette = *palette;
    AnimatedCollapse::new(collapse_id, visible, move || {
        div().w_full().pb(px(10.0)).child(
            SettingRow::new(row_id, title, render_gesture_badge(badge_label, &palette))
                .palette(palette),
        )
    })
    .fast(true)
}

fn render_shortcut_row_collapse(
    action: ShortcutAction,
    open: bool,
    shortcuts: ShortcutBindings,
    edit: ShortcutEditState,
    language: Language,
    palette: &UiPalette,
    handlers: ShortcutActionHandlers,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let key_id = action.config_key();
    AnimatedCollapse::new(
        SharedString::from(format!("search-shortcut-row-{key_id}")),
        open,
        move || {
            div().w_full().pb(px(10.0)).child(build_shortcut_action_row(
                action,
                &shortcuts,
                &edit,
                language,
                &palette,
                &handlers.start_record,
                &handlers.remove,
                &handlers.reset_action,
                &handlers.confirm_conflict,
                &handlers.cancel_edit,
            ))
        },
    )
    .fast(true)
}

#[expect(
    clippy::too_many_arguments,
    reason = "shortcuts section renderer receives flat UI state, palette, and callbacks"
)]
fn render_numbered_shortcuts_disclosure(
    sub_group: ShortcutGroup,
    numbered_shortcuts_expanded: bool,
    shortcuts: ShortcutBindings,
    edit: ShortcutEditState,
    language: Language,
    palette: &UiPalette,
    handlers: ShortcutActionHandlers,
    toggle_cb: Option<ClickHandler>,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    let active_in_sub = match &edit {
        ShortcutEditState::Recording { action, .. }
        | ShortcutEditState::Conflict { action, .. } => action.group() == sub_group,
        ShortcutEditState::Idle => false,
    };
    let show_sub = numbered_shortcuts_expanded || active_in_sub;
    let sub_count = ShortcutAction::ALL
        .iter()
        .filter(|a| a.group() == sub_group)
        .count();
    let mut disc = DisclosureCard::new(
        "setting-shortcuts-numbered-tabs",
        shortcut_group_title(sub_group, s),
        show_sub,
    )
    .badge(sub_count.to_string())
    .palette(palette)
    .body_fn(move || {
        let mut sub_list = div().w_full().flex().flex_col().gap(px(10.0));
        for &action in ShortcutAction::ALL {
            if action.group() == sub_group {
                sub_list = sub_list.child(build_shortcut_action_row(
                    action,
                    &shortcuts,
                    &edit,
                    language,
                    &palette,
                    &handlers.start_record,
                    &handlers.remove,
                    &handlers.reset_action,
                    &handlers.confirm_conflict,
                    &handlers.cancel_edit,
                ));
            }
        }
        sub_list
    });
    if let Some(cb) = toggle_cb {
        disc = disc.on_toggle(cb);
    }
    div()
        .w_full()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(disc)
}

#[expect(
    clippy::too_many_arguments,
    reason = "shortcuts section renderer receives flat UI state, palette, and callbacks"
)]
fn append_shortcut_sub_group(
    mut group_col: gpui::Div,
    sub_group: ShortcutGroup,
    is_searching: bool,
    numbered_shortcuts_expanded: bool,
    matched_in_group: &HashSet<ShortcutAction>,
    shortcuts: ShortcutBindings,
    edit: ShortcutEditState,
    language: Language,
    palette: &UiPalette,
    handlers: ShortcutActionHandlers,
    toggle_numbered: Option<ClickHandler>,
) -> gpui::Div {
    if is_searching {
        for &action in ShortcutAction::ALL {
            if action.group() == sub_group {
                group_col = group_col.child(render_shortcut_row_collapse(
                    action,
                    matched_in_group.contains(&action),
                    shortcuts.clone(),
                    edit.clone(),
                    language,
                    palette,
                    handlers.clone(),
                ));
            }
        }
        group_col
    } else {
        group_col.child(render_numbered_shortcuts_disclosure(
            sub_group,
            numbered_shortcuts_expanded,
            shortcuts,
            edit,
            language,
            palette,
            handlers,
            toggle_numbered,
        ))
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "shortcuts section renderer receives flat UI state, palette, and callbacks"
)]
fn render_shortcut_block(
    block_idx: usize,
    block: ShortcutSettingsBlockSpec,
    is_searching: bool,
    numbered_shortcuts_expanded: bool,
    matched_set: &HashSet<ShortcutAction>,
    shortcuts: &ShortcutBindings,
    edit: &ShortcutEditState,
    language: Language,
    palette: &UiPalette,
    handlers: &ShortcutActionHandlers,
    toggle_numbered: Option<ClickHandler>,
) -> impl IntoElement + use<> {
    let palette = *palette;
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

    let matched_in_group = matched_set.clone();
    let shortcuts_g = shortcuts.clone();
    let edit_g = edit.clone();
    let handlers_g = handlers.clone();
    let s = language.strings();

    AnimatedCollapse::new(
        SharedString::from(format!("search-shortcut-group-{block_idx}")),
        direct_has_match || sub_has_match,
        move || {
            let mut group_col = div().w_full().pb(px(10.0)).flex().flex_col();
            if block_idx > 0 {
                group_col = group_col.pt(px(6.0));
            }
            group_col =
                group_col.child(div().pb(px(10.0)).child(
                    SectionHeader::new(shortcut_group_title(direct_group, s)).palette(palette),
                ));
            for action in direct_actions {
                group_col = group_col.child(render_shortcut_row_collapse(
                    action,
                    matched_in_group.contains(&action),
                    shortcuts_g.clone(),
                    edit_g.clone(),
                    language,
                    &palette,
                    handlers_g.clone(),
                ));
            }
            if let Some(sub_group) = collapsible_group {
                group_col = append_shortcut_sub_group(
                    group_col,
                    sub_group,
                    is_searching,
                    numbered_shortcuts_expanded,
                    &matched_in_group,
                    shortcuts_g,
                    edit_g,
                    language,
                    &palette,
                    handlers_g,
                    toggle_numbered,
                );
            }
            group_col
        },
    )
    .fast(true)
}

struct MouseGestureActions {
    on_toggle_alt_click: ClickHandler,
    on_toggle_middle_click: ClickHandler,
    on_toggle_tab_drag: ClickHandler,
    on_toggle_tab_bar_wheel: ClickHandler,
    on_toggle_link_click_picker: ToggleLinkClickPickerHandler,
    on_dismiss_link_click_picker: LinkClickPickerDismissHandler,
    on_select_link_click_gesture: SelectLinkClickGestureHandler,
    on_remove_link_click_gesture: RemoveLinkClickGestureHandler,
    on_reset_link_click_action: ResetLinkClickActionHandler,
    confirm_link_rc: WindowActionCallback,
    cancel_link_rc: WindowActionCallback,
}

#[expect(
    clippy::too_many_arguments,
    reason = "shortcuts section renderer receives flat UI state, palette, and callbacks"
)]
fn render_mouse_toggle_row(
    collapse_id: &'static str,
    visible: bool,
    row_id: &'static str,
    title: &'static str,
    description: Option<&'static str>,
    checked: bool,
    palette: &UiPalette,
    on_click: ClickHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    AnimatedCollapse::new(collapse_id, visible, move || {
        let mut row = SettingToggleRow::new(row_id, title, checked)
            .as_switch()
            .palette(palette)
            .on_click(on_click);
        if let Some(desc) = description {
            row = row.description(desc);
        }
        div().w_full().pb(px(10.0)).child(row)
    })
    .fast(true)
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat mouse gesture toggle and search-match flags"
)]
struct MouseStaticFlags {
    alt_click: bool,
    middle_click: bool,
    tab_drag: bool,
    tab_bar_wheel: bool,
    m_alt: bool,
    m_close: bool,
    m_menu: bool,
    m_drag: bool,
    m_hist: bool,
    m_dbl: bool,
    m_move: bool,
    m_zoom: bool,
    m_wheel: bool,
}

fn append_link_click_rows(
    mut mouse_col: gpui::Div,
    link_actions: &[LinkOpenAction],
    link_clicks: &LinkClickBindings,
    link_click_edit: &LinkClickEditState,
    language: Language,
    palette: &UiPalette,
    actions: &MouseGestureActions,
) -> gpui::Div {
    let palette = *palette;
    for &action in LinkOpenAction::ALL {
        let row_visible = link_actions.contains(&action);
        let lc = link_clicks.clone();
        let le = link_click_edit.clone();
        let tog = actions.on_toggle_link_click_picker.clone();
        let dis = actions.on_dismiss_link_click_picker.clone();
        let sel = actions.on_select_link_click_gesture.clone();
        let rem = actions.on_remove_link_click_gesture.clone();
        let res = actions.on_reset_link_click_action.clone();
        let cfm = actions.confirm_link_rc.clone();
        let can = actions.cancel_link_rc.clone();
        let collapse_id =
            SharedString::from(format!("search-mouse-link-action-{}", action.config_key()));
        mouse_col = mouse_col.child(
            AnimatedCollapse::new(collapse_id, row_visible, move || {
                div()
                    .w_full()
                    .pb(px(10.0))
                    .child(build_link_click_action_row(
                        action, &lc, &le, language, &palette, &tog, &dis, &sel, &rem, &res, &cfm,
                        &can,
                    ))
            })
            .fast(true),
        );
    }
    mouse_col
}

fn append_mouse_gesture_rows(
    mouse_col: gpui::Div,
    flags: &MouseStaticFlags,
    language: Language,
    palette: &UiPalette,
    actions: MouseGestureActions,
) -> gpui::Div {
    let s = language.strings();
    mouse_col
        .child(render_mouse_toggle_row(
            "search-mouse-row-alt-click",
            flags.m_alt,
            "setting-alt-click-toggle-tab-load",
            s.settings_alt_click_toggle_tab_load_title,
            Some(s.settings_alt_click_toggle_tab_load_description),
            flags.alt_click,
            palette,
            actions.on_toggle_alt_click,
        ))
        .child(render_mouse_toggle_row(
            "search-mouse-row-close-tab",
            flags.m_close,
            "setting-middle-click-close-tab",
            s.gesture_close_tab_title,
            None,
            flags.middle_click,
            palette,
            actions.on_toggle_middle_click,
        ))
        .child(render_gesture_badge_row(
            "search-mouse-row-tab-menu",
            flags.m_menu,
            "gesture-tab-context-menu",
            s.gesture_tab_menu_title,
            s.gesture_tab_menu_badge,
            palette,
        ))
        .child(render_mouse_toggle_row(
            "search-mouse-row-tab-drag",
            flags.m_drag,
            "setting-tab-drag-reorder",
            s.gesture_tab_drag_title,
            None,
            flags.tab_drag,
            palette,
            actions.on_toggle_tab_drag,
        ))
        .child(render_gesture_badge_row(
            "search-mouse-row-nav-history",
            flags.m_hist,
            "gesture-nav-history-menu",
            s.gesture_nav_history_title,
            s.gesture_nav_history_badge,
            palette,
        ))
        .child(render_gesture_badge_row(
            "search-mouse-row-bar-double-click",
            flags.m_dbl,
            "gesture-bar-double-click",
            s.gesture_bar_double_click_title,
            s.gesture_bar_double_click_badge,
            palette,
        ))
        .child(render_gesture_badge_row(
            "search-mouse-row-bar-drag-move",
            flags.m_move,
            "gesture-bar-drag-move",
            s.gesture_bar_drag_move_title,
            s.gesture_bar_drag_move_badge,
            palette,
        ))
        .child(render_gesture_badge_row(
            "search-mouse-row-page-zoom-wheel",
            flags.m_zoom,
            "gesture-page-zoom-wheel",
            s.gesture_page_zoom_wheel_title,
            s.gesture_page_zoom_wheel_badge,
            palette,
        ))
        .child(render_mouse_toggle_row(
            "search-mouse-row-tab-bar-wheel",
            flags.m_wheel,
            "setting-tab-bar-wheel-scroll",
            s.gesture_tab_bar_wheel_title,
            None,
            flags.tab_bar_wheel,
            palette,
            actions.on_toggle_tab_bar_wheel,
        ))
}

fn render_mouse_gestures_group(
    input: &ShortcutsSectionInput,
    actions: MouseGestureActions,
) -> impl IntoElement {
    let palette = input.palette;
    let language = input.language;
    let s = language.strings();
    let link_actions = input.mouse_link_actions.clone();
    let link_clicks = input.link_clicks.clone();
    let link_click_edit = input.link_click_edit.clone();
    let flags = MouseStaticFlags {
        alt_click: input.alt_click_toggle_tab_load,
        middle_click: input.middle_click_close_tab,
        tab_drag: input.tab_drag_reorder,
        tab_bar_wheel: input.tab_bar_wheel_scroll,
        m_alt: input.mouse_alt_click,
        m_close: input.mouse_close_tab,
        m_menu: input.mouse_tab_menu,
        m_drag: input.mouse_tab_drag,
        m_hist: input.mouse_nav_history,
        m_dbl: input.mouse_bar_double_click,
        m_move: input.mouse_bar_drag_move,
        m_zoom: input.mouse_page_zoom_wheel,
        m_wheel: input.mouse_tab_bar_wheel,
    };

    AnimatedCollapse::new("search-shortcuts-mouse-group", input.has_mouse, move || {
        let mouse_col = div()
            .w_full()
            .pt(px(6.0))
            .pb(px(10.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .pb(px(10.0))
                    .child(SectionHeader::new(s.settings_shortcuts_group_mouse).palette(palette)),
            );
        let mouse_col = append_link_click_rows(
            mouse_col,
            &link_actions,
            &link_clicks,
            &link_click_edit,
            language,
            &palette,
            &actions,
        );
        append_mouse_gesture_rows(mouse_col, &flags, language, &palette, actions)
    })
    .fast(true)
}

fn render_builtin_keys_group(
    palette: &UiPalette,
    language: Language,
    visible: bool,
    escape_match: bool,
    scroll_match: bool,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    AnimatedCollapse::new("search-shortcuts-builtin-keys-group", visible, move || {
        div()
            .w_full()
            .pt(px(6.0))
            .pb(px(10.0))
            .flex()
            .flex_col()
            .child(div().pb(px(10.0)).child(
                SectionHeader::new(s.settings_shortcuts_group_builtin_keys).palette(palette),
            ))
            .child(render_gesture_badge_row(
                "search-builtin-key-row-escape",
                escape_match,
                "builtin-key-escape",
                s.builtin_key_escape_title,
                s.builtin_key_escape_badge,
                &palette,
            ))
            .child(render_gesture_badge_row(
                "search-builtin-key-row-scroll",
                scroll_match,
                "builtin-key-scroll",
                s.builtin_key_scroll_title,
                s.builtin_key_scroll_badge,
                &palette,
            ))
    })
    .fast(true)
}

fn render_shortcuts_header(
    palette: &UiPalette,
    language: Language,
    is_searching: bool,
    all_default: bool,
    on_reset_all_shortcuts: ClickHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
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
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    Button::new(
                        "setting-shortcuts-reset-all",
                        s.settings_shortcuts_reset_all,
                    )
                    .size(ButtonSize::Sm)
                    .icon(IconGlyph::RotateCw)
                    .danger_on_hover()
                    .disabled(all_default)
                    .palette(palette)
                    .on_click(on_reset_all_shortcuts),
                ),
        );
    }
    div()
        .pb(px(16.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(header_row)
        .child(Divider::dialog().palette(palette))
}

pub(super) fn render_shortcuts_section(
    input: ShortcutsSectionInput,
    actions: ShortcutsSectionActions,
) -> impl IntoElement {
    let palette = input.palette;
    let language = input.language;
    let s = language.strings();
    let all_default = input.shortcuts.is_all_default() && input.link_clicks.is_all_default();
    let shortcut_handlers = ShortcutActionHandlers {
        start_record: actions.start_record_shortcut,
        remove: actions.remove_shortcut,
        reset_action: actions.reset_shortcut_action,
        confirm_conflict: wrap_click_as_window_cb(actions.confirm_shortcut_conflict),
        cancel_edit: wrap_click_as_window_cb(actions.cancel_shortcut_edit),
    };
    let mouse_actions = MouseGestureActions {
        on_toggle_alt_click: actions.toggle_alt_click_toggle_tab_load,
        on_toggle_middle_click: actions.toggle_middle_click_close_tab,
        on_toggle_tab_drag: actions.toggle_tab_drag_reorder,
        on_toggle_tab_bar_wheel: actions.toggle_tab_bar_wheel_scroll,
        on_toggle_link_click_picker: actions.toggle_link_click_picker,
        on_dismiss_link_click_picker: actions.dismiss_link_click_picker,
        on_select_link_click_gesture: actions.select_link_click_gesture,
        on_remove_link_click_gesture: actions.remove_link_click_gesture,
        on_reset_link_click_action: actions.reset_link_click_action,
        confirm_link_rc: wrap_click_as_window_cb(actions.confirm_link_click_conflict),
        cancel_link_rc: wrap_click_as_window_cb(actions.cancel_link_click_edit),
    };

    AnimatedCollapse::new("search-section-shortcuts", input.visible, move || {
        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .child(render_shortcuts_header(
                &palette,
                language,
                input.is_searching,
                all_default,
                actions.reset_all_shortcuts,
            ))
            .child(
                AnimatedCollapse::new(
                    "shortcuts-caption-collapse",
                    !input.is_searching,
                    move || {
                        div().w_full().pb(px(16.0)).child(
                            CaptionText::new(s.settings_shortcuts_description).palette(palette),
                        )
                    },
                )
                .fast(true),
            );

        let mut on_toggle_numbered_opt = Some(actions.toggle_numbered_shortcuts);
        for (block_idx, &block) in SHORTCUT_SETTINGS_BLOCKS.iter().enumerate() {
            let toggle_numbered = matches!(
                block,
                ShortcutSettingsBlockSpec::Tabs {
                    collapsible_group: Some(_),
                    ..
                }
            )
            .then(|| on_toggle_numbered_opt.take())
            .flatten();
            col = col.child(render_shortcut_block(
                block_idx,
                block,
                input.is_searching,
                input.numbered_shortcuts_expanded,
                &input.matched_shortcuts,
                &input.shortcuts,
                &input.shortcut_edit,
                language,
                &palette,
                &shortcut_handlers,
                toggle_numbered,
            ));
        }

        col.child(render_mouse_gestures_group(&input, mouse_actions))
            .child(render_builtin_keys_group(
                &palette,
                language,
                input.has_builtin_keys,
                input.builtin_key_escape,
                input.builtin_key_scroll,
            ))
    })
    .fast(true)
}
