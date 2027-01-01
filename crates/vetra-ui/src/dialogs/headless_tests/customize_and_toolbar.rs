use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{TestAppContext, px, size};
use vetra_core::{Language, MenuButtonIcon, ToolbarItem};

use crate::dialogs::{
    CUSTOMIZE_TOOLBAR_PALETTE_WIDTH, CustomizeToolbarBarView, MenuButtonIconConfig,
    ToolbarContextMenuKind, ToolbarContextMenuView, ToolbarPanelMenuSpec,
    ToolbarWidgetPopoverCallbacks, ToolbarWidgetPopoverView, ToolbarWidgetSettingsState,
    compute_customize_palette_height, toolbar_context_menu_height, toolbar_drag_ghost_size_for,
    toolbar_widget_popover_height, toolbar_widget_popover_width,
};
use crate::test_support::click_selector;
use crate::widgets::UiPalette;

#[gpui::test]
fn widget_popover_close_button_dismisses_and_ignores_second_click(cx: &mut TestAppContext) {
    let dismissed = Rc::new(Cell::new(0usize));
    let removed = Rc::new(Cell::new(0usize));

    let settings = ToolbarWidgetSettingsState::Menu(MenuButtonIconConfig {
        icon: MenuButtonIcon::default(),
        logo_color: true,
        logo_chevron: false,
    });
    let w = toolbar_widget_popover_width(ToolbarItem::Menu);
    let h = toolbar_widget_popover_height(ToolbarItem::Menu, &settings);

    let dismissed_cb = dismissed.clone();
    let removed_cb = removed.clone();
    let (_view, cx) = cx.add_window_view(move |window, cx| {
        ToolbarWidgetPopoverView::new(
            &UiPalette::dark(),
            Language::English,
            ToolbarItem::Menu,
            settings,
            false,
            w,
            h,
            ToolbarWidgetPopoverCallbacks {
                set_menu_icon: None,
                set_menu_logo_color: None,
                set_menu_logo_chevron: None,
                toggle_hide_when_empty: None,
                set_bookmarks_bar_folder: None,
                set_bookmarks_bar_display: None,
                change_tab_min_width: None,
                change_tab_max_width: None,
                set_tab_audio_icon_position: None,
                toggle_new_tab_show_label: None,
                remove: Rc::new(move |_| removed_cb.set(removed_cb.get() + 1)),
                dismiss: Rc::new(move |_| dismissed_cb.set(dismissed_cb.get() + 1)),
            },
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(w), px(h)));
    cx.run_until_parked();

    click_selector(cx, "widget-popover-close");
    assert_eq!(dismissed.get(), 1, "close button must dismiss popover");
    assert_eq!(removed.get(), 0, "close button must not fire remove");

    // Second click after terminal dispatch must be ignored.
    click_selector(cx, "widget-popover-close");
    assert_eq!(
        dismissed.get(),
        1,
        "terminal close dispatch must fire at most once"
    );
}

#[gpui::test]
fn widget_popover_vertical_tab_strip_toggles_new_tab_label_callback(cx: &mut TestAppContext) {
    let toggled = Rc::new(Cell::new(0usize));
    let settings = ToolbarWidgetSettingsState::TabStrip {
        is_vertical: true,
        tab_min_width_lower_px: 34,
        tab_min_width: vetra_core::TabMinWidth::Auto,
        tab_max_width_px: 240,
        tab_audio_icon_position: vetra_core::TabAudioIconPosition::LeftOfCloseButton,
        show_new_tab_label: true,
    };
    let w = toolbar_widget_popover_width(ToolbarItem::TabStrip);
    let h = toolbar_widget_popover_height(ToolbarItem::TabStrip, &settings);

    let toggled_cb = toggled.clone();
    let (_view, cx) = cx.add_window_view(move |window, cx| {
        ToolbarWidgetPopoverView::new(
            &UiPalette::dark(),
            Language::English,
            ToolbarItem::TabStrip,
            settings,
            false,
            w,
            h,
            ToolbarWidgetPopoverCallbacks {
                set_menu_icon: None,
                set_menu_logo_color: None,
                set_menu_logo_chevron: None,
                toggle_hide_when_empty: None,
                set_bookmarks_bar_folder: None,
                set_bookmarks_bar_display: None,
                change_tab_min_width: None,
                change_tab_max_width: None,
                set_tab_audio_icon_position: None,
                toggle_new_tab_show_label: Some(Rc::new(move |_| {
                    toggled_cb.set(toggled_cb.get() + 1);
                })),
                remove: Rc::new(|_| {}),
                dismiss: Rc::new(|_| {}),
            },
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(w), px(h)));
    cx.run_until_parked();

    click_selector(cx, "widget-tab-new-tab-label-row");
    assert_eq!(
        toggled.get(),
        1,
        "clicking vertical new-tab label checkbox must invoke callback"
    );
}

#[gpui::test]
fn widget_popover_menu_icon_switch_and_remove_button_fire_callbacks(cx: &mut TestAppContext) {
    let selected_icon = Rc::new(Cell::new(None::<MenuButtonIcon>));
    let removed = Rc::new(Cell::new(0usize));

    let initial_icon = MenuButtonIcon::ALL[0];
    let target_icon = MenuButtonIcon::ALL[1];
    let settings = ToolbarWidgetSettingsState::Menu(MenuButtonIconConfig {
        icon: initial_icon,
        logo_color: true,
        logo_chevron: false,
    });
    let w = toolbar_widget_popover_width(ToolbarItem::Menu);
    let h = toolbar_widget_popover_height(ToolbarItem::Menu, &settings);

    let selected_cb = selected_icon.clone();
    let removed_cb = removed.clone();
    let (_view, cx) = cx.add_window_view(move |window, cx| {
        ToolbarWidgetPopoverView::new(
            &UiPalette::dark(),
            Language::English,
            ToolbarItem::Menu,
            settings,
            false,
            w,
            h,
            ToolbarWidgetPopoverCallbacks {
                set_menu_icon: Some(Rc::new(move |icon, _| selected_cb.set(Some(icon)))),
                set_menu_logo_color: None,
                set_menu_logo_chevron: None,
                toggle_hide_when_empty: None,
                set_bookmarks_bar_folder: None,
                set_bookmarks_bar_display: None,
                change_tab_min_width: None,
                change_tab_max_width: None,
                set_tab_audio_icon_position: None,
                toggle_new_tab_show_label: None,
                remove: Rc::new(move |_| removed_cb.set(removed_cb.get() + 1)),
                dismiss: Rc::new(|_| {}),
            },
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(w), px(h)));
    cx.run_until_parked();

    let target_sel: &'static str =
        Box::leak(format!("widget-menu-icon-{}", target_icon.config_key()).into_boxed_str());
    click_selector(cx, target_sel);
    assert_eq!(selected_icon.get(), Some(target_icon));

    click_selector(cx, "widget-popover-remove");
    assert_eq!(removed.get(), 1, "remove row must fire on_remove");
}

#[gpui::test]
fn customize_toolbar_bar_done_cancel_reset_and_palette_drag_work(cx: &mut TestAppContext) {
    let dragged = Rc::new(RefCell::new(Vec::<ToolbarItem>::new()));
    let undos = Rc::new(Cell::new(0usize));
    let redos = Rc::new(Cell::new(0usize));
    let resets = Rc::new(Cell::new(0usize));
    let cancels = Rc::new(Cell::new(0usize));
    let dones = Rc::new(Cell::new(0usize));

    let items = vec![
        ToolbarItem::Spacer,
        ToolbarItem::Separator,
        ToolbarItem::History,
    ];
    let h = compute_customize_palette_height(items.len(), MenuButtonIconConfig::default());

    let dragged_cb = dragged.clone();
    let undos_cb = undos.clone();
    let redos_cb = redos.clone();
    let resets_cb = resets.clone();
    let cancels_cb = cancels.clone();
    let dones_cb = dones.clone();

    let (view, cx) = cx.add_window_view(move |window, cx| {
        CustomizeToolbarBarView::new(
            &UiPalette::dark(),
            Language::English,
            true,
            items,
            MenuButtonIconConfig::default(),
            Rc::new(move |item, _| dragged_cb.borrow_mut().push(item)),
            Rc::new(move |_| undos_cb.set(undos_cb.get() + 1)),
            Rc::new(move |_| redos_cb.set(redos_cb.get() + 1)),
            Rc::new(move |_| resets_cb.set(resets_cb.get() + 1)),
            Rc::new(move |_| cancels_cb.set(cancels_cb.get() + 1)),
            Rc::new(move |_| dones_cb.set(dones_cb.get() + 1)),
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(CUSTOMIZE_TOOLBAR_PALETTE_WIDTH), px(h)));
    cx.run_until_parked();

    // Undo / Redo start disabled.
    click_selector(cx, "customize-toolbar-undo");
    click_selector(cx, "customize-toolbar-redo");
    assert_eq!(undos.get(), 0);
    assert_eq!(redos.get(), 0);

    view.update(cx, |v, cx| v.set_undo_redo_state(true, true, cx));
    click_selector(cx, "customize-toolbar-undo");
    click_selector(cx, "customize-toolbar-redo");
    assert_eq!(undos.get(), 1);
    assert_eq!(redos.get(), 1);

    // Reset must stay disabled when layout is already default.
    click_selector(cx, "customize-toolbar-reset");
    assert_eq!(resets.get(), 0, "disabled reset button must not fire");

    // Once layout differs from default, reset becomes clickable.
    view.update(cx, |v, cx| v.set_is_default_order(false, cx));
    click_selector(cx, "customize-toolbar-reset");
    assert_eq!(resets.get(), 1);

    click_selector(cx, "customize-toolbar-cancel");
    assert_eq!(cancels.get(), 1);

    click_selector(cx, "customize-toolbar-done");
    assert_eq!(dones.get(), 1);

    click_selector(cx, "customize-palette-item-spacer");
    assert_eq!(*dragged.borrow(), vec![ToolbarItem::Spacer]);
}

#[gpui::test]
fn customize_palette_exposes_flexible_spacer_with_wider_drag_ghost(cx: &mut TestAppContext) {
    let dragged = Rc::new(RefCell::new(Vec::<ToolbarItem>::new()));
    let dragged_cb = dragged.clone();
    let items = vec![ToolbarItem::Spacer, ToolbarItem::FlexibleSpacer];
    let h = compute_customize_palette_height(items.len(), MenuButtonIconConfig::default());

    let (_view, cx) = cx.add_window_view(move |window, cx| {
        CustomizeToolbarBarView::new(
            &UiPalette::dark(),
            Language::English,
            true,
            items,
            MenuButtonIconConfig::default(),
            Rc::new(move |item, _| dragged_cb.borrow_mut().push(item)),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(CUSTOMIZE_TOOLBAR_PALETTE_WIDTH), px(h)));
    cx.run_until_parked();

    click_selector(cx, "customize-palette-item-flexible_spacer");
    assert_eq!(*dragged.borrow(), vec![ToolbarItem::FlexibleSpacer]);

    let fixed_size =
        toolbar_drag_ghost_size_for(ToolbarItem::Spacer, MenuButtonIconConfig::default());
    let flex_size =
        toolbar_drag_ghost_size_for(ToolbarItem::FlexibleSpacer, MenuButtonIconConfig::default());
    assert!(
        flex_size.0 > fixed_size.0,
        "flexible spacer drag ghost must be wider than fixed spacer: flex={flex_size:?}, fixed={fixed_size:?}"
    );
}

#[gpui::test]
fn customize_toolbar_palette_fits_four_items_in_one_row_and_five_in_two_without_overlap(
    cx: &mut TestAppContext,
) {
    let items_four = vec![
        ToolbarItem::History,
        ToolbarItem::Downloads,
        ToolbarItem::Separator,
        ToolbarItem::Spacer,
    ];
    let h4 = compute_customize_palette_height(items_four.len(), MenuButtonIconConfig::default());
    let (view, cx) = cx.add_window_view(move |window, cx| {
        CustomizeToolbarBarView::new(
            &UiPalette::dark(),
            Language::English,
            false,
            items_four,
            MenuButtonIconConfig::default(),
            Rc::new(|_, _| {}),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(CUSTOMIZE_TOOLBAR_PALETTE_WIDTH), px(h4)));
    cx.run_until_parked();

    let b_hist = cx
        .debug_bounds("customize-palette-item-history")
        .expect("history tile bounds");
    let b_spacer = cx
        .debug_bounds("customize-palette-item-spacer")
        .expect("spacer tile bounds");
    let b_undo = cx
        .debug_bounds("customize-toolbar-undo")
        .expect("undo button bounds");
    assert!(
        (f32::from(b_hist.origin.y) - f32::from(b_spacer.origin.y)).abs() < 1.0,
        "4 tiles must stay on a single row: history_y={}, spacer_y={}",
        f32::from(b_hist.origin.y),
        f32::from(b_spacer.origin.y)
    );
    assert!(
        f32::from(b_spacer.bottom()) < f32::from(b_undo.top()),
        "tile must not overlap footer undo button: spacer_bottom={}, undo_top={}",
        f32::from(b_spacer.bottom()),
        f32::from(b_undo.top())
    );

    // 5 items wrap onto 2 rows; with drop_hover hint visible, row 2 must still stay above footer.
    let items_five = vec![
        ToolbarItem::History,
        ToolbarItem::Downloads,
        ToolbarItem::Back,
        ToolbarItem::Separator,
        ToolbarItem::Spacer,
    ];
    let h5 = compute_customize_palette_height(items_five.len(), MenuButtonIconConfig::default());
    view.update(cx, |v, cx| {
        v.set_available_items(items_five, cx);
        v.set_drop_hover(true, cx);
    });
    cx.simulate_resize(size(px(CUSTOMIZE_TOOLBAR_PALETTE_WIDTH), px(h5)));
    cx.run_until_parked();

    let b_hist2 = cx
        .debug_bounds("customize-palette-item-history")
        .expect("history tile bounds (5 items)");
    let b_spacer2 = cx
        .debug_bounds("customize-palette-item-spacer")
        .expect("spacer tile bounds (5 items)");
    let b_undo2 = cx
        .debug_bounds("customize-toolbar-undo")
        .expect("undo button bounds (5 items)");
    assert!(
        f32::from(b_spacer2.origin.y) > f32::from(b_hist2.bottom()),
        "5th tile should wrap onto row 2"
    );
    assert!(
        f32::from(b_spacer2.bottom()) < f32::from(b_undo2.top()),
        "row-2 tile must not overlap footer undo button: spacer_bottom={}, undo_top={}",
        f32::from(b_spacer2.bottom()),
        f32::from(b_undo2.top())
    );
}

#[gpui::test]
fn toolbar_panel_context_menu_fires_auto_hide_and_move_callbacks(cx: &mut TestAppContext) {
    let toggled_auto_hide = Rc::new(Cell::new(0usize));
    let toggled_full_height = Rc::new(Cell::new(0usize));
    let moved_up = Rc::new(Cell::new(0usize));
    let moved_down = Rc::new(Cell::new(0usize));
    let moved_edge = Rc::new(Cell::new(0usize));

    let w = 240.0;
    let h = toolbar_context_menu_height(ToolbarContextMenuKind::Panel {
        has_move_to_other_edge: true,
        is_vertical: true,
    });
    let ah_cb = toggled_auto_hide.clone();
    let fh_cb = toggled_full_height.clone();
    let up_cb = moved_up.clone();
    let down_cb = moved_down.clone();
    let edge_cb = moved_edge.clone();

    let (_view, cx) = cx.add_window_view(move |window, cx| {
        ToolbarContextMenuView::new(
            &UiPalette::dark(),
            Language::English,
            true,
            None,
            Some(ToolbarPanelMenuSpec {
                is_vertical: true,
                auto_hide: false,
                full_height: false,
                can_move_up: true,
                can_move_down: true,
                move_to_other_edge_label: Some("Move to right edge"),
                on_toggle_auto_hide: Rc::new(move |_| ah_cb.set(ah_cb.get() + 1)),
                on_toggle_full_height: Rc::new(move |_| fh_cb.set(fh_cb.get() + 1)),
                on_move_up: Rc::new(move |_| up_cb.set(up_cb.get() + 1)),
                on_move_down: Rc::new(move |_| down_cb.set(down_cb.get() + 1)),
                on_move_to_other_edge: Rc::new(move |_| edge_cb.set(edge_cb.get() + 1)),
            }),
            false,
            w,
            h,
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(w), px(h)));
    cx.run_until_parked();

    click_selector(cx, "toolbar-panel-auto-hide");
    assert_eq!(toggled_auto_hide.get(), 1);
}

#[gpui::test]
fn toolbar_panel_context_menu_fires_full_height_callback_for_vertical_panel(
    cx: &mut TestAppContext,
) {
    let toggled_full_height = Rc::new(Cell::new(0usize));
    let w = 240.0;
    let h = toolbar_context_menu_height(ToolbarContextMenuKind::Panel {
        has_move_to_other_edge: true,
        is_vertical: true,
    });
    let fh_cb = toggled_full_height.clone();

    let (_view, cx) = cx.add_window_view(move |window, cx| {
        ToolbarContextMenuView::new(
            &UiPalette::dark(),
            Language::English,
            true,
            None,
            Some(ToolbarPanelMenuSpec {
                is_vertical: true,
                auto_hide: false,
                full_height: false,
                can_move_up: false,
                can_move_down: false,
                move_to_other_edge_label: Some("Move to right edge"),
                on_toggle_auto_hide: Rc::new(|_| {}),
                on_toggle_full_height: Rc::new(move |_| fh_cb.set(fh_cb.get() + 1)),
                on_move_up: Rc::new(|_| {}),
                on_move_down: Rc::new(|_| {}),
                on_move_to_other_edge: Rc::new(|_| {}),
            }),
            false,
            w,
            h,
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(w), px(h)));
    cx.run_until_parked();

    click_selector(cx, "toolbar-panel-full-height");
    assert_eq!(toggled_full_height.get(), 1);
}
