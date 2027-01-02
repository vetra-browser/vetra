use gpui::IntoElement;
use vetra_core::{
    Language, LinkClickBindings, LinkClickGesture, LinkOpenAction, SearchEngineCatalog,
    ShortcutAction, ShortcutBindings, ShortcutGroup, UrlDisplaySettings, UrlDisplayTone, UrlPart,
    UrlPartDisplayMode,
};

use super::{noop_settings_page_actions, sample_settings_page_data};
use crate::pages::settings::{
    URL_PREVIEW_SAMPLE, url_part_example, url_part_label, url_part_mode_label,
    url_part_mode_label_for, url_parts_preview_segments,
};
use crate::pages::{
    LinkClickEditState, PendingLinkClickOp, PendingShortcutOp, SETTINGS_CONTENT_MAX_WIDTH_PX,
    SHORTCUT_SETTINGS_BLOCKS, SettingsSection, ShortcutEditState, ShortcutSettingsBlockSpec,
    collect_settings_search_matches, collect_settings_search_matches_with_links,
    normalize_settings_search_text, render_settings_page,
};
use crate::widgets::{
    SEARCH_ENGINE_KEYWORD_INPUT_WIDTH_PX, SEARCH_ENGINE_LIST_PADDING_PX,
    SEARCH_ENGINE_LIST_VIEWPORT_HEIGHT_PX, SEARCH_ENGINE_ROW_GAP_PX, SEARCH_ENGINE_ROW_HEIGHT_PX,
};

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

    let mut custom_links = LinkClickBindings::default();
    custom_links.remove_gesture_at(LinkOpenAction::NewWindow, 0);
    let link_edit_states = [
        LinkClickEditState::Idle,
        LinkClickEditState::Selecting {
            action: LinkOpenAction::BackgroundTab,
            replace_index: Some(0),
        },
        LinkClickEditState::Selecting {
            action: LinkOpenAction::NewWindow,
            replace_index: None,
        },
        LinkClickEditState::Conflict {
            action: LinkOpenAction::ForegroundTab,
            conflicting_action: LinkOpenAction::BackgroundTab,
            pending: PendingLinkClickOp::Assign {
                replace_index: None,
                gesture: LinkClickGesture::MiddleClick,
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
            .contains(&LinkOpenAction::BackgroundTab)
            && link_mmb_ru
                .mouse_link_actions
                .contains(&LinkOpenAction::ForegroundTab)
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
            .contains(&LinkOpenAction::NewWindow)
    );

    assert_tabs_and_search_engine_matches(&bindings);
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

    let ru_bookmarks = collect_settings_search_matches(
        "подсказки из закладок",
        Language::Russian,
        "settings.cfg",
        &shortcuts,
    );
    assert!(ru_bookmarks.has_address_bar());
    assert!(ru_bookmarks.address_bar_bookmark_suggestions);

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
    assert!(en_section.address_bar_bookmark_suggestions);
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

#[test]
fn url_parts_preview_segments_reflect_display_settings() {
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
