use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{Context, IntoElement, Render, ScrollHandle, TestAppContext, Window, point, px, size};
use vetra_core::{BookmarkId, DownloadFilter, DownloadId, DownloadRecord, DownloadState, Language};

use crate::pages::bookmarks::bookmark_drop_slot_padding;
use crate::pages::{
    BookmarkDragGhostView, BookmarkListRowView, BookmarkTreeNodeView, BookmarksDropVisual,
    BookmarksPageActions, BookmarksPageData, DownloadsPageActions, DownloadsPageData,
    render_bookmarks_page, render_downloads_page,
};
use crate::test_support::{click_selector, sample_download_record as make_record};
use crate::widgets::{SmoothScrollHandle, UiPalette, new_smooth_scroll_handle};

#[derive(Default, Clone)]
struct DownloadsPageActionLog {
    opened_folder: Rc<Cell<usize>>,
    cleared: Rc<Cell<usize>>,
    selected_filters: Rc<RefCell<Vec<DownloadFilter>>>,
    paused: Rc<RefCell<Vec<DownloadId>>>,
    resumed: Rc<RefCell<Vec<DownloadId>>>,
    canceled: Rc<RefCell<Vec<DownloadId>>>,
    retried: Rc<RefCell<Vec<DownloadId>>>,
    copied: Rc<RefCell<Vec<DownloadId>>>,
    removed: Rc<RefCell<Vec<DownloadId>>>,
}

struct DownloadsPageHarness {
    filter: DownloadFilter,
    entries: Vec<DownloadRecord>,
    log: DownloadsPageActionLog,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    search_text_line: Rc<RefCell<Option<gpui::ShapedLine>>>,
    search_text_origin_x: Rc<RefCell<f32>>,
}

impl Render for DownloadsPageHarness {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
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
fn downloads_page_renders_and_dispatches_filter_header_and_card_actions(cx: &mut TestAppContext) {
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

struct BookmarksPageTestHarness {
    selected_folder: Rc<Cell<BookmarkId>>,
    add_clicked: Rc<Cell<usize>>,
    new_folder_clicked: Rc<Cell<usize>>,
    edit_clicked: Rc<Cell<Option<BookmarkId>>>,
    delete_clicked: Rc<Cell<Option<BookmarkId>>>,
    sidebar_scroll: ScrollHandle,
    sidebar_smooth: SmoothScrollHandle,
    content_scroll: ScrollHandle,
    content_smooth: SmoothScrollHandle,
}

impl BookmarksPageTestHarness {
    fn sample_page_data(&self) -> BookmarksPageData {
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
fn bookmarks_page_tree_navigation_and_action_buttons_fire_callbacks(cx: &mut TestAppContext) {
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
        sidebar_smooth: new_smooth_scroll_handle(),
        content_scroll: ScrollHandle::new(),
        content_smooth: new_smooth_scroll_handle(),
    });
    vcx.simulate_resize(size(px(1080.0), px(720.0)));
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
fn bookmarks_page_mounts_occluding_drag_shield_only_while_dragging(cx: &mut TestAppContext) {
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
                    cursor_pos: point(px(400.0), px(120.0)),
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
            sidebar_smooth: new_smooth_scroll_handle(),
            content_scroll: ScrollHandle::new(),
            content_smooth: new_smooth_scroll_handle(),
        },
    });
    vcx.simulate_resize(size(px(1080.0), px(720.0)));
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
