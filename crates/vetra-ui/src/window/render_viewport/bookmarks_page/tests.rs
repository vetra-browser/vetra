use super::super::super::*;
use super::actions::BOOKMARK_COPY_FEEDBACK_DURATION;
use super::*;
use gpui::{Modifiers, MouseButton};

#[test]
fn bookmark_drop_target_resolves_sidebar_folders_row_reorder_and_cycle_guard() {
    let mut store = BookmarkStore::new();
    let parent_folder = store.add_folder(BookmarkId::ROOT, "Parent", 1).unwrap();
    let child_folder = store.add_folder(parent_folder, "Child", 2).unwrap();
    let bm = store
        .add_bookmark(BookmarkId::ROOT, "Rust", "https://rust-lang.org", 3)
        .unwrap();

    let mut tree_bounds = HashMap::new();
    tree_bounds.insert(
        parent_folder,
        gpui::bounds(point(px(10.0), px(100.0)), size(px(200.0), px(32.0))),
    );
    tree_bounds.insert(
        child_folder,
        gpui::bounds(point(px(24.0), px(136.0)), size(px(186.0), px(32.0))),
    );

    let mut row_bounds = HashMap::new();
    row_bounds.insert(
        parent_folder,
        (
            gpui::bounds(point(px(300.0), px(100.0)), size(px(500.0), px(60.0))),
            true,
        ),
    );
    row_bounds.insert(
        bm,
        (
            gpui::bounds(point(px(300.0), px(170.0)), size(px(500.0), px(60.0))),
            false,
        ),
    );

    let hit = |dragged, is_folder, x: f32, y: f32| {
        resolve_bookmark_drop_target(
            &store,
            dragged,
            is_folder,
            point(px(x), px(y)),
            false,
            &tree_bounds,
            &row_bounds,
        )
    };

    // Dragging bookmark over sidebar folder -> IntoFolder.
    assert_eq!(
        hit(bm, false, 50.0, 115.0),
        Some(BookmarkDropTarget::IntoFolder(parent_folder))
    );
    // Dragging parent_folder over its own descendant child_folder -> rejected (cycle guard).
    assert_eq!(hit(parent_folder, true, 50.0, 150.0), None);

    // Middle 50% of a folder row -> IntoFolder; top 25% -> Before; bottom 25% is a no-op
    // because `bm` is already immediately after `parent_folder`; top gap -> Before.
    assert_eq!(
        hit(bm, false, 400.0, 130.0),
        Some(BookmarkDropTarget::IntoFolder(parent_folder))
    );
    assert_eq!(
        hit(bm, false, 400.0, 105.0),
        Some(BookmarkDropTarget::Before(parent_folder))
    );
    assert_eq!(
        hit(bm, false, 400.0, 155.0),
        None,
        "dropping `bm` immediately after its current predecessor is a no-op"
    );
    assert_eq!(
        hit(bm, false, 400.0, 90.0),
        Some(BookmarkDropTarget::Before(parent_folder))
    );
}

#[test]
fn bookmark_drop_target_skips_noops_and_canonicalizes_adjacent_seams() {
    let mut store = BookmarkStore::new();
    let parent_folder = store.add_folder(BookmarkId::ROOT, "Parent", 1).unwrap();
    let bm = store
        .add_bookmark(BookmarkId::ROOT, "Rust", "https://rust-lang.org", 2)
        .unwrap();
    let bm2 = store
        .add_bookmark(BookmarkId::ROOT, "GPUI", "https://gpui.rs", 3)
        .unwrap();

    let tree_bounds = HashMap::new();
    let mut row_bounds = HashMap::new();
    row_bounds.insert(
        parent_folder,
        (
            gpui::bounds(point(px(300.0), px(100.0)), size(px(500.0), px(60.0))),
            true,
        ),
    );
    row_bounds.insert(
        bm,
        (
            gpui::bounds(point(px(300.0), px(170.0)), size(px(500.0), px(60.0))),
            false,
        ),
    );
    row_bounds.insert(
        bm2,
        (
            gpui::bounds(point(px(300.0), px(240.0)), size(px(500.0), px(60.0))),
            false,
        ),
    );

    assert_eq!(
        resolve_bookmark_drop_target(
            &store,
            bm2,
            false,
            point(px(400.0), px(155.0)),
            false,
            &tree_bounds,
            &row_bounds,
        ),
        Some(BookmarkDropTarget::Before(bm)),
        "bottom of row 0 and top of row 1 must share one canonical seam target"
    );
    assert_eq!(
        resolve_bookmark_drop_target(
            &store,
            bm2,
            false,
            point(px(400.0), px(180.0)),
            false,
            &tree_bounds,
            &row_bounds,
        ),
        Some(BookmarkDropTarget::Before(bm))
    );
    assert_eq!(
        resolve_bookmark_drop_target(
            &store,
            parent_folder,
            true,
            point(px(400.0), px(180.0)),
            false,
            &tree_bounds,
            &row_bounds,
        ),
        None,
        "dropping `parent_folder` before its current successor `bm` is a no-op"
    );
    assert_eq!(
        resolve_bookmark_drop_target(
            &store,
            parent_folder,
            true,
            point(px(400.0), px(285.0)),
            false,
            &tree_bounds,
            &row_bounds,
        ),
        Some(BookmarkDropTarget::After(bm2))
    );
}

fn open_test_bookmarks_window_at(
    cx: &mut gpui::TestAppContext,
    store: BookmarkStore,
    initial_folder: BookmarkId,
) -> (
    gpui::Entity<VetraWindow>,
    &mut gpui::VisualTestContext,
    PathBuf,
) {
    static TEST_DIR_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let dir = std::env::temp_dir().join(format!(
        "vetra-bm-dnd-test-{}-{}",
        std::process::id(),
        TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::create_dir_all(&dir);
    let config = AppConfig {
        theme_path: dir.join("theme.css"),
        script_path: dir.join("init.js"),
        settings_path: dir.join("settings.cfg"),
        session_path: dir.join("session.cfg"),
        app_version: "test".to_string(),
        initial_urls: vec![InternalPage::Bookmarks(initial_folder).url().to_string()],
    };
    let (view, vcx) = cx.add_window_view(move |window, cx| {
        hub::create_test_vetra_window(config, Some(store), window, cx)
    });
    let handle = vcx
        .window_handle()
        .downcast::<VetraWindow>()
        .expect("test window handle must downcast to VetraWindow");
    view.read_with(vcx, |w, _| {
        hub::register_test_vetra_window(w, handle);
    });
    vcx.simulate_resize(size(px(1100.0), px(760.0)));
    vcx.run_until_parked();
    (view, vcx, dir)
}

fn open_test_bookmarks_window(
    cx: &mut gpui::TestAppContext,
    store: BookmarkStore,
) -> (
    gpui::Entity<VetraWindow>,
    &mut gpui::VisualTestContext,
    PathBuf,
) {
    open_test_bookmarks_window_at(cx, store, BookmarkId::ROOT)
}

fn settle_bookmark_row_slides(view: &gpui::Entity<VetraWindow>, vcx: &mut gpui::VisualTestContext) {
    view.update(vcx, |w, cx| {
        for state in w.internal_pages.bookmarks.row_slide_offsets.values_mut() {
            state.step(1.0, true);
        }
        w.internal_pages.bookmarks.clear_row_slides();
        cx.notify();
    });
    vcx.run_until_parked();
}

fn root_child_ids(
    view: &gpui::Entity<VetraWindow>,
    vcx: &mut gpui::VisualTestContext,
) -> Vec<BookmarkId> {
    view.read_with(vcx, |w, _| {
        w.shared_bookmarks
            .lock()
            .unwrap()
            .store
            .children_of(BookmarkId::ROOT)
            .into_iter()
            .map(|n| n.id)
            .collect()
    })
}

fn begin_drag_past_threshold(
    vcx: &mut gpui::VisualTestContext,
    start_pos: Point<Pixels>,
    delta_x: f32,
) {
    vcx.simulate_mouse_down(start_pos, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    vcx.simulate_mouse_move(
        point(start_pos.x + px(delta_x), start_pos.y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    vcx.run_until_parked();
}

fn drag_and_drop(vcx: &mut gpui::VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    begin_drag_past_threshold(vcx, from, 10.0);
    vcx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    vcx.run_until_parked();
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
}

#[gpui::test]
fn bookmarks_drag_reorder_moves_ghost_and_reorders_items_while_drag_shield_is_mounted(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
    let bm_id = store
        .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 2)
        .unwrap();
    assert_eq!(folder_id, BookmarkId(1));
    assert_eq!(bm_id, BookmarkId(2));

    let (view, vcx, dir) = open_test_bookmarks_window(cx, store);
    assert_eq!(root_child_ids(&view, vcx), vec![folder_id, bm_id]);

    let folder_bounds = vcx
        .debug_bounds("bm-row-card:1")
        .expect("folder card must be laid out");
    let bm_bounds = vcx
        .debug_bounds("bm-row-card:2")
        .expect("bookmark card must be laid out");

    // 1. Start dragging `Google` past the 4px threshold so `bookmarks-drag-shield` mounts.
    begin_drag_past_threshold(vcx, bm_bounds.center(), 12.0);
    assert!(
        vcx.debug_bounds("bookmarks-drag-shield").is_some(),
        "occluding drag shield must be mounted once drag is active"
    );
    let ghost_pos_1 = vcx
        .debug_bounds("bookmarks-drag-ghost")
        .expect("drag ghost must be visible once drag is active")
        .origin;

    // 2. While `bookmarks-drag-shield` is mounted, move to the no-op seam right below `Test`.
    let noop_pos = point(folder_bounds.center().x, folder_bounds.bottom() - px(4.0));
    vcx.simulate_mouse_move(noop_pos, Some(MouseButton::Left), Modifiers::default());
    vcx.run_until_parked();
    let ghost_pos_2 = vcx
        .debug_bounds("bookmarks-drag-ghost")
        .expect("drag ghost must stay visible while moving over shield")
        .origin;
    assert_ne!(
        ghost_pos_2, ghost_pos_1,
        "drag ghost MUST keep tracking cursor moves even while occluding drag shield is mounted"
    );
    assert_eq!(
        view.read_with(vcx, |w, _| {
            w.internal_pages
                .bookmarks
                .drag
                .as_ref()
                .and_then(|d| d.drop_target)
        }),
        None,
        "moving over the no-op seam immediately after predecessor must not produce a drop target"
    );

    // 3. Move to the top edge of `Test` -> drop target must become `Before(Test)`.
    let before_folder_pos = point(folder_bounds.center().x, folder_bounds.origin.y + px(4.0));
    vcx.simulate_mouse_move(
        before_folder_pos,
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |w, _| {
            w.internal_pages
                .bookmarks
                .drag
                .as_ref()
                .and_then(|d| d.drop_target)
        }),
        Some(BookmarkDropTarget::Before(folder_id)),
        "dragging over top of folder card must target Before(folder)"
    );

    // 4. Release mouse over the shield -> drag finishes and reorders `[Google, Test]`.
    vcx.simulate_mouse_up(before_folder_pos, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("bookmarks-drag-shield").is_none(),
        "drag shield must unmount on mouse up"
    );
    assert_eq!(
        root_child_ids(&view, vcx),
        vec![bm_id, folder_id],
        "dropping Google before Test must persist the reordered sequence"
    );

    // 5. Let the reorder slide settle, then drag `Google` (now row 0) back below `Test` (row 1).
    settle_bookmark_row_slides(&view, vcx);
    let bm_bounds_after = vcx
        .debug_bounds("bm-row-card:2")
        .expect("bookmark card after reorder");
    let folder_bounds_after = vcx
        .debug_bounds("bm-row-card:1")
        .expect("folder card after reorder");
    drag_and_drop(
        vcx,
        bm_bounds_after.center(),
        point(
            folder_bounds_after.center().x,
            folder_bounds_after.bottom() + px(4.0),
        ),
    );
    assert_eq!(
        root_child_ids(&view, vcx),
        vec![folder_id, bm_id],
        "dragging Google below Test must restore [Test, Google]"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn bookmark_parent_id(
    view: &gpui::Entity<VetraWindow>,
    vcx: &mut gpui::VisualTestContext,
    id: BookmarkId,
) -> Option<BookmarkId> {
    view.read_with(vcx, |w, _| {
        w.shared_bookmarks
            .lock()
            .unwrap()
            .store
            .get(id)
            .map(|n| n.parent_id)
    })
}

#[gpui::test]
fn bookmarks_drag_into_folder_card_and_self_drop_vs_click_behave_cleanly(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
    let bm1 = store
        .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 2)
        .unwrap();
    assert_eq!(folder_id, BookmarkId(1));
    assert_eq!(bm1, BookmarkId(2));

    let (view, vcx, dir) = open_test_bookmarks_window(cx, store);

    // 1. Drag folder `Test` >= 4px and drop back onto itself -> must NOT open the folder.
    let folder_bounds = vcx
        .debug_bounds("bm-row-card:1")
        .expect("folder card bounds");
    drag_and_drop(vcx, folder_bounds.center(), folder_bounds.center());
    assert_eq!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
        BookmarkId::ROOT,
        "releasing an active drag on a folder card must not enter the folder"
    );

    // 2. Drag `bm1` onto folder card center (surviving a synthetic off-window hover-clear).
    let bm1_bounds = vcx.debug_bounds("bm-row-card:2").expect("bm1 card bounds");
    begin_drag_past_threshold(vcx, bm1_bounds.center(), 10.0);
    vcx.simulate_mouse_move(
        point(
            px(crate::widgets::OFF_WINDOW_CURSOR_COORD),
            px(crate::widgets::OFF_WINDOW_CURSOR_COORD),
        ),
        None,
        Modifiers::default(),
    );
    vcx.run_until_parked();
    assert!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.drag.is_some()),
        "synthetic off-window hover-clear move must not abort active bookmark drag"
    );
    vcx.simulate_mouse_move(
        folder_bounds.center(),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    vcx.run_until_parked();
    vcx.simulate_mouse_up(
        folder_bounds.center(),
        MouseButton::Left,
        Modifiers::default(),
    );
    vcx.run_until_parked();
    assert_eq!(
        bookmark_parent_id(&view, vcx, bm1),
        Some(folder_id),
        "dropping bookmark onto folder card center must move it into that folder"
    );

    // 3. Plain click (< 4px) on folder card `Test` must still enter the folder.
    let folder_bounds_final = vcx
        .debug_bounds("bm-row-card:1")
        .expect("folder card bounds before click");
    vcx.simulate_click(folder_bounds_final.center(), Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
        folder_id,
        "plain click on folder card must still enter the folder"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn bookmarks_drag_into_sidebar_folder_and_escape_cancel_behave_cleanly(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
    let bm = store
        .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org/", 2)
        .unwrap();
    assert_eq!(folder_id, BookmarkId(1));
    assert_eq!(bm, BookmarkId(2));

    let (view, vcx, dir) = open_test_bookmarks_window(cx, store);
    let bm_bounds = vcx.debug_bounds("bm-row-card:2").expect("bm card bounds");
    let tree_folder_bounds = vcx
        .debug_bounds("bm-tree-row:1")
        .expect("sidebar folder row bounds");

    // 1. Drag `bm` onto sidebar tree row `Test`, then cancel with Escape -> stays in ROOT.
    begin_drag_past_threshold(vcx, bm_bounds.center(), -10.0);
    vcx.simulate_mouse_move(
        tree_folder_bounds.center(),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |w, _| {
            w.internal_pages
                .bookmarks
                .drag
                .as_ref()
                .and_then(|d| d.drop_target)
        }),
        Some(BookmarkDropTarget::IntoFolder(folder_id))
    );
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.drag.is_none()),
        "Escape must cancel active bookmark drag"
    );
    assert_eq!(bookmark_parent_id(&view, vcx, bm), Some(BookmarkId::ROOT));

    // 2. Drag `bm` onto sidebar tree row `Test` and release -> moves into `Test`.
    drag_and_drop(vcx, bm_bounds.center(), tree_folder_bounds.center());
    assert_eq!(
        bookmark_parent_id(&view, vcx, bm),
        Some(folder_id),
        "dropping bookmark onto sidebar folder tree row must move it into that folder"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn bookmarks_drag_into_folder_collapses_departing_row_and_reorder_animates_positions(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
    let bm_id = store
        .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 2)
        .unwrap();
    assert_eq!(folder_id, BookmarkId(1));
    assert_eq!(bm_id, BookmarkId(2));

    let (view, vcx, dir) = open_test_bookmarks_window(cx, store);
    let folder_bounds = vcx
        .debug_bounds("bm-row-card:1")
        .expect("folder card bounds");
    let bm_bounds = vcx.debug_bounds("bm-row-card:2").expect("bm card bounds");

    // Reordering `Google` before `Test` must NOT snap rows instantly to their final Y on
    // the very first frame after drop when animations are enabled: `Google` should still be
    // sliding up from below `Test`, and `Test` sliding down from above `Google`.
    let drop_pos = point(folder_bounds.center().x, folder_bounds.origin.y + px(4.0));
    begin_drag_past_threshold(vcx, bm_bounds.center(), 10.0);
    vcx.simulate_mouse_move(drop_pos, Some(MouseButton::Left), Modifiers::default());
    vcx.run_until_parked();
    vcx.simulate_mouse_up(drop_pos, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();

    assert_eq!(root_child_ids(&view, vcx), vec![bm_id, folder_id]);
    let bm_after_drop = vcx
        .debug_bounds("bm-row-card:2")
        .expect("bm card bounds right after reorder drop");
    let folder_after_drop = vcx
        .debug_bounds("bm-row-card:1")
        .expect("folder card bounds right after reorder drop");
    assert!(
        bm_after_drop.origin.y > folder_bounds.origin.y + px(8.0),
        "reordered bookmark must animate from its previous lower position instead of snapping immediately (got {:?}, resting top {:?})",
        bm_after_drop.origin.y,
        folder_bounds.origin.y
    );
    assert!(
        folder_after_drop.origin.y < bm_bounds.origin.y - px(8.0),
        "displaced folder must animate from its previous upper position instead of snapping immediately (got {:?}, resting lower {:?})",
        folder_after_drop.origin.y,
        bm_bounds.origin.y
    );

    // Settle the reorder slide, verify the rows reached their swapped resting positions, then
    // move `Google` into `Test` and confirm the departing row keeps a closing snapshot.
    settle_bookmark_row_slides(&view, vcx);
    let bm_settled = vcx
        .debug_bounds("bm-row-card:2")
        .expect("settled bm card bounds");
    let folder_settled = vcx
        .debug_bounds("bm-row-card:1")
        .expect("settled folder card bounds");
    assert!(
        bm_settled.origin.y < folder_settled.origin.y,
        "after slide settles, reordered bookmark must sit above the displaced folder"
    );
    drag_and_drop(vcx, bm_settled.center(), folder_settled.center());
    assert_eq!(bookmark_parent_id(&view, vcx, bm_id), Some(folder_id));
    assert!(
        view.read_with(vcx, |w, _| {
            w.internal_pages
                .bookmarks
                .closing_nodes
                .iter()
                .any(|n| n.id == bm_id && n.parent_id == BookmarkId::ROOT)
        }),
        "moving a bookmark into a folder must animate the departing row out via closing_nodes"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn bookmarks_drag_onto_top_breadcrumbs_moves_bookmark_and_folder(cx: &mut gpui::TestAppContext) {
    let mut store = BookmarkStore::new();
    let work_id = store.add_folder(BookmarkId::ROOT, "Work", 1).unwrap();
    let projects_id = store.add_folder(work_id, "Projects", 2).unwrap();
    let spec_id = store
        .add_bookmark(projects_id, "Spec", "https://example.com/spec", 3)
        .unwrap();
    let drafts_id = store.add_folder(projects_id, "Drafts", 4).unwrap();
    assert_eq!(work_id, BookmarkId(1));
    assert_eq!(projects_id, BookmarkId(2));
    assert_eq!(spec_id, BookmarkId(3));
    assert_eq!(drafts_id, BookmarkId(4));

    let (view, vcx, dir) = open_test_bookmarks_window_at(cx, store, projects_id);

    let root_crumb = vcx
        .debug_bounds("bm-crumb:0")
        .expect("root breadcrumb must be laid out as a drop target");
    let work_crumb = vcx
        .debug_bounds("bm-crumb:1")
        .expect("parent breadcrumb `Work` must be laid out as a drop target");
    let spec_card = vcx
        .debug_bounds("bm-row-card:3")
        .expect("Spec bookmark card must be laid out");

    // Drag `Spec` onto `Work` breadcrumb -> highlights as drop target and moves into `Work`.
    begin_drag_past_threshold(vcx, spec_card.center(), 10.0);
    vcx.simulate_mouse_move(
        work_crumb.center(),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |w, _| {
            w.internal_pages
                .bookmarks
                .drag
                .as_ref()
                .and_then(|d| d.drop_target)
        }),
        Some(BookmarkDropTarget::IntoFolder(work_id)),
        "hovering a dragged bookmark over a parent breadcrumb must target IntoFolder"
    );
    vcx.simulate_mouse_up(work_crumb.center(), MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        bookmark_parent_id(&view, vcx, spec_id),
        Some(work_id),
        "dropping bookmark onto `Work` breadcrumb must move it into `Work`"
    );

    // Drag subfolder `Drafts` onto root `Bookmarks` breadcrumb -> moves into ROOT.
    let drafts_card = vcx
        .debug_bounds("bm-row-card:4")
        .expect("Drafts folder card must be laid out");
    drag_and_drop(vcx, drafts_card.center(), root_crumb.center());
    assert_eq!(
        bookmark_parent_id(&view, vcx, drafts_id),
        Some(BookmarkId::ROOT),
        "dropping folder onto root breadcrumb must move it into root"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn bookmarks_copy_address_button_turns_into_non_clickable_checkmark_temporarily(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let bm_id = store
        .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 1)
        .unwrap();
    assert_eq!(bm_id, BookmarkId(1));

    let (_view, vcx, dir) = open_test_bookmarks_window(cx, store);
    let copy_bounds = vcx
        .debug_bounds("bm-copy:1")
        .expect("copy address button must be laid out");

    // 1. Clicking Copy copies the URL and switches the button into the non-clickable check state.
    vcx.simulate_click(copy_bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_from_clipboard().and_then(|item| item.text()),
        Some("https://www.google.com/".to_string()),
        "clicking Copy must write the bookmark URL to the clipboard"
    );

    // 2. While the temporary checkmark is active, clicking the button again must do nothing.
    vcx.write_to_clipboard(gpui::ClipboardItem::new_string("sentinel".to_string()));
    let check_bounds = vcx
        .debug_bounds("bm-copy:1")
        .expect("copied checkmark slot must stay laid out at the same spot");
    vcx.simulate_click(check_bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_from_clipboard().and_then(|item| item.text()),
        Some("sentinel".to_string()),
        "while showing the temporary checkmark, the copy button must be non-clickable"
    );

    // 3. After the feedback timer elapses, the button reverts to clickable Copy again.
    vcx.background_executor
        .advance_clock(BOOKMARK_COPY_FEEDBACK_DURATION + Duration::from_millis(50));
    vcx.run_until_parked();
    let copy_again_bounds = vcx
        .debug_bounds("bm-copy:1")
        .expect("copy button must remain laid out after revert");
    vcx.simulate_click(copy_again_bounds.center(), Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        vcx.read_from_clipboard().and_then(|item| item.text()),
        Some("https://www.google.com/".to_string()),
        "after feedback timeout, Copy must become clickable again"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn bookmarks_inline_editor_closes_when_clean_and_prompts_before_unload_when_dirty(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let work_id = store.add_folder(BookmarkId::ROOT, "Work", 1).unwrap();
    let _bm_id = store
        .add_bookmark(BookmarkId::ROOT, "Google", "https://www.google.com/", 2)
        .unwrap();
    assert_eq!(work_id, BookmarkId(1));

    let (view, vcx, dir) = open_test_bookmarks_window(cx, store);

    // 1. Clean open form: switching folders must close the form without asking.
    let new_folder_btn = vcx
        .debug_bounds("bookmarks-new-folder-btn")
        .expect("new folder button");
    vcx.simulate_click(new_folder_btn.center(), Modifiers::default());
    vcx.run_until_parked();
    assert!(view.read_with(vcx, |w, _| w.internal_pages.bookmarks.editor_open));

    let work_tree = vcx
        .debug_bounds("bm-tree-row:1")
        .expect("Work sidebar folder");
    vcx.simulate_click(work_tree.center(), Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
        work_id,
        "switching folders with an untouched form must navigate immediately"
    );
    assert!(
        !view.read_with(vcx, |w, _| w.internal_pages.bookmarks.editor_open),
        "switching folders with an untouched form must close the inline editor"
    );
    assert!(
        view.read_with(vcx, |w, _| w
            .close_confirm
            .active_before_unload_tab
            .is_none()),
        "untouched form must not open a beforeunload confirmation"
    );

    // 2. Dirty open form: switching folders must stay on the current folder and ask beforeunload.
    let new_folder_btn_2 = vcx
        .debug_bounds("bookmarks-new-folder-btn")
        .expect("new folder button in Work");
    vcx.simulate_click(new_folder_btn_2.center(), Modifiers::default());
    vcx.run_until_parked();
    vcx.simulate_keystrokes("Draft");
    vcx.run_until_parked();

    let root_tree = vcx
        .debug_bounds("bm-tree-row:0")
        .expect("root Bookmarks sidebar folder");
    vcx.simulate_click(root_tree.center(), Modifiers::default());
    vcx.run_until_parked();

    let active_tab = view
        .read_with(vcx, |w, _| w.state.active_tab)
        .expect("active tab");
    assert_eq!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
        work_id,
        "dirty inline editor must block immediate folder switch until confirmed"
    );
    assert!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.editor_open),
        "dirty inline editor must remain open while confirmation is pending"
    );
    assert_eq!(
        view.read_with(vcx, |w, _| w.close_confirm.active_before_unload_tab),
        Some(active_tab),
        "dirty inline editor must trigger beforeunload confirmation"
    );

    // 3. Cancelling keeps the folder and unsaved text; confirming discards editor and navigates.
    let leave_action = PendingSettingsLeaveAction::NavigateUrl {
        url: InternalPage::BOOKMARKS_ROOT.url().to_string(),
        clear_search: true,
    };
    view.update(vcx, |w, cx| {
        w.apply_settings_leave_cancel(active_tab, &leave_action, cx);
    });
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
        work_id
    );
    assert!(view.read_with(vcx, |w, _| w.has_unsaved_bookmarks_changes(active_tab)));

    view.update(vcx, |w, cx| {
        w.apply_settings_leave_proceed(active_tab, leave_action, cx);
    });
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(vcx, |w, _| w.internal_pages.bookmarks.selected_folder_id),
        BookmarkId::ROOT,
        "confirming beforeunload must navigate to the target folder"
    );
    assert!(
        !view.read_with(vcx, |w, _| w.internal_pages.bookmarks.editor_open),
        "confirming beforeunload must close and discard the inline editor"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn adding_bookmark_fetches_missing_standalone_favicon_and_caches_result(
    cx: &mut gpui::TestAppContext,
) {
    // Valid 1x1 transparent PNG.
    const TEST_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let (view, vcx, dir) = open_test_bookmarks_window(cx, BookmarkStore::new());
    view.update(vcx, |w, cx| {
        let now = Instant::now();
        let mut editor = BookmarkInlineEditorState::new_bookmark(BookmarkId::ROOT, now);
        editor.title_input.input.set_text("Docs");
        editor
            .url_input
            .input
            .set_text("https://docs.example.org/guide");
        w.internal_pages.bookmarks.editor = Some(editor);
        w.internal_pages.bookmarks.editor_open = true;
        w.submit_bookmarks_inline_editor(cx);
    });
    vcx.run_until_parked();

    assert!(
        view.read_with(vcx, |w, _| {
            w.favicons
                .in_flight_standalone
                .contains("https://docs.example.org/")
        }),
        "adding a bookmark without a cached favicon must start a standalone favicon fetch"
    );

    // Delivering the fetched standalone favicon caches it for the origin and makes it available to UI.
    vcx.update(|window, app| {
        view.update(app, |w, cx| {
            let changed = w.handle_engine_event(
                vetra_engine::EngineEvent::StandaloneFaviconFetched {
                    cache_url: "https://docs.example.org/".to_string(),
                    image_bytes: Some(TEST_PNG.to_vec()),
                },
                window,
                cx,
            );
            assert!(changed);
        });
    });
    vcx.run_until_parked();

    assert!(
        view.read_with(vcx, |w, cx| {
            !w.favicons
                .in_flight_standalone
                .contains("https://docs.example.org/")
                && w.resolve_cached_favicon_image("https://docs.example.org/guide", cx)
                    .is_some()
        }),
        "fetched favicon must be decoded and cached for the bookmark URL"
    );

    // Adding another bookmark on the same cached origin must not re-fetch.
    view.update(vcx, |w, cx| {
        let now = Instant::now();
        let mut editor = BookmarkInlineEditorState::new_bookmark(BookmarkId::ROOT, now);
        editor.title_input.input.set_text("API");
        editor
            .url_input
            .input
            .set_text("https://docs.example.org/api");
        w.internal_pages.bookmarks.editor = Some(editor);
        w.internal_pages.bookmarks.editor_open = true;
        w.submit_bookmarks_inline_editor(cx);
    });
    vcx.run_until_parked();
    assert!(
        view.read_with(vcx, |w, _| w.favicons.in_flight_standalone.is_empty()),
        "already-cached origin must not trigger a duplicate standalone favicon fetch"
    );

    // Anonymous windows must not trigger standalone favicon fetches on bookmark add.
    view.update(vcx, |w, cx| {
        w.is_anonymous = true;
        let now = Instant::now();
        let mut editor = BookmarkInlineEditorState::new_bookmark(BookmarkId::ROOT, now);
        editor.title_input.input.set_text("Private");
        editor
            .url_input
            .input
            .set_text("https://private.example.net/");
        w.internal_pages.bookmarks.editor = Some(editor);
        w.internal_pages.bookmarks.editor_open = true;
        w.submit_bookmarks_inline_editor(cx);
    });
    vcx.run_until_parked();
    assert!(
        view.read_with(vcx, |w, _| w.favicons.in_flight_standalone.is_empty()),
        "anonymous window must skip standalone favicon fetch when adding bookmarks"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
