use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{Modifiers, MouseButton, SharedString, TestAppContext, VisualTestContext, px, size};
use vetra_core::{
    DownloadId, DownloadRecord, DownloadState, Language, MenuButtonIcon, SitePermission,
    ToolbarItem,
};

use super::{
    ADDRESS_SUGGESTIONS_MIN_WIDTH_PX, AddressSuggestionRow, AddressSuggestionsPopupView,
    BLOCKED_POPUPS_WIDTH_PX, BlockedPopupsPopupView, CLOSE_CONFIRM_DIALOG_HEIGHT,
    CLOSE_CONFIRM_DIALOG_WIDTH, CUSTOMIZE_TOOLBAR_PALETTE_WIDTH, CustomizeToolbarBarView,
    DOWNLOADS_POPUP_WIDTH_PX, DownloadsPopupCallbacks, DownloadsPopupView, MenuButtonIconConfig,
    ModalConfirmActionSpec, ModalConfirmPlacement, ModalConfirmSpec, PAGE_ZOOM_POPUP_WIDTH_PX,
    PERMISSION_PROMPT_WIDTH_PX, PageZoomPopupView, PermissionPromptPopupView,
    ToolbarWidgetPopoverCallbacks, ToolbarWidgetPopoverView, ToolbarWidgetSettingsState,
    address_suggestions_popup_height, blocked_popups_popup_height,
    compute_customize_palette_height, downloads_popup_height, modal::ModalConfirmDialogView,
    page_zoom_popup_height, permission_prompt_height, toolbar_widget_popover_height,
    toolbar_widget_popover_width,
};
use crate::widgets::{ButtonVariant, UiPalette};

fn click_selector(cx: &mut VisualTestContext, selector: &'static str) {
    cx.run_until_parked();
    let bounds = cx.debug_bounds(selector).unwrap_or_else(|| {
        panic!("expected element with debug selector {selector:?} to be laid out")
    });
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn sample_download(id: u64, filename: &str, state: DownloadState) -> DownloadRecord {
    DownloadRecord {
        id: DownloadId(id),
        url: format!("https://example.com/{filename}"),
        original_url: format!("https://example.com/{filename}"),
        filename: filename.to_string(),
        full_path: std::path::PathBuf::new(),
        mime_type: "application/octet-stream".to_string(),
        total_bytes: 1024,
        received_bytes: if state == DownloadState::Completed {
            1024
        } else {
            512
        },
        current_speed_bps: if state == DownloadState::InProgress {
            256
        } else {
            0
        },
        state,
        started_at_ms: 1_700_000_000_000,
        finished_at_ms: if state.is_finished() {
            Some(1_700_000_005_000)
        } else {
            None
        },
        opened_or_acknowledged: false,
        can_resume: state == DownloadState::Paused,
    }
}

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
            UiPalette::dark(),
            Language::English,
            ToolbarItem::Menu,
            settings,
            false,
            w,
            h,
            ToolbarWidgetPopoverCallbacks {
                on_set_menu_icon: None,
                on_set_menu_logo_color: None,
                on_set_menu_logo_chevron: None,
                on_toggle_hide_when_empty: None,
                on_toggle_auto_hide_tabs: None,
                on_change_tab_min_width: None,
                on_change_tab_max_width: None,
                on_set_tab_audio_icon_position: None,
                on_remove: Rc::new(move |_| removed_cb.set(removed_cb.get() + 1)),
                on_dismiss: Rc::new(move |_| dismissed_cb.set(dismissed_cb.get() + 1)),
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
            UiPalette::dark(),
            Language::English,
            ToolbarItem::Menu,
            settings,
            false,
            w,
            h,
            ToolbarWidgetPopoverCallbacks {
                on_set_menu_icon: Some(Rc::new(move |icon, _| selected_cb.set(Some(icon)))),
                on_set_menu_logo_color: None,
                on_set_menu_logo_chevron: None,
                on_toggle_hide_when_empty: None,
                on_toggle_auto_hide_tabs: None,
                on_change_tab_min_width: None,
                on_change_tab_max_width: None,
                on_set_tab_audio_icon_position: None,
                on_remove: Rc::new(move |_| removed_cb.set(removed_cb.get() + 1)),
                on_dismiss: Rc::new(|_| {}),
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
    let resets = Rc::new(Cell::new(0usize));
    let cancels = Rc::new(Cell::new(0usize));
    let dones = Rc::new(Cell::new(0usize));

    let items = vec![ToolbarItem::Spacer, ToolbarItem::History];
    let h = compute_customize_palette_height(items.len(), MenuButtonIconConfig::default());

    let dragged_cb = dragged.clone();
    let resets_cb = resets.clone();
    let cancels_cb = cancels.clone();
    let dones_cb = dones.clone();

    let (view, cx) = cx.add_window_view(move |window, cx| {
        CustomizeToolbarBarView::new(
            UiPalette::dark(),
            Language::English,
            true,
            items,
            MenuButtonIconConfig::default(),
            Rc::new(move |item, _| dragged_cb.borrow_mut().push(item)),
            Rc::new(move |_| resets_cb.set(resets_cb.get() + 1)),
            Rc::new(move |_| cancels_cb.set(cancels_cb.get() + 1)),
            Rc::new(move |_| dones_cb.set(dones_cb.get() + 1)),
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(CUSTOMIZE_TOOLBAR_PALETTE_WIDTH), px(h)));
    cx.run_until_parked();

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
            UiPalette::dark(),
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
            UiPalette::dark(),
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
            UiPalette::dark(),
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
            UiPalette::dark(),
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
            UiPalette::dark(),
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
            UiPalette::dark(),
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
            UiPalette::dark(),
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
            UiPalette::dark(),
            Language::English,
            entries,
            Some(SharedString::from("Ctrl+J")),
            false,
            DownloadsPopupCallbacks {
                on_open_file: Rc::new(|_, _| {}),
                on_show_in_folder: Rc::new(|_, _| {}),
                on_pause: Rc::new(move |id, _| paused_cb.borrow_mut().push(id)),
                on_resume: Rc::new(move |id, _| resumed_cb.borrow_mut().push(id)),
                on_cancel: Rc::new(move |id, _| canceled_cb.borrow_mut().push(id)),
                on_retry: Rc::new(move |id, _| retried_cb.borrow_mut().push(id)),
                on_remove: Rc::new(move |id, _| removed_cb.borrow_mut().push(id)),
                on_clear_finished: Rc::new(move |_| cleared_cb.set(cleared_cb.get() + 1)),
                on_open_downloads_folder: Rc::new(move |_| {
                    opened_folder_cb.set(opened_folder_cb.get() + 1);
                }),
                on_open_all_downloads: Rc::new(move |_| {
                    opened_all_cb.set(opened_all_cb.get() + 1);
                }),
                on_dismiss: Rc::new(|_| {}),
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
            UiPalette::dark(),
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
            UiPalette::dark(),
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
            UiPalette::dark(),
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
    view.update(vcx, |this, cx| this.begin_close(cx));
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
            ModalConfirmDialogView::new(UiPalette::dark(), spec, false, window, cx)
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
            ModalConfirmDialogView::new(UiPalette::dark(), spec, true, window, cx)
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
