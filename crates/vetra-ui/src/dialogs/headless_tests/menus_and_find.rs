use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{Modifiers, SharedString, TestAppContext, VisualTestContext, px, size};
use vetra_core::Language;

use crate::dialogs::{
    FIND_BAR_HEIGHT_PX, FIND_BAR_WIDTH_PX, FindBarCallbacks, FindBarMatchState, FindBarOpenProps,
    FindBarPopupView, FindBarShortcutHints, FindBarTabSnapshot, FindBarTooltipHover,
    MENU_POPUP_HEIGHT, MenuPopupCallbacks, MenuPopupHints, MenuPopupProps, MenuPopupView,
    MenuZoomState,
};
use crate::test_support::click_selector;
use crate::widgets::UiPalette;

#[gpui::test]
fn main_menu_open_file_item_fires_callback_once(cx: &mut TestAppContext) {
    let opened_file = Rc::new(Cell::new(0usize));
    let opened_cb = opened_file.clone();
    let noop = Rc::new(|_: &mut gpui::App| {});
    let width = 260.0_f32;
    let height = MENU_POPUP_HEIGHT;

    let (_view, vcx) = cx.add_window_view(move |_window, cx| {
        MenuPopupView::new(
            MenuPopupProps {
                palette: UiPalette::dark(),
                language: Language::English,
                zoom: MenuZoomState::default(),
                can_find_in_page: true,
                hints: MenuPopupHints {
                    new_window: Some(SharedString::from("Ctrl+N")),
                    new_anonymous_window: Some(SharedString::from("Ctrl+Shift+N")),
                    open_file: Some(SharedString::from("Ctrl+O")),
                    find_in_page: Some(SharedString::from("Ctrl+F")),
                    close_window: Some(SharedString::from("Ctrl+Shift+W")),
                    bookmarks: Some(SharedString::from("Ctrl+Shift+O")),
                    bookmarks_bar: None,
                    history: Some(SharedString::from("Ctrl+H")),
                    downloads: Some(SharedString::from("Ctrl+J")),
                    settings: Some(SharedString::from("Ctrl+,")),
                    restart: None,
                    exit: Some(SharedString::from("Ctrl+Shift+Q")),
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
                open_file: Rc::new(move |_| opened_cb.set(opened_cb.get() + 1)),
                find_in_page: noop.clone(),
                zoom_out: noop.clone(),
                zoom_in: noop.clone(),
                zoom_reset: noop.clone(),
                close_window: noop.clone(),
                toggle_customize_toolbar: noop.clone(),
                open_bookmarks: noop.clone(),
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

    click_selector(vcx, "menu-open-file");
    assert_eq!(
        opened_file.get(),
        1,
        "Open file menu item must fire callback"
    );

    click_selector(vcx, "menu-open-file");
    assert_eq!(
        opened_file.get(),
        1,
        "terminal menu dispatch must ignore repeated clicks"
    );
}

fn spawn_main_menu_for_find_test(
    cx: &mut TestAppContext,
    language: Language,
    can_find_in_page: bool,
) -> (Rc<Cell<usize>>, &mut VisualTestContext) {
    let triggered = Rc::new(Cell::new(0usize));
    let triggered_cb = triggered.clone();
    let noop = Rc::new(|_: &mut gpui::App| {});
    let width = 260.0_f32;
    let height = MENU_POPUP_HEIGHT;

    let (_view, vcx) = cx.add_window_view(move |_window, cx| {
        MenuPopupView::new(
            MenuPopupProps {
                palette: UiPalette::dark(),
                language,
                zoom: MenuZoomState::default(),
                can_find_in_page,
                hints: MenuPopupHints {
                    new_window: None,
                    new_anonymous_window: None,
                    open_file: None,
                    find_in_page: Some(SharedString::from("Ctrl+F")),
                    close_window: None,
                    bookmarks: None,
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
                find_in_page: Rc::new(move |_| triggered_cb.set(triggered_cb.get() + 1)),
                zoom_out: noop.clone(),
                zoom_in: noop.clone(),
                zoom_reset: noop.clone(),
                close_window: noop.clone(),
                toggle_customize_toolbar: noop.clone(),
                open_bookmarks: noop.clone(),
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
    (triggered, vcx)
}

#[gpui::test]
fn main_menu_find_in_page_item_fires_callback_when_enabled_and_blocks_when_disabled(
    cx: &mut TestAppContext,
) {
    let (triggered, vcx) = spawn_main_menu_for_find_test(cx, Language::Russian, true);
    click_selector(vcx, "menu-find-in-page");
    assert_eq!(triggered.get(), 1);
    click_selector(vcx, "menu-find-in-page");
    assert_eq!(
        triggered.get(),
        1,
        "terminal menu dispatch must ignore repeated clicks"
    );

    let (disabled_hits, vcx2) = spawn_main_menu_for_find_test(cx, Language::English, false);
    click_selector(vcx2, "menu-find-in-page");
    assert_eq!(
        disabled_hits.get(),
        0,
        "disabled Find in page item must not fire callback"
    );
}

#[gpui::test]
fn find_bar_popup_handles_typing_step_buttons_shortcuts_and_close(cx: &mut TestAppContext) {
    let queries = Rc::new(RefCell::new(Vec::<String>::new()));
    let steps = Rc::new(RefCell::new(Vec::<bool>::new()));
    let shortcuts = Rc::new(RefCell::new(Vec::<String>::new()));
    let closes = Rc::new(Cell::new(0usize));

    let query_cb = queries.clone();
    let step_cb = steps.clone();
    let shortcut_cb = shortcuts.clone();
    let close_cb = closes.clone();
    let noop = Rc::new(|_: &mut gpui::App| {});

    let (view, vcx) = cx.add_window_view(move |window, cx| {
        FindBarPopupView::new(
            FindBarOpenProps {
                palette: UiPalette::dark(),
                language: Language::Russian,
                shortcut_hints: FindBarShortcutHints::default(),
                snapshot: FindBarTabSnapshot::default(),
                select_all: false,
                animations_enabled: false,
            },
            FindBarCallbacks {
                query_changed: Rc::new(move |q, _| query_cb.borrow_mut().push(q)),
                step: Rc::new(move |fwd, _| step_cb.borrow_mut().push(fwd)),
                close: Rc::new(move |_| close_cb.set(close_cb.get() + 1)),
                shortcut: Rc::new(move |sc, _| shortcut_cb.borrow_mut().push(sc)),
                close_window: noop,
                tooltip_hover: Rc::new(|_, _| {}),
            },
            window,
            cx,
        )
    });
    vcx.simulate_resize(size(px(FIND_BAR_WIDTH_PX), px(FIND_BAR_HEIGHT_PX)));
    vcx.run_until_parked();

    click_selector(vcx, "find-bar-next");
    click_selector(vcx, "find-bar-prev");
    assert!(steps.borrow().is_empty());

    vcx.simulate_keystrokes("a b");
    vcx.run_until_parked();
    assert_eq!(queries.borrow().last().map(String::as_str), Some("ab"));

    view.update(vcx, |this, cx| {
        this.set_match_state(
            FindBarMatchState {
                active_match: 1,
                total_matches: 3,
                final_update: true,
            },
            cx,
        );
    });
    vcx.run_until_parked();

    click_selector(vcx, "find-bar-next");
    click_selector(vcx, "find-bar-prev");
    vcx.simulate_keystrokes("enter");
    vcx.simulate_keystrokes("shift-enter");
    vcx.run_until_parked();
    assert_eq!(*steps.borrow(), vec![true, false, true, false]);

    vcx.simulate_keystrokes("f3");
    vcx.simulate_keystrokes("shift-f3");
    vcx.simulate_keystrokes("ctrl-g");
    vcx.simulate_keystrokes("ctrl-f");
    vcx.run_until_parked();
    assert_eq!(
        *shortcuts.borrow(),
        vec![
            "f3".to_string(),
            "shift+f3".to_string(),
            "ctrl+g".to_string(),
            "ctrl+f".to_string(),
        ]
    );

    click_selector(vcx, "find-bar-close");
    assert_eq!(closes.get(), 1);
    click_selector(vcx, "find-bar-close");
    assert_eq!(closes.get(), 1);
}

#[gpui::test]
fn find_bar_keeps_match_counter_visible_during_recalculation_until_cleared(
    cx: &mut TestAppContext,
) {
    let noop = Rc::new(|_: &mut gpui::App| {});
    let (view, vcx) = cx.add_window_view(move |window, cx| {
        FindBarPopupView::new(
            FindBarOpenProps {
                palette: UiPalette::dark(),
                language: Language::Russian,
                shortcut_hints: FindBarShortcutHints::default(),
                snapshot: FindBarTabSnapshot::default(),
                select_all: false,
                animations_enabled: false,
            },
            FindBarCallbacks {
                query_changed: Rc::new(|_, _| {}),
                step: Rc::new(|_, _| {}),
                close: noop.clone(),
                shortcut: Rc::new(|_, _| {}),
                close_window: noop,
                tooltip_hover: Rc::new(|_, _| {}),
            },
            window,
            cx,
        )
    });
    vcx.simulate_resize(size(px(FIND_BAR_WIDTH_PX), px(FIND_BAR_HEIGHT_PX)));
    vcx.run_until_parked();

    vcx.simulate_keystrokes("a");
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |this, _| this.current_counter_badge()),
        None
    );

    view.update(vcx, |this, cx| {
        this.set_match_state(
            FindBarMatchState {
                active_match: 1,
                total_matches: 8,
                final_update: true,
            },
            cx,
        );
    });
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |this, _| this.current_counter_badge()),
        Some(("1/8".to_string(), false))
    );

    // Typing another character recalculates matches, but the badge must stay visible in place
    // instead of hiding and reappearing with a collapse animation.
    vcx.simulate_keystrokes("b");
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |this, _| this.current_counter_badge()),
        Some(("1/8".to_string(), false))
    );

    // Clearing the query completely hides the badge.
    vcx.simulate_keystrokes("backspace backspace");
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |this, _| this.current_counter_badge()),
        None
    );
}

#[gpui::test]
fn find_bar_action_buttons_emit_tooltip_shortcut_hints_and_sync_updates(cx: &mut TestAppContext) {
    let hovers = Rc::new(RefCell::new(Vec::<FindBarTooltipHover>::new()));
    let hovers_cb = hovers.clone();
    let noop = Rc::new(|_: &mut gpui::App| {});

    let (view, vcx) = cx.add_window_view(move |window, cx| {
        FindBarPopupView::new(
            FindBarOpenProps {
                palette: UiPalette::dark(),
                language: Language::Russian,
                shortcut_hints: FindBarShortcutHints {
                    prev: Some(SharedString::from("Shift+F3")),
                    next: Some(SharedString::from("F3")),
                },
                snapshot: FindBarTabSnapshot::default(),
                select_all: false,
                animations_enabled: false,
            },
            FindBarCallbacks {
                query_changed: Rc::new(|_, _| {}),
                step: Rc::new(|_, _| {}),
                close: noop.clone(),
                shortcut: Rc::new(|_, _| {}),
                close_window: noop,
                tooltip_hover: Rc::new(move |h, _| hovers_cb.borrow_mut().push(h)),
            },
            window,
            cx,
        )
    });
    vcx.simulate_resize(size(px(FIND_BAR_WIDTH_PX), px(FIND_BAR_HEIGHT_PX)));
    vcx.run_until_parked();

    for (selector, expected_key, expected_shortcut) in [
        ("find-bar-prev", "find-bar-prev", Some("Shift+F3")),
        ("find-bar-next", "find-bar-next", Some("F3")),
        ("find-bar-close", "find-bar-close", Some("Esc")),
    ] {
        let bounds = vcx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing selector {selector}"));
        vcx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
        vcx.run_until_parked();
        let last = hovers
            .borrow()
            .iter()
            .rev()
            .find(|h| h.hovered && h.key.as_ref() == expected_key)
            .cloned()
            .unwrap_or_else(|| panic!("expected hover event for {expected_key}"));
        assert_eq!(last.shortcut.as_deref(), expected_shortcut);
        assert!(last.anchor_bounds.is_some());
    }

    // Live shortcut update reflects immediately on subsequent hovers.
    view.update(vcx, |this, cx| {
        this.set_shortcut_hints(
            FindBarShortcutHints {
                prev: Some(SharedString::from("Ctrl+Shift+G")),
                next: Some(SharedString::from("Ctrl+G")),
            },
            cx,
        );
    });
    vcx.run_until_parked();

    let next_bounds = vcx.debug_bounds("find-bar-next").unwrap();
    vcx.simulate_mouse_move(next_bounds.center(), None, Modifiers::none());
    vcx.run_until_parked();
    let updated = hovers
        .borrow()
        .iter()
        .rev()
        .find(|h| h.hovered && h.key.as_ref() == "find-bar-next")
        .cloned()
        .expect("expected updated hover for find-bar-next");
    assert_eq!(updated.shortcut.as_deref(), Some("Ctrl+G"));
}
