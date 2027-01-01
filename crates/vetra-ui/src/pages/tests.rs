use super::*;
use crate::widgets::{UiPalette, new_smooth_scroll_handle};
use gpui::{IntoElement, ScrollHandle, SvgRenderer};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vetra_core::{
    CivilDate, HistoryClearRange, HistoryEntryId, HistoryRetention, IdleUnloadTimeout, Language,
    ShortcutAction, ShortcutBindings, ShortcutGroup, TabId,
};

#[test]
fn about_page_header_includes_app_icon_matched_to_heading_block() {
    let icon = about_header_app_icon();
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
                profile_dir: "C:\\Vetra\\profile".to_string(),
            },
            AboutPageActions {
                author_url: Box::new(|_, _, _| {}),
                profile_dir: Box::new(|_, _, _| {}),
                credits: Box::new(|_, _, _| {}),
            },
        )
        .into_any_element();
    }
}

#[test]
fn about_page_rows_include_version_author_engine_license_profile_and_move_cef_source_to_credits() {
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
        profile_dir: "C:\\Vetra\\profile".to_string(),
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
                value: "GPL-3.0".to_string(),
                action: AboutRowAction::None,
            },
            AboutRowSpec {
                label: "Профиль:",
                value: "C:\\Vetra\\profile".to_string(),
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
                    engine_display: "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)".to_string(),
                    engine_source_label: Some("github.com/vetra-browser/cef-builds".to_string()),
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

fn sample_search_engine_items(
    catalog: &vetra_core::SearchEngineCatalog,
    lang: Language,
) -> Vec<crate::pages::SearchEngineItemView> {
    catalog
        .entries()
        .iter()
        .map(|entry| crate::pages::SearchEngineItemView {
            id: entry.id.clone(),
            title: entry.display_name(lang).to_string(),
            keyword: entry.keyword.clone(),
            favicon: None,
            favicon_opacity: 1.0,
            transition_phase: None,
            is_closing_ghost: false,
        })
        .collect()
}

fn sample_search_engine_editor(is_adding: bool) -> crate::pages::SearchEngineEditorView {
    crate::pages::SearchEngineEditorView {
        inspected_id: "google".to_string(),
        is_adding,
        is_dirty: false,
        submit_attempted: false,
        preview_favicon: None,
        preview_favicon_opacity: 1.0,
        name: crate::pages::SearchEngineFieldView::empty(Instant::now()),
        keyword: crate::pages::SearchEngineFieldView::empty(Instant::now()),
        url: crate::pages::SearchEngineFieldView::empty(Instant::now()),
    }
}

fn sample_settings_page_data(
    lang: Language,
    section: SettingsSection,
    is_adding: bool,
    link_clicks: vetra_core::LinkClickBindings,
    link_click_edit: crate::pages::LinkClickEditState,
    shortcuts: ShortcutBindings,
    shortcut_edit: ShortcutEditState,
) -> SettingsPageData {
    let search_engines = vetra_core::SearchEngineCatalog::default();
    let search_engine_items = sample_search_engine_items(&search_engines, lang);
    SettingsPageData {
        palette: UiPalette::dark(),
        language: lang,
        active_section: section,
        scroll_handle: ScrollHandle::new(),
        smooth_scroll: new_smooth_scroll_handle(),
        overlay_scrollbars: false,
        language_select_open: false,
        find_bar_position: vetra_core::FindBarPosition::default(),
        find_bar_position_select_open: false,
        find_in_page_toggle_on_shortcut: false,
        history_retention_select_open: false,
        idle_unload_select_open: false,
        close_tab_activation_select_open: false,
        search_engines,
        search_engine_list_scroll: ScrollHandle::new(),
        search_engine_list_smooth_scroll: new_smooth_scroll_handle(),
        search_engine_items,
        search_engine_editor: sample_search_engine_editor(is_adding),
        address_bar_history_suggestions: true,
        address_bar_inline_autocomplete: false,
        address_bar_search_suggestions: true,
        address_bar_search_suggestions_in_anonymous: false,
        url_display: vetra_core::UrlDisplaySettings::default(),
        open_url_part_select: None,
        animations: true,
        system_window_frame: false,
        restore_previous_tabs: true,
        unload_background_tabs_on_startup: false,
        defer_background_tab_media: true,
        history_retention: HistoryRetention::Forever,
        downloads_dir_display: "C:\\Users\\test\\Downloads".to_string(),
        downloads_dir_is_custom: false,
        ask_where_to_save_downloads: true,
        auto_load_unloaded_tabs: true,
        idle_unload_timeout: IdleUnloadTimeout::Minutes30,
        prefer_related_tab_on_close: true,
        close_tab_activation: vetra_core::CloseTabActivation::Right,
        alt_click_toggle_tab_load: true,
        middle_click_close_tab: true,
        tab_drag_reorder: true,
        tab_bar_wheel_scroll: true,
        link_clicks,
        link_click_edit,
        shortcuts,
        shortcut_edit,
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
        is_anonymous: false,
        site_permissions: vetra_core::SitePermissions::default(),
        site_favicons: std::collections::HashMap::new(),
        site_add_input: SiteAddInputView::empty(Instant::now()),
        added_empty_sites: Vec::new(),
        expanded_site_origins: std::collections::HashSet::new(),
        expanded_default_groups: std::collections::HashSet::new(),
        entering_site_origins: std::collections::HashSet::new(),
        closing_sites: std::collections::HashMap::new(),
        settled_closed_sites: Rc::new(RefCell::new(Vec::new())),
        entering_site_perms: std::collections::HashSet::new(),
        closing_site_perms: std::collections::HashMap::new(),
        settled_closed_site_perms: Rc::new(RefCell::new(Vec::new())),
        entering_site_zoom: std::collections::HashSet::new(),
        closing_site_zoom: std::collections::HashMap::new(),
        settled_closed_site_zoom: Rc::new(RefCell::new(Vec::new())),
        select_state: crate::widgets::SelectState::new(),
    }
}

fn noop_settings_page_actions() -> SettingsPageActions {
    SettingsPageActions {
        select_section: Rc::new(|_, _, _| {}),
        search_mouse_down: Box::new(|_, _, _| {}),
        clear_search: Box::new(|_, _, _| {}),
        toggle_language_select: Box::new(|_, _, _| {}),
        dismiss_language_select: Box::new(|_, _, _| {}),
        select_language: Rc::new(|_, _, _| {}),
        inspect_search_engine: Rc::new(|_, _, _| {}),
        set_default_search_engine: Rc::new(|_, _, _| {}),
        start_add_search_engine: Box::new(|_, _, _| {}),
        restore_default_search_engines: Box::new(|_, _, _| {}),
        search_engine_field_mouse_down: Rc::new(|_, _, _| {}),
        clear_search_engine_field: Rc::new(|_, _, _| {}),
        delete_search_engine: Box::new(|_, _, _| {}),
        cancel_search_engine_edit: Box::new(|_, _, _| {}),
        save_search_engine_edit: Box::new(|_, _, _| {}),
        toggle_find_bar_position_select: Box::new(|_, _, _| {}),
        dismiss_find_bar_position_select: Box::new(|_, _, _| {}),
        select_find_bar_position: Rc::new(|_, _, _| {}),
        toggle_find_in_page_toggle_on_shortcut: Box::new(|_, _, _| {}),
        reset_find_in_page: Box::new(|_, _, _| {}),
        toggle_address_bar_history_suggestions: Box::new(|_, _, _| {}),
        toggle_address_bar_inline_autocomplete: Box::new(|_, _, _| {}),
        toggle_address_bar_search_suggestions: Box::new(|_, _, _| {}),
        toggle_address_bar_search_suggestions_anonymous: Box::new(|_, _, _| {}),
        toggle_url_part_select: Rc::new(|_, _, _| {}),
        dismiss_url_part_select: Box::new(|_, _, _| {}),
        select_url_part_mode: Rc::new(|_, _, _| {}),
        reset_url_parts: Box::new(|_, _, _| {}),
        toggle_animations: Box::new(|_, _, _| {}),
        toggle_system_window_frame: Box::new(|_, _, _| {}),
        toggle_restore_tabs: Box::new(|_, _, _| {}),
        toggle_unload_bg_tabs_on_startup: Box::new(|_, _, _| {}),
        reset_tabs_startup: Box::new(|_, _, _| {}),
        toggle_defer_bg_tab_media: Box::new(|_, _, _| {}),
        reset_tabs_background: Box::new(|_, _, _| {}),
        toggle_history_retention_select: Box::new(|_, _, _| {}),
        dismiss_history_retention_select: Box::new(|_, _, _| {}),
        select_history_retention: Rc::new(|_, _, _| {}),
        choose_downloads_dir: Box::new(|_, _, _| {}),
        reset_downloads_dir: Box::new(|_, _, _| {}),
        toggle_ask_where_to_save_downloads: Box::new(|_, _, _| {}),
        toggle_auto_load_unloaded: Box::new(|_, _, _| {}),
        toggle_idle_unload_select: Box::new(|_, _, _| {}),
        dismiss_idle_unload_select: Box::new(|_, _, _| {}),
        select_idle_unload_timeout: Rc::new(|_, _, _| {}),
        toggle_prefer_related_tab_on_close: Box::new(|_, _, _| {}),
        toggle_close_tab_activation_select: Box::new(|_, _, _| {}),
        dismiss_close_tab_activation_select: Box::new(|_, _, _| {}),
        select_close_tab_activation: Rc::new(|_, _, _| {}),
        reset_tabs_closing: Box::new(|_, _, _| {}),
        toggle_alt_click_toggle_tab_load: Box::new(|_, _, _| {}),
        toggle_middle_click_close_tab: Box::new(|_, _, _| {}),
        toggle_tab_drag_reorder: Box::new(|_, _, _| {}),
        toggle_tab_bar_wheel_scroll: Box::new(|_, _, _| {}),
        toggle_link_click_picker: Rc::new(|_, _, _| {}),
        dismiss_link_click_picker: Rc::new(|_, _, _| {}),
        select_link_click_gesture: Rc::new(|_, _, _| {}),
        remove_link_click_gesture: Rc::new(|_, _, _| {}),
        reset_link_click_action: Rc::new(|_, _, _| {}),
        confirm_link_click_conflict: Box::new(|_, _, _| {}),
        cancel_link_click_edit: Box::new(|_, _, _| {}),
        start_record_shortcut: Rc::new(|_, _, _| {}),
        remove_shortcut: Rc::new(|_, _, _| {}),
        reset_shortcut_action: Rc::new(|_, _, _| {}),
        reset_all_shortcuts: Box::new(|_, _, _| {}),
        confirm_shortcut_conflict: Box::new(|_, _, _| {}),
        cancel_shortcut_edit: Box::new(|_, _, _| {}),
        toggle_numbered_shortcuts: Box::new(|_, _, _| {}),
        restart_app: Box::new(|_, _, _| {}),
        open_settings_file: Box::new(|_, _, _| {}),
        toggle_site_select: Rc::new(|_, _, _| {}),
        dismiss_site_select: Rc::new(|_, _, _| {}),
        set_site_permission: Rc::new(|_, _, _| {}),
        set_site_zoom: Rc::new(|_, _, _| {}),
        remove_site_permissions: Rc::new(|_, _, _| {}),
        request_clear_all_site_permissions: Rc::new(|_, _, _| {}),
        set_default_permission: Rc::new(|_, _, _| {}),
        set_default_zoom: Rc::new(|_, _, _| {}),
        reset_default_permissions: Rc::new(|_, _, _| {}),
        toggle_add_site_form: Box::new(|_, _, _| {}),
        add_site_mouse_down: Box::new(|_, _, _| {}),
        clear_add_site: Box::new(|_, _, _| {}),
        submit_add_site: Box::new(|_, _, _| {}),
        toggle_site_expanded: Rc::new(|_, _, _| {}),
        toggle_default_group_expanded: Rc::new(|_, _, _| {}),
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

    let mut custom_links = vetra_core::LinkClickBindings::default();
    custom_links.remove_gesture_at(vetra_core::LinkOpenAction::NewWindow, 0);
    let link_edit_states = [
        crate::pages::LinkClickEditState::Idle,
        crate::pages::LinkClickEditState::Selecting {
            action: vetra_core::LinkOpenAction::BackgroundTab,
            replace_index: Some(0),
        },
        crate::pages::LinkClickEditState::Selecting {
            action: vetra_core::LinkOpenAction::NewWindow,
            replace_index: None,
        },
        crate::pages::LinkClickEditState::Conflict {
            action: vetra_core::LinkOpenAction::ForegroundTab,
            conflicting_action: vetra_core::LinkOpenAction::BackgroundTab,
            pending: crate::pages::PendingLinkClickOp::Assign {
                replace_index: None,
                gesture: vetra_core::LinkClickGesture::MiddleClick,
            },
        },
    ];

    for lang in Language::ALL {
        for &section in SettingsSection::ALL {
            for (idx, state) in edit_states.iter().enumerate() {
                let link_edit = link_edit_states[idx % link_edit_states.len()].clone();
                let data = sample_settings_page_data(
                    *lang,
                    section,
                    idx % 2 == 1,
                    custom_links.clone(),
                    link_edit,
                    custom.clone(),
                    state.clone(),
                );
                let _el =
                    render_settings_page(data, noop_settings_page_actions()).into_any_element();
            }
        }
    }
}

fn assert_tabs_and_search_engine_matches(bindings: &ShortcutBindings) {
    let startup_ru =
        collect_settings_search_matches("при запуске", Language::Russian, "settings.cfg", bindings);
    assert!(
        startup_ru.has_tabs() && !startup_ru.has_general(),
        "startup tab restore/unload settings belong to Tabs, not General"
    );

    let defer_media_ru = collect_settings_search_matches(
        "видео и звук в фоновых",
        Language::Russian,
        "settings.cfg",
        bindings,
    );
    assert!(
        defer_media_ru.has_tabs()
            && defer_media_ru.tabs_defer_bg_media
            && !defer_media_ru.has_general()
    );

    let defer_media_en = collect_settings_search_matches(
        "video and audio in background",
        Language::English,
        "settings.cfg",
        bindings,
    );
    assert!(defer_media_en.has_tabs() && defer_media_en.tabs_defer_bg_media);

    let close_related_ru = collect_settings_search_matches(
        "связанной вкладке",
        Language::Russian,
        "settings.cfg",
        bindings,
    );
    assert!(
        close_related_ru.has_tabs()
            && close_related_ru.tabs_prefer_related_on_close
            && !close_related_ru.tabs_restore_on_startup
    );

    let close_mru_ru = collect_settings_search_matches(
        "последней активной",
        Language::Russian,
        "settings.cfg",
        bindings,
    );
    assert!(
        close_mru_ru.has_tabs()
            && close_mru_ru.tabs_close_tab_activation
            && !close_mru_ru.tabs_idle_unload
    );

    let close_related_en =
        collect_settings_search_matches("related tab", Language::English, "settings.cfg", bindings);
    assert!(close_related_en.has_tabs() && close_related_en.tabs_prefer_related_on_close);

    let close_mru_en = collect_settings_search_matches(
        "most recently used",
        Language::English,
        "settings.cfg",
        bindings,
    );
    assert!(close_mru_en.has_tabs() && close_mru_en.tabs_close_tab_activation);

    let tabs_ru =
        collect_settings_search_matches("вкладки", Language::Russian, "settings.cfg", bindings);
    assert!(
        tabs_ru.tabs_restore_on_startup
            && tabs_ru.tabs_unload_bg_on_startup
            && tabs_ru.tabs_idle_unload
            && tabs_ru.tabs_auto_load
    );

    let mute_shortcut_ru =
        collect_settings_search_matches("ctrl+m", Language::Russian, "settings.cfg", bindings);
    assert!(
        mute_shortcut_ru
            .shortcut_actions
            .contains(&ShortcutAction::MuteTab)
    );

    let search_ddg_en =
        collect_settings_search_matches("duckduckgo", Language::English, "settings.cfg", bindings);
    assert!(search_ddg_en.has_search());
    assert_eq!(search_ddg_en.search_engine_ids, vec!["duckduckgo"]);

    let search_alias_ru =
        collect_settings_search_matches("поисковик", Language::Russian, "settings.cfg", bindings);
    assert!(search_alias_ru.has_search());
    assert_eq!(search_alias_ru.search_engine_ids.len(), 7);

    let search_yandex_ru =
        collect_settings_search_matches("яндекс", Language::Russian, "settings.cfg", bindings);
    assert!(search_yandex_ru.has_search());
    assert_eq!(search_yandex_ru.search_engine_ids, vec!["yandex"]);

    let search_domain_ru =
        collect_settings_search_matches("ya.ru", Language::Russian, "settings.cfg", bindings);
    assert_eq!(search_domain_ru.search_engine_ids, vec!["yandex"]);
}

#[test]
fn settings_search_normalizes_case_yo_and_matches_across_titles_and_shortcuts() {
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

    let retention_ru =
        collect_settings_search_matches("бессрочно", Language::Russian, "settings.cfg", &bindings);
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

    let link_mmb_ru =
        collect_settings_search_matches("скм", Language::Russian, "settings.cfg", &bindings);
    assert!(
        link_mmb_ru
            .mouse_link_actions
            .contains(&vetra_core::LinkOpenAction::BackgroundTab)
            && link_mmb_ru
                .mouse_link_actions
                .contains(&vetra_core::LinkOpenAction::ForegroundTab)
            && link_mmb_ru.has_mouse()
    );

    let link_shift_en = collect_settings_search_matches(
        "shift + click",
        Language::English,
        "settings.cfg",
        &bindings,
    );
    assert!(
        link_shift_en
            .mouse_link_actions
            .contains(&vetra_core::LinkOpenAction::NewWindow)
    );

    assert_tabs_and_search_engine_matches(&bindings);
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
                    search_mouse_down: Box::new(|_, _, _| {}),
                    clear_search: Box::new(|_, _, _| {}),
                    toggle_clear_range_select: Box::new(|_, _, _| {}),
                    dismiss_clear_range_select: Box::new(|_, _, _| {}),
                    select_clear_range: Rc::new(|_, _, _| {}),
                    request_clear_range: Box::new(|_, _, _| {}),
                    open_settings: Box::new(|_, _, _| {}),
                    open_entry: Rc::new(|_, _, _| {}),
                    toggle_entry: Rc::new(|_, _, _| {}),
                    toggle_day_group: Rc::new(|_, _, _| {}),
                    delete_selected: Box::new(|_, _, _| {}),
                    clear_selection: Box::new(|_, _, _| {}),
                    show_more: Box::new(|_, _, _| {}),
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
                    search_mouse_down: Box::new(|_, _, _| {}),
                    clear_search: Box::new(|_, _, _| {}),
                    toggle_clear_range_select: Box::new(|_, _, _| {}),
                    dismiss_clear_range_select: Box::new(|_, _, _| {}),
                    select_clear_range: Rc::new(|_, _, _| {}),
                    request_clear_range: Box::new(|_, _, _| {}),
                    open_settings: Box::new(|_, _, _| {}),
                    open_entry: Rc::new(|_, _, _| {}),
                    toggle_entry: Rc::new(|_, _, _| {}),
                    toggle_day_group: Rc::new(|_, _, _| {}),
                    delete_selected: Box::new(|_, _, _| {}),
                    clear_selection: Box::new(|_, _, _| {}),
                    show_more: Box::new(|_, _, _| {}),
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
        is_anonymous: false,
        language: Language::English,
    })
    .into_any_element();

    let _anon = render_new_tab_page(NewTabPageData {
        palette: UiPalette::anonymous_dark(),
        app_name: "Vetra".to_string(),
        is_anonymous: true,
        language: Language::Russian,
    })
    .into_any_element();
}

#[test]
fn shortcuts_settings_places_numbered_tabs_disclosure_inside_tabs_before_pages_navigation_and_window()
 {
    assert_eq!(
        SHORTCUT_SETTINGS_BLOCKS,
        &[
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
        ]
    );
}

#[test]
fn settings_search_matches_pages_navigation_window_groups_and_mouse_wheel_zoom() {
    let shortcuts = ShortcutBindings::default();

    let pages_ru = collect_settings_search_matches(
        "Страницы масштаб",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
    );
    assert!(pages_ru.shortcut_actions.contains(&ShortcutAction::ZoomIn));

    let nav_en = collect_settings_search_matches(
        "Navigation Back",
        Language::English,
        "settings.cfg",
        &shortcuts,
    );
    assert!(nav_en.shortcut_actions.contains(&ShortcutAction::GoBack));
    assert!(!nav_en.shortcut_actions.contains(&ShortcutAction::NewWindow));

    let win_ru = collect_settings_search_matches(
        "Окно полноэкранный",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
    );
    assert!(
        win_ru
            .shortcut_actions
            .contains(&ShortcutAction::ToggleFullscreen)
    );

    let wheel_ru = collect_settings_search_matches(
        "колесо мыши масштаб",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
    );
    assert!(wheel_ru.has_mouse());
    assert!(wheel_ru.mouse_page_zoom_wheel);

    let wheel_en = collect_settings_search_matches(
        "Ctrl + Mouse wheel",
        Language::English,
        "settings.cfg",
        &shortcuts,
    );
    assert!(wheel_en.has_mouse());
    assert!(wheel_en.mouse_page_zoom_wheel);
}

#[test]
fn settings_search_matches_action_oriented_mouse_link_rows_and_assigned_gestures() {
    use super::collect_settings_search_matches_with_links;
    use vetra_core::{LinkClickBindings, LinkClickGesture, LinkOpenAction};

    let shortcuts = ShortcutBindings::default();
    let mut links = LinkClickBindings::default();

    let bg_ru = collect_settings_search_matches_with_links(
        "фоновой вкладке",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
        &links,
    );
    assert_eq!(
        bg_ru.mouse_link_actions,
        vec![LinkOpenAction::BackgroundTab]
    );

    let mmb_ru = collect_settings_search_matches_with_links(
        "скм",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
        &links,
    );
    assert!(
        mmb_ru
            .mouse_link_actions
            .contains(&LinkOpenAction::BackgroundTab)
    );
    assert!(
        mmb_ru
            .mouse_link_actions
            .contains(&LinkOpenAction::ForegroundTab)
    );
    assert!(
        !mmb_ru
            .mouse_link_actions
            .contains(&LinkOpenAction::NewWindow)
    );

    // Reassigning Shift+Click from NewWindow to ForegroundTab makes "shift + click" match
    // ForegroundTab instead of NewWindow.
    let _ = links.assign_gesture(
        LinkOpenAction::ForegroundTab,
        None,
        LinkClickGesture::ShiftClick,
        true,
    );
    let shift_en = collect_settings_search_matches_with_links(
        "shift + click",
        Language::English,
        "settings.cfg",
        &shortcuts,
        &links,
    );
    assert_eq!(
        shift_en.mouse_link_actions,
        vec![LinkOpenAction::ForegroundTab]
    );
}

#[test]
fn settings_and_search_engine_card_geometry_keeps_compact_column_and_full_width_stacked_editor() {
    use super::SETTINGS_CONTENT_MAX_WIDTH_PX;
    use crate::widgets::{
        SEARCH_ENGINE_KEYWORD_INPUT_WIDTH_PX, SEARCH_ENGINE_LIST_PADDING_PX,
        SEARCH_ENGINE_LIST_VIEWPORT_HEIGHT_PX, SEARCH_ENGINE_ROW_GAP_PX,
        SEARCH_ENGINE_ROW_HEIGHT_PX,
    };
    use vetra_core::SearchEngineCatalog;

    // Keep Settings at the compact 760px reading width so labels and right-aligned controls stay
    // close together, while giving both the search-engine list and the stacked editor below the
    // full 688px card width.
    let settings_max_w = std::hint::black_box(SETTINGS_CONTENT_MAX_WIDTH_PX);
    let keyword_w = std::hint::black_box(SEARCH_ENGINE_KEYWORD_INPUT_WIDTH_PX);
    let viewport_h = std::hint::black_box(SEARCH_ENGINE_LIST_VIEWPORT_HEIGHT_PX);
    assert_eq!(settings_max_w, 760.0);
    assert!((170.0..=220.0).contains(&keyword_w));

    let builtin_count =
        vetra_core::num::usize_to_f32(SearchEngineCatalog::default().entries().len());
    let row_slot = SEARCH_ENGINE_ROW_HEIGHT_PX + SEARCH_ENGINE_ROW_GAP_PX;
    let builtin_list_h = 2.0 * SEARCH_ENGINE_LIST_PADDING_PX + builtin_count * row_slot;
    assert!(
        (250.0..=295.0).contains(&viewport_h) && builtin_list_h > viewport_h + 10.0,
        "stacked list viewport ({viewport_h}) should cap height at ~5.5 rows so the editor form below stays above the fold"
    );

    let card_inner_w = settings_max_w - 72.0 - 2.0;
    let editor_inner_w = card_inner_w - 32.0;
    let name_input_w = editor_inner_w - 16.0 - keyword_w;
    assert!(
        editor_inner_w >= 640.0 && name_input_w >= 420.0,
        "expected roomy full-width URL ({editor_inner_w}) and Name ({name_input_w}) fields"
    );
}

#[test]
fn settings_search_finds_address_bar_section_and_autocomplete_toggles() {
    let shortcuts = ShortcutBindings::default();
    let ru_dropdown = collect_settings_search_matches(
        "подсказки из истории",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
    );
    assert!(ru_dropdown.has_address_bar());
    assert!(ru_dropdown.address_bar_history_suggestions);

    let ru_inline = collect_settings_search_matches(
        "автоподстановка",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
    );
    assert!(ru_inline.has_address_bar());
    assert!(ru_inline.address_bar_inline_autocomplete);

    let ru_search_suggestions = collect_settings_search_matches(
        "поисковые подсказки",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
    );
    assert!(ru_search_suggestions.has_address_bar());
    assert!(ru_search_suggestions.address_bar_search_suggestions);

    let ru_anon_suggestions = collect_settings_search_matches(
        "анонимный подсказки",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
    );
    assert!(ru_anon_suggestions.has_address_bar());
    assert!(ru_anon_suggestions.address_bar_search_suggestions_anonymous);

    let en_section = collect_settings_search_matches(
        "Address bar",
        Language::English,
        "settings.cfg",
        &shortcuts,
    );
    assert!(en_section.has_address_bar());
    assert!(en_section.address_bar_history_suggestions);
    assert!(en_section.address_bar_inline_autocomplete);
    assert_eq!(en_section.address_bar_url_parts, [true; 6]);

    let ru_port =
        collect_settings_search_matches("порт", Language::Russian, "settings.cfg", &shortcuts);
    assert!(ru_port.has_address_bar());
    assert!(ru_port.address_bar_url_parts[2]);

    let en_query = collect_settings_search_matches(
        "query parameters",
        Language::English,
        "settings.cfg",
        &shortcuts,
    );
    assert!(en_query.has_address_bar());
    assert!(en_query.address_bar_url_parts[4]);

    let ru_fragment =
        collect_settings_search_matches("якорь", Language::Russian, "settings.cfg", &shortcuts);
    assert!(ru_fragment.has_address_bar());
    assert!(ru_fragment.address_bar_url_parts[5]);
}

#[derive(Default, Clone)]
struct DownloadsPageActionLog {
    opened_folder: Rc<std::cell::Cell<usize>>,
    cleared: Rc<std::cell::Cell<usize>>,
    selected_filters: Rc<RefCell<Vec<vetra_core::DownloadFilter>>>,
    paused: Rc<RefCell<Vec<vetra_core::DownloadId>>>,
    resumed: Rc<RefCell<Vec<vetra_core::DownloadId>>>,
    canceled: Rc<RefCell<Vec<vetra_core::DownloadId>>>,
    retried: Rc<RefCell<Vec<vetra_core::DownloadId>>>,
    copied: Rc<RefCell<Vec<vetra_core::DownloadId>>>,
    removed: Rc<RefCell<Vec<vetra_core::DownloadId>>>,
}

struct DownloadsPageHarness {
    filter: vetra_core::DownloadFilter,
    entries: Vec<vetra_core::DownloadRecord>,
    log: DownloadsPageActionLog,
    scroll_handle: ScrollHandle,
    smooth_scroll: crate::widgets::SmoothScrollHandle,
    search_text_line: Rc<RefCell<Option<gpui::ShapedLine>>>,
    search_text_origin_x: Rc<RefCell<f32>>,
}

impl gpui::Render for DownloadsPageHarness {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        let log = self.log.clone();
        let opened_folder = log.opened_folder.clone();
        let cleared = log.cleared.clone();
        let selected_filters = log.selected_filters.clone();
        let paused = log.paused.clone();
        let resumed = log.resumed.clone();
        let canceled = log.canceled.clone();
        let retried = log.retried.clone();
        let copied = log.copied.clone();
        let removed = log.removed.clone();
        render_downloads_page(
            DownloadsPageData {
                palette: UiPalette::dark(),
                language: Language::English,
                scroll_handle: self.scroll_handle.clone(),
                smooth_scroll: self.smooth_scroll.clone(),
                overlay_scrollbars: false,
                is_anonymous: false,
                filter: self.filter,
                entries: self.entries.clone(),
                has_finished: true,
                search_query: String::new(),
                search_focused: false,
                search_cursor: 0,
                search_selection: 0..0,
                search_caret_active_at: Instant::now(),
                search_text_line: self.search_text_line.clone(),
                search_text_origin_x: self.search_text_origin_x.clone(),
            },
            DownloadsPageActions {
                search_mouse_down: Box::new(|_, _, _| {}),
                clear_search: Box::new(|_, _, _| {}),
                select_filter: Rc::new(move |f, _, _| {
                    selected_filters.borrow_mut().push(*f);
                }),
                open_downloads_folder: Box::new(move |_, _, _| {
                    opened_folder.set(opened_folder.get() + 1);
                }),
                clear_finished: Box::new(move |_, _, _| {
                    cleared.set(cleared.get() + 1);
                }),
                open_file: Rc::new(|_, _, _| {}),
                show_in_folder: Rc::new(|_, _, _| {}),
                pause: Rc::new(move |id, _, _| paused.borrow_mut().push(*id)),
                resume: Rc::new(move |id, _, _| resumed.borrow_mut().push(*id)),
                cancel: Rc::new(move |id, _, _| canceled.borrow_mut().push(*id)),
                retry: Rc::new(move |id, _, _| retried.borrow_mut().push(*id)),
                copy_link: Rc::new(move |id, _, _| copied.borrow_mut().push(*id)),
                remove: Rc::new(move |id, _, _| removed.borrow_mut().push(*id)),
            },
        )
    }
}

#[gpui::test]
fn downloads_page_renders_and_dispatches_filter_header_and_card_actions(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_support::{click_selector, sample_download_record as make_record};
    use gpui::{px, size};
    use vetra_core::{DownloadFilter, DownloadId, DownloadState};

    let log = DownloadsPageActionLog::default();
    let harness_log = log.clone();

    let mut interrupted_resumable =
        make_record(5, "interrupted-live.tar", DownloadState::Interrupted);
    interrupted_resumable.can_resume = true;
    let interrupted_persisted = make_record(6, "interrupted-old.tar", DownloadState::Interrupted);

    let (_view, vcx) = cx.add_window_view(move |_w, _cx| DownloadsPageHarness {
        filter: DownloadFilter::All,
        entries: vec![
            make_record(1, "active.zip", DownloadState::InProgress),
            make_record(2, "paused.iso", DownloadState::Paused),
            make_record(3, "canceled.bin", DownloadState::Canceled),
            make_record(4, "done.pdf", DownloadState::Completed),
            interrupted_resumable,
            interrupted_persisted,
        ],
        log: harness_log,
        scroll_handle: ScrollHandle::new(),
        smooth_scroll: new_smooth_scroll_handle(),
        search_text_line: Rc::new(RefCell::new(None)),
        search_text_origin_x: Rc::new(RefCell::new(0.0)),
    });
    vcx.simulate_resize(size(px(960.0), px(900.0)));
    vcx.run_until_parked();

    assert!(vcx.debug_bounds("dl-page-retry:5").is_none());
    assert!(vcx.debug_bounds("dl-page-resume:6").is_none());

    for sel in [
        "downloads-open-folder-btn",
        "downloads-clear-finished-btn",
        "downloads-filter-active",
        "downloads-filter-completed",
        "dl-page-pause:1",
        "dl-page-cancel:1",
        "dl-page-resume:2",
        "dl-page-retry:3",
        "dl-page-copy:4",
        "dl-page-remove:4",
        "dl-page-resume:5",
        "dl-page-retry:6",
    ] {
        click_selector(vcx, sel);
    }

    assert_eq!(log.opened_folder.get(), 1);
    assert_eq!(log.cleared.get(), 1);
    assert_eq!(
        *log.selected_filters.borrow(),
        vec![DownloadFilter::Active, DownloadFilter::Completed]
    );
    assert_eq!(*log.paused.borrow(), vec![DownloadId(1)]);
    assert_eq!(*log.canceled.borrow(), vec![DownloadId(1)]);
    assert_eq!(*log.resumed.borrow(), vec![DownloadId(2), DownloadId(5)]);
    assert_eq!(*log.retried.borrow(), vec![DownloadId(3), DownloadId(6)]);
    assert_eq!(*log.copied.borrow(), vec![DownloadId(4)]);
    assert_eq!(*log.removed.borrow(), vec![DownloadId(4)]);
}

#[gpui::test]
fn tabs_settings_page_clicks_close_tab_toggle_and_select(cx: &mut gpui::TestAppContext) {
    use crate::test_support::click_selector;

    struct TabsSettingsHarness {
        select_open: bool,
        prefer_related: bool,
        close_mode: vetra_core::CloseTabActivation,
        toggled_prefer_related: Rc<std::cell::Cell<usize>>,
        toggled_select: Rc<std::cell::Cell<usize>>,
        selected_modes: Rc<RefCell<Vec<vetra_core::CloseTabActivation>>>,
    }

    impl Render for TabsSettingsHarness {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut data = sample_settings_page_data(
                Language::Russian,
                SettingsSection::TabsAndPanels,
                false,
                vetra_core::LinkClickBindings::default(),
                crate::pages::LinkClickEditState::Idle,
                ShortcutBindings::default(),
                ShortcutEditState::Idle,
            );
            data.prefer_related_tab_on_close = self.prefer_related;
            data.close_tab_activation = self.close_mode;
            data.close_tab_activation_select_open = self.select_open;

            let mut actions = noop_settings_page_actions();
            let prefer_related_count = self.toggled_prefer_related.clone();
            actions.toggle_prefer_related_tab_on_close = Box::new(move |_, _, _| {
                prefer_related_count.set(prefer_related_count.get() + 1);
            });
            let select_toggle_count = self.toggled_select.clone();
            actions.toggle_close_tab_activation_select =
                Box::new(cx.listener(move |this, _, _, cx| {
                    select_toggle_count.set(select_toggle_count.get() + 1);
                    this.select_open = !this.select_open;
                    cx.notify();
                }));
            let sel_modes = self.selected_modes.clone();
            actions.select_close_tab_activation =
                Rc::new(cx.listener(move |this, &mode, _, cx| {
                    sel_modes.borrow_mut().push(mode);
                    this.close_mode = mode;
                    this.select_open = false;
                    cx.notify();
                }));

            render_settings_page(data, actions)
        }
    }

    let toggled_prefer_related = Rc::new(std::cell::Cell::new(0));
    let toggled_select = Rc::new(std::cell::Cell::new(0));
    let selected_modes = Rc::new(RefCell::new(Vec::new()));

    let rel_c = toggled_prefer_related.clone();
    let sel_c = toggled_select.clone();
    let modes_c = selected_modes.clone();

    let (_view, vcx) = cx.add_window_view(move |_window, _cx| TabsSettingsHarness {
        select_open: false,
        prefer_related: true,
        close_mode: vetra_core::CloseTabActivation::Right,
        toggled_prefer_related: rel_c,
        toggled_select: sel_c,
        selected_modes: modes_c,
    });
    vcx.simulate_resize(gpui::size(px(960.0), px(1400.0)));
    vcx.run_until_parked();

    click_selector(vcx, "setting-prefer-related-tab-on-close");
    assert_eq!(toggled_prefer_related.get(), 1);

    click_selector(vcx, "setting-close-tab-activation-select");
    assert_eq!(toggled_select.get(), 1);
    vcx.run_until_parked();

    click_selector(vcx, "setting-close-tab-activation-recently_used");
    assert_eq!(
        *selected_modes.borrow(),
        vec![vetra_core::CloseTabActivation::RecentlyUsed]
    );
}

#[test]
fn url_parts_preview_segments_reflect_display_settings() {
    use crate::pages::settings::{URL_PREVIEW_SAMPLE, url_parts_preview_segments};
    use vetra_core::{UrlDisplaySettings, UrlDisplayTone, UrlPart, UrlPartDisplayMode};

    let defaults = url_parts_preview_segments(UrlDisplaySettings::default());
    assert_eq!(
        defaults,
        vec![
            ("example.com:8080", UrlDisplayTone::Primary),
            ("/docs/page?a=1#section", UrlDisplayTone::Muted),
        ]
    );

    let mut custom = UrlDisplaySettings::default();
    custom.set_mode(UrlPart::Scheme, UrlPartDisplayMode::Show);
    custom.set_mode(UrlPart::Www, UrlPartDisplayMode::Dim);
    custom.set_mode(UrlPart::Port, UrlPartDisplayMode::Dim);
    custom.set_mode(UrlPart::Path, UrlPartDisplayMode::Show);
    assert_eq!(
        url_parts_preview_segments(custom),
        vec![
            ("https://", UrlDisplayTone::Primary),
            ("www.", UrlDisplayTone::Muted),
            ("example.com", UrlDisplayTone::Primary),
            (":8080", UrlDisplayTone::Muted),
            ("/docs/page", UrlDisplayTone::Primary),
            ("?a=1#section", UrlDisplayTone::Muted),
        ]
    );
    assert_eq!(
        URL_PREVIEW_SAMPLE,
        "https://www.example.com:8080/docs/page?a=1#section"
    );
}

#[test]
fn url_part_labels_examples_and_scheme_hide_option_are_consistent() {
    use crate::pages::settings::{
        URL_PREVIEW_SAMPLE, url_part_example, url_part_label, url_part_mode_label,
        url_part_mode_label_for,
    };
    use vetra_core::{Language, UrlPart, UrlPartDisplayMode};

    for lang in [Language::English, Language::Russian] {
        for part in UrlPart::ALL {
            let label = url_part_label(part, lang);
            assert!(
                !label.contains('(') && !label.contains(')') && !label.contains("www."),
                "label for {part:?} in {lang:?} should not inline examples: {label}"
            );
            let example = url_part_example(part);
            assert!(
                URL_PREVIEW_SAMPLE.contains(example),
                "example {example:?} for {part:?} should appear in preview sample"
            );
            for mode in UrlPartDisplayMode::ALL {
                let effective = url_part_mode_label_for(part, mode, lang);
                if matches!((part, mode), (UrlPart::Scheme, UrlPartDisplayMode::Hide)) {
                    assert_ne!(effective, url_part_mode_label(mode, lang));
                    assert!(effective.contains('('));
                } else {
                    assert_eq!(effective, url_part_mode_label(mode, lang));
                }
            }
        }
    }
}

struct UrlPartsSettingsHarness {
    url_display: vetra_core::UrlDisplaySettings,
    open_select: Option<vetra_core::UrlPart>,
    selected_updates: Rc<RefCell<Vec<(vetra_core::UrlPart, vetra_core::UrlPartDisplayMode)>>>,
}

impl Render for UrlPartsSettingsHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut data = sample_settings_page_data(
            Language::Russian,
            SettingsSection::AddressBar,
            false,
            vetra_core::LinkClickBindings::default(),
            crate::pages::LinkClickEditState::Idle,
            ShortcutBindings::default(),
            ShortcutEditState::Idle,
        );
        data.url_display = self.url_display;
        data.open_url_part_select = self.open_select;

        let mut actions = noop_settings_page_actions();
        actions.toggle_url_part_select = Rc::new(cx.listener(|this, &part, _, cx| {
            this.open_select = if this.open_select == Some(part) {
                None
            } else {
                Some(part)
            };
            cx.notify();
        }));
        actions.dismiss_url_part_select = Box::new(cx.listener(|this, _, _, cx| {
            this.open_select = None;
            cx.notify();
        }));
        let updates = self.selected_updates.clone();
        actions.select_url_part_mode = Rc::new(cx.listener(move |this, &(part, mode), _, cx| {
            updates.borrow_mut().push((part, mode));
            this.url_display.set_mode(part, mode);
            this.open_select = None;
            cx.notify();
        }));
        actions.reset_url_parts = Box::new(cx.listener(|this, _, _, cx| {
            this.url_display = vetra_core::UrlDisplaySettings::default();
            cx.notify();
        }));

        render_settings_page(data, actions)
    }
}

#[gpui::test]
fn address_bar_url_parts_preview_renders_and_select_updates_mode(cx: &mut gpui::TestAppContext) {
    use crate::test_support::click_selector;
    use vetra_core::{UrlDisplaySettings, UrlPart, UrlPartDisplayMode};

    let selected_updates = Rc::new(RefCell::new(Vec::new()));
    let updates_c = selected_updates.clone();
    let (view, vcx) = cx.add_window_view(move |_window, _cx| UrlPartsSettingsHarness {
        url_display: UrlDisplaySettings::default(),
        open_select: None,
        selected_updates: updates_c,
    });
    vcx.simulate_resize(gpui::size(px(960.0), px(1400.0)));
    vcx.run_until_parked();

    let preview_y_before = vcx
        .debug_bounds("setting-url-parts-preview")
        .expect("url parts preview bounds")
        .origin
        .y;
    assert!(vcx.debug_bounds("setting-url-parts-reset").is_none());
    assert!(vcx.debug_bounds("setting-url-preview-host").is_some());
    assert!(vcx.debug_bounds("setting-url-preview-port").is_some());
    assert!(vcx.debug_bounds("setting-url-preview-scheme").is_none());
    assert!(vcx.debug_bounds("setting-url-preview-www").is_none());

    click_selector(vcx, "setting-url-part-port-select");
    vcx.run_until_parked();

    click_selector(vcx, "setting-url-part-port-dim");
    vcx.run_until_parked();
    assert_eq!(
        *selected_updates.borrow(),
        vec![(UrlPart::Port, UrlPartDisplayMode::Dim)]
    );

    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-url-part-port-dim").is_none());
    assert!(vcx.debug_bounds("setting-url-parts-reset").is_some());
    let preview_y_with_reset = vcx
        .debug_bounds("setting-url-parts-preview")
        .expect("url parts preview bounds with reset visible")
        .origin
        .y;
    assert_eq!(
        preview_y_with_reset, preview_y_before,
        "group header must keep constant height when the reset button appears"
    );
    click_selector(vcx, "setting-url-part-scheme-select");
    vcx.run_until_parked();
    click_selector(vcx, "setting-url-part-scheme-show");
    vcx.run_until_parked();
    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-url-preview-scheme").is_some());

    click_selector(vcx, "setting-url-parts-reset");
    vcx.run_until_parked();
    view.read_with(vcx, |this, _| {
        assert_eq!(this.url_display, UrlDisplaySettings::default());
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while std::time::Instant::now() < deadline
        && vcx.debug_bounds("setting-url-preview-scheme").is_some()
    {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-url-preview-scheme").is_none());
}

#[gpui::test]
fn tabs_settings_group_reset_buttons_appear_when_custom_and_reset_groups(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_support::click_selector;

    struct TabsResetHarness {
        restore_previous_tabs: bool,
        defer_background_tab_media: bool,
        prefer_related_tab_on_close: bool,
        startup_resets: Rc<std::cell::Cell<usize>>,
        background_resets: Rc<std::cell::Cell<usize>>,
        closing_resets: Rc<std::cell::Cell<usize>>,
    }

    impl Render for TabsResetHarness {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut data = sample_settings_page_data(
                Language::Russian,
                SettingsSection::TabsAndPanels,
                false,
                vetra_core::LinkClickBindings::default(),
                crate::pages::LinkClickEditState::Idle,
                ShortcutBindings::default(),
                ShortcutEditState::Idle,
            );
            data.restore_previous_tabs = self.restore_previous_tabs;
            data.defer_background_tab_media = self.defer_background_tab_media;
            data.prefer_related_tab_on_close = self.prefer_related_tab_on_close;

            let mut actions = noop_settings_page_actions();
            let s_c = self.startup_resets.clone();
            actions.reset_tabs_startup = Box::new(cx.listener(move |this, _, _, cx| {
                s_c.set(s_c.get() + 1);
                this.restore_previous_tabs = true;
                cx.notify();
            }));
            let b_c = self.background_resets.clone();
            actions.reset_tabs_background = Box::new(cx.listener(move |this, _, _, cx| {
                b_c.set(b_c.get() + 1);
                this.defer_background_tab_media = true;
                cx.notify();
            }));
            let c_c = self.closing_resets.clone();
            actions.reset_tabs_closing = Box::new(cx.listener(move |this, _, _, cx| {
                c_c.set(c_c.get() + 1);
                this.prefer_related_tab_on_close = true;
                cx.notify();
            }));

            render_settings_page(data, actions)
        }
    }

    let startup_resets = Rc::new(std::cell::Cell::new(0));
    let background_resets = Rc::new(std::cell::Cell::new(0));
    let closing_resets = Rc::new(std::cell::Cell::new(0));
    let (s_c, b_c, c_c) = (
        startup_resets.clone(),
        background_resets.clone(),
        closing_resets.clone(),
    );

    let (_view, vcx) = cx.add_window_view(move |_window, _cx| TabsResetHarness {
        restore_previous_tabs: false,
        defer_background_tab_media: false,
        prefer_related_tab_on_close: false,
        startup_resets: s_c,
        background_resets: b_c,
        closing_resets: c_c,
    });
    vcx.simulate_resize(gpui::size(px(960.0), px(1400.0)));
    vcx.run_until_parked();

    click_selector(vcx, "setting-tabs-startup-reset");
    // Resetting Startup turns `restore_previous_tabs` back on, which expands the nested
    // startup sub-row above the lower groups; wait for that layout shift to settle so
    // `MouseDown -> MouseUp` on lower reset buttons never straddles a mid-flight jump.
    let settle_deadline = Instant::now() + std::time::Duration::from_secs(1);
    let mut stable_ticks = 0u8;
    let mut prev_closing_bounds = vcx.debug_bounds("setting-tabs-closing-reset");
    while stable_ticks < 2 && Instant::now() < settle_deadline {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
        let next_bounds = vcx.debug_bounds("setting-tabs-closing-reset");
        if next_bounds == prev_closing_bounds {
            stable_ticks += 1;
        } else {
            stable_ticks = 0;
            prev_closing_bounds = next_bounds;
        }
    }
    click_selector(vcx, "setting-tabs-background-reset");
    click_selector(vcx, "setting-tabs-closing-reset");
    vcx.run_until_parked();

    assert_eq!(startup_resets.get(), 1);
    assert_eq!(background_resets.get(), 1);
    assert_eq!(closing_resets.get(), 1);

    let deadline = Instant::now() + std::time::Duration::from_secs(1);
    while (vcx.debug_bounds("setting-tabs-startup-reset").is_some()
        || vcx.debug_bounds("setting-tabs-background-reset").is_some()
        || vcx.debug_bounds("setting-tabs-closing-reset").is_some())
        && Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-tabs-startup-reset").is_none());
    assert!(vcx.debug_bounds("setting-tabs-background-reset").is_none());
    assert!(vcx.debug_bounds("setting-tabs-closing-reset").is_none());
}

#[test]
fn settings_search_matches_find_in_page_position_and_shortcut_toggle() {
    let bindings = ShortcutBindings::default();

    let by_center_ru =
        collect_settings_search_matches("по центру", Language::Russian, "settings.cfg", &bindings);
    assert!(by_center_ru.has_search());
    assert!(by_center_ru.search_find_bar_position);
    assert!(!by_center_ru.search_find_toggle_on_shortcut);
    assert_eq!(by_center_ru.search_engine_ids, Vec::<String>::new());

    let by_toggle_ru = collect_settings_search_matches(
        "повторным сочетанием",
        Language::Russian,
        "settings.cfg",
        &bindings,
    );
    assert!(by_toggle_ru.has_search());
    assert!(by_toggle_ru.search_find_toggle_on_shortcut);
    assert!(!by_toggle_ru.search_find_bar_position);

    let by_ctrl_f_en =
        collect_settings_search_matches("ctrl+f", Language::English, "settings.cfg", &bindings);
    assert!(by_ctrl_f_en.has_search());
    assert!(by_ctrl_f_en.search_find_bar_position);
    assert!(by_ctrl_f_en.search_find_toggle_on_shortcut);
}

#[gpui::test]
fn find_in_page_settings_select_toggle_and_reset_update_state(cx: &mut gpui::TestAppContext) {
    use crate::test_support::click_selector;
    use vetra_core::FindBarPosition;

    struct FindInPageSettingsHarness {
        position: FindBarPosition,
        position_select_open: bool,
        toggle_on_shortcut: bool,
    }

    impl Render for FindInPageSettingsHarness {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut data = sample_settings_page_data(
                Language::Russian,
                SettingsSection::Search,
                false,
                vetra_core::LinkClickBindings::default(),
                crate::pages::LinkClickEditState::Idle,
                ShortcutBindings::default(),
                ShortcutEditState::Idle,
            );
            data.find_bar_position = self.position;
            data.find_bar_position_select_open = self.position_select_open;
            data.find_in_page_toggle_on_shortcut = self.toggle_on_shortcut;

            let mut actions = noop_settings_page_actions();
            actions.toggle_find_bar_position_select = Box::new(cx.listener(|this, _, _, cx| {
                this.position_select_open = !this.position_select_open;
                cx.notify();
            }));
            actions.dismiss_find_bar_position_select = Box::new(cx.listener(|this, _, _, cx| {
                this.position_select_open = false;
                cx.notify();
            }));
            actions.select_find_bar_position = Rc::new(cx.listener(|this, &pos, _, cx| {
                this.position = pos;
                this.position_select_open = false;
                cx.notify();
            }));
            actions.toggle_find_in_page_toggle_on_shortcut =
                Box::new(cx.listener(|this, _, _, cx| {
                    this.toggle_on_shortcut = !this.toggle_on_shortcut;
                    cx.notify();
                }));
            actions.reset_find_in_page = Box::new(cx.listener(|this, _, _, cx| {
                this.position = FindBarPosition::default();
                this.toggle_on_shortcut = false;
                cx.notify();
            }));

            render_settings_page(data, actions)
        }
    }

    let (view, vcx) = cx.add_window_view(|_window, _cx| FindInPageSettingsHarness {
        position: FindBarPosition::TopRight,
        position_select_open: false,
        toggle_on_shortcut: false,
    });
    vcx.simulate_resize(gpui::size(px(960.0), px(1400.0)));
    vcx.run_until_parked();

    assert!(vcx.debug_bounds("setting-find-in-page-reset").is_none());

    click_selector(vcx, "setting-find-bar-position-select");
    vcx.run_until_parked();
    click_selector(vcx, "setting-find-bar-position-top_center");
    vcx.run_until_parked();
    click_selector(vcx, "setting-find-in-page-toggle-on-shortcut");
    vcx.run_until_parked();

    view.read_with(vcx, |this, _| {
        assert_eq!(this.position, FindBarPosition::TopCenter);
        assert!(this.toggle_on_shortcut);
    });

    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-find-in-page-reset").is_some());

    click_selector(vcx, "setting-find-in-page-reset");
    vcx.run_until_parked();
    view.read_with(vcx, |this, _| {
        assert_eq!(this.position, FindBarPosition::TopRight);
        assert!(!this.toggle_on_shortcut);
    });
}

struct BookmarksPageTestHarness {
    selected_folder: Rc<std::cell::Cell<vetra_core::BookmarkId>>,
    add_clicked: Rc<std::cell::Cell<usize>>,
    new_folder_clicked: Rc<std::cell::Cell<usize>>,
    edit_clicked: Rc<std::cell::Cell<Option<vetra_core::BookmarkId>>>,
    delete_clicked: Rc<std::cell::Cell<Option<vetra_core::BookmarkId>>>,
    sidebar_scroll: ScrollHandle,
    sidebar_smooth: crate::widgets::SmoothScrollHandle,
    content_scroll: ScrollHandle,
    content_smooth: crate::widgets::SmoothScrollHandle,
}

impl BookmarksPageTestHarness {
    fn sample_page_data(&self) -> crate::pages::BookmarksPageData {
        use crate::pages::{BookmarkListRowView, BookmarkTreeNodeView, BookmarksPageData};
        use std::collections::HashMap;
        use vetra_core::BookmarkId;

        BookmarksPageData {
            palette: UiPalette::dark(),
            language: Language::Russian,
            animations_enabled: true,
            sidebar_scroll: self.sidebar_scroll.clone(),
            sidebar_smooth_scroll: self.sidebar_smooth.clone(),
            content_scroll: self.content_scroll.clone(),
            content_smooth_scroll: self.content_smooth.clone(),
            overlay_scrollbars: false,
            selected_folder_id: self.selected_folder.get(),
            breadcrumbs: vec![(BookmarkId::ROOT, "Закладки".to_string())],
            tree_root: BookmarkTreeNodeView {
                id: BookmarkId::ROOT,
                title: "Закладки".to_string(),
                depth: 0,
                has_children: true,
                expanded: true,
                item_count: 2,
                is_closing: false,
                animate_on_mount: false,
                children: vec![BookmarkTreeNodeView {
                    id: BookmarkId(1),
                    title: "Работа".to_string(),
                    depth: 1,
                    has_children: false,
                    expanded: false,
                    item_count: 0,
                    is_closing: false,
                    animate_on_mount: false,
                    children: Vec::new(),
                }],
            },
            rows: vec![
                BookmarkListRowView {
                    id: BookmarkId(1),
                    title: "Работа".to_string(),
                    is_folder: true,
                    url: None,
                    folder_summary: Some("Пусто".to_string()),
                    search_folder_path: None,
                    favicon: None,
                    slide_y: 0.0,
                    is_copied: false,
                    copy_anim_nonce: 0,
                    is_closing: false,
                    animate_on_mount: false,
                },
                BookmarkListRowView {
                    id: BookmarkId(2),
                    title: "Rust".to_string(),
                    is_folder: false,
                    url: Some("https://www.rust-lang.org".to_string()),
                    folder_summary: None,
                    search_folder_path: None,
                    favicon: None,
                    slide_y: 0.0,
                    is_copied: false,
                    copy_anim_nonce: 0,
                    is_closing: false,
                    animate_on_mount: false,
                },
            ],
            is_searching: false,
            search_query: String::new(),
            search_focused: false,
            search_cursor: 0,
            search_selection: 0..0,
            search_caret_active_at: Instant::now(),
            search_text_line: Rc::new(RefCell::new(None)),
            search_text_origin_x: Rc::new(RefCell::new(0.0)),
            editor_open: false,
            editor: None,
            drag_ghost: None,
            drop_slot_epoch: 0,
            row_bounds: Rc::new(RefCell::new(HashMap::new())),
            tree_folder_bounds: Rc::new(RefCell::new(HashMap::new())),
            breadcrumb_folder_bounds: Rc::new(RefCell::new(HashMap::new())),
            page_origin: Rc::new(RefCell::new(None)),
        }
    }
}

impl Render for BookmarksPageTestHarness {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        use crate::pages::{BookmarksPageActions, render_bookmarks_page};

        let data = self.sample_page_data();
        let sel = self.selected_folder.clone();
        let add_c = self.add_clicked.clone();
        let nf_c = self.new_folder_clicked.clone();
        let ed_c = self.edit_clicked.clone();
        let del_c = self.delete_clicked.clone();
        let actions = BookmarksPageActions {
            search_mouse_down: Rc::new(|_, _, _| {}),
            clear_search: Rc::new(|_, _, _| {}),
            select_folder: Rc::new(move |&id, _, _| sel.set(id)),
            toggle_folder_expand: Rc::new(|_, _, _| {}),
            start_add_bookmark: Rc::new(move |_, _, _| add_c.set(add_c.get() + 1)),
            start_new_folder: Rc::new(move |_, _, _| nf_c.set(nf_c.get() + 1)),
            start_edit_item: Rc::new(move |&id, _, _| ed_c.set(Some(id))),
            delete_item: Rc::new(move |&id, _, _| del_c.set(Some(id))),
            open_bookmark: Rc::new(|_, _, _| {}),
            copy_bookmark_url: Rc::new(|_, _, _| {}),
            editor_title_mouse_down: Rc::new(|_, _, _| {}),
            editor_url_mouse_down: Rc::new(|_, _, _| {}),
            editor_toggle_folder_select: Rc::new(|_, _, _| {}),
            editor_dismiss_folder_select: Rc::new(|_, _, _| {}),
            editor_select_folder: Rc::new(|_, _, _| {}),
            editor_submit: Rc::new(|_, _, _| {}),
            editor_cancel: Rc::new(|_, _, _| {}),
            start_drag: Rc::new(|_, _, _| {}),
            on_row_closed: Rc::new(|_| {}),
        };
        render_bookmarks_page(data, actions)
    }
}

#[gpui::test]
fn bookmarks_page_tree_navigation_and_action_buttons_fire_callbacks(cx: &mut gpui::TestAppContext) {
    use crate::test_support::click_selector;
    use std::cell::Cell;
    use vetra_core::BookmarkId;

    let selected_folder = Rc::new(Cell::new(BookmarkId::ROOT));
    let add_clicked = Rc::new(Cell::new(0usize));
    let new_folder_clicked = Rc::new(Cell::new(0usize));
    let edit_clicked = Rc::new(Cell::new(None::<BookmarkId>));
    let delete_clicked = Rc::new(Cell::new(None::<BookmarkId>));

    let sel = selected_folder.clone();
    let add = add_clicked.clone();
    let nf = new_folder_clicked.clone();
    let ed = edit_clicked.clone();
    let del = delete_clicked.clone();
    let (_view, vcx) = cx.add_window_view(move |_win, _cx| BookmarksPageTestHarness {
        selected_folder: sel,
        add_clicked: add,
        new_folder_clicked: nf,
        edit_clicked: ed,
        delete_clicked: del,
        sidebar_scroll: ScrollHandle::new(),
        sidebar_smooth: crate::widgets::new_smooth_scroll_handle(),
        content_scroll: ScrollHandle::new(),
        content_smooth: crate::widgets::new_smooth_scroll_handle(),
    });
    vcx.simulate_resize(gpui::size(px(1080.0), px(720.0)));
    vcx.run_until_parked();

    click_selector(vcx, "bm-tree-row:1");
    assert_eq!(selected_folder.get(), BookmarkId(1));

    // Return to root via the sidebar root item, then click the center of the folder card in the
    // right pane — it must enter that folder.
    click_selector(vcx, "bm-tree-row:0");
    assert_eq!(selected_folder.get(), BookmarkId::ROOT);
    click_selector(vcx, "bm-row-card:1");
    assert_eq!(
        selected_folder.get(),
        BookmarkId(1),
        "clicking anywhere on a folder card must enter the folder"
    );

    // Return to root and click Edit inside the folder card — must fire Edit without entering.
    click_selector(vcx, "bm-tree-row:0");
    assert_eq!(selected_folder.get(), BookmarkId::ROOT);
    click_selector(vcx, "bm-edit:1");
    assert_eq!(edit_clicked.get(), Some(BookmarkId(1)));
    assert_eq!(
        selected_folder.get(),
        BookmarkId::ROOT,
        "clicking Edit inside a folder card must not enter the folder"
    );

    click_selector(vcx, "bookmarks-add-btn");
    assert_eq!(add_clicked.get(), 1);

    click_selector(vcx, "bookmarks-new-folder-btn");
    assert_eq!(new_folder_clicked.get(), 1);

    click_selector(vcx, "bm-edit:2");
    assert_eq!(edit_clicked.get(), Some(BookmarkId(2)));

    click_selector(vcx, "bm-delete:2");
    assert_eq!(delete_clicked.get(), Some(BookmarkId(2)));
}

#[test]
fn bookmark_drop_slot_padding_keeps_symmetric_margins_everywhere() {
    use super::bookmarks::bookmark_drop_slot_padding;

    // Resting gaps: 8px above slot 0 (parent gap), 8px top_gap on each row below slots 0..N-1.
    // Every slot must produce 10px total above and 10px total below the 3px drop bar.
    let row_count = 3usize;
    let (pt0, pb0) = bookmark_drop_slot_padding(0, row_count);
    assert!((8.0 + pt0 - 10.0).abs() < 0.01);
    assert!((pb0 + 8.0 - 10.0).abs() < 0.01);

    for slot in 1..row_count {
        let (pt, pb) = bookmark_drop_slot_padding(slot, row_count);
        assert!((pt - 10.0).abs() < 0.01);
        assert!((pb + 8.0 - 10.0).abs() < 0.01);
    }

    let (top_end, bottom_end) = bookmark_drop_slot_padding(row_count, row_count);
    assert!((top_end - 10.0).abs() < 0.01);
    assert!((bottom_end - 10.0).abs() < 0.01);
}

#[gpui::test]
fn bookmarks_page_mounts_occluding_drag_shield_only_while_dragging(cx: &mut gpui::TestAppContext) {
    use crate::pages::{
        BookmarkDragGhostView, BookmarksDropVisual, BookmarksPageActions, render_bookmarks_page,
    };
    use std::cell::Cell;
    use vetra_core::BookmarkId;

    struct DragShieldHarness {
        dragging: Rc<Cell<bool>>,
        inner: BookmarksPageTestHarness,
    }

    impl Render for DragShieldHarness {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let mut data = self.inner.sample_page_data();
            if self.dragging.get() {
                data.drag_ghost = Some(BookmarkDragGhostView {
                    dragged_id: BookmarkId(2),
                    title: "Rust".to_string(),
                    is_folder: false,
                    cursor_pos: gpui::point(px(400.0), px(120.0)),
                    drop_target: Some(BookmarksDropVisual::Before(BookmarkId(1))),
                });
            }
            let actions = BookmarksPageActions {
                search_mouse_down: Rc::new(|_, _, _| {}),
                clear_search: Rc::new(|_, _, _| {}),
                select_folder: Rc::new(|_, _, _| {}),
                toggle_folder_expand: Rc::new(|_, _, _| {}),
                start_add_bookmark: Rc::new(|_, _, _| {}),
                start_new_folder: Rc::new(|_, _, _| {}),
                start_edit_item: Rc::new(|_, _, _| {}),
                delete_item: Rc::new(|_, _, _| {}),
                open_bookmark: Rc::new(|_, _, _| {}),
                copy_bookmark_url: Rc::new(|_, _, _| {}),
                editor_title_mouse_down: Rc::new(|_, _, _| {}),
                editor_url_mouse_down: Rc::new(|_, _, _| {}),
                editor_toggle_folder_select: Rc::new(|_, _, _| {}),
                editor_dismiss_folder_select: Rc::new(|_, _, _| {}),
                editor_select_folder: Rc::new(|_, _, _| {}),
                editor_submit: Rc::new(|_, _, _| {}),
                editor_cancel: Rc::new(|_, _, _| {}),
                start_drag: Rc::new(|_, _, _| {}),
                on_row_closed: Rc::new(|_| {}),
            };
            render_bookmarks_page(data, actions)
        }
    }

    let dragging = Rc::new(Cell::new(false));
    let drag_flag = dragging.clone();
    let (view, vcx) = cx.add_window_view(move |_win, _cx| DragShieldHarness {
        dragging: drag_flag,
        inner: BookmarksPageTestHarness {
            selected_folder: Rc::new(Cell::new(BookmarkId::ROOT)),
            add_clicked: Rc::new(Cell::new(0)),
            new_folder_clicked: Rc::new(Cell::new(0)),
            edit_clicked: Rc::new(Cell::new(None)),
            delete_clicked: Rc::new(Cell::new(None)),
            sidebar_scroll: ScrollHandle::new(),
            sidebar_smooth: crate::widgets::new_smooth_scroll_handle(),
            content_scroll: ScrollHandle::new(),
            content_smooth: crate::widgets::new_smooth_scroll_handle(),
        },
    });
    vcx.simulate_resize(gpui::size(px(1080.0), px(720.0)));
    vcx.run_until_parked();

    assert!(
        vcx.debug_bounds("bookmarks-drag-shield").is_none(),
        "drag shield must not mount when not dragging"
    );

    dragging.set(true);
    view.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();

    assert!(
        vcx.debug_bounds("bookmarks-drag-shield").is_some(),
        "occluding drag shield must mount while bookmark drag is active"
    );
}
