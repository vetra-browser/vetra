use super::*;
use crate::dialogs::{
    BOOKMARKS_BAR_MENU_GAP_PX, BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX,
    BookmarksBarContextTarget,
};
use crate::window::{
    AppConfig, BookmarkDropTarget, Duration, HashMap, Ordering, PanelEdge, PathBuf, Pixels, Point,
    VetraWindow, bounds, hub, point, px, size,
};
use vetra_core::{
    AppSettings, BookmarkId, BookmarkStore, ChromePanelConfig, InternalPage, ToolbarItem,
};

#[test]
fn visibility_policy_hides_empty_bar_by_default_and_always_shows_in_customize() {
    let mut settings = AppSettings::default();
    assert!(!is_bookmarks_bar_visible_for(false, &settings, false));
    assert!(is_bookmarks_bar_visible_for(false, &settings, true));
    assert!(is_bookmarks_bar_visible_for(true, &settings, false));

    settings.hide_bookmarks_bar_when_empty = false;
    assert!(is_bookmarks_bar_visible_for(false, &settings, false));

    settings.bookmarks_bar_visible = false;
    assert!(!is_bookmarks_bar_visible_for(false, &settings, true));
    assert!(!is_bookmarks_bar_visible_for(false, &settings, false));
    assert!(is_bookmarks_bar_visible_for(true, &settings, false));
}

#[test]
fn dedicated_panel_collapses_when_hidden_while_shared_panel_stays_open() {
    let dedicated = ChromePanelConfig {
        id: "bookmarks-bar".to_string(),
        edge: PanelEdge::Top,
        auto_hide: false,
        items: vec![ToolbarItem::BookmarksBar],
        width_px: None,
        full_height: false,
    };
    let dedicated_with_spacer = ChromePanelConfig {
        id: "bookmarks-bar".to_string(),
        edge: PanelEdge::Top,
        auto_hide: false,
        items: vec![ToolbarItem::BookmarksBar, ToolbarItem::FlexibleSpacer],
        width_px: None,
        full_height: false,
    };
    let shared = ChromePanelConfig {
        id: "url-bar".to_string(),
        edge: PanelEdge::Top,
        auto_hide: false,
        items: vec![ToolbarItem::AddressBar, ToolbarItem::BookmarksBar],
        width_px: None,
        full_height: false,
    };

    assert!(should_collapse_panel_for_hidden_bookmarks_bar(
        &dedicated, false, false
    ));
    assert!(should_collapse_panel_for_hidden_bookmarks_bar(
        &dedicated_with_spacer,
        false,
        false
    ));
    assert!(!should_collapse_panel_for_hidden_bookmarks_bar(
        &dedicated, true, false
    ));
    assert!(!should_collapse_panel_for_hidden_bookmarks_bar(
        &dedicated, false, true
    ));
    assert!(!should_collapse_panel_for_hidden_bookmarks_bar(
        &shared, false, false
    ));
}

#[test]
fn horizontal_overflow_computes_exact_prefix_with_overflow_button_budget() {
    // 3 items of 100px + 2*4px gaps = 308px -> all fit in 310px
    assert_eq!(
        compute_horizontal_bookmarks_visible_count(&[100.0, 100.0, 100.0], 310.0, 4.0, 26.0),
        3
    );
    // Available 260px -> budget after 26px overflow button = 234px; 2 items need 2*(100+4)=208px
    assert_eq!(
        compute_horizontal_bookmarks_visible_count(&[100.0, 100.0, 100.0], 260.0, 4.0, 26.0),
        2
    );
    // Very narrow 80px -> 0 items fit, all move to overflow
    assert_eq!(
        compute_horizontal_bookmarks_visible_count(&[100.0, 100.0], 80.0, 4.0, 26.0),
        0
    );
}

#[test]
fn drag_hit_test_distinguishes_reorder_and_folder_drop_and_prevents_cycles() {
    let mut store = BookmarkStore::new();
    let b1 = store
        .add_bookmark(BookmarkId::ROOT, "One", "https://one.test", 1)
        .unwrap();
    let f1 = store.add_folder(BookmarkId::ROOT, "Folder", 2).unwrap();
    let b2 = store
        .add_bookmark(BookmarkId::ROOT, "Two", "https://two.test", 3)
        .unwrap();
    let ordered = vec![b1, f1, b2];
    let mut bounds_map = HashMap::new();
    bounds_map.insert(
        b1,
        (
            bounds(point(px(0.0), px(0.0)), size(px(80.0), px(26.0))),
            false,
        ),
    );
    bounds_map.insert(
        f1,
        (
            bounds(point(px(84.0), px(0.0)), size(px(80.0), px(26.0))),
            true,
        ),
    );
    bounds_map.insert(
        b2,
        (
            bounds(point(px(168.0), px(0.0)), size(px(80.0), px(26.0))),
            false,
        ),
    );

    // Dragging b1 onto middle of f1 -> IntoFolder(f1)
    assert_eq!(
        hit_test_bookmarks_bar_drag(
            b1,
            false,
            point(px(124.0), px(12.0)),
            false,
            &ordered,
            &bounds_map,
            &store,
        ),
        Some(BookmarkDropTarget::IntoFolder(f1))
    );
    // Dragging b1 onto right half of b2 -> After(b2)
    assert_eq!(
        hit_test_bookmarks_bar_drag(
            b1,
            false,
            point(px(230.0), px(12.0)),
            false,
            &ordered,
            &bounds_map,
            &store,
        ),
        Some(BookmarkDropTarget::After(b2))
    );
    // Dragging b1 right before f1 is a no-op (already immediately before f1) -> None
    assert_eq!(
        hit_test_bookmarks_bar_drag(
            b1,
            false,
            point(px(90.0), px(12.0)),
            false,
            &ordered,
            &bounds_map,
            &store,
        ),
        None
    );
}

fn open_test_bookmarks_bar_window(
    cx: &mut gpui::TestAppContext,
    store: BookmarkStore,
) -> (
    gpui::Entity<VetraWindow>,
    &mut gpui::VisualTestContext,
    PathBuf,
) {
    static TEST_DIR_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let dir = std::env::temp_dir().join(format!(
        "vetra-bbar-test-{}-{}",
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
        initial_urls: vec![InternalPage::NewTab.url().to_string()],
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
    vcx.simulate_resize(size(px(1100.0), px(720.0)));
    vcx.run_until_parked();
    (view, vcx, dir)
}

#[gpui::test]
fn bookmarks_bar_click_navigates_shortcut_toggles_and_removed_widget_is_noop(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let b1 = store
        .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org", 1)
        .unwrap();
    let b2 = store
        .add_bookmark(BookmarkId::ROOT, "Docs", "https://docs.rs", 2)
        .unwrap();

    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

    // Both bookmark pills must be rendered when non-empty and visible.
    assert_eq!(b1.0, 1);
    assert_eq!(b2.0, 2);
    let b1_bounds = vcx
        .debug_bounds("bbar-item-1")
        .expect("first bookmark pill must be visible on bookmarks bar");
    assert!(vcx.debug_bounds("bbar-item-2").is_some());

    // Real left-click gesture on first bookmark pill navigates active tab.
    let center = b1_bounds.center();
    vcx.simulate_mouse_move(center, None, gpui::Modifiers::default());
    vcx.simulate_mouse_down(center, gpui::MouseButton::Left, gpui::Modifiers::default());
    vcx.simulate_mouse_up(center, gpui::MouseButton::Left, gpui::Modifiers::default());
    vcx.run_until_parked();

    let active_url = view.read_with(vcx, |w, _| {
        w.state.active_tab().map_or_default(|t| t.url.clone())
    });
    assert_eq!(active_url, "https://www.rust-lang.org");

    // Ctrl+Shift+B toggles bookmarks_bar_visible off and back on.
    view.update(vcx, |w, cx| {
        w.toggle_bookmarks_bar(cx);
    });
    vcx.run_until_parked();
    view.read_with(vcx, |w, _| {
        assert!(!w.settings.bookmarks_bar_visible);
        assert!(!w.is_bookmarks_bar_currently_visible());
    });

    view.update(vcx, |w, cx| {
        w.toggle_bookmarks_bar(cx);
    });
    vcx.run_until_parked();
    view.read_with(vcx, |w, _| {
        assert!(w.settings.bookmarks_bar_visible);
        assert!(w.is_bookmarks_bar_currently_visible());
    });

    // Removing BookmarksBar from all panels makes Ctrl+Shift+B a strict no-op (no auto-creation).
    view.update(vcx, |w, cx| {
        w.settings
            .panels
            .retain(|p| !p.items.contains(&ToolbarItem::BookmarksBar));
        let panel_count_before = w.settings.panels.len();
        let visible_before = w.settings.bookmarks_bar_visible;
        w.toggle_bookmarks_bar(cx);
        assert_eq!(w.settings.panels.len(), panel_count_before);
        assert_eq!(w.settings.bookmarks_bar_visible, visible_before);
        assert!(!w.settings.contains_toolbar_item(ToolbarItem::BookmarksBar));
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn bookmarks_bar_pointer_drag_reorders_items_in_store(cx: &mut gpui::TestAppContext) {
    let mut store = BookmarkStore::new();
    let b1 = store
        .add_bookmark(BookmarkId::ROOT, "Alpha", "https://alpha.test", 1)
        .unwrap();
    let b2 = store
        .add_bookmark(BookmarkId::ROOT, "Beta", "https://beta.test", 2)
        .unwrap();
    let b3 = store
        .add_bookmark(BookmarkId::ROOT, "Gamma", "https://gamma.test", 3)
        .unwrap();

    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);
    assert_eq!(b1.0, 1);
    assert_eq!(b3.0, 3);
    let b1_bounds = vcx.debug_bounds("bbar-item-1").expect("b1 visible");
    let b3_bounds = vcx.debug_bounds("bbar-item-3").expect("b3 visible");

    let start = b1_bounds.center();
    let drop_pt = point(
        b3_bounds.origin.x + b3_bounds.size.width - px(4.0),
        b3_bounds.center().y,
    );
    vcx.simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::default());
    vcx.simulate_mouse_move(
        drop_pt,
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::default(),
    );
    vcx.simulate_mouse_up(drop_pt, gpui::MouseButton::Left, gpui::Modifiers::default());
    vcx.run_until_parked();

    let ids: Vec<BookmarkId> = view.read_with(vcx, |w, _| {
        let guard = w.shared_bookmarks.lock().unwrap();
        guard
            .store
            .children_of(BookmarkId::ROOT)
            .into_iter()
            .map(|n| n.id)
            .collect()
    });
    assert_eq!(ids, vec![b2, b3, b1]);
    let _ = std::fs::remove_dir_all(dir);
}

fn step_animation_frames(
    view: &gpui::Entity<VetraWindow>,
    vcx: &mut gpui::VisualTestContext,
    frames: usize,
    step_ms: u64,
) {
    for _ in 0..frames {
        std::thread::sleep(Duration::from_millis(step_ms));
        view.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
    }
}

#[gpui::test]
fn dedicated_side_panel_bookmarks_bar_slides_smoothly_and_hides_chrome_cleanly(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    store
        .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org", 1)
        .unwrap();
    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

    view.update(vcx, |w, cx| {
        w.settings.animations = true;
        if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
            p.edge = PanelEdge::Left;
            p.auto_hide = false;
            p.set_width_px(220);
        }
        cx.notify();
    });
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 25, 20);

    let expanded_right_x = view
        .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
        .expect("dedicated left bookmarks panel must report width when visible");
    assert!(
        expanded_right_x >= 215.0,
        "expected expanded side panel width >= 215px, got {expanded_right_x}"
    );

    // Toggle hidden: mid-animation width must smoothly shrink instead of staying frozen at 220px.
    view.update(vcx, |w, cx| {
        w.toggle_bookmarks_bar(cx);
    });
    vcx.run_until_parked();
    let mut saw_mid_width = false;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(20));
        view.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        let cur_x = view
            .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
            .unwrap_or(0.0);
        if cur_x > 10.0 && cur_x < expanded_right_x - 15.0 {
            saw_mid_width = true;
        }
        if cur_x <= 0.5 {
            break;
        }
    }
    assert!(
        saw_mid_width,
        "expected dedicated side panel to pass through intermediate widths while sliding closed"
    );

    // Once settled closed, no empty #chrome-left border strip may remain.
    step_animation_frames(&view, vcx, 10, 20);
    let closed_right_x = view.read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow());
    assert!(
        closed_right_x.is_none(),
        "expected no leftover #chrome-left container when hidden, got {closed_right_x:?}"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn auto_hide_dedicated_side_panel_bookmarks_bar_hides_rail_smoothly(cx: &mut gpui::TestAppContext) {
    let mut store = BookmarkStore::new();
    store
        .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org", 1)
        .unwrap();
    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

    view.update(vcx, |w, cx| {
        w.settings.animations = true;
        if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
            p.edge = PanelEdge::Left;
            p.auto_hide = true;
            p.set_width_px(220);
        }
        cx.notify();
    });
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 20, 20);

    let rail_right_x = view
        .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
        .expect("auto-hide left bookmarks rail must be visible while enabled");
    assert!(
        (45.0..=55.0).contains(&rail_right_x),
        "expected ~50px collapsed rail width, got {rail_right_x}"
    );

    // Hiding the bookmarks bar must smoothly slide the 50px rail out to 0px and unmount it.
    view.update(vcx, |w, cx| {
        w.toggle_bookmarks_bar(cx);
    });
    vcx.run_until_parked();
    let mut saw_mid_rail = false;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(20));
        view.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        let cur_x = view
            .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
            .unwrap_or(0.0);
        if cur_x > 2.0 && cur_x < rail_right_x - 3.0 {
            saw_mid_rail = true;
        }
        if cur_x <= 0.5 {
            break;
        }
    }
    assert!(
        saw_mid_rail,
        "expected auto-hide rail to pass through intermediate widths while sliding closed"
    );

    step_animation_frames(&view, vcx, 10, 20);
    let closed_right_x = view.read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow());
    assert!(
        closed_right_x.is_none(),
        "expected auto-hide rail to hide completely when bookmarks bar is off, got {closed_right_x:?}"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn shared_side_panel_bookmarks_bar_measures_and_collapses_smoothly(cx: &mut gpui::TestAppContext) {
    let mut store = BookmarkStore::new();
    store
        .add_bookmark(BookmarkId::ROOT, "Alpha", "https://alpha.test", 1)
        .unwrap();
    store
        .add_bookmark(BookmarkId::ROOT, "Beta", "https://beta.test", 2)
        .unwrap();
    store
        .add_bookmark(BookmarkId::ROOT, "Gamma", "https://gamma.test", 3)
        .unwrap();
    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

    view.update(vcx, |w, cx| {
        w.settings.animations = true;
        w.settings
            .panels
            .retain(|p| p.id != "bookmarks-bar" && p.id != "tab-bar");
        w.settings.panels.push(vetra_core::ChromePanelConfig {
            id: "left-shared".to_string(),
            edge: PanelEdge::Left,
            items: vec![ToolbarItem::BookmarksBar, ToolbarItem::TabStrip],
            auto_hide: false,
            width_px: Some(220),
            full_height: false,
        });
        cx.notify();
    });
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 25, 20);

    let expanded_bar_h = view
        .read_with(vcx, |w, _| {
            w.bookmarks_bar
                .bar_bounds
                .borrow()
                .map(|b| f32::from(b.size.height))
        })
        .unwrap_or(0.0);
    assert!(
        expanded_bar_h >= 60.0,
        "expected shared side panel bookmarks bar to show all 3 pills (>= 60px), got {expanded_bar_h}"
    );
    assert!(vcx.debug_bounds("bbar-item-1").is_some());

    // Toggle hidden: item stays mounted during the collapse animation, then unmounts cleanly.
    view.update(vcx, |w, cx| {
        w.toggle_bookmarks_bar(cx);
    });
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 2, 20);
    assert!(
        vcx.debug_bounds("bbar-item-1").is_some(),
        "shared side panel bookmarks bar must animate out instead of disappearing on frame 1"
    );
    step_animation_frames(&view, vcx, 35, 20);

    // Bookmarks bar collapses while the shared left side panel remains visible for TabStrip.
    assert!(vcx.debug_bounds("bbar-item-1").is_none());
    let left_x = view
        .read_with(vcx, |w, _| *w.chrome_metrics.left_chrome_right_x.borrow())
        .expect("shared side panel must stay visible for TabStrip");
    assert!(left_x >= 215.0);

    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn clicking_left_side_of_wide_vertical_folder_with_1px_wiggle_does_not_trigger_drag(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let folder = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
    store
        .add_bookmark(folder, "Child", "https://child.test", 2)
        .unwrap();
    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

    view.update(vcx, |w, cx| {
        w.settings.animations = false;
        if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
            p.edge = PanelEdge::Right;
            p.auto_hide = false;
            p.set_width_px(220);
        }
        cx.notify();
    });
    vcx.run_until_parked();

    assert_eq!(folder.0, 1);
    let b = vcx
        .debug_bounds("bbar-item-1")
        .expect("vertical folder pill must be rendered");
    // Click near the left edge of the 220px-wide pill (far from its horizontal center)
    // and move by just 1px — must NOT cross the drag threshold.
    let press_pt = point(b.origin.x + px(16.0), b.center().y);
    let wiggle_pt = point(press_pt.x + px(1.0), press_pt.y);
    vcx.simulate_mouse_down(
        press_pt,
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.simulate_mouse_move(
        wiggle_pt,
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::default(),
    );

    let drag_active = view.read_with(vcx, |w, _| {
        w.bookmarks_bar.drag.as_ref().is_some_and(|d| d.active)
    });
    assert!(
        !drag_active,
        "1px pointer wiggle on left side of wide pill must not activate drag"
    );
    vcx.simulate_mouse_up(
        wiggle_pt,
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.run_until_parked();
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn vertical_bookmarks_bar_expands_folder_inline_as_tree_instead_of_popup(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    let folder = store.add_folder(BookmarkId::ROOT, "Work", 1).unwrap();
    let child = store
        .add_bookmark(folder, "Rust", "https://www.rust-lang.org", 2)
        .unwrap();
    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

    view.update(vcx, |w, cx| {
        w.settings.animations = true;
        if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
            p.edge = PanelEdge::Right;
            p.auto_hide = false;
            p.set_width_px(220);
        }
        cx.notify();
    });
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 20, 20);

    assert_eq!(folder.0, 1);
    assert_eq!(child.0, 2);
    assert!(vcx.debug_bounds("bbar-item-1").is_some());
    assert!(vcx.debug_bounds("bbar-item-2").is_none());

    // Click folder: must expand inline as a tree without opening a popup window.
    let click_pt = vcx.debug_bounds("bbar-item-1").unwrap().center();
    vcx.simulate_mouse_down(
        click_pt,
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.simulate_mouse_up(
        click_pt,
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 20, 20);

    assert!(
        !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
        "expanded vertical bookmarks bar must not open a popup menu for folders"
    );
    let child_b = vcx
        .debug_bounds("bbar-item-2")
        .expect("clicking folder in vertical bookmarks bar must reveal child inline");
    assert!(
        f32::from(child_b.size.height) >= 20.0,
        "inline child bookmark row must have standard height, got {:?}",
        child_b.size.height
    );

    // Clicking the child bookmark opens its URL.
    vcx.simulate_mouse_down(
        child_b.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.simulate_mouse_up(
        child_b.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.run_until_parked();
    let active_url = view.read_with(vcx, |w, _| {
        w.state.active_tab().map_or_default(|t| t.url.clone())
    });
    assert_eq!(active_url, "https://www.rust-lang.org");

    // Clicking the folder again collapses it smoothly and unmounts the child after settling.
    let click_pt = vcx.debug_bounds("bbar-item-1").unwrap().center();
    vcx.simulate_mouse_down(
        click_pt,
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.simulate_mouse_up(
        click_pt,
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 30, 20);
    assert!(
        vcx.debug_bounds("bbar-item-2").is_none(),
        "collapsing folder in vertical bookmarks bar must hide child after animation settles"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn auto_hide_side_panel_delays_collapse_when_cursor_leaves(cx: &mut gpui::TestAppContext) {
    let mut store = BookmarkStore::new();
    store
        .add_bookmark(BookmarkId::ROOT, "Rust", "https://www.rust-lang.org", 1)
        .unwrap();
    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

    view.update(vcx, |w, cx| {
        w.settings.animations = true;
        if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
            p.edge = PanelEdge::Left;
            p.auto_hide = true;
            p.set_width_px(220);
        }
        w.state.set_panel_visible("bookmarks-bar", false);
        w.chrome_metrics.pointer_near_left = true;
        cx.notify();
    });
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 25, 20);

    let open_phase = view.read_with(vcx, |w, _| {
        w.chrome_metrics
            .panel_slides
            .get("bookmarks-bar")
            .map_or(0.0, crate::motion::TabBarSlideState::phase)
    });
    assert!(
        open_phase > 0.9,
        "expected auto-hide side panel to expand after hover dwell, got phase={open_phase}"
    );

    // Move cursor away: panel must stay open during the 100ms collapse dwell pause.
    view.update(vcx, |w, cx| {
        w.chrome_metrics.pointer_near_left = false;
        cx.notify();
    });
    vcx.run_until_parked();
    step_animation_frames(&view, vcx, 2, 20);
    let during_pause_phase = view.read_with(vcx, |w, _| {
        w.chrome_metrics
            .panel_slides
            .get("bookmarks-bar")
            .map_or(0.0, crate::motion::TabBarSlideState::phase)
    });
    assert!(
        during_pause_phase > 0.95,
        "panel must wait for collapse dwell pause instead of collapsing immediately, got phase={during_pause_phase}"
    );

    // After the 100ms pause + slide duration, panel must collapse cleanly.
    step_animation_frames(&view, vcx, 30, 20);
    let closed_phase = view.read_with(vcx, |w, _| {
        w.chrome_metrics
            .panel_slides
            .get("bookmarks-bar")
            .map_or(1.0, crate::motion::TabBarSlideState::phase)
    });
    assert!(
        closed_phase < 0.05,
        "panel must collapse once collapse dwell pause elapses, got phase={closed_phase}"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn root_menu_local_origin_opens_to_side_for_vertical_rails_and_above_for_bottom() {
    let anchor_b = bounds(point(px(10.0), px(120.0)), size(px(34.0), px(24.0)));
    let (lx, ly) = compute_bookmarks_bar_root_menu_local_origin(
        PanelEdge::Left,
        BookmarksBarRootAnchor::Folder(BookmarkId(1)),
        anchor_b,
        200.0,
        100.0,
        8.0,
    );
    assert!((lx - (10.0 + 34.0 + BOOKMARKS_BAR_MENU_GAP_PX)).abs() < 0.01);
    assert!((ly - 120.0).abs() < 0.01);

    let right_b = bounds(point(px(950.0), px(120.0)), size(px(34.0), px(24.0)));
    let (rx, ry) = compute_bookmarks_bar_root_menu_local_origin(
        PanelEdge::Right,
        BookmarksBarRootAnchor::Folder(BookmarkId(1)),
        right_b,
        200.0,
        100.0,
        8.0,
    );
    assert!((rx - (950.0 - 200.0 - BOOKMARKS_BAR_MENU_GAP_PX)).abs() < 0.01);
    assert!((ry - 120.0).abs() < 0.01);

    let bottom_b = bounds(point(px(80.0), px(700.0)), size(px(90.0), px(24.0)));
    let (bx, by) = compute_bookmarks_bar_root_menu_local_origin(
        PanelEdge::Bottom,
        BookmarksBarRootAnchor::Folder(BookmarkId(1)),
        bottom_b,
        200.0,
        100.0,
        8.0,
    );
    assert!(((bx + BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX) - (80.0 + 8.0)).abs() < 0.01);
    assert!((by - (700.0 - 100.0 - BOOKMARKS_BAR_MENU_GAP_PX)).abs() < 0.01);
}

#[gpui::test]
fn bookmarks_bar_context_menu_from_side_panel_overlay_enters_customize_mode(
    cx: &mut gpui::TestAppContext,
) {
    let mut store = BookmarkStore::new();
    store
        .add_bookmark(BookmarkId::ROOT, "Google", "https://google.com", 1)
        .unwrap();
    let (view, dir) = {
        let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);
        view.update(vcx, |w, cx| {
            w.settings.animations = false;
            if let Some(p) = w.settings.panel_by_id_mut("bookmarks-bar") {
                p.edge = PanelEdge::Right;
                p.auto_hide = true;
                p.set_width_px(220);
            }
            w.state.set_panel_visible("bookmarks-bar", false);
            w.chrome_metrics.pointer_near_right = true;
            cx.notify();
        });
        vcx.run_until_parked();
        (view, dir)
    };

    // Open a real SidePanelOverlayView window (whose WindowHandle is NOT VetraWindow),
    // matching live auto-hide side panels, and open the bookmarks bar context menu from it.
    {
        let parent_entity = view.clone();
        let (_overlay_view, overlay_vcx) = cx.add_window_view(move |_win, cx| {
            crate::window::render_viewport::SidePanelOverlayView::new(
                parent_entity,
                PanelEdge::Right,
                cx,
            )
        });
        overlay_vcx.simulate_resize(size(px(236.0), px(640.0)));
        overlay_vcx.run_until_parked();

        overlay_vcx.update(|overlay_win, app| {
            view.update(app, |w, cx| {
                w.open_bookmarks_bar_context_menu(
                    BookmarksBarContextTarget::Bar {
                        folder_id: BookmarkId::ROOT,
                    },
                    point(px(120.0), px(300.0)),
                    overlay_win,
                    cx,
                );
            });
        });
        overlay_vcx.run_until_parked();
    }
    cx.run_until_parked();

    let menu_handle = cx
        .read_entity(&view, |w, _| w.bookmarks_bar.context_menu.window)
        .expect("context menu popup window must open from SidePanelOverlayView");
    {
        let mut menu_vcx = gpui::VisualTestContext::from_window(menu_handle.into(), cx);
        menu_vcx.run_until_parked();

        let customize_bounds = menu_vcx
            .debug_bounds("bbar-ctx-customize")
            .expect("Customize interface row must be present in bookmarks bar context menu");
        let click_pt = customize_bounds.center();
        menu_vcx.simulate_mouse_down(
            click_pt,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        menu_vcx.simulate_mouse_up(
            click_pt,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        menu_vcx.run_until_parked();
    }
    cx.run_until_parked();

    let customize_active = cx.read_entity(&view, |w, _| w.toolbar.customize_active);
    assert!(
        customize_active,
        "clicking 'Customize interface' in a context menu opened from SidePanelOverlayView must enter customize mode"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn single_click_on_empty_bar_window_or_open_folder_pill_closes_folder_popup(
    cx: &mut gpui::TestAppContext,
) {
    let click_at = |vcx: &mut gpui::VisualTestContext, pt: Point<Pixels>| {
        vcx.simulate_mouse_down(pt, gpui::MouseButton::Left, gpui::Modifiers::default());
        vcx.simulate_mouse_up(pt, gpui::MouseButton::Left, gpui::Modifiers::default());
        vcx.run_until_parked();
    };

    let mut store = BookmarkStore::new();
    let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
    store
        .add_bookmark(folder_id, "Popup Block Test", "https://example.com", 2)
        .unwrap();
    store
        .add_bookmark(BookmarkId::ROOT, "Google", "https://google.com", 3)
        .unwrap();

    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);
    view.update(vcx, |w, cx| {
        w.settings.animations = false;
        cx.notify();
    });
    vcx.run_until_parked();

    let folder_bounds = view
        .read_with(vcx, |w, _| {
            w.bookmarks_bar
                .item_bounds
                .borrow()
                .get(&folder_id)
                .copied()
        })
        .expect("folder pill must be rendered on the bookmarks bar");
    let bar_bounds = view
        .read_with(vcx, |w, _| *w.bookmarks_bar.bar_bounds.borrow())
        .expect("bookmarks bar bounds must be measured");

    // 1. Click folder pill to open its dropdown popup.
    click_at(vcx, folder_bounds.center());
    assert!(
        view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
        "clicking folder pill must open its popup menu"
    );

    // 2. Single-click empty space on the bookmarks bar to the right of all pills: must close.
    let empty_bar_pt = point(
        bar_bounds.origin.x + bar_bounds.size.width - px(24.0),
        bar_bounds.center().y,
    );
    click_at(vcx, empty_bar_pt);
    assert!(
        !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
        "single-clicking empty space on the bookmarks bar must close the open folder popup"
    );

    // 3. Reopen folder popup, then single-click empty viewport/window area below chrome.
    click_at(vcx, folder_bounds.center());
    assert!(view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open));

    let viewport_pt = point(bar_bounds.center().x, bar_bounds.bottom() + px(80.0));
    click_at(vcx, viewport_pt);
    assert!(
        !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
        "single-clicking inside the window below chrome must close the open folder popup"
    );

    // 4. Reopen folder popup, then press & release on the open folder pill itself:
    //    must close immediately on mouse-down and stay closed after mouse-up.
    click_at(vcx, folder_bounds.center());
    assert!(view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open));

    vcx.simulate_mouse_down(
        folder_bounds.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.run_until_parked();
    assert!(
        !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
        "pressing the open folder pill must close its popup immediately on mouse-down"
    );
    vcx.simulate_mouse_up(
        folder_bounds.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.run_until_parked();
    assert!(
        !view.read_with(vcx, VetraWindow::is_bookmarks_bar_menu_open),
        "releasing the mouse after closing the open folder pill must not reopen it"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn bookmarks_bar_pill_recorded_bounds_match_outer_border_box(cx: &mut gpui::TestAppContext) {
    let mut store = BookmarkStore::new();
    let folder_id = store.add_folder(BookmarkId::ROOT, "Test", 1).unwrap();
    assert_eq!(folder_id, BookmarkId(1));
    let (view, vcx, dir) = open_test_bookmarks_bar_window(cx, store);

    let outer = vcx
        .debug_bounds("bbar-item-1")
        .expect("folder pill outer bounds must be present");
    let recorded = view.read_with(vcx, |w, _| {
        w.bookmarks_bar
            .item_bounds
            .borrow()
            .get(&folder_id)
            .copied()
            .expect("folder pill bounds must be recorded")
    });

    assert!(
        (f32::from(recorded.origin.x) - f32::from(outer.origin.x)).abs() < 0.01,
        "recorded origin.x ({:?}) must match outer border-box ({:?})",
        recorded.origin.x,
        outer.origin.x
    );
    assert!(
        (f32::from(recorded.origin.y) - f32::from(outer.origin.y)).abs() < 0.01,
        "recorded origin.y ({:?}) must match outer border-box ({:?})",
        recorded.origin.y,
        outer.origin.y
    );
    assert!(
        (f32::from(recorded.size.width) - f32::from(outer.size.width)).abs() < 0.01,
        "recorded width ({:?}) must match outer border-box ({:?})",
        recorded.size.width,
        outer.size.width
    );
    assert!(
        (f32::from(recorded.size.height) - f32::from(outer.size.height)).abs() < 0.01,
        "recorded height ({:?}) must match outer border-box ({:?})",
        recorded.size.height,
        outer.size.height
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn root_menu_local_origin_aligns_popup_leading_icon_with_folder_pill_icon() {
    let folder_b = bounds(point(px(80.0), px(72.0)), size(px(90.0), px(24.0)));
    // Default `.bookmark-item`: 1px border + 7px left padding = 8px to leading icon.
    let (top_x, top_y) = compute_bookmarks_bar_root_menu_local_origin(
        PanelEdge::Top,
        BookmarksBarRootAnchor::Folder(BookmarkId(1)),
        folder_b,
        200.0,
        100.0,
        8.0,
    );
    assert!(
        ((top_x + BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX) - (80.0 + 8.0)).abs() < 0.01,
        "top folder popup icon x ({}) must match folder pill icon x ({})",
        top_x + BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX,
        80.0 + 8.0
    );
    assert!((top_y - (72.0 + 24.0 + BOOKMARKS_BAR_MENU_GAP_PX)).abs() < 0.01);

    // IconOnly horizontal pill: 28px wide with 14px centered icon -> 7px to leading icon.
    let icon_only_b = bounds(point(px(40.0), px(72.0)), size(px(28.0), px(24.0)));
    let (icon_only_x, _) = compute_bookmarks_bar_root_menu_local_origin(
        PanelEdge::Top,
        BookmarksBarRootAnchor::Folder(BookmarkId(2)),
        icon_only_b,
        200.0,
        100.0,
        7.0,
    );
    assert!(
        ((icon_only_x + BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX) - (40.0 + 7.0)).abs() < 0.01
    );

    // Overflow button remains right-aligned to the outer right border of the `»` pill.
    let overflow_b = bounds(point(px(500.0), px(72.0)), size(px(26.0), px(24.0)));
    let (ov_x, _) = compute_bookmarks_bar_root_menu_local_origin(
        PanelEdge::Top,
        BookmarksBarRootAnchor::Overflow,
        overflow_b,
        200.0,
        100.0,
        8.0,
    );
    assert!((ov_x - (500.0 + 26.0 - 200.0)).abs() < 0.01);
}
