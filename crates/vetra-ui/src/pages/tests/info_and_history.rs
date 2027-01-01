use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{IntoElement, ScrollHandle, SvgRenderer};
use vetra_core::{CivilDate, HistoryClearRange, HistoryEntryId, HistoryRetention, Language, TabId};

use crate::pages::{
    APP_AUTHOR_LABEL, AboutPageActions, AboutPageData, AboutRowAction, AboutRowSpec,
    CreditsPageActions, CreditsPageData, GroupCheckState, HistoryDayGroupView, HistoryEntryRowView,
    HistoryPageActions, HistoryPageData, NewTabPageData, UnloadedTabCardSpec, UnloadedTabPageData,
    about_header_app_icon, about_page_row_specs, apply_history_day_group_toggle,
    apply_history_item_toggle, render_about_page, render_credits_page, render_history_page,
    render_new_tab_page, render_unloaded_tab_page, resolve_group_check_state,
    unloaded_tab_card_spec,
};
use crate::widgets::{UiPalette, new_smooth_scroll_handle};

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
