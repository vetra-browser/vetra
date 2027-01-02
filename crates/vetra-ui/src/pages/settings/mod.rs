mod address_bar_and_tabs;
mod general;
mod search_engines;
mod shortcuts;
mod shortcuts_section;
mod types;

#[cfg(test)]
pub(crate) use address_bar_and_tabs::{URL_PREVIEW_SAMPLE, url_parts_preview_segments};
pub(super) use shortcuts::shortcut_group_title;
#[cfg(test)]
pub(crate) use shortcuts::{SHORTCUT_SETTINGS_BLOCKS, ShortcutSettingsBlockSpec};
pub use types::*;

use address_bar_and_tabs::{
    AddressBarSectionActions, AddressBarSectionInput, TabsSectionActions, TabsSectionInput,
    render_address_bar_section, render_tabs_section,
};
use general::{GeneralSectionActions, GeneralSectionInput, render_general_section};
use gpui::{Animation, AnimationExt, IntoElement, SharedString, div, prelude::*, px};
use search_engines::{SearchSectionActions, SearchSectionInput, render_search_section};
use shortcuts_section::{ShortcutsSectionActions, ShortcutsSectionInput, render_shortcuts_section};
use vetra_core::{Language, LinkOpenAction, ShortcutAction, SitePermission};

use super::{
    SettingsSearchMatches, SitesSettingsSectionActions, SitesSettingsSectionData,
    collect_settings_search_matches_full, normalize_settings_search_text,
    render_sites_settings_section,
};
use crate::motion::{PAGE_ENTER_DURATION, lerp_hsla, m3_emphasized_decelerate};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, Button, ButtonSize, ClickHandler, Divider,
    FLUENT_SCROLLBAR_THICKNESS_PX, IconButton, IconGlyph, SearchInput, SectionHeader,
    SidebarNavItem, UiPalette, VectorIcon, VerticalScrollbar,
};

pub(super) struct GroupResetSpec {
    pub reveal_id: &'static str,
    pub button_id: &'static str,
    pub is_custom: bool,
    pub on_reset: ClickHandler,
}

pub(super) fn render_group_header_with_reset(
    title: &'static str,
    language: Language,
    palette: &UiPalette,
    reset: GroupResetSpec,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    div().pb(px(8.0)).child(
        div()
            .min_h(px(24.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(SectionHeader::new(title).palette(palette))
            .child(
                AnimatedHorizontalReveal::new(reset.reveal_id, reset.is_custom, move || {
                    IconButton::new(reset.button_id, IconGlyph::RotateCw)
                        .ghost()
                        .danger_on_hover()
                        .box_size(24.0)
                        .icon_size(13.0)
                        .palette(palette)
                        .tooltip(s.settings_downloads_folder_reset)
                        .on_click(reset.on_reset)
                })
                .leading_gap_px(6.0),
            ),
    )
}

pub(super) fn render_section_heading(
    title: &'static str,
    palette: &UiPalette,
) -> impl IntoElement + use<> {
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
                .child(title),
        )
        .child(Divider::dialog().palette(*palette))
}

pub(super) fn settings_row_collapse<E, F>(
    id: &'static str,
    open: bool,
    build: F,
) -> impl IntoElement
where
    E: IntoElement + 'static,
    F: FnOnce() -> E + 'static,
{
    AnimatedCollapse::new(id, open, move || div().w_full().pb(px(16.0)).child(build())).fast(true)
}

pub(super) fn settings_indented_row_collapse<E, F>(
    id: &'static str,
    open: bool,
    build: F,
) -> impl IntoElement
where
    E: IntoElement + 'static,
    F: FnOnce() -> E + 'static,
{
    AnimatedCollapse::new(id, open, move || {
        div().w_full().pl(px(20.0)).pb(px(16.0)).child(build())
    })
    .fast(true)
}

fn resolve_settings_matches(data: &SettingsPageData, is_searching: bool) -> SettingsSearchMatches {
    if is_searching {
        return collect_settings_search_matches_full(
            &data.search_query,
            data.language,
            &data.settings_path,
            &data.shortcuts,
            &data.link_clicks,
            &data.search_engines,
            &data.site_permissions,
        );
    }
    let active = data.active_section;
    let is_general = active == SettingsSection::General;
    let is_addr = active == SettingsSection::AddressBar;
    let is_tabs = active == SettingsSection::TabsAndPanels;
    let is_shortcuts = active == SettingsSection::Shortcuts;
    let is_sites = active == SettingsSection::Sites;

    SettingsSearchMatches {
        general_language: is_general,
        general_animations: is_general,
        general_system_frame: is_general,
        general_history_retention: is_general,
        general_downloads_folder: is_general,
        general_downloads_ask: is_general,
        general_file: is_general,
        search_engine_ids: if active == SettingsSection::Search {
            data.search_engines
                .entries()
                .iter()
                .map(|e| e.id.clone())
                .collect()
        } else {
            Vec::new()
        },
        search_find_bar_position: active == SettingsSection::Search,
        search_find_toggle_on_shortcut: active == SettingsSection::Search,
        address_bar_history_suggestions: is_addr,
        address_bar_bookmark_suggestions: is_addr,
        address_bar_inline_autocomplete: is_addr
            && (data.address_bar_history_suggestions || data.address_bar_bookmark_suggestions),
        address_bar_search_suggestions: is_addr,
        address_bar_search_suggestions_anonymous: is_addr && data.address_bar_search_suggestions,
        address_bar_url_parts: [is_addr; 6],
        tabs_restore_on_startup: is_tabs,
        tabs_unload_bg_on_startup: is_tabs && data.restore_previous_tabs,
        tabs_defer_bg_media: is_tabs,
        tabs_idle_unload: is_tabs,
        tabs_auto_load: is_tabs,
        tabs_prefer_related_on_close: is_tabs,
        tabs_close_tab_activation: is_tabs,
        shortcut_actions: if is_shortcuts {
            ShortcutAction::ALL.to_vec()
        } else {
            Vec::new()
        },
        mouse_link_actions: if is_shortcuts {
            LinkOpenAction::ALL.to_vec()
        } else {
            Vec::new()
        },
        mouse_alt_click: is_shortcuts,
        mouse_close_tab: is_shortcuts,
        mouse_tab_menu: is_shortcuts,
        mouse_tab_drag: is_shortcuts,
        mouse_nav_history: is_shortcuts,
        mouse_bar_double_click: is_shortcuts,
        mouse_bar_drag_move: is_shortcuts,
        mouse_page_zoom_wheel: is_shortcuts,
        mouse_tab_bar_wheel: is_shortcuts,
        builtin_key_escape: is_shortcuts,
        builtin_key_scroll: is_shortcuts,
        sites_show_overrides: is_sites,
        sites_show_default_zoom: is_sites,
        sites_matched_origins: if is_sites {
            data.site_permissions
                .all_site_origins()
                .into_iter()
                .collect()
        } else {
            Vec::new()
        },
        sites_matched_defaults: if is_sites {
            SitePermission::ALL.to_vec()
        } else {
            Vec::new()
        },
    }
}

fn render_settings_sidebar(
    data: &SettingsPageData,
    is_searching: bool,
    on_select_section: &SelectSettingsSectionHandler,
    on_search_mouse_down: crate::widgets::TextInputMouseDownHandler,
    on_clear_search: ClickHandler,
) -> impl IntoElement + use<> {
    let palette = data.palette;
    let language = data.language;
    let s = language.strings();
    let sidebar_bg = lerp_hsla(palette.window_bg, palette.card_bg, 0.38);

    let mut nav_list = div().w_full().flex().flex_col().gap(px(4.0));
    for &section in SettingsSection::ALL {
        let cb = on_select_section.clone();
        nav_list = nav_list.child(
            SidebarNavItem::new(
                SharedString::from(format!("settings-nav-{}", section.id_suffix())),
                section.title(language),
                !is_searching && section == data.active_section,
            )
            .icon(settings_section_icon(section))
            .palette(palette)
            .on_link_click(move |&disp, window, cx| cb(&(section, disp), window, cx)),
        );
    }

    let search_input = SearchInput::new("settings-search-input", data.search_query.clone())
        .placeholder(s.settings_search_placeholder)
        .focused(data.search_focused)
        .cursor(data.search_cursor)
        .selection(data.search_selection.clone())
        .caret_active_at(data.search_caret_active_at)
        .text_metrics(
            data.search_text_line.clone(),
            data.search_text_origin_x.clone(),
        )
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
            gpui::Styled::opacity,
        );

    div()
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
        .child(sidebar_content)
}

fn render_search_empty_state(
    palette: &UiPalette,
    language: Language,
    is_empty: bool,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    AnimatedCollapse::new("search-empty-state", is_empty, move || {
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
    .fast(true)
}

fn render_restart_bar(
    palette: &UiPalette,
    language: Language,
    restart_required: bool,
    on_restart_app: ClickHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    let restart_msg = s.settings_restart_required_message;
    let restart_label = s.settings_restart_button;
    AnimatedCollapse::new("settings-restart-bar", restart_required, move || {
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
    })
}

fn render_sites_section_from_page(
    matches: &SettingsSearchMatches,
    is_searching: bool,
    data: SettingsPageData,
    actions: SitesSettingsSectionActions,
) -> impl IntoElement {
    render_sites_settings_section(
        SitesSettingsSectionData {
            palette: data.palette,
            language: data.language,
            is_anonymous: data.is_anonymous,
            is_searching,
            site_permissions: data.site_permissions,
            site_favicons: data.site_favicons,
            select_state: data.select_state,
            add_site: data.site_add_input,
            added_empty_sites: data.added_empty_sites,
            expanded_site_origins: data.expanded_site_origins,
            expanded_default_groups: data.expanded_default_groups,
            entering_site_origins: data.entering_site_origins,
            closing_sites: data.closing_sites,
            settled_closed_sites: data.settled_closed_sites,
            entering_site_perms: data.entering_site_perms,
            closing_site_perms: data.closing_site_perms,
            settled_closed_site_perms: data.settled_closed_site_perms,
            entering_site_zoom: data.entering_site_zoom,
            closing_site_zoom: data.closing_site_zoom,
            settled_closed_site_zoom: data.settled_closed_site_zoom,
            visible: matches.has_sites(),
            show_sites_group: matches.sites_show_overrides,
            show_default_zoom: matches.sites_show_default_zoom,
            matched_site_origins: matches.sites_matched_origins.clone(),
            matched_default_permissions: matches.sites_matched_defaults.clone(),
        },
        actions,
    )
}

fn take_click(slot: &mut ClickHandler) -> ClickHandler {
    std::mem::replace(slot, Box::new(|_, _, _| {}))
}

fn take_dismiss(slot: &mut super::SelectDismissHandler) -> super::SelectDismissHandler {
    std::mem::replace(slot, Box::new(|_, _, _| {}))
}

fn build_general_and_search_sections(
    matches: &SettingsSearchMatches,
    data: &SettingsPageData,
    actions: &mut SettingsPageActions,
) -> (gpui::AnyElement, gpui::AnyElement) {
    let general_section = render_general_section(
        GeneralSectionInput::from_page_data(matches, data),
        GeneralSectionActions {
            toggle_language_select: take_click(&mut actions.toggle_language_select),
            dismiss_language_select: take_dismiss(&mut actions.dismiss_language_select),
            select_language: actions.select_language.clone(),
            toggle_animations: take_click(&mut actions.toggle_animations),
            toggle_system_window_frame: take_click(&mut actions.toggle_system_window_frame),
            toggle_history_retention_select: take_click(
                &mut actions.toggle_history_retention_select,
            ),
            dismiss_history_retention_select: take_dismiss(
                &mut actions.dismiss_history_retention_select,
            ),
            select_history_retention: actions.select_history_retention.clone(),
            choose_downloads_dir: take_click(&mut actions.choose_downloads_dir),
            reset_downloads_dir: take_click(&mut actions.reset_downloads_dir),
            toggle_ask_where_to_save_downloads: take_click(
                &mut actions.toggle_ask_where_to_save_downloads,
            ),
            open_settings_file: take_click(&mut actions.open_settings_file),
        },
    )
    .into_any_element();

    let search_section = render_search_section(
        SearchSectionInput {
            palette: data.palette,
            language: data.language,
            visible: matches.has_search(),
            overlay_scrollbars: data.overlay_scrollbars,
            search_engines: data.search_engines.clone(),
            list_scroll: data.search_engine_list_scroll.clone(),
            list_smooth_scroll: data.search_engine_list_smooth_scroll.clone(),
            items: data.search_engine_items.clone(),
            editor: data.search_engine_editor.clone(),
            matched_engine_ids: matches.search_engine_ids.clone(),
            show_find_bar_position: matches.search_find_bar_position,
            show_find_toggle_on_shortcut: matches.search_find_toggle_on_shortcut,
            find_bar_position: data.find_bar_position,
            find_bar_position_select_open: data.find_bar_position_select_open,
            find_in_page_toggle_on_shortcut: data.find_in_page_toggle_on_shortcut,
        },
        SearchSectionActions {
            inspect_search_engine: actions.inspect_search_engine.clone(),
            set_default_search_engine: actions.set_default_search_engine.clone(),
            start_add_search_engine: take_click(&mut actions.start_add_search_engine),
            restore_default_search_engines: take_click(&mut actions.restore_default_search_engines),
            field_mouse_down: actions.search_engine_field_mouse_down.clone(),
            clear_field: actions.clear_search_engine_field.clone(),
            delete_search_engine: take_click(&mut actions.delete_search_engine),
            cancel_search_engine_edit: take_click(&mut actions.cancel_search_engine_edit),
            save_search_engine_edit: take_click(&mut actions.save_search_engine_edit),
            toggle_find_bar_position_select: take_click(
                &mut actions.toggle_find_bar_position_select,
            ),
            dismiss_find_bar_position_select: take_dismiss(
                &mut actions.dismiss_find_bar_position_select,
            ),
            select_find_bar_position: actions.select_find_bar_position.clone(),
            toggle_find_in_page_toggle_on_shortcut: take_click(
                &mut actions.toggle_find_in_page_toggle_on_shortcut,
            ),
            reset_find_in_page: take_click(&mut actions.reset_find_in_page),
        },
    )
    .into_any_element();

    (general_section, search_section)
}

fn build_address_bar_and_tabs_sections(
    matches: &SettingsSearchMatches,
    is_searching: bool,
    data: &SettingsPageData,
    actions: &mut SettingsPageActions,
) -> (gpui::AnyElement, gpui::AnyElement) {
    let address_bar_section = render_address_bar_section(
        &AddressBarSectionInput::from_page_data(matches, is_searching, data),
        AddressBarSectionActions {
            history_suggestions: take_click(&mut actions.toggle_address_bar_history_suggestions),
            bookmark_suggestions: take_click(&mut actions.toggle_address_bar_bookmark_suggestions),
            inline_autocomplete: take_click(&mut actions.toggle_address_bar_inline_autocomplete),
            search_suggestions: take_click(&mut actions.toggle_address_bar_search_suggestions),
            search_suggestions_anonymous: take_click(
                &mut actions.toggle_address_bar_search_suggestions_anonymous,
            ),
            toggle_url_part_select: actions.toggle_url_part_select.clone(),
            dismiss_url_part_select: take_dismiss(&mut actions.dismiss_url_part_select),
            select_url_part_mode: actions.select_url_part_mode.clone(),
            reset_url_parts: take_click(&mut actions.reset_url_parts),
        },
    )
    .into_any_element();

    let tabs_section = render_tabs_section(
        &TabsSectionInput::from_page_data(matches, is_searching, data),
        TabsSectionActions {
            toggle_restore_tabs: take_click(&mut actions.toggle_restore_tabs),
            toggle_unload_bg_tabs_on_startup: take_click(
                &mut actions.toggle_unload_bg_tabs_on_startup,
            ),
            reset_tabs_startup: take_click(&mut actions.reset_tabs_startup),
            toggle_defer_bg_tab_media: take_click(&mut actions.toggle_defer_bg_tab_media),
            toggle_auto_load_unloaded: take_click(&mut actions.toggle_auto_load_unloaded),
            toggle_idle_unload_select: take_click(&mut actions.toggle_idle_unload_select),
            dismiss_idle_unload_select: take_dismiss(&mut actions.dismiss_idle_unload_select),
            select_idle_unload_timeout: actions.select_idle_unload_timeout.clone(),
            reset_tabs_background: take_click(&mut actions.reset_tabs_background),
            toggle_prefer_related_tab_on_close: take_click(
                &mut actions.toggle_prefer_related_tab_on_close,
            ),
            toggle_close_tab_activation_select: take_click(
                &mut actions.toggle_close_tab_activation_select,
            ),
            dismiss_close_tab_activation_select: take_dismiss(
                &mut actions.dismiss_close_tab_activation_select,
            ),
            select_close_tab_activation: actions.select_close_tab_activation.clone(),
            reset_tabs_closing: take_click(&mut actions.reset_tabs_closing),
        },
    )
    .into_any_element();

    (address_bar_section, tabs_section)
}

fn build_section_body(
    matches: &SettingsSearchMatches,
    is_searching: bool,
    data: SettingsPageData,
    mut actions: SettingsPageActions,
) -> impl IntoElement {
    let palette = data.palette;
    let language = data.language;
    let (general_section, search_section) =
        build_general_and_search_sections(matches, &data, &mut actions);
    let (address_bar_section, tabs_section) =
        build_address_bar_and_tabs_sections(matches, is_searching, &data, &mut actions);
    let shortcuts_input = ShortcutsSectionInput::from_page_data(matches, is_searching, &data);

    let shortcuts_section = render_shortcuts_section(
        shortcuts_input,
        ShortcutsSectionActions {
            toggle_alt_click_toggle_tab_load: actions.toggle_alt_click_toggle_tab_load,
            toggle_middle_click_close_tab: actions.toggle_middle_click_close_tab,
            toggle_tab_drag_reorder: actions.toggle_tab_drag_reorder,
            toggle_tab_bar_wheel_scroll: actions.toggle_tab_bar_wheel_scroll,
            toggle_link_click_picker: actions.toggle_link_click_picker,
            dismiss_link_click_picker: actions.dismiss_link_click_picker,
            select_link_click_gesture: actions.select_link_click_gesture,
            remove_link_click_gesture: actions.remove_link_click_gesture,
            reset_link_click_action: actions.reset_link_click_action,
            confirm_link_click_conflict: actions.confirm_link_click_conflict,
            cancel_link_click_edit: actions.cancel_link_click_edit,
            start_record_shortcut: actions.start_record_shortcut,
            remove_shortcut: actions.remove_shortcut,
            reset_shortcut_action: actions.reset_shortcut_action,
            reset_all_shortcuts: actions.reset_all_shortcuts,
            confirm_shortcut_conflict: actions.confirm_shortcut_conflict,
            cancel_shortcut_edit: actions.cancel_shortcut_edit,
            toggle_numbered_shortcuts: actions.toggle_numbered_shortcuts,
        },
    );
    let sites_section = render_sites_section_from_page(
        matches,
        is_searching,
        data,
        SitesSettingsSectionActions {
            toggle_select: actions.toggle_site_select,
            dismiss_select: actions.dismiss_site_select,
            set_site_permission: actions.set_site_permission,
            set_site_zoom: actions.set_site_zoom,
            remove_site_permissions: actions.remove_site_permissions,
            request_clear_all_site_permissions: actions.request_clear_all_site_permissions,
            set_default_permission: actions.set_default_permission,
            set_default_zoom: actions.set_default_zoom,
            reset_default_permissions: actions.reset_default_permissions,
            toggle_add_site_form: actions.toggle_add_site_form,
            add_site_mouse_down: actions.add_site_mouse_down,
            clear_add_site: actions.clear_add_site,
            submit_add_site: actions.submit_add_site,
            toggle_site_expanded: actions.toggle_site_expanded,
            toggle_default_group_expanded: actions.toggle_default_group_expanded,
        },
    );

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(render_search_empty_state(
            &palette,
            language,
            is_searching && matches.is_empty(),
        ))
        .child(general_section)
        .child(search_section)
        .child(address_bar_section)
        .child(tabs_section)
        .child(sites_section)
        .child(shortcuts_section)
}

fn render_settings_scroll_pane(
    active_section: SettingsSection,
    scroll_handle: gpui::ScrollHandle,
    smooth_scroll: crate::widgets::SmoothScrollHandle,
    overlay_scrollbars: bool,
    palette: &UiPalette,
    section_body: impl IntoElement,
) -> gpui::Div {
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

    div()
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
                .palette(*palette),
        )
}

pub fn render_settings_page(
    data: SettingsPageData,
    mut actions: SettingsPageActions,
) -> impl IntoElement {
    let palette = data.palette;
    let language = data.language;
    let active_section = data.active_section;
    let scroll_handle = data.scroll_handle.clone();
    let smooth_scroll = data.smooth_scroll.clone();
    let overlay_scrollbars = data.overlay_scrollbars;
    let restart_required = data.restart_required;
    let is_searching = !normalize_settings_search_text(&data.search_query).is_empty();
    let matches = resolve_settings_matches(&data, is_searching);

    let on_search_mouse_down =
        std::mem::replace(&mut actions.search_mouse_down, Box::new(|_, _, _| {}));
    let on_clear_search = std::mem::replace(&mut actions.clear_search, Box::new(|_, _, _| {}));
    let on_restart_app = std::mem::replace(&mut actions.restart_app, Box::new(|_, _, _| {}));

    let sidebar = render_settings_sidebar(
        &data,
        is_searching,
        &actions.select_section,
        on_search_mouse_down,
        on_clear_search,
    );
    let section_body = build_section_body(&matches, is_searching, data, actions);
    let scroll_pane = render_settings_scroll_pane(
        active_section,
        scroll_handle,
        smooth_scroll,
        overlay_scrollbars,
        &palette,
        section_body,
    );

    let right_pane = div()
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex()
        .flex_col()
        .child(scroll_pane)
        .child(render_restart_bar(
            &palette,
            language,
            restart_required,
            on_restart_app,
        ));

    div()
        .size_full()
        .flex()
        .flex_row()
        .bg(palette.window_bg)
        .text_color(palette.text_primary)
        .child(sidebar)
        .child(right_pane)
}
