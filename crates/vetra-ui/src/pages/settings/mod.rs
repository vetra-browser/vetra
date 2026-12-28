mod shortcuts;
mod types;

pub(super) use shortcuts::shortcut_group_title;
pub(crate) use shortcuts::{SHORTCUT_SETTINGS_BLOCKS, ShortcutSettingsBlockSpec};
use shortcuts::{build_link_click_action_row, build_shortcut_action_row};
pub use types::*;

use gpui::{Animation, AnimationExt, IntoElement, SharedString, div, prelude::*, px};
use std::collections::HashSet;
use std::rc::Rc;
use vetra_core::{
    HistoryRetention, IdleUnloadTimeout, Language, LinkOpenAction, SearchEngineDraft,
    SearchEngineValidationError, ShortcutAction, SitePermission,
};

use super::{
    SettingsSearchMatches, SitesSettingsSectionActions, SitesSettingsSectionData,
    collect_settings_search_matches_full, history_retention_label, normalize_settings_search_text,
    render_sites_settings_section,
};
use crate::motion::{PAGE_ENTER_DURATION, lerp_hsla, m3_emphasized_decelerate};
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, Button, ButtonSize, CaptionText, ClickHandler,
    DisclosureCard, Divider, FLUENT_SCROLLBAR_THICKNESS_PX, IconButton, IconGlyph,
    SearchEngineEditorSpec, SearchEngineFieldBinding, SearchEngineListCard,
    SearchEngineListRowSpec, SearchInput, SectionHeader, Select, SelectOption, SettingRow,
    SettingToggleRow, SidebarNavItem, TextLink, VectorIcon, VerticalScrollbar,
};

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
        idle_unload_select_open,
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
        restore_previous_tabs,
        unload_background_tabs_on_startup,
        defer_background_tab_media,
        history_retention,
        downloads_dir_display,
        downloads_dir_is_custom,
        ask_where_to_save_downloads,
        auto_load_unloaded_tabs,
        idle_unload_timeout,
        alt_click_toggle_tab_load,
        middle_click_close_tab,
        tab_drag_reorder,
        tab_bar_wheel_scroll,
        link_clicks,
        link_click_edit,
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
        on_toggle_restore_tabs,
        on_toggle_unload_bg_tabs_on_startup,
        on_toggle_defer_bg_tab_media,
        on_toggle_history_retention_select,
        on_dismiss_history_retention_select,
        on_select_history_retention,
        on_choose_downloads_dir,
        on_reset_downloads_dir,
        on_toggle_ask_where_to_save_downloads,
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
            gpui::Styled::opacity,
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
                general_history_retention: active_section == SettingsSection::General,
                general_downloads_folder: active_section == SettingsSection::General,
                general_downloads_ask: active_section == SettingsSection::General,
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
                            "search-row-downloads-folder",
                            matches.general_downloads_folder,
                            move || {
                                let controls = div()
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .child(
                                        Button::new(
                                            "setting-downloads-folder-choose",
                                            s.settings_downloads_folder_choose,
                                        )
                                        .size(ButtonSize::Lg)
                                        .icon(IconGlyph::FolderOpen)
                                        .palette(palette)
                                        .on_click(on_choose_downloads_dir),
                                    )
                                    .child(
                                        AnimatedHorizontalReveal::new(
                                            "setting-downloads-folder-reset-reveal",
                                            downloads_dir_is_custom,
                                            move || {
                                                IconButton::new(
                                                    "setting-downloads-folder-reset",
                                                    IconGlyph::RotateCw,
                                                )
                                                .ghost()
                                                .danger_on_hover()
                                                .box_size(34.0)
                                                .icon_size(14.0)
                                                .palette(palette)
                                                .tooltip(s.settings_downloads_folder_reset)
                                                .on_click(on_reset_downloads_dir)
                                            },
                                        )
                                        .leading_gap_px(6.0),
                                    );
                                div().w_full().pb(px(16.0)).child(
                                    SettingRow::new(
                                        "setting-downloads-folder",
                                        s.settings_downloads_folder,
                                        controls,
                                    )
                                    .description(SharedString::from(downloads_dir_display))
                                    .palette(palette),
                                )
                            },
                        )
                        .fast(true),
                    )
                    .child(
                        AnimatedCollapse::new(
                            "search-row-downloads-ask",
                            matches.general_downloads_ask,
                            move || {
                                div().w_full().pb(px(16.0)).child(
                                    SettingToggleRow::new(
                                        "setting-downloads-ask-where-to-save",
                                        s.settings_downloads_ask_where_to_save,
                                        ask_where_to_save_downloads,
                                    )
                                    .description(s.settings_downloads_ask_where_to_save_desc)
                                    .palette(palette)
                                    .on_click(on_toggle_ask_where_to_save_downloads),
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
                    down_cb(&(field_kind, ev.clone()), window, cx);
                }),
                on_clear: Some(Box::new(move |_, window, cx| {
                    clear_cb(&field_kind, window, cx);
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
                on_set_default_from_editor(&inspected_id_for_default, window, cx);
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
                            inspect_rc(&inspect_id, window, cx);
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
                                .description(s.settings_unload_bg_tabs_on_startup_description)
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
                                .description(s.settings_defer_bg_tab_media_description)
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
                                .description(s.settings_auto_load_unloaded_tabs_description)
                                .palette(palette)
                                .on_click(on_toggle_auto_load_unloaded),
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
                                cx.stop_propagation();
                            })
                            .child(
                                Button::new(
                                    "setting-shortcuts-reset-all",
                                    s.settings_shortcuts_reset_all,
                                )
                                .size(ButtonSize::Sm)
                                .icon(IconGlyph::RotateCw)
                                .danger_on_hover()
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
                                                        action, &sc, &ed, language, &palette, &st,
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
                                                                &palette, &st, &rm, &rs, &cf, &cn,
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
                                                            &palette, &st_sub, &rm_sub, &rs_sub,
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
                                            action, &lc, &le, language, &palette, &tog_cb, &dis_cb,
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
