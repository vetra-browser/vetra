use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{Modifiers, MouseButton, SharedString, TestAppContext, VisualTestContext, px, size};
use vetra_core::{
    CertErrorKind, CertificateInfo, DownloadId, DownloadState, Language, PermissionDecision,
    SitePermission, SiteSecurityState, TabSecurityInfo, TlsVersion,
};

use crate::dialogs::{
    ADDRESS_SUGGESTIONS_MIN_WIDTH_PX, AddressSuggestionKind, AddressSuggestionRow,
    AddressSuggestionsPopupView, BLOCKED_POPUPS_WIDTH_PX, BlockedPopupsPopupView,
    CERT_MODAL_HEIGHT_PX, CERT_MODAL_WIDTH_PX, CLOSE_CONFIRM_DIALOG_HEIGHT,
    CLOSE_CONFIRM_DIALOG_WIDTH, CertificateModalView, DOWNLOADS_POPUP_WIDTH_PX,
    DownloadsPopupCallbacks, DownloadsPopupView, ModalConfirmActionSpec, ModalConfirmPlacement,
    ModalConfirmSpec, PAGE_ZOOM_POPUP_WIDTH_PX, PERMISSION_PROMPT_WIDTH_PX, PageZoomPopupView,
    PermissionPromptPopupView, SITE_INFO_POPUP_WIDTH_PX, SiteInfoPopupCallbacks, SiteInfoPopupData,
    SiteInfoPopupView, address_suggestions_popup_height, blocked_popups_popup_height,
    downloads_popup_height, modal::ModalConfirmDialogView, page_zoom_popup_height,
    permission_prompt_height, site_info_popup_height,
};
use crate::test_support::{click_selector, sample_download_record as sample_download};
use crate::widgets::{ButtonVariant, UiPalette};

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

fn sample_address_suggestion_rows() -> Vec<AddressSuggestionRow> {
    vec![
        AddressSuggestionRow {
            url: "https://alpha.example.test/docs".to_string(),
            title: "Alpha Docs".to_string(),
            display_url: "alpha.example.test/docs".to_string(),
            favicon: None,
            kind: AddressSuggestionKind::History,
        },
        AddressSuggestionRow {
            url: "https://search.example.test/?q=alpha".to_string(),
            title: "alpha".to_string(),
            display_url: String::new(),
            favicon: None,
            kind: AddressSuggestionKind::Search,
        },
        AddressSuggestionRow {
            url: "https://bookmark.example.test/".to_string(),
            title: "Alpha Bookmark".to_string(),
            display_url: "bookmark.example.test".to_string(),
            favicon: None,
            kind: AddressSuggestionKind::Bookmark,
        },
    ]
}

#[gpui::test]
fn address_suggestions_popup_clicks_select_middle_delete_and_blocks_while_closing(
    cx: &mut TestAppContext,
) {
    let selected: Rc<RefCell<Vec<(String, bool)>>> = Rc::new(RefCell::new(Vec::new()));
    let deleted: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let selected_cb = selected.clone();
    let deleted_cb = deleted.clone();

    let items = sample_address_suggestion_rows();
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

    // 1. History row 1 (slot_id = 1) is selected, so its delete button is laid out;
    //    search row 2 and bookmark row 3 have no delete button, and bookmark row 3 shows its bookmark badge.
    assert!(
        vcx.debug_bounds("address-suggestion-delete-2").is_none(),
        "search suggestion row must not render a delete button"
    );
    assert!(
        vcx.debug_bounds("address-suggestion-delete-3").is_none(),
        "bookmark suggestion row must not render a delete button"
    );
    assert!(
        vcx.debug_bounds("address-suggestion-bookmark-3").is_some(),
        "bookmark suggestion row must render a bookmark indicator"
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
fn site_info_popup_controls_fire_callbacks(cx: &mut TestAppContext) {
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
