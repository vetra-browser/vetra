use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{SharedString, TestAppContext, VisualTestContext, px, size};
use vetra_core::{
    BookmarkFolderOption, BookmarkId, BookmarksBarDisplayMode, Language, ToolbarItem,
};

use crate::dialogs::{
    BOOKMARK_POPUP_WIDTH_PX, BookmarkPopupCallbacks, BookmarkPopupOpenProps,
    BookmarkPopupSavePayload, BookmarkPopupView, BookmarksBarContextAction,
    BookmarksBarContextMenuProps, BookmarksBarContextMenuView, BookmarksBarContextTarget,
    BookmarksBarMenuEntry, BookmarksBarMenuEvent, BookmarksBarMenuProps, BookmarksBarMenuView,
    MENU_POPUP_HEIGHT, MenuPopupCallbacks, MenuPopupHints, MenuPopupProps, MenuPopupView,
    MenuZoomState, ToolbarWidgetPopoverCallbacks, ToolbarWidgetPopoverView,
    ToolbarWidgetSettingsState, bookmark_popup_base_height,
    compute_bookmarks_bar_context_menu_height, compute_bookmarks_bar_menu_height,
    main_menu_popup_height, toolbar_widget_popover_height, toolbar_widget_popover_width,
};
use crate::test_support::click_selector;
use crate::widgets::UiPalette;

#[gpui::test]
fn main_menu_bookmarks_row_fires_open_bookmarks_callback(cx: &mut TestAppContext) {
    let opened_bookmarks = Rc::new(Cell::new(0usize));
    let opened_cb = opened_bookmarks.clone();
    let noop = Rc::new(|_: &mut gpui::App| {});
    let width = 260.0;
    let height = MENU_POPUP_HEIGHT;

    let (_view, vcx) = cx.add_window_view(move |_win, cx| {
        MenuPopupView::new(
            MenuPopupProps {
                palette: UiPalette::dark(),
                language: Language::Russian,
                zoom: MenuZoomState::default(),
                can_find_in_page: true,
                hints: MenuPopupHints {
                    new_window: None,
                    new_anonymous_window: None,
                    open_file: None,
                    find_in_page: None,
                    close_window: None,
                    bookmarks: Some(SharedString::from("Ctrl+Shift+O")),
                    bookmarks_bar: None,
                    history: None,
                    downloads: None,
                    settings: None,
                    restart: None,
                    exit: None,
                },
                customizing_toolbar: false,
                show_bookmarks_bar_toggle: false,
                bookmarks_bar_visible: true,
                animations_enabled: false,
                size_logical: (width, height),
            },
            MenuPopupCallbacks {
                new_window: noop.clone(),
                new_anonymous_window: noop.clone(),
                open_file: noop.clone(),
                find_in_page: noop.clone(),
                zoom_out: noop.clone(),
                zoom_in: noop.clone(),
                zoom_reset: noop.clone(),
                close_window: noop.clone(),
                toggle_customize_toolbar: noop.clone(),
                open_bookmarks: Rc::new(move |_| opened_cb.set(opened_cb.get() + 1)),
                toggle_bookmarks_bar: noop.clone(),
                open_history: noop.clone(),
                open_downloads: noop.clone(),
                open_settings: noop.clone(),
                open_about: noop.clone(),
                restart: noop.clone(),
                exit: noop.clone(),
                dismiss: noop,
            },
            cx,
        )
    });
    vcx.simulate_resize(size(px(width), px(height)));
    vcx.run_until_parked();

    click_selector(vcx, "menu-bookmarks");
    assert_eq!(opened_bookmarks.get(), 1);
}

#[gpui::test]
fn bookmark_popup_create_mode_saves_only_on_explicit_add_and_supports_folder_selection(
    cx: &mut TestAppContext,
) {
    let saved = Rc::new(RefCell::new(None::<BookmarkPopupSavePayload>));
    let deleted = Rc::new(Cell::new(0usize));
    let dismissed = Rc::new(Cell::new(0usize));

    let saved_cb = saved.clone();
    let deleted_cb = deleted.clone();
    let dismissed_cb = dismissed.clone();
    let work_id = BookmarkId(10);
    let folders = vec![
        BookmarkFolderOption {
            id: BookmarkId::ROOT,
            title: "Закладки".to_string(),
            depth: 0,
        },
        BookmarkFolderOption {
            id: work_id,
            title: "Работа".to_string(),
            depth: 1,
        },
    ];

    let (_view, vcx) = cx.add_window_view(move |window, cx| {
        BookmarkPopupView::new(
            BookmarkPopupOpenProps {
                palette: UiPalette::dark(),
                language: Language::Russian,
                existing_id: None,
                is_folder: false,
                initial_title: "Rust Lang".to_string(),
                initial_url: "https://www.rust-lang.org".to_string(),
                initial_folder_id: BookmarkId::ROOT,
                folders,
                animations_enabled: false,
            },
            BookmarkPopupCallbacks {
                save: Rc::new(move |payload, _| *saved_cb.borrow_mut() = Some(payload)),
                delete: Rc::new(move |_, _| deleted_cb.set(deleted_cb.get() + 1)),
                create_folder: Rc::new(|_, _, _| None),
                dismiss: Rc::new(move |_| dismissed_cb.set(dismissed_cb.get() + 1)),
                dismiss_on_deactivate: Rc::new(|_| {}),
                shortcut: Rc::new(|_, _| {}),
            },
            window,
            cx,
        )
    });
    vcx.simulate_resize(size(
        px(BOOKMARK_POPUP_WIDTH_PX),
        px(bookmark_popup_base_height() + 180.0),
    ));
    vcx.run_until_parked();

    // Opening in create mode must NOT save automatically and must NOT show Delete button.
    assert!(saved.borrow().is_none());
    assert!(vcx.debug_bounds("bookmark-popup-delete-btn").is_none());

    // Open folder picker, let the animated drawer settle, pick "Работа", and click "Добавить".
    click_selector(vcx, "bookmark-popup-folder-trigger");
    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    click_selector(vcx, "bookmark-popup-folder-opt:10");
    vcx.run_until_parked();
    click_selector(vcx, "bookmark-popup-save-btn");
    vcx.run_until_parked();

    let payload = saved
        .borrow()
        .clone()
        .expect("clicking Add must emit save payload");
    assert_eq!(payload.existing_id, None);
    assert_eq!(payload.title, "Rust Lang");
    assert_eq!(payload.url, "https://www.rust-lang.org");
    assert_eq!(payload.folder_id, work_id);
    assert_eq!(deleted.get(), 0);
}

#[gpui::test]
fn bookmark_popup_edit_mode_supports_delete_and_cancel(cx: &mut TestAppContext) {
    let deleted_id = Rc::new(Cell::new(None::<BookmarkId>));
    let deleted_cb = deleted_id.clone();
    let bm_id = BookmarkId(42);

    let (_view, vcx) = cx.add_window_view(move |window, cx| {
        BookmarkPopupView::new(
            BookmarkPopupOpenProps {
                palette: UiPalette::dark(),
                language: Language::English,
                existing_id: Some(bm_id),
                is_folder: false,
                initial_title: "Example".to_string(),
                initial_url: "https://example.com".to_string(),
                initial_folder_id: BookmarkId::ROOT,
                folders: vec![BookmarkFolderOption {
                    id: BookmarkId::ROOT,
                    title: "Bookmarks".to_string(),
                    depth: 0,
                }],
                animations_enabled: false,
            },
            BookmarkPopupCallbacks {
                save: Rc::new(|_, _| {}),
                delete: Rc::new(move |id, _| deleted_cb.set(Some(id))),
                create_folder: Rc::new(|_, _, _| None),
                dismiss: Rc::new(|_| {}),
                dismiss_on_deactivate: Rc::new(|_| {}),
                shortcut: Rc::new(|_, _| {}),
            },
            window,
            cx,
        )
    });
    vcx.simulate_resize(size(
        px(BOOKMARK_POPUP_WIDTH_PX),
        px(bookmark_popup_base_height()),
    ));
    vcx.run_until_parked();

    click_selector(vcx, "bookmark-popup-delete-btn");
    vcx.run_until_parked();
    assert_eq!(deleted_id.get(), Some(bm_id));
}

fn open_test_main_menu_for_bookmarks_bar(
    cx: &mut TestAppContext,
    show_toggle: bool,
    visible: bool,
    toggled: Rc<Cell<usize>>,
) -> &mut VisualTestContext {
    let noop = Rc::new(|_: &mut gpui::App| {});
    let width = 260.0;
    let height = main_menu_popup_height(show_toggle);
    let (_view, vcx) = cx.add_window_view(move |_win, cx| {
        MenuPopupView::new(
            MenuPopupProps {
                palette: UiPalette::dark(),
                language: Language::Russian,
                zoom: MenuZoomState::default(),
                can_find_in_page: true,
                hints: MenuPopupHints {
                    new_window: None,
                    new_anonymous_window: None,
                    open_file: None,
                    find_in_page: None,
                    close_window: None,
                    bookmarks: Some(SharedString::from("Ctrl+Shift+O")),
                    bookmarks_bar: show_toggle.then(|| SharedString::from("Ctrl+Shift+B")),
                    history: None,
                    downloads: None,
                    settings: None,
                    restart: None,
                    exit: None,
                },
                customizing_toolbar: false,
                show_bookmarks_bar_toggle: show_toggle,
                bookmarks_bar_visible: visible,
                animations_enabled: false,
                size_logical: (width, height),
            },
            MenuPopupCallbacks {
                new_window: noop.clone(),
                new_anonymous_window: noop.clone(),
                open_file: noop.clone(),
                find_in_page: noop.clone(),
                zoom_out: noop.clone(),
                zoom_in: noop.clone(),
                zoom_reset: noop.clone(),
                close_window: noop.clone(),
                toggle_customize_toolbar: noop.clone(),
                open_bookmarks: noop.clone(),
                toggle_bookmarks_bar: Rc::new(move |_| toggled.set(toggled.get() + 1)),
                open_history: noop.clone(),
                open_downloads: noop.clone(),
                open_settings: noop.clone(),
                open_about: noop.clone(),
                restart: noop.clone(),
                exit: noop.clone(),
                dismiss: noop,
            },
            cx,
        )
    });
    vcx.simulate_resize(size(px(width), px(height)));
    vcx.run_until_parked();
    vcx
}

#[gpui::test]
fn main_menu_shows_bookmarks_bar_toggle_only_when_placed_and_invokes_callback(
    cx: &mut TestAppContext,
) {
    let toggled = Rc::new(Cell::new(0usize));
    let vcx = open_test_main_menu_for_bookmarks_bar(cx, true, true, toggled.clone());
    click_selector(vcx, "menu-bookmarks-bar");
    assert_eq!(toggled.get(), 1);

    let unused = Rc::new(Cell::new(0usize));
    let vcx2 = open_test_main_menu_for_bookmarks_bar(cx, false, false, unused);
    assert!(vcx2.debug_bounds("menu-bookmarks-bar").is_none());
}

#[gpui::test]
fn widget_popover_bookmarks_bar_updates_folder_display_mode_and_hide_when_empty(
    cx: &mut TestAppContext,
) {
    let picked_folder = Rc::new(Cell::new(None::<BookmarkId>));
    let picked_display = Rc::new(Cell::new(None::<BookmarksBarDisplayMode>));
    let toggled_empty = Rc::new(Cell::new(0usize));

    let work_id = BookmarkId(9);
    let settings = ToolbarWidgetSettingsState::BookmarksBar {
        folder_id: BookmarkId::ROOT,
        folders: vec![
            BookmarkFolderOption {
                id: BookmarkId::ROOT,
                title: "Bookmarks".to_string(),
                depth: 0,
            },
            BookmarkFolderOption {
                id: work_id,
                title: "Work".to_string(),
                depth: 1,
            },
        ],
        display_mode: BookmarksBarDisplayMode::IconAndTitle,
        hide_when_empty: true,
    };
    let w = toolbar_widget_popover_width(ToolbarItem::BookmarksBar);
    let h = toolbar_widget_popover_height(ToolbarItem::BookmarksBar, &settings) + 120.0;

    let folder_cb = picked_folder.clone();
    let display_cb = picked_display.clone();
    let empty_cb = toggled_empty.clone();

    let (_view, vcx) = cx.add_window_view(move |window, cx| {
        ToolbarWidgetPopoverView::new(
            &UiPalette::dark(),
            Language::English,
            ToolbarItem::BookmarksBar,
            settings,
            false,
            w,
            h,
            ToolbarWidgetPopoverCallbacks {
                set_menu_icon: None,
                set_menu_logo_color: None,
                set_menu_logo_chevron: None,
                toggle_hide_when_empty: Some(Rc::new(move |_| {
                    empty_cb.set(empty_cb.get() + 1);
                })),
                set_bookmarks_bar_folder: Some(Rc::new(move |id, _| folder_cb.set(Some(id)))),
                set_bookmarks_bar_display: Some(Rc::new(move |m, _| display_cb.set(Some(m)))),
                change_tab_min_width: None,
                change_tab_max_width: None,
                set_tab_audio_icon_position: None,
                toggle_new_tab_show_label: None,
                remove: Rc::new(|_| {}),
                dismiss: Rc::new(|_| {}),
            },
            window,
            cx,
        )
    });
    vcx.simulate_resize(size(px(w), px(h)));
    vcx.run_until_parked();

    click_selector(vcx, "widget-bookmarks-folder-trigger");
    vcx.run_until_parked();
    click_selector(vcx, "widget-bookmarks-folder-opt-9");
    vcx.run_until_parked();
    assert_eq!(picked_folder.get(), Some(work_id));

    click_selector(vcx, "widget-bookmarks-display-icon_only");
    vcx.run_until_parked();
    assert_eq!(
        picked_display.get(),
        Some(BookmarksBarDisplayMode::IconOnly)
    );

    click_selector(vcx, "widget-bookmarks-hide-empty-row");
    vcx.run_until_parked();
    assert_eq!(toggled_empty.get(), 1);
}

#[gpui::test]
fn bookmarks_bar_dropdown_menu_clicks_bookmark_and_context_menu_dispatches_action(
    cx: &mut TestAppContext,
) {
    let opened_url = Rc::new(RefCell::new(None::<String>));
    let opened_cb = opened_url.clone();
    let entries = vec![
        BookmarksBarMenuEntry::Bookmark {
            id: BookmarkId(1),
            title: "Example".to_string(),
            url: "https://example.org".to_string(),
            favicon: None,
        },
        BookmarksBarMenuEntry::Folder {
            id: BookmarkId(2),
            title: "Sub".to_string(),
        },
    ];
    let h = compute_bookmarks_bar_menu_height(entries.len(), 320.0);
    let (_view, vcx) = cx.add_window_view(move |_win, cx| {
        BookmarksBarMenuView::new(
            BookmarksBarMenuProps {
                palette: UiPalette::dark(),
                language: Language::English,
                depth: 0,
                entries,
                open_subfolder_id: None,
                animations_enabled: false,
                size_logical: (220.0, h),
                needs_scroll: false,
            },
            Rc::new(move |ev, _| {
                if let BookmarksBarMenuEvent::OpenBookmark { url, .. } = ev {
                    *opened_cb.borrow_mut() = Some(url);
                }
            }),
            Rc::new(|_| {}),
            cx,
        )
    });
    vcx.simulate_resize(size(px(220.0), px(h)));
    vcx.run_until_parked();

    click_selector(vcx, "bbar-menu-d0-row-1");
    vcx.run_until_parked();
    assert_eq!(opened_url.borrow().as_deref(), Some("https://example.org"));

    let dispatched = Rc::new(RefCell::new(None::<BookmarksBarContextAction>));
    let disp_cb = dispatched.clone();
    let target = BookmarksBarContextTarget::Bookmark {
        id: BookmarkId(1),
        url: "https://example.org".to_string(),
        parent_id: BookmarkId::ROOT,
    };
    let ch = compute_bookmarks_bar_context_menu_height(&target, true);
    let (_ctx_view, cvcx) = cx.add_window_view(move |_win, cx| {
        BookmarksBarContextMenuView::new(
            BookmarksBarContextMenuProps {
                palette: UiPalette::dark(),
                language: Language::English,
                target,
                can_bookmark_active_tab: true,
                customizing_toolbar: false,
                hide_bar_hint: Some(SharedString::from("Ctrl+Shift+B")),
                animations_enabled: false,
                size_logical: (240.0, ch),
            },
            Rc::new(move |act, _| *disp_cb.borrow_mut() = Some(act)),
            Rc::new(|_| {}),
            cx,
        )
    });
    cvcx.simulate_resize(size(px(240.0), px(ch)));
    cvcx.run_until_parked();

    click_selector(cvcx, "bbar-ctx-copy");
    cvcx.run_until_parked();
    assert_eq!(
        *dispatched.borrow(),
        Some(BookmarksBarContextAction::CopyUrl(
            "https://example.org".to_string()
        ))
    );
}
