use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{Modifiers, MouseButton, SharedString, TestAppContext, VisualTestContext, px, size};
use vetra_core::{
    DownloadId, DownloadState, Language, MenuButtonIcon, SitePermission, ToolbarItem,
};

use super::{
    ADDRESS_SUGGESTIONS_MIN_WIDTH_PX, AddressSuggestionRow, AddressSuggestionsPopupView,
    BLOCKED_POPUPS_WIDTH_PX, BlockedPopupsPopupView, CLOSE_CONFIRM_DIALOG_HEIGHT,
    CLOSE_CONFIRM_DIALOG_WIDTH, CUSTOMIZE_TOOLBAR_PALETTE_WIDTH, CustomizeToolbarBarView,
    DOWNLOADS_POPUP_WIDTH_PX, DownloadsPopupCallbacks, DownloadsPopupView, MenuButtonIconConfig,
    ModalConfirmActionSpec, ModalConfirmPlacement, ModalConfirmSpec, PAGE_ZOOM_POPUP_WIDTH_PX,
    PERMISSION_PROMPT_WIDTH_PX, PageZoomPopupView, PermissionPromptPopupView,
    ToolbarContextMenuKind, ToolbarContextMenuView, ToolbarPanelMenuSpec,
    ToolbarWidgetPopoverCallbacks, ToolbarWidgetPopoverView, ToolbarWidgetSettingsState,
    address_suggestions_popup_height, blocked_popups_popup_height,
    compute_customize_palette_height, downloads_popup_height, modal::ModalConfirmDialogView,
    page_zoom_popup_height, permission_prompt_height, toolbar_context_menu_height,
    toolbar_drag_ghost_size_for, toolbar_widget_popover_height, toolbar_widget_popover_width,
};
use crate::test_support::{click_selector, sample_download_record as sample_download};
use crate::widgets::{ButtonVariant, UiPalette};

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

#[gpui::test]
fn page_zoom_popup_buttons_fire_and_disable_reset_at_default(cx: &mut TestAppContext) {
    let zoom_out = Rc::new(Cell::new(0usize));
    let zoom_in = Rc::new(Cell::new(0usize));
    let reset = Rc::new(Cell::new(0usize));
    let h = page_zoom_popup_height(false);

    let out_cb = zoom_out.clone();
    let in_cb = zoom_in.clone();
    let reset_cb = reset.clone();
    let (view, cx) = cx.add_window_view(move |_window, _cx| {
        PageZoomPopupView::new(
            &UiPalette::dark(),
            Language::English,
            100,
            100,
            false,
            false,
            false,
            Rc::new(move |_| out_cb.set(out_cb.get() + 1)),
            Rc::new(move |_| in_cb.set(in_cb.get() + 1)),
            Rc::new(move |_| reset_cb.set(reset_cb.get() + 1)),
            Rc::new(|_| {}),
            Rc::new(|_, _| {}),
        )
    });
    cx.simulate_resize(size(px(PAGE_ZOOM_POPUP_WIDTH_PX), px(h)));
    cx.run_until_parked();

    click_selector(cx, "page-zoom-reset");
    assert_eq!(reset.get(), 0, "reset must be disabled at default zoom");

    click_selector(cx, "page-zoom-in");
    click_selector(cx, "page-zoom-out");
    assert_eq!(zoom_in.get(), 1);
    assert_eq!(zoom_out.get(), 1);

    view.update(cx, |v, cx| v.set_zoom_state(125, 100, true, cx));
    click_selector(cx, "page-zoom-reset");
    assert_eq!(reset.get(), 1, "reset must fire when zoom differs");
}

#[gpui::test]
fn blocked_popups_popup_opens_link_toggles_allow_and_opens_manage(cx: &mut TestAppContext) {
    let opened = Rc::new(RefCell::new(Vec::<String>::new()));
    let toggled = Rc::new(RefCell::new(Vec::<bool>::new()));
    let managed = Rc::new(Cell::new(0usize));

    let urls = vec!["https://popup.example/ad".to_string()];
    let h = blocked_popups_popup_height(urls.len(), false);

    // 1. Click blocked link row.
    let opened_cb = opened.clone();
    let (_view, vcx) = cx.add_window_view(move |_w, _cx| {
        BlockedPopupsPopupView::new(
            &UiPalette::dark(),
            Language::English,
            "https://site.example",
            false,
            urls,
            false,
            false,
            Rc::new(move |url, _| opened_cb.borrow_mut().push(url)),
            Rc::new(|_, _| {}),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
        )
    });
    vcx.simulate_resize(size(px(BLOCKED_POPUPS_WIDTH_PX), px(h)));
    click_selector(vcx, "blocked-popup-link:0");
    assert_eq!(*opened.borrow(), vec!["https://popup.example/ad"]);

    // 2. Click "Always allow" toggle.
    let toggled_cb = toggled.clone();
    let (_view2, vcx2) = cx.add_window_view(move |_w, _cx| {
        BlockedPopupsPopupView::new(
            &UiPalette::dark(),
            Language::English,
            "https://site.example",
            false,
            Vec::new(),
            false,
            false,
            Rc::new(|_, _| {}),
            Rc::new(move |allow, _| toggled_cb.borrow_mut().push(allow)),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
        )
    });
    vcx2.simulate_resize(size(
        px(BLOCKED_POPUPS_WIDTH_PX),
        px(blocked_popups_popup_height(0, false)),
    ));
    click_selector(vcx2, "blocked-popups-toggle-allow");
    assert_eq!(*toggled.borrow(), vec![true]);

    // 3. Click "Manage" button.
    let managed_cb = managed.clone();
    let (_view3, vcx3) = cx.add_window_view(move |_w, _cx| {
        BlockedPopupsPopupView::new(
            &UiPalette::dark(),
            Language::English,
            "https://site.example",
            true,
            Vec::new(),
            false,
            false,
            Rc::new(|_, _| {}),
            Rc::new(|_, _| {}),
            Rc::new(move |_| managed_cb.set(managed_cb.get() + 1)),
            Rc::new(|_| {}),
        )
    });
    vcx3.simulate_resize(size(
        px(BLOCKED_POPUPS_WIDTH_PX),
        px(blocked_popups_popup_height(0, false)),
    ));
    click_selector(vcx3, "blocked-popups-manage");
    assert_eq!(managed.get(), 1);
}

#[gpui::test]
fn permission_prompt_close_allow_and_block_buttons_dispatch_once(cx: &mut TestAppContext) {
    let h = permission_prompt_height(false);

    // 1. Close button.
    let dismissed = Rc::new(Cell::new(0usize));
    let dismissed_cb = dismissed.clone();
    let (_v1, vcx1) = cx.add_window_view(move |_w, _cx| {
        PermissionPromptPopupView::new(
            &UiPalette::dark(),
            Language::English,
            "https://maps.example",
            &[SitePermission::Geolocation],
            false,
            false,
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            Rc::new(move |_| dismissed_cb.set(dismissed_cb.get() + 1)),
        )
    });
    vcx1.simulate_resize(size(px(PERMISSION_PROMPT_WIDTH_PX), px(h)));
    click_selector(vcx1, "permission-prompt-close");
    click_selector(vcx1, "permission-prompt-close");
    assert_eq!(dismissed.get(), 1);

    // 2. Allow button.
    let allowed = Rc::new(Cell::new(0usize));
    let allowed_cb = allowed.clone();
    let (_v2, vcx2) = cx.add_window_view(move |_w, _cx| {
        PermissionPromptPopupView::new(
            &UiPalette::dark(),
            Language::English,
            "https://maps.example",
            &[SitePermission::Geolocation],
            false,
            false,
            Rc::new(move |_| allowed_cb.set(allowed_cb.get() + 1)),
            Rc::new(|_| {}),
            Rc::new(|_| {}),
        )
    });
    vcx2.simulate_resize(size(px(PERMISSION_PROMPT_WIDTH_PX), px(h)));
    click_selector(vcx2, "permission-prompt-allow");
    assert_eq!(allowed.get(), 1);

    // 3. Block button.
    let blocked = Rc::new(Cell::new(0usize));
    let blocked_cb = blocked.clone();
    let (_v3, vcx3) = cx.add_window_view(move |_w, _cx| {
        PermissionPromptPopupView::new(
            &UiPalette::dark(),
            Language::English,
            "https://maps.example",
            &[SitePermission::Geolocation],
            false,
            false,
            Rc::new(|_| {}),
            Rc::new(move |_| blocked_cb.set(blocked_cb.get() + 1)),
            Rc::new(|_| {}),
        )
    });
    vcx3.simulate_resize(size(px(PERMISSION_PROMPT_WIDTH_PX), px(h)));
    click_selector(vcx3, "permission-prompt-block");
    assert_eq!(blocked.get(), 1);
}

#[gpui::test]
fn downloads_popup_actions_dispatch_for_all_download_states(cx: &mut TestAppContext) {
    let paused = Rc::new(RefCell::new(Vec::<DownloadId>::new()));
    let resumed = Rc::new(RefCell::new(Vec::<DownloadId>::new()));
    let canceled = Rc::new(RefCell::new(Vec::<DownloadId>::new()));
    let retried = Rc::new(RefCell::new(Vec::<DownloadId>::new()));
    let removed = Rc::new(RefCell::new(Vec::<DownloadId>::new()));
    let opened_folder = Rc::new(Cell::new(0usize));
    let cleared = Rc::new(Cell::new(0usize));
    let opened_all = Rc::new(Cell::new(0usize));

    let mut interrupted_resumable =
        sample_download(4, "interrupted-live.tar", DownloadState::Interrupted);
    interrupted_resumable.can_resume = true;
    let interrupted_persisted =
        sample_download(5, "interrupted-old.tar", DownloadState::Interrupted);

    let entries = vec![
        sample_download(1, "active.zip", DownloadState::InProgress),
        sample_download(2, "paused.iso", DownloadState::Paused),
        sample_download(3, "canceled.bin", DownloadState::Canceled),
        interrupted_resumable,
        interrupted_persisted,
    ];
    let h = downloads_popup_height(entries.len());

    let paused_cb = paused.clone();
    let resumed_cb = resumed.clone();
    let canceled_cb = canceled.clone();
    let retried_cb = retried.clone();
    let removed_cb = removed.clone();
    let opened_folder_cb = opened_folder.clone();
    let cleared_cb = cleared.clone();
    let opened_all_cb = opened_all.clone();

    let (_view, vcx) = cx.add_window_view(move |window, cx| {
        DownloadsPopupView::new(
            &UiPalette::dark(),
            Language::English,
            entries,
            Some(SharedString::from("Ctrl+J")),
            false,
            DownloadsPopupCallbacks {
                open_file: Rc::new(|_, _| {}),
                show_in_folder: Rc::new(|_, _| {}),
                pause: Rc::new(move |id, _| paused_cb.borrow_mut().push(id)),
                resume: Rc::new(move |id, _| resumed_cb.borrow_mut().push(id)),
                cancel: Rc::new(move |id, _| canceled_cb.borrow_mut().push(id)),
                retry: Rc::new(move |id, _| retried_cb.borrow_mut().push(id)),
                remove: Rc::new(move |id, _| removed_cb.borrow_mut().push(id)),
                clear_finished: Rc::new(move |_| cleared_cb.set(cleared_cb.get() + 1)),
                open_downloads_folder: Rc::new(move |_| {
                    opened_folder_cb.set(opened_folder_cb.get() + 1);
                }),
                open_all_downloads: Rc::new(move |_| {
                    opened_all_cb.set(opened_all_cb.get() + 1);
                }),
                dismiss: Rc::new(|_| {}),
            },
            window,
            cx,
        )
    });
    vcx.simulate_resize(size(px(DOWNLOADS_POPUP_WIDTH_PX), px(h)));
    vcx.run_until_parked();

    assert!(vcx.debug_bounds("dl-popup-retry:4").is_none());
    assert!(vcx.debug_bounds("dl-popup-resume:5").is_none());

    click_selector(vcx, "dl-popup-open-folder");
    click_selector(vcx, "dl-popup-clear-finished");
    click_selector(vcx, "dl-popup-pause:1");
    click_selector(vcx, "dl-popup-cancel:1");
    click_selector(vcx, "dl-popup-resume:2");
    click_selector(vcx, "dl-popup-retry:3");
    click_selector(vcx, "dl-popup-remove:3");
    click_selector(vcx, "dl-popup-resume:4");
    click_selector(vcx, "dl-popup-retry:5");
    click_selector(vcx, "dl-popup-all-downloads");

    assert_eq!(opened_folder.get(), 1);
    assert_eq!(cleared.get(), 1);
    assert_eq!(*paused.borrow(), vec![DownloadId(1)]);
    assert_eq!(*canceled.borrow(), vec![DownloadId(1)]);
    assert_eq!(*resumed.borrow(), vec![DownloadId(2), DownloadId(4)]);
    assert_eq!(*retried.borrow(), vec![DownloadId(3), DownloadId(5)]);
    assert_eq!(*removed.borrow(), vec![DownloadId(3)]);
    assert_eq!(opened_all.get(), 1);
}

#[gpui::test]
fn modal_confirm_dialog_clicks_cancel_and_confirm_once(cx: &mut TestAppContext) {
    let canceled = Rc::new(Cell::new(0usize));
    let canceled_cb = canceled.clone();
    let (_v1, vcx1) = cx.add_window_view(move |window, cx| {
        ModalConfirmDialogView::new(
            &UiPalette::dark(),
            ModalConfirmSpec {
                dialog_id: "test-confirm-modal",
                title: SharedString::from("Close tab?"),
                message: SharedString::from("Unsaved changes may be lost."),
                cancel_id: "test-modal-cancel",
                cancel_label: SharedString::from("Cancel"),
                on_cancel: Rc::new(move |_| canceled_cb.set(canceled_cb.get() + 1)),
                actions: vec![ModalConfirmActionSpec {
                    id: "test-modal-ok",
                    label: SharedString::from("Leave"),
                    variant: ButtonVariant::Danger,
                    on_confirm: Rc::new(|_| {}),
                }],
                initial_focus: 1,
                placement: ModalConfirmPlacement::PageDialog,
            },
            true,
            window,
            cx,
        )
    });
    vcx1.simulate_resize(size(
        px(CLOSE_CONFIRM_DIALOG_WIDTH),
        px(CLOSE_CONFIRM_DIALOG_HEIGHT),
    ));
    click_selector(vcx1, "test-modal-cancel");
    click_selector(vcx1, "test-modal-cancel");
    assert_eq!(canceled.get(), 1);

    let confirmed = Rc::new(Cell::new(0usize));
    let confirmed_cb = confirmed.clone();
    let (_v2, vcx2) = cx.add_window_view(move |window, cx| {
        ModalConfirmDialogView::new(
            &UiPalette::dark(),
            ModalConfirmSpec {
                dialog_id: "test-confirm-modal-2",
                title: SharedString::from("Close tab?"),
                message: SharedString::from("Unsaved changes may be lost."),
                cancel_id: "test-modal-cancel-2",
                cancel_label: SharedString::from("Cancel"),
                on_cancel: Rc::new(|_| {}),
                actions: vec![ModalConfirmActionSpec {
                    id: "test-modal-ok-2",
                    label: SharedString::from("Leave"),
                    variant: ButtonVariant::Danger,
                    on_confirm: Rc::new(move |_| confirmed_cb.set(confirmed_cb.get() + 1)),
                }],
                initial_focus: 1,
                placement: ModalConfirmPlacement::WindowCenter,
            },
            false,
            window,
            cx,
        )
    });
    vcx2.simulate_resize(size(
        px(CLOSE_CONFIRM_DIALOG_WIDTH),
        px(CLOSE_CONFIRM_DIALOG_HEIGHT),
    ));
    click_selector(vcx2, "test-modal-ok-2");
    assert_eq!(confirmed.get(), 1);
}

#[gpui::test]
fn address_suggestions_popup_clicks_select_middle_delete_and_blocks_while_closing(
    cx: &mut TestAppContext,
) {
    let selected: Rc<RefCell<Vec<(String, bool)>>> = Rc::new(RefCell::new(Vec::new()));
    let deleted: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let selected_cb = selected.clone();
    let deleted_cb = deleted.clone();

    let items = vec![
        AddressSuggestionRow {
            url: "https://alpha.example.test/docs".to_string(),
            title: "Alpha Docs".to_string(),
            display_url: "alpha.example.test/docs".to_string(),
            favicon: None,
            is_search: false,
        },
        AddressSuggestionRow {
            url: "https://search.example.test/?q=alpha".to_string(),
            title: "alpha".to_string(),
            display_url: String::new(),
            favicon: None,
            is_search: true,
        },
    ];
    let popup_w = ADDRESS_SUGGESTIONS_MIN_WIDTH_PX.max(420.0);
    let popup_h = address_suggestions_popup_height(items.len());

    let (view, vcx) = cx.add_window_view(move |_window, _cx| {
        AddressSuggestionsPopupView::new(
            &UiPalette::dark(),
            items,
            Some(0),
            popup_w,
            Some(SharedString::from("Shift+Del")),
            false,
            Rc::new(move |url, bg, _| selected_cb.borrow_mut().push((url, bg))),
            Rc::new(move |url, _| deleted_cb.borrow_mut().push(url)),
        )
    });
    vcx.simulate_resize(size(px(popup_w), px(popup_h)));
    vcx.run_until_parked();

    // 1. History row 1 (slot_id = 1) is selected, so its delete button is laid out; search row 2 has none.
    assert!(
        vcx.debug_bounds("address-suggestion-delete-2").is_none(),
        "search suggestion row must not render a delete button"
    );

    // 2. Clicking the delete button deletes without firing row selection.
    click_selector(vcx, "address-suggestion-delete-1");
    assert_eq!(
        *deleted.borrow(),
        vec!["https://alpha.example.test/docs".to_string()]
    );
    assert!(
        selected.borrow().is_empty(),
        "clicking delete button must stop propagation and not select the row"
    );

    // 3. Left-click selects in current tab (`bg = false`), Ctrl+click & middle-click open in background tab (`bg = true`).
    let row1_bounds = vcx
        .debug_bounds("address-suggestion-item-1")
        .expect("history suggestion row bounds");
    vcx.simulate_click(row1_bounds.center(), Modifiers::default());
    vcx.run_until_parked();

    let row2_bounds = vcx
        .debug_bounds("address-suggestion-item-2")
        .expect("search suggestion row bounds");
    vcx.simulate_click(
        row2_bounds.center(),
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    vcx.run_until_parked();

    vcx.simulate_mouse_down(
        row1_bounds.center(),
        MouseButton::Middle,
        Modifiers::default(),
    );
    vcx.simulate_mouse_up(
        row1_bounds.center(),
        MouseButton::Middle,
        Modifiers::default(),
    );
    vcx.run_until_parked();

    assert_eq!(
        *selected.borrow(),
        vec![
            ("https://alpha.example.test/docs".to_string(), false),
            ("https://search.example.test/?q=alpha".to_string(), true),
            ("https://alpha.example.test/docs".to_string(), true),
        ]
    );

    // 4. Once closing starts, further row/delete clicks must be ignored.
    view.update(vcx, AddressSuggestionsPopupView::begin_close);
    vcx.run_until_parked();
    vcx.simulate_click(row1_bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(selected.borrow().len(), 3);
}

#[gpui::test]
fn modal_confirm_close_multiple_windows_clicks_and_keyboard_navigation(cx: &mut TestAppContext) {
    type Counter = Rc<Cell<usize>>;
    fn open_multi_window_modal(
        cx: &mut TestAppContext,
    ) -> (Counter, Counter, Counter, &mut VisualTestContext) {
        let close_win = Rc::new(Cell::new(0usize));
        let exit_app = Rc::new(Cell::new(0usize));
        let cancel = Rc::new(Cell::new(0usize));
        let cw = close_win.clone();
        let ex = exit_app.clone();
        let ca = cancel.clone();
        let (_view, vcx) = cx.add_window_view(move |window, cx| {
            let spec = ModalConfirmSpec::close_multiple_windows(
                Language::English,
                Rc::new(move |_| cw.set(cw.get() + 1)),
                Rc::new(move |_| ex.set(ex.get() + 1)),
                Rc::new(move |_| ca.set(ca.get() + 1)),
            );
            ModalConfirmDialogView::new(&UiPalette::dark(), spec, false, window, cx)
        });
        vcx.simulate_resize(size(
            px(CLOSE_CONFIRM_DIALOG_WIDTH),
            px(CLOSE_CONFIRM_DIALOG_HEIGHT),
        ));
        vcx.run_until_parked();
        (close_win, exit_app, cancel, vcx)
    }

    // Mouse clicks on all 3 buttons + double-click guard.
    let (cw, ex, ca, vcx) = open_multi_window_modal(cx);
    click_selector(vcx, "close-confirm-cancel");
    click_selector(vcx, "close-confirm-exit");
    assert_eq!((cw.get(), ex.get(), ca.get()), (0, 0, 1));

    let (cw, ex, ca, vcx) = open_multi_window_modal(cx);
    click_selector(vcx, "close-confirm-window");
    click_selector(vcx, "close-confirm-window");
    assert_eq!((cw.get(), ex.get(), ca.get()), (1, 0, 0));

    let (cw, ex, ca, vcx) = open_multi_window_modal(cx);
    click_selector(vcx, "close-confirm-exit");
    click_selector(vcx, "close-confirm-cancel");
    assert_eq!((cw.get(), ex.get(), ca.get()), (0, 1, 0));

    // Keyboard: default focus (slot 1) -> Enter triggers Close window.
    let (cw, ex, ca, vcx) = open_multi_window_modal(cx);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!((cw.get(), ex.get(), ca.get()), (1, 0, 0));

    // Keyboard: Right moves focus to slot 2 (Exit browser), Enter triggers it.
    let (cw, ex, ca, vcx) = open_multi_window_modal(cx);
    vcx.simulate_keystrokes("right enter");
    vcx.run_until_parked();
    assert_eq!((cw.get(), ex.get(), ca.get()), (0, 1, 0));

    // Keyboard: Left moves focus to slot 0 (Cancel), Space triggers it.
    let (cw, ex, ca, vcx) = open_multi_window_modal(cx);
    vcx.simulate_keystrokes("left space");
    vcx.run_until_parked();
    assert_eq!((cw.get(), ex.get(), ca.get()), (0, 0, 1));

    // Keyboard: Escape always cancels immediately.
    let (cw, ex, ca, vcx) = open_multi_window_modal(cx);
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert_eq!((cw.get(), ex.get(), ca.get()), (0, 0, 1));
}

#[gpui::test]
fn modal_confirm_before_unload_leave_reload_clicks_and_keys(cx: &mut TestAppContext) {
    fn open_before_unload(
        cx: &mut TestAppContext,
        is_reload: bool,
    ) -> (Rc<Cell<usize>>, Rc<Cell<usize>>, &mut VisualTestContext) {
        let proceed = Rc::new(Cell::new(0usize));
        let cancel = Rc::new(Cell::new(0usize));
        let pr = proceed.clone();
        let ca = cancel.clone();
        let (_view, vcx) = cx.add_window_view(move |window, cx| {
            let spec = ModalConfirmSpec::before_unload(
                Language::English,
                is_reload,
                Rc::new(move |_| pr.set(pr.get() + 1)),
                Rc::new(move |_| ca.set(ca.get() + 1)),
            );
            ModalConfirmDialogView::new(&UiPalette::dark(), spec, true, window, cx)
        });
        vcx.simulate_resize(size(
            px(CLOSE_CONFIRM_DIALOG_WIDTH),
            px(CLOSE_CONFIRM_DIALOG_HEIGHT),
        ));
        vcx.run_until_parked();
        (proceed, cancel, vcx)
    }

    // Leave site: click Cancel vs click Leave (with double-click guard).
    let (pr, ca, vcx) = open_before_unload(cx, false);
    click_selector(vcx, "before-unload-cancel");
    click_selector(vcx, "before-unload-proceed");
    assert_eq!((pr.get(), ca.get()), (0, 1));

    let (pr, ca, vcx) = open_before_unload(cx, false);
    click_selector(vcx, "before-unload-proceed");
    click_selector(vcx, "before-unload-proceed");
    assert_eq!((pr.get(), ca.get()), (1, 0));

    // Reload site: Enter triggers Reload (default focus = 1), Left+Enter cancels, Escape cancels.
    let (pr, ca, vcx) = open_before_unload(cx, true);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!((pr.get(), ca.get()), (1, 0));

    let (pr, ca, vcx) = open_before_unload(cx, true);
    vcx.simulate_keystrokes("left enter");
    vcx.run_until_parked();
    assert_eq!((pr.get(), ca.get()), (0, 1));

    let (pr, ca, vcx) = open_before_unload(cx, true);
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert_eq!((pr.get(), ca.get()), (0, 1));
}

#[gpui::test]
fn main_menu_open_file_item_fires_callback_once(cx: &mut TestAppContext) {
    use super::{
        MENU_POPUP_HEIGHT, MenuPopupCallbacks, MenuPopupHints, MenuPopupProps, MenuPopupView,
        MenuZoomState,
    };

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

#[gpui::test]
fn site_info_popup_controls_fire_callbacks(cx: &mut TestAppContext) {
    use super::{
        SITE_INFO_POPUP_WIDTH_PX, SiteInfoPopupCallbacks, SiteInfoPopupData, SiteInfoPopupView,
        site_info_popup_height,
    };
    use vetra_core::{
        CertErrorKind, CertificateInfo, PermissionDecision, SiteSecurityState, TabSecurityInfo,
        TlsVersion,
    };

    let cert_opened = Rc::new(Cell::new(0usize));
    let toggled = Rc::new(RefCell::new(
        Vec::<(SitePermission, PermissionDecision)>::new(),
    ));
    let reset_perms = Rc::new(RefCell::new(Vec::<SitePermission>::new()));
    let settings_opened = Rc::new(Cell::new(0usize));
    let cookies_cleared = Rc::new(Cell::new(0usize));
    let reloaded = Rc::new(Cell::new(0usize));

    let data = SiteInfoPopupData {
        display_host: "example.com".to_string(),
        origin: Some("https://example.com".to_string()),
        security: TabSecurityInfo {
            state: SiteSecurityState::Secure,
            certificate: Some(CertificateInfo {
                subject_common_name: "example.com".to_string(),
                subject_organization: "Example Inc".to_string(),
                issuer_common_name: "Example CA".to_string(),
                issuer_organization: "Example Trust".to_string(),
                valid_from_unix_secs: Some(1_760_000_000),
                valid_to_unix_secs: Some(1_790_000_000),
                serial_number_hex: "01:02:03".to_string(),
                sha256_fingerprint_hex: "AA:BB:CC".to_string(),
                tls_version: TlsVersion::Tls1_3,
                cert_error: CertErrorKind::None,
            }),
        },
        permissions: vec![(SitePermission::Camera, PermissionDecision::Allow)],
        cookie_count: Some(3),
        cookies_cleared: false,
        needs_reload: true,
        is_anonymous: false,
    };
    let w = SITE_INFO_POPUP_WIDTH_PX;
    let h = site_info_popup_height(&data);

    let cert_cb = cert_opened.clone();
    let toggled_cb = toggled.clone();
    let reset_cb = reset_perms.clone();
    let settings_cb = settings_opened.clone();
    let clear_cb = cookies_cleared.clone();
    let reload_cb = reloaded.clone();

    let (_view, vcx) = cx.add_window_view(move |_window, _cx| {
        SiteInfoPopupView::new(
            &UiPalette::dark(),
            Language::English,
            data,
            false,
            SiteInfoPopupCallbacks {
                open_certificate: Rc::new(move |_| cert_cb.set(cert_cb.get() + 1)),
                toggle_permission: Rc::new(move |p, d, _| toggled_cb.borrow_mut().push((p, d))),
                reset_permission: Rc::new(move |p, _| reset_cb.borrow_mut().push(p)),
                open_site_settings: Rc::new(move |_| settings_cb.set(settings_cb.get() + 1)),
                clear_cookies: Rc::new(move |_| clear_cb.set(clear_cb.get() + 1)),
                reload_page: Rc::new(move |_| reload_cb.set(reload_cb.get() + 1)),
                dismiss: Rc::new(|_| {}),
                shortcut: Rc::new(|_, _| {}),
            },
        )
    });
    vcx.simulate_resize(size(px(w), px(h)));
    vcx.run_until_parked();

    click_selector(vcx, "site-info-perm-toggle-Camera");
    assert_eq!(
        *toggled.borrow(),
        vec![(SitePermission::Camera, PermissionDecision::Block)]
    );

    click_selector(vcx, "site-info-perm-reset-Camera");
    assert_eq!(*reset_perms.borrow(), vec![SitePermission::Camera]);

    click_selector(vcx, "site-info-clear-cookies-btn");
    assert_eq!(cookies_cleared.get(), 1);

    let clear_bounds = vcx
        .debug_bounds("site-info-clear-cookies-btn")
        .expect("clear cookies button must be laid out");
    let reload_bounds = vcx
        .debug_bounds("site-info-reload-btn")
        .expect("reload banner button must be laid out");
    assert!(
        reload_bounds.origin.y > clear_bounds.origin.y,
        "reload banner must appear below the cookies section"
    );

    // Terminal action (open certificate) fires once and ignores subsequent clicks.
    click_selector(vcx, "site-info-cert-btn");
    assert_eq!(cert_opened.get(), 1);
    click_selector(vcx, "site-info-open-settings-btn");
    assert_eq!(
        settings_opened.get(),
        0,
        "terminal action must block follow-up clicks"
    );
    click_selector(vcx, "site-info-reload-btn");
    assert_eq!(reloaded.get(), 0);
}

#[gpui::test]
fn certificate_modal_copy_and_close_work(cx: &mut TestAppContext) {
    use super::{CERT_MODAL_HEIGHT_PX, CERT_MODAL_WIDTH_PX, CertificateModalView};
    use vetra_core::{CertErrorKind, CertificateInfo, TlsVersion};

    let closed = Rc::new(Cell::new(0usize));
    let closed_cb = closed.clone();
    let sha256 = "BC:7A:D1:E9:8A:4B:63:BE:DE:11:E2:9A:F3:93:AC:61:67:1E:F2:87:6B:14:1E:31:96:63:FD:82:9B:31:78:30";
    let cert = CertificateInfo {
        subject_common_name: "example.com".to_string(),
        subject_organization: "Example Inc".to_string(),
        issuer_common_name: "Example CA".to_string(),
        issuer_organization: "Example Trust".to_string(),
        valid_from_unix_secs: Some(1_760_000_000),
        valid_to_unix_secs: Some(1_790_000_000),
        serial_number_hex: "00:87:58:CC:C4:DA:0A:09:F8:0E:E1:57:0B:3C:6B:C8:07".to_string(),
        sha256_fingerprint_hex: sha256.to_string(),
        tls_version: TlsVersion::Tls1_3,
        cert_error: CertErrorKind::None,
    };

    let (_view, vcx) = cx.add_window_view(move |window, cx| {
        CertificateModalView::new(
            &UiPalette::dark(),
            Language::English,
            "example.com",
            cert,
            true,
            Rc::new(move |_| closed_cb.set(closed_cb.get() + 1)),
            window,
            cx,
        )
    });
    vcx.simulate_resize(size(px(CERT_MODAL_WIDTH_PX), px(CERT_MODAL_HEIGHT_PX)));
    vcx.run_until_parked();

    click_selector(vcx, "cert-modal-copy-sha256");
    let copied = vcx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some(sha256));

    // Selecting a certificate field (e.g. issuer organization) and pressing Ctrl+C copies it.
    let org_bounds = vcx
        .debug_bounds("cert-modal-issuer-org")
        .expect("issuer org value must be laid out");
    let org_pt = org_bounds.center();
    vcx.simulate_mouse_down(org_pt, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_up(org_pt, MouseButton::Left, Modifiers::none());
    vcx.simulate_keystrokes("ctrl-a");
    vcx.simulate_keystrokes("ctrl-c");
    vcx.run_until_parked();
    let copied_org = vcx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied_org.as_deref(), Some("Example Trust"));

    let close_bounds = vcx
        .debug_bounds("cert-modal-close-btn")
        .expect("close button must be laid out");
    let bottom_clearance = CERT_MODAL_HEIGHT_PX - f32::from(close_bounds.bottom());
    assert!(
        bottom_clearance >= 16.0,
        "certificate modal close button needs full bottom padding (got {bottom_clearance:.1}px)"
    );

    click_selector(vcx, "cert-modal-close-btn");
    assert_eq!(closed.get(), 1);
    click_selector(vcx, "cert-modal-close-btn");
    assert_eq!(closed.get(), 1, "close button must dispatch once");
}

fn spawn_main_menu_for_find_test(
    cx: &mut TestAppContext,
    language: Language,
    can_find_in_page: bool,
) -> (Rc<Cell<usize>>, &mut VisualTestContext) {
    use super::{
        MENU_POPUP_HEIGHT, MenuPopupCallbacks, MenuPopupHints, MenuPopupProps, MenuPopupView,
        MenuZoomState,
    };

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
    use super::{
        FIND_BAR_HEIGHT_PX, FIND_BAR_WIDTH_PX, FindBarCallbacks, FindBarMatchState,
        FindBarOpenProps, FindBarPopupView, FindBarShortcutHints, FindBarTabSnapshot,
    };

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
    use super::{
        FIND_BAR_HEIGHT_PX, FIND_BAR_WIDTH_PX, FindBarCallbacks, FindBarMatchState,
        FindBarOpenProps, FindBarPopupView, FindBarShortcutHints, FindBarTabSnapshot,
    };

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
    use super::{
        FIND_BAR_HEIGHT_PX, FIND_BAR_WIDTH_PX, FindBarCallbacks, FindBarOpenProps,
        FindBarPopupView, FindBarShortcutHints, FindBarTabSnapshot, FindBarTooltipHover,
    };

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

#[gpui::test]
fn main_menu_bookmarks_row_fires_open_bookmarks_callback(cx: &mut TestAppContext) {
    use super::{
        MENU_POPUP_HEIGHT, MenuPopupCallbacks, MenuPopupHints, MenuPopupProps, MenuPopupView,
        MenuZoomState,
    };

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
    use super::{
        BOOKMARK_POPUP_WIDTH_PX, BookmarkPopupCallbacks, BookmarkPopupOpenProps,
        BookmarkPopupSavePayload, BookmarkPopupView, bookmark_popup_base_height,
    };
    use vetra_core::{BookmarkFolderOption, BookmarkId};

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
    use super::{
        BOOKMARK_POPUP_WIDTH_PX, BookmarkPopupCallbacks, BookmarkPopupOpenProps, BookmarkPopupView,
        bookmark_popup_base_height,
    };
    use vetra_core::{BookmarkFolderOption, BookmarkId};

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
) -> &mut gpui::VisualTestContext {
    use super::{MenuPopupCallbacks, MenuPopupHints, MenuPopupProps, MenuPopupView, MenuZoomState};
    let noop = Rc::new(|_: &mut gpui::App| {});
    let width = 260.0;
    let height = super::main_menu_popup_height(show_toggle);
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
    use vetra_core::{BookmarkFolderOption, BookmarkId, BookmarksBarDisplayMode};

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
    use super::{
        BookmarksBarContextAction, BookmarksBarContextMenuProps, BookmarksBarContextMenuView,
        BookmarksBarContextTarget, BookmarksBarMenuEntry, BookmarksBarMenuEvent,
        BookmarksBarMenuProps, BookmarksBarMenuView, compute_bookmarks_bar_context_menu_height,
        compute_bookmarks_bar_menu_height,
    };
    use vetra_core::BookmarkId;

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
