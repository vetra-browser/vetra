use super::super::*;

#[test]
fn toolbar_customize_pulse_respects_reduce_motion_and_stays_in_unit_range() {
    use super::super::toolbar_customize_pulse;
    assert_eq!(toolbar_customize_pulse(0.25, true), 0.5);
    assert_eq!(toolbar_customize_pulse(1.1, true), 0.5);

    let p0 = toolbar_customize_pulse(0.0, false);
    let p_mid = toolbar_customize_pulse(1.11, false);
    assert!((0.0..=1.0).contains(&p0));
    assert!((0.0..=1.0).contains(&p_mid));
    assert!(p0 < 0.01);
    assert!(p_mid > 0.99);
}

#[test]
fn compute_toolbar_reorder_moves_items_across_midpoints() {
    use super::super::{ToolbarItemKey, compute_toolbar_reorder_by_key};
    use vetra_core::ToolbarItem;

    let k = |item| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    let keys = vec![
        k(ToolbarItem::Back),
        k(ToolbarItem::Forward),
        k(ToolbarItem::Reload),
        k(ToolbarItem::AddressBar),
        k(ToolbarItem::Menu),
    ];
    let bounds = vec![
        (k(ToolbarItem::Back), 0.0, 32.0),
        (k(ToolbarItem::Forward), 38.0, 32.0),
        (k(ToolbarItem::Reload), 76.0, 32.0),
        (k(ToolbarItem::AddressBar), 114.0, 400.0),
        (k(ToolbarItem::Menu), 520.0, 32.0),
    ];

    // Staying inside its own region yields no change.
    assert_eq!(
        compute_toolbar_reorder_by_key(&keys, 0, 20.0, &bounds),
        None
    );

    // Dragging Back past Forward's center (54) puts Back after Forward.
    assert_eq!(
        compute_toolbar_reorder_by_key(&keys, 0, 60.0, &bounds),
        Some((
            vec![
                k(ToolbarItem::Forward),
                k(ToolbarItem::Back),
                k(ToolbarItem::Reload),
                k(ToolbarItem::AddressBar),
                k(ToolbarItem::Menu),
            ],
            1,
        ))
    );

    // Dragging Menu all the way left past Back's center (16) puts Menu first.
    assert_eq!(
        compute_toolbar_reorder_by_key(&keys, 4, 10.0, &bounds),
        Some((
            vec![
                k(ToolbarItem::Menu),
                k(ToolbarItem::Back),
                k(ToolbarItem::Forward),
                k(ToolbarItem::Reload),
                k(ToolbarItem::AddressBar),
            ],
            0,
        ))
    );

    // Dragging AddressBar left past Reload's center (92) puts AddressBar before Reload.
    assert_eq!(
        compute_toolbar_reorder_by_key(&keys, 3, 80.0, &bounds),
        Some((
            vec![
                k(ToolbarItem::Back),
                k(ToolbarItem::Forward),
                k(ToolbarItem::AddressBar),
                k(ToolbarItem::Reload),
                k(ToolbarItem::Menu),
            ],
            2,
        ))
    );
}

#[test]
fn toolbar_drag_visual_offset_stays_glued_across_swaps_and_slide_spring_settles() {
    use super::super::{ToolbarItemKey, ToolbarSlideOffset, predict_toolbar_slot_lefts_by_key};
    use vetra_core::ToolbarItem;

    let k = |item| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    // Predicted slot positions after reorder preserve exact spacing.
    let next_order = vec![
        k(ToolbarItem::Forward),
        k(ToolbarItem::Back),
        k(ToolbarItem::Reload),
    ];
    let old_bounds = vec![
        (k(ToolbarItem::Back), 8.0, 32.0),
        (k(ToolbarItem::Forward), 46.0, 32.0),
        (k(ToolbarItem::Reload), 84.0, 32.0),
    ];
    let predicted = predict_toolbar_slot_lefts_by_key(&next_order, &old_bounds, 6.0);
    assert_eq!(
        predicted,
        vec![
            (k(ToolbarItem::Forward), 8.0, 32.0),
            (k(ToolbarItem::Back), 46.0, 32.0),
            (k(ToolbarItem::Reload), 84.0, 32.0),
        ]
    );

    // Critically-damped slide spring settles cleanly to 0.0 without overshoot.
    let mut slide = ToolbarSlideOffset::default();
    slide.add_delta(38.0);
    let mut settled = false;
    for _ in 0..40 {
        let prev_x = slide.x;
        settled = slide.step(1.0 / 60.0, false);
        assert!(slide.x >= 0.0, "x must not overshoot past 0");
        assert!(slide.x <= prev_x + 1e-5, "x must decay monotonically");
        if settled {
            break;
        }
    }
    assert!(settled);
    assert_eq!(slide.x, 0.0);

    slide.add_delta(-24.0);
    assert!(slide.step(1.0 / 60.0, true));
    assert_eq!(slide.x, 0.0);

    // Background-sync slide spring uses a faster omega (~170ms visual settle) and catches up
    // on 30Hz frames instead of slowing down via a 1/60s dt cap.
    let mut sync_slide = ToolbarSlideOffset::default();
    sync_slide.add_sync_delta(38.0);
    let mut sync_frames = 0usize;
    let mut sync_settled = false;
    for _ in 0..40 {
        sync_frames += 1;
        let prev_x = sync_slide.x;
        sync_settled = sync_slide.step(1.0 / 60.0, false);
        assert!(sync_slide.x >= 0.0, "sync x must not overshoot past 0");
        assert!(
            sync_slide.x <= prev_x + 1e-5,
            "sync x must decay monotonically"
        );
        if sync_settled {
            break;
        }
    }
    assert!(sync_settled);
    assert!(
        sync_frames <= 16,
        "sync slide should settle within ~270ms at 60Hz, took {sync_frames} frames"
    );

    let mut slow_frame_a = ToolbarSlideOffset::default();
    slow_frame_a.add_sync_delta(38.0);
    slow_frame_a.step(1.0 / 30.0, false);
    let mut slow_frame_b = ToolbarSlideOffset::default();
    slow_frame_b.add_sync_delta(38.0);
    slow_frame_b.step(1.0 / 60.0, false);
    slow_frame_b.step(1.0 / 60.0, false);
    assert!(
        (slow_frame_a.x - slow_frame_b.x).abs() < 1e-3,
        "a 1/30s frame should advance the same distance as two 1/60s frames"
    );

    // Cross-fade ghost fades smoothly 1.0 -> 0.0, incoming item fades 0.0 -> 1.0.
    let t0 = std::time::Instant::now();
    let ghost = super::super::ToolbarFadeGhost::new(ToolbarItem::Menu, 10.0, 4.0, 30.0, 30.0, t0);
    assert!((ghost.opacity(t0, false) - 1.0).abs() < 1e-4);
    assert!((super::super::toolbar_crossfade_progress(t0, t0, false) - 0.0).abs() < 1e-4);
    let mid = t0 + super::super::TOOLBAR_CROSSFADE_DURATION / 2;
    assert!(ghost.opacity(mid, false) > 0.0 && ghost.opacity(mid, false) < 1.0);
    assert!(super::super::toolbar_crossfade_progress(t0, mid, false) > 0.0);
    let end = t0 + super::super::TOOLBAR_CROSSFADE_DURATION;
    assert_eq!(ghost.opacity(end, false), 0.0);
    assert!(ghost.is_finished(end, false));
    assert_eq!(
        super::super::toolbar_crossfade_progress(t0, end, false),
        1.0
    );
    assert_eq!(ghost.opacity(t0, true), 0.0);
    assert_eq!(super::super::toolbar_crossfade_progress(t0, t0, true), 1.0);
}

#[test]
fn detects_single_moved_toolbar_item_for_same_panel_crossfade() {
    use super::super::{ToolbarItemKey, detect_single_moved_toolbar_item};
    use vetra_core::ToolbarItem;

    let k = |item: ToolbarItem| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    let back = k(ToolbarItem::Back);
    let fwd = k(ToolbarItem::Forward);
    let reload = k(ToolbarItem::Reload);
    let menu = k(ToolbarItem::Menu);
    let addr = k(ToolbarItem::AddressBar);

    // Single button jumped across 2+ items -> uniquely detected.
    assert_eq!(
        detect_single_moved_toolbar_item(
            &[back, reload, fwd, menu, addr],
            &[back, menu, reload, fwd, addr],
        ),
        Some(menu)
    );
    // Unchanged -> None.
    assert_eq!(
        detect_single_moved_toolbar_item(&[back, reload, fwd], &[back, reload, fwd]),
        None
    );
    // Adjacent 2-item swap is ambiguous -> None (both slide smoothly).
    assert_eq!(
        detect_single_moved_toolbar_item(&[back, reload, fwd], &[reload, back, fwd]),
        None
    );
    // Flex container moved across panel -> None (never cross-fades address bar / tab strip).
    assert_eq!(
        detect_single_moved_toolbar_item(&[addr, back, reload, fwd], &[back, reload, fwd, addr]),
        None
    );
    // Different lengths (cross-panel add/remove) -> None.
    assert_eq!(
        detect_single_moved_toolbar_item(&[back, reload, menu], &[back, reload]),
        None
    );
}

#[test]
fn shared_strip_crossfade_and_tab_transfer_sync_deltas() {
    use super::super::{
        CrossfadeGhost, TOOLBAR_CROSSFADE_DURATION, compute_tab_strip_sync_deltas,
        detect_single_moved_strip_item,
    };
    use vetra_core::TabId;

    let (t1, t2, t3, t4) = (TabId(1), TabId(2), TabId(3), TabId(4));

    // Adjacent 1-slot Move Left / Move Right -> None (both neighbors slide smoothly).
    assert_eq!(
        detect_single_moved_strip_item(&[t1, t2, t3], &[t2, t1, t3], |_| true),
        None
    );
    // Multi-slot jump (Move to beginning / Move to end across 2+ tabs) -> uniquely detected.
    assert_eq!(
        detect_single_moved_strip_item(&[t1, t2, t3, t4], &[t4, t1, t2, t3], |_| true),
        Some(t4)
    );
    assert_eq!(
        detect_single_moved_strip_item(&[t1, t2, t3, t4], &[t2, t3, t4, t1], |_| true),
        Some(t1)
    );

    // Interrupted half-faded-in item starts fading out from its current opacity instead of flashing to 1.0.
    let now = std::time::Instant::now();
    let ghost = CrossfadeGhost::new("tab-ghost", 12.0, 2.0, 180.0, 30.0, now)
        .with_initial_opacity(0.45)
        .with_clip_x(Some((0.0, 400.0)));
    assert!((ghost.opacity(now, false) - 0.45).abs() < 1e-4);
    assert_eq!(ghost.clip_x, Some((0.0, 400.0)));
    let mid = now + TOOLBAR_CROSSFADE_DURATION / 2;
    assert!(ghost.opacity(mid, false) > 0.0 && ghost.opacity(mid, false) < 0.45);
    let end = now + TOOLBAR_CROSSFADE_DURATION;
    assert_eq!(ghost.opacity(end, false), 0.0);
    assert!(ghost.is_finished(end, false));

    // 1) Adjacent swap: both tabs get opposite slide deltas, strip width unchanged.
    let old_3 = vec![(t1, 0.0, 200.0), (t2, 206.0, 200.0), (t3, 412.0, 200.0)];
    let new_swap = vec![(t2, 0.0, 200.0), (t1, 206.0, 200.0), (t3, 412.0, 200.0)];
    let (deltas, vp_delta) = compute_tab_strip_sync_deltas(&old_3, 612.0, &new_swap, 612.0, None);
    assert_eq!(deltas, vec![(t2, 206.0), (t1, -206.0)]);
    assert_eq!(vp_delta, 0.0);

    // 2) Multi-slot jump (t4 -> beginning): t4 cross-fades (skipped in slide), t1..t3 slide right 1 slot.
    let old_4 = vec![
        (t1, 0.0, 200.0),
        (t2, 206.0, 200.0),
        (t3, 412.0, 200.0),
        (t4, 618.0, 200.0),
    ];
    let new_jump = vec![
        (t4, 0.0, 200.0),
        (t1, 206.0, 200.0),
        (t2, 412.0, 200.0),
        (t3, 618.0, 200.0),
    ];
    let (deltas, vp_delta) =
        compute_tab_strip_sync_deltas(&old_4, 824.0, &new_jump, 824.0, Some(t4));
    assert_eq!(deltas, vec![(t1, -206.0), (t2, -206.0), (t3, -206.0)]);
    assert_eq!(vp_delta, 0.0);

    // 3) Cross-window detach of middle tab t2 from roomy strip: t3 slides left +206, strip shrinks +206 (gliding `+` left).
    let new_after_detach = vec![(t1, 0.0, 200.0), (t3, 206.0, 200.0)];
    let (deltas, vp_delta) =
        compute_tab_strip_sync_deltas(&old_3, 612.0, &new_after_detach, 406.0, None);
    assert_eq!(deltas, vec![(t3, 206.0)]);
    assert_eq!(vp_delta, 206.0);

    // 4) Cross-window arrival of t3 into target window [t1, t2] -> [t1, t2, t3]: t3 fades in (skipped), `+` glides right (-206).
    let (deltas, vp_delta) = compute_tab_strip_sync_deltas(
        &new_after_detach[..1],
        200.0,
        &new_after_detach,
        406.0,
        Some(t3),
    );
    assert_eq!(deltas, []);
    assert_eq!(vp_delta, -206.0);
}

#[test]
fn toolbar_sync_slide_deltas_only_animates_same_panel_reorders() {
    use super::super::{ToolbarItemKey, compute_toolbar_sync_slide_deltas};
    use vetra_core::ToolbarItem;

    let key = |item| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    let k_back = key(ToolbarItem::Back);
    let k_fwd = key(ToolbarItem::Forward);
    let k_reload = key(ToolbarItem::Reload);
    let k_menu = key(ToolbarItem::Menu);
    let k_addr = key(ToolbarItem::AddressBar);
    let k_strip = key(ToolbarItem::TabStrip);
    let k_spacer = key(ToolbarItem::Spacer);
    let old_keys = vec![k_back, k_fwd, k_reload];
    let old_bounds = vec![
        (k_back, 8.0, 32.0),
        (k_fwd, 46.0, 32.0),
        (k_reload, 84.0, 32.0),
    ];

    assert_eq!(
        compute_toolbar_sync_slide_deltas(&old_keys, &old_bounds, &old_keys, &[], 6.0),
        []
    );
    let reordered = vec![k_fwd, k_back, k_reload];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(&old_keys, &old_bounds, &reordered, &[], 6.0),
        vec![(k_fwd, 38.0), (k_back, -38.0)]
    );

    let url_bounds = vec![
        (k_reload, 8.0, 32.0),
        (k_menu, 46.0, 32.0),
        (k_addr, 84.0, 600.0),
    ];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &[k_reload, k_menu, k_addr],
            &url_bounds,
            &[k_reload, k_addr],
            &[],
            6.0
        ),
        vec![(k_addr, 38.0)]
    );
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &[k_strip],
            &[(k_strip, 8.0, 700.0)],
            &[k_menu, k_strip],
            &[(k_menu, 32.0)],
            6.0
        ),
        vec![(k_strip, -38.0)]
    );

    let url_right_bounds = vec![
        (k_reload, 8.0, 32.0),
        (k_addr, 46.0, 614.0),
        (k_menu, 666.0, 32.0),
    ];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &[k_reload, k_addr, k_menu],
            &url_right_bounds,
            &[k_reload, k_addr, k_menu, k_spacer],
            &[(k_spacer, 28.0)],
            6.0
        ),
        vec![(k_menu, 34.0)]
    );
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &[k_strip, k_menu],
            &[(k_strip, 8.0, 652.0), (k_menu, 666.0, 32.0)],
            &[k_strip],
            &[],
            6.0
        ),
        []
    );
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &[k_back, k_fwd, k_menu, k_reload],
            &[(k_menu, 8.0, 32.0), (k_reload, 46.0, 32.0)],
            &[k_back, k_fwd, k_reload, k_menu],
            &[],
            6.0
        ),
        vec![(k_reload, 38.0), (k_menu, -38.0)]
    );
}

#[test]
fn panel_seam_hit_test_matches_boundaries_without_triggering_inside_panel_body() {
    let top_rects = [(0.0, 36.0), (36.0, 72.0)];
    assert_eq!(
        collect_panel_seam_positions(PanelEdge::Top, &top_rects),
        vec![(0, 0.0), (1, 36.0), (2, 72.0)]
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 2.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Top,
            edge_slot_idx: 0,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 18.0, &[]),
        None
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 35.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Top,
            edge_slot_idx: 1,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 54.0, &[]),
        None
    );
    // Viewport-facing bottom seam of Top panels accepts pointers just inside and up to 24px below.
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 88.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Top,
            edge_slot_idx: 2,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 100.0, &[]),
        None
    );

    let bottom_rects = [(600.0, 636.0), (636.0, 672.0)];
    assert_eq!(
        collect_panel_seam_positions(PanelEdge::Bottom, &bottom_rects),
        vec![(0, 600.0), (1, 636.0), (2, 672.0)]
    );
    // Viewport-facing top seam of Bottom panels accepts pointers up to 24px above and 6px inside.
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Bottom, &bottom_rects, 584.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Bottom,
            edge_slot_idx: 0,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Bottom, &bottom_rects, 602.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Bottom,
            edge_slot_idx: 0,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Bottom, &bottom_rects, 618.0, &[]),
        None
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Bottom, &bottom_rects, 636.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Bottom,
            edge_slot_idx: 1,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Bottom, &bottom_rects, 670.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Bottom,
            edge_slot_idx: 2,
        })
    );
}

#[test]
fn panel_seam_hit_test_skips_redundant_slots_adjacent_to_empty_or_sole_item_panels() {
    let top_rects = [(0.0, 36.0), (36.0, 72.0)];
    // Dragging a sole item from top panel 0 (or hovering near an already-emptied panel 0 after
    // transferring its sole item into panel 1) must skip adjacent no-op seams (0 and 1), while
    // still allowing non-adjacent slots (e.g. slot 2 below panel 1 or bottom edge).
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 2.0, &[(PanelEdge::Top, 0)]),
        None
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 35.0, &[(PanelEdge::Top, 0)]),
        None
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 80.0, &[(PanelEdge::Top, 0)]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Top,
            edge_slot_idx: 2,
        })
    );
    assert!(!is_redundant_new_panel_slot(
        NewPanelDropSlot {
            edge: PanelEdge::Bottom,
            edge_slot_idx: 0,
        },
        &[(PanelEdge::Top, 0)],
    ));
    // Dragging the sole item from top panel 1 skips seam 1 and outer seam 2, but keeps seam 0.
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 2.0, &[(PanelEdge::Top, 1)]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Top,
            edge_slot_idx: 0,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 35.0, &[(PanelEdge::Top, 1)]),
        None
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Top, &top_rects, 74.0, &[(PanelEdge::Top, 1)]),
        None
    );
}

fn make_test_tab_drag(
    tab_id: vetra_core::TabId,
    grab_offset_x: f32,
    current_x: f32,
) -> super::super::TabDragState {
    super::super::TabDragState {
        tab_id,
        start_x: 10.0 + grab_offset_x,
        start_y: 20.0,
        grab_offset_x,
        grab_offset_y: 12.0,
        current_x,
        turn_anchor_left: 10.0,
        move_dir: 0,
        dragging: true,
        dirty: false,
        origin_host_id: None,
        origin_tab_index: 0,
    }
}

#[test]
fn tab_drag_helpers_clamp_and_autoscroll() {
    use super::super::{
        compute_tab_drag_autoscroll_delta, compute_tab_drag_visual_dx, step_tab_drag_reorder,
    };
    use crate::tab_layout::TAB_DRAG_AUTOSCROLL_EDGE_PX;
    use vetra_core::TabId;

    let (t1, t2, t3) = (TabId(1), TabId(2), TabId(3));
    let (vp_left, vp_right) = (10.0, 322.0);
    let initial_bounds = vec![(t1, 10.0, 100.0), (t2, 116.0, 100.0), (t3, 222.0, 100.0)];

    let mut clamp_drag = make_test_tab_drag(t1, 40.0, -50.0);
    assert!(
        (compute_tab_drag_visual_dx(clamp_drag, 10.0, 100.0, vp_left, vp_right) - 0.0).abs() < 1e-4
    );
    clamp_drag.current_x = 500.0;
    let clamped_dx = compute_tab_drag_visual_dx(clamp_drag, 10.0, 100.0, vp_left, vp_right);
    assert!((clamped_dx - 212.0).abs() < 1e-4);
    assert_eq!(
        step_tab_drag_reorder(
            &mut clamp_drag,
            &[t1, t2, t3],
            &initial_bounds,
            vp_left,
            vp_right
        ),
        Some(2),
        "clamped drag must still reach the last slot cleanly"
    );

    assert_eq!(
        compute_tab_drag_autoscroll_delta(150.0, vp_left, vp_right),
        0.0
    );
    assert!(
        compute_tab_drag_autoscroll_delta(
            vp_left + TAB_DRAG_AUTOSCROLL_EDGE_PX * 0.5,
            vp_left,
            vp_right
        ) < 0.0
    );
    assert!(
        compute_tab_drag_autoscroll_delta(
            vp_right - TAB_DRAG_AUTOSCROLL_EDGE_PX * 0.5,
            vp_left,
            vp_right
        ) > 0.0
    );
}

#[test]
fn tab_drag_reorder_round_trip_and_pullback_respect_anti_tremor() {
    use super::super::{predict_tab_slot_lefts, step_tab_drag_reorder};
    use vetra_core::TabId;

    let (t1, t2, t3) = (TabId(1), TabId(2), TabId(3));
    let (vp_left, vp_right) = (10.0, 322.0);
    let initial_bounds = vec![(t1, 10.0, 100.0), (t2, 116.0, 100.0), (t3, 222.0, 100.0)];

    for grab_offset in [8.0_f32, 45.0, 92.0] {
        let mut order = vec![t1, t2, t3];
        let mut bounds = initial_bounds.clone();
        let mut drag = make_test_tab_drag(t1, grab_offset, 10.0 + grab_offset);

        drag.current_x = 50.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None
        );
        drag.current_x = 52.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(1)
        );
        order = vec![t2, t1, t3];
        bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);

        drag.current_x = 48.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None
        );
        drag.current_x = 116.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None
        );
        drag.current_x = 76.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None
        );
        drag.current_x = 74.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(0)
        );
        order = vec![t1, t2, t3];
        bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);
        drag.current_x = 78.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None
        );
    }

    let mut order = vec![t1, t2, t3];
    let mut bounds = initial_bounds;
    let mut drag = make_test_tab_drag(t1, 40.0, 92.0);
    assert_eq!(
        step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
        Some(1)
    );
    order = vec![t2, t1, t3];
    bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);
    drag.current_x = 85.0;
    assert_eq!(
        step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
        Some(0)
    );
}

#[test]
fn tab_drag_detach_dock_helpers_hysteresis_and_insert_index() {
    use super::super::{
        compute_detached_tab_grab_x, compute_tab_dock_insert_index, exceeds_tab_drag_threshold,
        is_point_in_tab_strip_dock_zone, should_detach_tab_from_strip,
    };
    use crate::tab_layout::{TAB_DETACH_THRESHOLD_DOWN_PX, TAB_DETACH_THRESHOLD_UP_PX};
    use vetra_core::TabId;

    // Threshold triggers on pure vertical pull too (not only horizontal).
    assert!(!exceeds_tab_drag_threshold(100.0, 20.0, 102.0, 22.0));
    assert!(exceeds_tab_drag_threshold(100.0, 20.0, 100.0, 25.0));
    assert!(exceeds_tab_drag_threshold(100.0, 20.0, 105.0, 20.0));

    // Detach threshold & dock-zone hysteresis (no bounce-back immediately after detaching).
    let (bar_left, bar_top, bar_right, bar_bottom) = (10.0, 4.0, 800.0, 38.0);
    assert!(!should_detach_tab_from_strip(20.0, bar_top, bar_bottom));
    assert!(!should_detach_tab_from_strip(
        bar_bottom + TAB_DETACH_THRESHOLD_DOWN_PX - 1.0,
        bar_top,
        bar_bottom
    ));
    let just_detached_down = bar_bottom + TAB_DETACH_THRESHOLD_DOWN_PX + 1.0;
    assert!(should_detach_tab_from_strip(
        just_detached_down,
        bar_top,
        bar_bottom
    ));
    assert!(
        !is_point_in_tab_strip_dock_zone(
            200.0,
            just_detached_down,
            bar_left,
            bar_top,
            bar_right,
            bar_bottom
        ),
        "just-detached cursor below strip must not immediately re-enter dock zone"
    );

    let just_detached_up = bar_top - TAB_DETACH_THRESHOLD_UP_PX - 1.0;
    assert!(should_detach_tab_from_strip(
        just_detached_up,
        bar_top,
        bar_bottom
    ));
    assert!(
        !is_point_in_tab_strip_dock_zone(
            200.0,
            just_detached_up,
            bar_left,
            bar_top,
            bar_right,
            bar_bottom
        ),
        "just-detached cursor above strip must not immediately re-enter dock zone"
    );

    // Dock zone accepts cursor inside the strip and within comfortable magnetic margin.
    assert!(is_point_in_tab_strip_dock_zone(
        200.0, 20.0, bar_left, bar_top, bar_right, bar_bottom
    ));
    assert!(is_point_in_tab_strip_dock_zone(
        200.0,
        bar_bottom + 10.0,
        bar_left,
        bar_top,
        bar_right,
        bar_bottom
    ));
    assert!(!is_point_in_tab_strip_dock_zone(
        bar_right + 40.0,
        20.0,
        bar_left,
        bar_top,
        bar_right,
        bar_bottom
    ));

    // Dock insert index by tab midpoints.
    let bounds = vec![
        (TabId(1), 10.0, 100.0),  // mid = 60
        (TabId(2), 116.0, 100.0), // mid = 166
        (TabId(3), 222.0, 100.0), // mid = 272
    ];
    assert_eq!(compute_tab_dock_insert_index(20.0, &[]), 0);
    assert_eq!(compute_tab_dock_insert_index(50.0, &bounds), 0);
    assert_eq!(compute_tab_dock_insert_index(70.0, &bounds), 1);
    assert_eq!(compute_tab_dock_insert_index(170.0, &bounds), 2);
    assert_eq!(compute_tab_dock_insert_index(300.0, &bounds), 3);

    // Proportional grab offset when tearing a squeezed tab into a full-width detached tab.
    let grab_mid = compute_detached_tab_grab_x(30.0, 60.0, 220.0);
    assert!((grab_mid - 110.0).abs() < 1e-3);
    let grab_left_clamped = compute_detached_tab_grab_x(0.0, 60.0, 220.0);
    assert!((12.0..40.0).contains(&grab_left_clamped));
    let grab_right_clamped = compute_detached_tab_grab_x(60.0, 60.0, 220.0);
    assert!(grab_right_clamped <= 208.0 && grab_right_clamped > 180.0);
}

#[test]
fn detached_drag_hover_raise_dwell_and_reset() {
    use super::super::DetachedDragHoverRaise;
    use crate::tab_layout::TAB_DRAG_HOVER_RAISE_DELAY;

    let mut state = DetachedDragHoverRaise::default();
    let t0 = Instant::now();

    // Hovering over nothing never triggers.
    assert_eq!(state.update(None, t0), None);
    assert!(!state.is_pending());

    // Entering target window A starts dwell timer without raising immediately.
    assert_eq!(state.update(Some(101), t0), None);
    assert!(state.is_pending());
    assert_eq!(state.target_hwnd(), Some(101));

    // Still inside dwell window: no raise yet.
    assert_eq!(
        state.update(Some(101), t0 + Duration::from_millis(200)),
        None
    );
    assert!(state.is_pending());

    // Once dwell threshold is reached, raises exactly once.
    assert_eq!(
        state.update(Some(101), t0 + TAB_DRAG_HOVER_RAISE_DELAY),
        Some(101)
    );
    assert!(!state.is_pending());

    // Continuing to hover over the same window does not re-raise.
    assert_eq!(
        state.update(
            Some(101),
            t0 + TAB_DRAG_HOVER_RAISE_DELAY + Duration::from_millis(500)
        ),
        None
    );

    // Leaving before dwell completes cancels raise cleanly.
    let t1 = t0 + Duration::from_secs(2);
    assert_eq!(state.update(Some(202), t1), None);
    assert_eq!(state.update(None, t1 + Duration::from_millis(150)), None);
    assert!(!state.is_pending());
    assert_eq!(
        state.update(Some(202), t1 + TAB_DRAG_HOVER_RAISE_DELAY),
        None,
        "re-entering after leaving must restart the dwell timer"
    );
    assert_eq!(
        state.update(
            Some(202),
            t1 + TAB_DRAG_HOVER_RAISE_DELAY + TAB_DRAG_HOVER_RAISE_DELAY
        ),
        Some(202)
    );
}

#[test]
fn compute_toolbar_insert_index_finds_slot_across_panel_bounds() {
    use super::super::{ToolbarItemKey, compute_toolbar_insert_index_by_key};
    use vetra_core::ToolbarItem;

    let k = |item| ToolbarItemKey {
        item,
        occurrence: 0,
    };
    let items = vec![
        k(ToolbarItem::Back),
        k(ToolbarItem::TabStrip),
        k(ToolbarItem::Menu),
    ];
    let bounds = vec![
        (k(ToolbarItem::Back), 8.0, 32.0),
        (k(ToolbarItem::TabStrip), 46.0, 400.0),
        (k(ToolbarItem::Menu), 452.0, 32.0),
    ];

    assert_eq!(
        compute_toolbar_insert_index_by_key(&items, 10.0, &bounds),
        0
    );
    assert_eq!(
        compute_toolbar_insert_index_by_key(&items, 100.0, &bounds),
        1
    );
    assert_eq!(
        compute_toolbar_insert_index_by_key(&items, 460.0, &bounds),
        2
    );
    assert_eq!(
        compute_toolbar_insert_index_by_key(&items, 600.0, &bounds),
        3
    );
}

#[test]
fn toolbar_resting_x_recovers_actual_slot_after_cross_panel_move() {
    use super::super::resolve_toolbar_item_resting_x;

    let applied_offset_x = 196.0;
    let actual_slot_left = 612.0;
    let painted_x = actual_slot_left + applied_offset_x;

    let recovered_slot_left = resolve_toolbar_item_resting_x(painted_x, applied_offset_x);
    assert!((recovered_slot_left - actual_slot_left).abs() < 1e-4);
}

#[test]
fn palette_lists_repeatable_and_removed_items_with_unique_spacer_keys() {
    use super::super::{ToolbarItemKey, available_palette_items};
    use crate::toolbar_drag::build_panel_item_keys;
    use vetra_core::{ChromePanelConfig, PanelEdge, ToolbarItem};

    let panels = vec![
        ChromePanelConfig {
            id: "tab-bar".to_string(),
            edge: PanelEdge::Top,
            auto_hide: false,
            items: vec![ToolbarItem::TabStrip, ToolbarItem::Spacer],
            width_px: None,
            full_height: false,
        },
        ChromePanelConfig {
            id: "url-bar".to_string(),
            edge: PanelEdge::Top,
            auto_hide: false,
            items: vec![
                ToolbarItem::AddressBar,
                ToolbarItem::Spacer,
                ToolbarItem::Spacer,
                ToolbarItem::Separator,
            ],
            width_px: None,
            full_height: false,
        },
    ];

    let palette_frameless = available_palette_items(&panels, true);
    assert!(palette_frameless.contains(&ToolbarItem::Spacer));
    assert!(palette_frameless.contains(&ToolbarItem::FlexibleSpacer));
    assert!(palette_frameless.contains(&ToolbarItem::Separator));
    assert!(palette_frameless.contains(&ToolbarItem::WindowControls));
    assert!(palette_frameless.contains(&ToolbarItem::Back));
    assert!(palette_frameless.contains(&ToolbarItem::Forward));
    assert!(palette_frameless.contains(&ToolbarItem::Reload));
    assert!(palette_frameless.contains(&ToolbarItem::Menu));
    assert!(!palette_frameless.contains(&ToolbarItem::TabStrip));
    assert!(!palette_frameless.contains(&ToolbarItem::AddressBar));

    let palette_system_frame = available_palette_items(&panels, false);
    assert!(!palette_system_frame.contains(&ToolbarItem::WindowControls));

    let url_keys = build_panel_item_keys(&panels[1].items);
    assert_eq!(
        url_keys,
        vec![
            ToolbarItemKey {
                item: ToolbarItem::AddressBar,
                occurrence: 0,
            },
            ToolbarItemKey {
                item: ToolbarItem::Spacer,
                occurrence: 0,
            },
            ToolbarItemKey {
                item: ToolbarItem::Spacer,
                occurrence: 1,
            },
            ToolbarItemKey {
                item: ToolbarItem::Separator,
                occurrence: 0,
            },
        ]
    );
}

#[test]
fn window_controls_rect_excludes_clicks_from_empty_area_drag() {
    use super::super::WINDOW_CONTROLS_TOTAL_WIDTH_PX;
    use crate::platform::window_controls_rect_contains_point;
    use vetra_core::WindowControlsSide;

    let vp_w = 1000.0;
    let ch = 36.0;
    let right_left = vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX;
    assert!(window_controls_rect_contains_point(
        right_left,
        0.0,
        vp_w,
        ch,
        WindowControlsSide::Right
    ));
    assert!(window_controls_rect_contains_point(
        vp_w - 1.0,
        ch - 1.0,
        vp_w,
        ch,
        WindowControlsSide::Right
    ));
    assert!(!window_controls_rect_contains_point(
        right_left - 1.0,
        10.0,
        vp_w,
        ch,
        WindowControlsSide::Right
    ));
    assert!(!window_controls_rect_contains_point(
        right_left + 10.0,
        ch,
        vp_w,
        ch,
        WindowControlsSide::Right
    ));

    assert!(window_controls_rect_contains_point(
        0.0,
        0.0,
        vp_w,
        ch,
        WindowControlsSide::Left
    ));
    assert!(window_controls_rect_contains_point(
        WINDOW_CONTROLS_TOTAL_WIDTH_PX - 1.0,
        ch - 1.0,
        vp_w,
        ch,
        WindowControlsSide::Left
    ));
    assert!(!window_controls_rect_contains_point(
        WINDOW_CONTROLS_TOTAL_WIDTH_PX,
        10.0,
        vp_w,
        ch,
        WindowControlsSide::Left
    ));
}

#[test]
fn window_control_pills_fit_hitbox_slots_with_equal_gaps_and_outer_margin() {
    use super::super::WINDOW_CONTROL_BTN_WIDTH_PX;
    use super::super::render_chrome::{WINDOW_CONTROL_PILL_WIDTH_PX, window_control_pill_margins};

    let (ml0, mr0) = window_control_pill_margins(0);
    let (ml1, mr1) = window_control_pill_margins(1);
    let (ml2, mr2) = window_control_pill_margins(2);

    assert_eq!(
        ml0 + WINDOW_CONTROL_PILL_WIDTH_PX + mr0,
        WINDOW_CONTROL_BTN_WIDTH_PX
    );
    assert_eq!(
        ml1 + WINDOW_CONTROL_PILL_WIDTH_PX + mr1,
        WINDOW_CONTROL_BTN_WIDTH_PX
    );
    assert_eq!(
        ml2 + WINDOW_CONTROL_PILL_WIDTH_PX + mr2,
        WINDOW_CONTROL_BTN_WIDTH_PX
    );

    // Adjacent inter-pill gaps are equal and outer edge margins are symmetric.
    assert_eq!(mr0 + ml1, mr1 + ml2);
    assert_eq!(ml0, mr2);
}

#[test]
fn panel_drag_and_double_click_zoom_apply_only_to_titlebar_panels() {
    use super::super::render_chrome::panel_allows_window_drag_and_zoom;
    use vetra_core::PanelEdge;

    // Topmost visible horizontal bar (e.g. tab bar or URL bar when tabs moved to sidebar) allows it.
    assert!(panel_allows_window_drag_and_zoom(
        PanelEdge::Top,
        true,
        false
    ));
    assert!(panel_allows_window_drag_and_zoom(
        PanelEdge::Top,
        true,
        true
    ));
    // Secondary top bars (such as Bookmarks Bar or URL bar below Tab Bar) do not maximize on double-click.
    assert!(!panel_allows_window_drag_and_zoom(
        PanelEdge::Top,
        false,
        false
    ));
    // Unless the user explicitly moved WindowControls onto that horizontal bar.
    assert!(panel_allows_window_drag_and_zoom(
        PanelEdge::Top,
        false,
        true
    ));
    assert!(panel_allows_window_drag_and_zoom(
        PanelEdge::Bottom,
        false,
        true
    ));
    // Regular bottom and side panels never maximize on double-click.
    assert!(!panel_allows_window_drag_and_zoom(
        PanelEdge::Bottom,
        false,
        false
    ));
    assert!(!panel_allows_window_drag_and_zoom(
        PanelEdge::Left,
        false,
        false
    ));
    assert!(!panel_allows_window_drag_and_zoom(
        PanelEdge::Left,
        false,
        true
    ));
    assert!(!panel_allows_window_drag_and_zoom(
        PanelEdge::Right,
        false,
        false
    ));
}

#[cfg(target_os = "windows")]
#[test]
fn window_controls_hit_test_is_per_hwnd_and_respects_measured_max_button_bounds() {
    use crate::platform::{
        hit_test_window_controls_from_client_rect, update_window_controls_hit_rect,
    };

    let hwnd_a = 0xDEAD_BEEF_usize;
    let hwnd_b = 0xFEED_FACE_usize;

    // Window A has WindowControls inset by 8px CSS padding-right on a 1000px client width:
    // min=[854..900), max=[900..946), close=[946..992), extended to right edge (i32::MAX).
    update_window_controls_hit_rect(
        hwnd_a,
        true,
        40.0,
        46.0,
        false,
        Some((854, i32::MAX, 900, 946)),
    );
    // Window B disables native hit-rect (e.g. entering Customize mode or having a full-height right panel).
    update_window_controls_hit_rect(hwnd_b, false, 0.0, 0.0, false, None);

    // Window B's update must not wipe Window A's hit-rect.
    assert_eq!(
        hit_test_window_controls_from_client_rect(hwnd_a, 870, 20, 1000),
        Some(1)
    );
    assert_eq!(
        hit_test_window_controls_from_client_rect(hwnd_a, 902, 20, 1000),
        Some(9)
    );
    assert_eq!(
        hit_test_window_controls_from_client_rect(hwnd_a, 945, 20, 1000),
        Some(9)
    );
    assert_eq!(
        hit_test_window_controls_from_client_rect(hwnd_a, 960, 20, 1000),
        Some(1)
    );
    assert_eq!(
        hit_test_window_controls_from_client_rect(hwnd_a, 998, 20, 1000),
        Some(1)
    );
    assert_eq!(
        hit_test_window_controls_from_client_rect(hwnd_a, 850, 20, 1000),
        None
    );
    assert_eq!(
        hit_test_window_controls_from_client_rect(hwnd_b, 920, 20, 1000),
        None
    );

    // Clean up test entries.
    update_window_controls_hit_rect(hwnd_a, false, 0.0, 0.0, false, None);
    update_window_controls_hit_rect(hwnd_b, false, 0.0, 0.0, false, None);
}

#[gpui::test]
fn separator_line_has_uniform_horizontal_and_vertical_gaps_between_toolbar_controls(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::render_chrome::{build_separator_box, compute_separator_device_metrics};
    use super::super::{NAV_CONTROL_INNER_HEIGHT_PX, gpui_round_to_device_px};

    struct SeparatorRowTestView;
    impl gpui::Render for SeparatorRowTestView {
        fn render(
            &mut self,
            window: &mut gpui::Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            let ctrl_h = NAV_CONTROL_INNER_HEIGHT_PX + 10.0;
            let gap = 6.0;
            div()
                .w_full()
                .p(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .child(
                    div()
                        .id("test-prev-btn")
                        .debug_selector(|| "test-prev-btn".to_string())
                        .w(px(32.0))
                        .h(px(ctrl_h))
                        .flex_shrink_0(),
                )
                .child(div().flex_shrink_0().pl(px(gap)).child(build_separator_box(
                    0,
                    window.scale_factor(),
                    gpui::white(),
                )))
                .child(
                    div().flex_1().min_w_0().pl(px(gap)).child(
                        div()
                            .id("test-next-input")
                            .debug_selector(|| "test-next-input".to_string())
                            .w_full()
                            .h(px(ctrl_h)),
                    ),
                )
        }
    }

    let (_view, cx) = cx.add_window_view(|_win, _cx| SeparatorRowTestView);
    cx.simulate_resize(size(px(400.0), px(56.0)));
    cx.run_until_parked();

    let b_prev = cx
        .debug_bounds("test-prev-btn")
        .expect("prev button bounds");
    let b_line = cx
        .debug_bounds("nav-separator-line-0")
        .expect("separator line bounds");
    let b_next = cx
        .debug_bounds("test-next-input")
        .expect("next input bounds");

    let left_gap = f32::from(b_line.origin.x - b_prev.right());
    let right_gap = f32::from(b_next.origin.x - b_line.right());
    assert!(
        (left_gap - right_gap).abs() < 0.01,
        "expected equal horizontal spacing around separator line, got left={left_gap} vs right={right_gap}"
    );

    let top_inset = f32::from(b_line.origin.y - b_prev.origin.y);
    let bottom_inset = f32::from(b_prev.bottom() - b_line.bottom());
    assert!(
        (top_inset - bottom_inset).abs() < 0.01,
        "expected equal vertical insets around separator line, got top={top_inset} vs bottom={bottom_inset}"
    );

    // Also verify exact integer device-pixel symmetry across all common Windows/macOS DPI scales,
    // including 100% (1.0) and 125% (1.25) where an even 10px box around an odd 1px line previously
    // produced asymmetric 10px vs 11px spacing.
    for sf in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5] {
        let m = compute_separator_device_metrics(NAV_CONTROL_INNER_HEIGHT_PX + 10.0, sf);
        let right_pad_dev = m.box_width - m.horizontal_pad - m.line_width;
        let bottom_pad_dev = m.box_height - m.vertical_pad - m.line_height;
        assert_eq!(
            m.horizontal_pad, right_pad_dev,
            "asymmetric horizontal separator device padding at scale {sf}"
        );
        assert_eq!(
            m.vertical_pad, bottom_pad_dev,
            "asymmetric vertical separator device padding at scale {sf}"
        );
        let gap_dev = vetra_core::num::f32_to_i32(gpui_round_to_device_px(6.0, sf));
        assert_eq!(
            gap_dev + m.horizontal_pad,
            right_pad_dev + gap_dev,
            "unequal neighbor device-pixel distances around separator at scale {sf}"
        );
    }
}

#[test]
fn palette_drag_retains_dragged_unique_item_until_drop_preventing_mid_drag_row_jumps() {
    use super::super::available_palette_items_with_active_drag;
    use vetra_core::{ChromePanelConfig, PanelEdge};

    // Start with 6 items in the palette (2 rows: History, Downloads, Menu, Separator, Spacer, FlexibleSpacer).
    let mut panels = vec![ChromePanelConfig {
        id: "url-bar".to_string(),
        edge: PanelEdge::Top,
        auto_hide: false,
        items: vec![
            ToolbarItem::TabStrip,
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Reload,
            ToolbarItem::AddressBar,
            ToolbarItem::WindowControls,
        ],
        width_px: None,
        full_height: false,
    }];
    let before = available_palette_items_with_active_drag(&panels, true, None);
    assert_eq!(before.len(), 7);

    // Mid-drag: user drags `Menu` onto `#url-bar` (`placed = Some`), temporarily inserting `Menu`
    // into `panels[0].items` for live toolbar preview. Palette item list MUST remain 7 items
    // (keeping `Menu` in its slot) so the palette window does not shift mid-drag.
    panels[0].items.push(ToolbarItem::Menu);
    let during_drag =
        available_palette_items_with_active_drag(&panels, true, Some(ToolbarItem::Menu));
    assert_eq!(during_drag, before);

    // Once mouse button is released (`active_palette_drag_item = None`), `Menu` leaves the palette.
    let after_drop = available_palette_items_with_active_drag(&panels, true, None);
    assert_eq!(after_drop.len(), 6);
    assert!(!after_drop.contains(&ToolbarItem::Menu));
}

#[test]
fn customize_palette_anchor_clamps_inside_narrow_resized_viewport() {
    use crate::dialogs::{
        CUSTOMIZE_TOOLBAR_PALETTE_WIDTH, MenuButtonIconConfig, compute_customize_palette_height,
    };

    let parent_bounds = bounds(point(px(175.0), px(80.0)), size(px(360.0), px(280.0)));
    let parent_vp = size(px(360.0), px(280.0));
    let bar_h = compute_customize_palette_height(5, MenuButtonIconConfig::default());
    let anchor = VetraWindow::compute_customize_bar_anchor(
        0,
        parent_bounds,
        parent_vp,
        1.0,
        76.0,
        None,
        CUSTOMIZE_TOOLBAR_PALETTE_WIDTH.min((360.0 - 16.0_f32).max(220.0)),
        bar_h,
    );
    let rendered_w = vetra_core::num::i32_to_f32(anchor.anchor.2);
    let rendered_h = vetra_core::num::i32_to_f32(anchor.anchor.3);
    assert!(
        anchor.local_origin.0 >= 8.0 && anchor.local_origin.0 + rendered_w <= 360.0 - 8.0 + 0.5,
        "palette horizontally overflowed narrow viewport: x={}, w={rendered_w}",
        anchor.local_origin.0
    );
    assert!(
        anchor.local_origin.1 >= 76.0 + 8.0
            && anchor.local_origin.1 + rendered_h <= 280.0 - 8.0 + 0.5,
        "palette vertically overflowed short viewport: y={}, h={rendered_h}",
        anchor.local_origin.1
    );
}

#[test]
fn toolbar_drag_drop_target_treats_scrim_outside_panels_and_seams_as_remove_zone() {
    use super::super::{
        NewPanelDropSlot, ToolbarDragDropTarget, ToolbarDragState, resolve_toolbar_drag_drop_target,
    };
    use vetra_core::ToolbarItem;

    let slot = NewPanelDropSlot {
        edge: PanelEdge::Bottom,
        edge_slot_idx: 0,
    };

    // Palette takes priority over scrim, seams, and panels.
    assert_eq!(
        resolve_toolbar_drag_drop_target(true, Some(slot), true, true),
        ToolbarDragDropTarget::Palette
    );
    assert_eq!(
        resolve_toolbar_drag_drop_target(true, None, false, false),
        ToolbarDragDropTarget::Palette
    );

    // New-panel seam / empty-edge hint inside the scrim bounds creates a panel instead of removing.
    assert_eq!(
        resolve_toolbar_drag_drop_target(false, Some(slot), true, false),
        ToolbarDragDropTarget::NewPanelSlot(slot)
    );

    // Dimmed background outside panels and new-panel drop slots removes the item.
    assert_eq!(
        resolve_toolbar_drag_drop_target(false, None, true, false),
        ToolbarDragDropTarget::Scrim
    );

    // Staying inside an existing panel's hysteresis band keeps reordering/transferring active.
    assert_eq!(
        resolve_toolbar_drag_drop_target(false, None, true, true),
        ToolbarDragDropTarget::PanelsOrOutside
    );

    // Moving completely outside the window (not over palette, seam, or scrim) does not remove.
    assert_eq!(
        resolve_toolbar_drag_drop_target(false, None, false, false),
        ToolbarDragDropTarget::PanelsOrOutside
    );

    let make_drag = |over_palette: bool, over_scrim: bool| ToolbarDragState {
        panel: 0,
        index: 0,
        item: ToolbarItem::Reload,
        start_screen_x: 0,
        start_screen_y: 0,
        dragging: true,
        suppress_click_popover: false,
        current_x: 0.0,
        dirty: false,
        over_palette,
        over_scrim,
        hovered_new_panel_slot: None,
    };
    assert!(!make_drag(false, false).is_over_remove_zone());
    assert!(make_drag(true, false).is_over_remove_zone());
    assert!(make_drag(false, true).is_over_remove_zone());
    assert!(make_drag(true, true).is_over_remove_zone());
}

#[derive(Clone)]
struct FlexRowLayoutProbe {
    specs: Vec<(&'static str, super::super::render_chrome::ToolbarSlotFlex)>,
    widths: std::rc::Rc<std::cell::RefCell<std::collections::HashMap<&'static str, f32>>>,
}

impl gpui::Render for FlexRowLayoutProbe {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use super::super::render_chrome::ToolbarSlotFlex;
        use gpui::{div, prelude::*, px};

        let mut row = div().w_full().h(px(40.0)).flex().flex_row();
        for &(name, flex_spec) in &self.specs {
            let widths = self.widths.clone();
            let mut slot = match flex_spec {
                ToolbarSlotFlex::Fixed => div().flex_shrink_0(),
                ToolbarSlotFlex::EqualShare => div().flex_1().min_w_0(),
                ToolbarSlotFlex::Grow {
                    weight,
                    min_width_px,
                } => div()
                    .flex_grow(weight)
                    .flex_shrink_0()
                    .flex_basis(px(0.0))
                    .min_w(px(min_width_px)),
                ToolbarSlotFlex::Preferred {
                    basis_px,
                    min_width_px,
                } => div()
                    .flex_grow_0()
                    .flex_shrink_1()
                    .flex_basis(px(basis_px))
                    .min_w(px(min_width_px)),
                ToolbarSlotFlex::GrowFromMin {
                    weight,
                    min_width_px,
                } => div()
                    .flex_grow(weight)
                    .flex_shrink_0()
                    .flex_basis(px(min_width_px))
                    .min_w(px(min_width_px)),
            };
            slot = slot.h_full().child(
                gpui::canvas(
                    move |bounds, _w, _cx| {
                        widths
                            .borrow_mut()
                            .insert(name, f32::from(bounds.size.width));
                    },
                    |_, (), _, _| {},
                )
                .size_full(),
            );
            row = row.child(slot);
        }
        row
    }
}

fn measure_flex_row_widths(
    cx: &mut gpui::TestAppContext,
    total_w: f32,
    specs: Vec<(&'static str, super::super::render_chrome::ToolbarSlotFlex)>,
) -> std::collections::HashMap<&'static str, f32> {
    let widths = std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::new()));
    let widths_ref = widths.clone();
    let (_view, cx) = cx.add_window_view(move |_w, _cx| FlexRowLayoutProbe {
        specs,
        widths: widths_ref,
    });
    cx.simulate_resize(gpui::size(gpui::px(total_w), gpui::px(40.0)));
    cx.run_until_parked();
    widths.borrow().clone()
}

#[gpui::test]
fn flexible_spacer_shares_width_four_to_one_and_respects_minimums(cx: &mut gpui::TestAppContext) {
    use super::super::WINDOW_DRAG_HANDLE_MIN_WIDTH_PX;
    use super::super::render_chrome::{
        ADDRESS_BAR_FLEX_WEIGHT, ADDRESS_BAR_MIN_WIDTH_PX, FLEXIBLE_SPACER_FLEX_WEIGHT,
        TAB_STRIP_FLEX_WEIGHT, ToolbarSlotFlex,
    };

    assert!((FLEXIBLE_SPACER_FLEX_WEIGHT - 1.0).abs() < f32::EPSILON);
    assert!((ADDRESS_BAR_FLEX_WEIGHT - 4.0).abs() < f32::EPSILON);
    assert!((TAB_STRIP_FLEX_WEIGHT - 4.0).abs() < f32::EPSILON);
    assert!((ADDRESS_BAR_MIN_WIDTH_PX - 200.0).abs() < f32::EPSILON);

    let flex = ToolbarSlotFlex::Grow {
        weight: FLEXIBLE_SPACER_FLEX_WEIGHT,
        min_width_px: WINDOW_DRAG_HANDLE_MIN_WIDTH_PX,
    };
    let addr = ToolbarSlotFlex::Grow {
        weight: ADDRESS_BAR_FLEX_WEIGHT,
        min_width_px: ADDRESS_BAR_MIN_WIDTH_PX,
    };
    let tabs = ToolbarSlotFlex::Grow {
        weight: TAB_STRIP_FLEX_WEIGHT,
        min_width_px: 120.0,
    };

    // [flex] [address_bar] [flex] on 900px -> 150 | 600 | 150
    let w = measure_flex_row_widths(cx, 900.0, vec![("f1", flex), ("addr", addr), ("f2", flex)]);
    assert!((w["f1"] - 150.0).abs() < 1.5, "got {w:?}");
    assert!((w["addr"] - 600.0).abs() < 1.5, "got {w:?}");
    assert!((w["f2"] - 150.0).abs() < 1.5, "got {w:?}");

    // [flex] [address_bar] [tab_strip] [flex] on 900px -> 90 | 360 | 360 | 90
    let w = measure_flex_row_widths(
        cx,
        900.0,
        vec![("f1", flex), ("addr", addr), ("tabs", tabs), ("f2", flex)],
    );
    assert!((w["f1"] - 90.0).abs() < 1.5, "got {w:?}");
    assert!((w["addr"] - 360.0).abs() < 1.5, "got {w:?}");
    assert!((w["tabs"] - 360.0).abs() < 1.5, "got {w:?}");
    assert!((w["f2"] - 90.0).abs() < 1.5, "got {w:?}");

    // [flex] [address_bar] [flex] [tab_strip] [flex] on 900px -> 82 | 327 | 82 | 327 | 82
    let w = measure_flex_row_widths(
        cx,
        900.0,
        vec![
            ("f1", flex),
            ("addr", addr),
            ("f2", flex),
            ("tabs", tabs),
            ("f3", flex),
        ],
    );
    assert!((w["f1"] - 81.8).abs() < 1.5, "got {w:?}");
    assert!((w["addr"] - 327.3).abs() < 1.5, "got {w:?}");
    assert!((w["f2"] - 81.8).abs() < 1.5, "got {w:?}");
    assert!((w["tabs"] - 327.3).abs() < 1.5, "got {w:?}");
    assert!((w["f3"] - 81.8).abs() < 1.5, "got {w:?}");

    // Narrow 376px: all clamp to minimums (28 | 200 | 120 | 28).
    let w = measure_flex_row_widths(
        cx,
        376.0,
        vec![("f1", flex), ("addr", addr), ("tabs", tabs), ("f2", flex)],
    );
    assert!((w["f1"] - 28.0).abs() < 1.5, "got {w:?}");
    assert!((w["addr"] - 200.0).abs() < 1.5, "got {w:?}");
    assert!((w["tabs"] - 120.0).abs() < 1.5, "got {w:?}");
    assert!((w["f2"] - 28.0).abs() < 1.5, "got {w:?}");
}

#[gpui::test]
fn tab_strip_reclaims_space_from_flexible_spacers_when_tabs_overflow(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::WINDOW_DRAG_HANDLE_MIN_WIDTH_PX;
    use super::super::render_chrome::{
        ADDRESS_BAR_FLEX_WEIGHT, ADDRESS_BAR_MIN_WIDTH_PX, FLEXIBLE_SPACER_FLEX_WEIGHT,
        ToolbarSlotFlex,
    };

    let flex = ToolbarSlotFlex::GrowFromMin {
        weight: FLEXIBLE_SPACER_FLEX_WEIGHT,
        min_width_px: WINDOW_DRAG_HANDLE_MIN_WIDTH_PX,
    };
    let addr = ToolbarSlotFlex::Grow {
        weight: ADDRESS_BAR_FLEX_WEIGHT,
        min_width_px: ADDRESS_BAR_MIN_WIDTH_PX,
    };

    // 9 tabs (preferred 2012px) with a flexible spacer on the left at 900px:
    // spacer must collapse to its 28px minimum so tabs get 872px (no empty gap).
    let crowded_tabs = ToolbarSlotFlex::Preferred {
        basis_px: 2012.0,
        min_width_px: 120.0,
    };
    let w = measure_flex_row_widths(cx, 900.0, vec![("f1", flex), ("tabs", crowded_tabs)]);
    assert!((w["f1"] - 28.0).abs() < 1.5, "got {w:?}");
    assert!((w["tabs"] - 872.0).abs() < 1.5, "got {w:?}");

    // 2 tabs (preferred 484px) with a flexible spacer on the left at 900px:
    // tabs stay at full 484px and spacer takes the remaining 416px.
    let two_tabs = ToolbarSlotFlex::Preferred {
        basis_px: 484.0,
        min_width_px: 120.0,
    };
    let w = measure_flex_row_widths(cx, 900.0, vec![("f1", flex), ("tabs", two_tabs)]);
    assert!((w["f1"] - 416.0).abs() < 1.5, "got {w:?}");
    assert!((w["tabs"] - 484.0).abs() < 1.5, "got {w:?}");

    // 2 tabs centered between two flexible spacers at 900px: 208 | 484 | 208.
    let w = measure_flex_row_widths(
        cx,
        900.0,
        vec![("f1", flex), ("tabs", two_tabs), ("f2", flex)],
    );
    assert!((w["f1"] - 208.0).abs() < 1.5, "got {w:?}");
    assert!((w["tabs"] - 484.0).abs() < 1.5, "got {w:?}");
    assert!((w["f2"] - 208.0).abs() < 1.5, "got {w:?}");

    // Narrow 376px with crowded tabs + flexible spacer + address bar:
    // spacer clamps to 28px, address bar clamps to 200px, tabs get 148px.
    let w = measure_flex_row_widths(
        cx,
        376.0,
        vec![("f1", flex), ("tabs", crowded_tabs), ("addr", addr)],
    );
    assert!((w["f1"] - 28.0).abs() < 1.5, "got {w:?}");
    assert!((w["addr"] - 200.0).abs() < 1.5, "got {w:?}");
    assert!((w["tabs"] - 148.0).abs() < 1.5, "got {w:?}");
}

#[test]
fn side_panel_seam_hit_testing_covers_left_and_right_viewport_reach() {
    use crate::toolbar_drag::{NewPanelDropSlot, hit_test_panel_seam_slot};
    use vetra_core::PanelEdge;

    let left_panels = [(0.0, 240.0)];
    // Viewport-facing right edge of a Left panel reaches 24px into the viewport.
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Left, &left_panels, 258.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Left,
            edge_slot_idx: 1,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Left, &left_panels, 270.0, &[]),
        None
    );

    let right_panels = [(760.0, 1000.0)];
    // Viewport-facing left edge of a Right panel reaches 24px into the viewport.
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Right, &right_panels, 742.0, &[]),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Right,
            edge_slot_idx: 0,
        })
    );
    assert_eq!(
        hit_test_panel_seam_slot(PanelEdge::Right, &right_panels, 730.0, &[]),
        None
    );
}

#[test]
fn panel_seam_hit_test_yields_to_existing_perpendicular_panels() {
    use crate::toolbar_drag::{NewPanelDropSlot, hit_test_panel_seam_slot_2d};
    use vetra_core::PanelEdge;

    let left_panels = [(0.0, 240.0)];
    let top_panel_rects = [(241.0, 0.0, 1200.0, 40.0), (241.0, 40.0, 1200.0, 80.0)];
    // Dragging into the start of the top panel (right next to a full-height left panel) must NOT
    // be hijacked by the left panel's 24px viewport-reach seam.
    assert_eq!(
        hit_test_panel_seam_slot_2d(
            PanelEdge::Left,
            &left_panels,
            248.0,
            20.0,
            &top_panel_rects,
            &[],
        ),
        None
    );
    // Below the top panels (over the web viewport), the left panel's seam still activates.
    assert_eq!(
        hit_test_panel_seam_slot_2d(
            PanelEdge::Left,
            &left_panels,
            248.0,
            200.0,
            &top_panel_rects,
            &[],
        ),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Left,
            edge_slot_idx: 1,
        })
    );

    // Symmetrically, a Top panel's bottom viewport-reach seam must not hijack drops near the top
    // of a non-full-height Left panel.
    let top_panels = [(0.0, 40.0), (40.0, 80.0)];
    let side_panel_rects = [(0.0, 81.0, 240.0, 800.0)];
    assert_eq!(
        hit_test_panel_seam_slot_2d(
            PanelEdge::Top,
            &top_panels,
            120.0,
            92.0,
            &side_panel_rects,
            &[],
        ),
        None
    );
    assert_eq!(
        hit_test_panel_seam_slot_2d(
            PanelEdge::Top,
            &top_panels,
            400.0,
            92.0,
            &side_panel_rects,
            &[],
        ),
        Some(NewPanelDropSlot {
            edge: PanelEdge::Top,
            edge_slot_idx: 2,
        })
    );
}

#[test]
fn removing_leading_flexible_spacer_cancels_pending_negative_slide_offset() {
    use crate::toolbar_drag::{
        ToolbarItemKey, ToolbarSlideOffset, predict_toolbar_slot_lefts_by_key,
    };
    use vetra_core::ToolbarItem;

    let k_flex = ToolbarItemKey {
        item: ToolbarItem::FlexibleSpacer,
        occurrence: 0,
    };
    let k_back = ToolbarItemKey {
        item: ToolbarItem::Back,
        occurrence: 0,
    };
    let k_reload = ToolbarItemKey {
        item: ToolbarItem::Reload,
        occurrence: 0,
    };
    let gap = 6.0_f32;
    // After FlexibleSpacer (200px) swapped before Back (34px), Back moved from 249 -> 455
    // and still carries an in-flight negative slide offset (-180px, visually at 275px).
    let bounds_with_flex = [
        (k_flex, 249.0, 200.0),
        (k_back, 455.0, 34.0),
        (k_reload, 495.0, 34.0),
    ];
    let mut back_slide = ToolbarSlideOffset {
        x: -180.0,
        ..ToolbarSlideOffset::default()
    };

    // Removing FlexibleSpacer predicts Back returning to 249.0 (+206px delta), which cancels the
    // negative offset to +26px so Back stays visually at 275px instead of flying left to 69px.
    let predicted = predict_toolbar_slot_lefts_by_key(&[k_back, k_reload], &bounds_with_flex, gap);
    let (_, new_back_left, _) = predicted
        .iter()
        .copied()
        .find(|(k, _, _)| *k == k_back)
        .expect("back predicted");
    let delta = 455.0 - new_back_left;
    back_slide.add_delta(delta);
    assert!((new_back_left - 249.0).abs() < 0.01);
    assert!(
        (new_back_left + back_slide.x - 275.0).abs() < 0.01,
        "visual position must remain continuous at 275px, got {}",
        new_back_left + back_slide.x
    );
}

#[test]
fn vertical_toolbar_2d_insert_and_reorder_handle_rows_and_columns() {
    use crate::toolbar_drag::{
        ToolbarItemKey, compute_vertical_toolbar_insert_index_by_key,
        compute_vertical_toolbar_reorder_by_key,
    };
    use vetra_core::ToolbarItem;

    let k_back = ToolbarItemKey {
        item: ToolbarItem::Back,
        occurrence: 0,
    };
    let k_fwd = ToolbarItemKey {
        item: ToolbarItem::Forward,
        occurrence: 0,
    };
    let k_addr = ToolbarItemKey {
        item: ToolbarItem::AddressBar,
        occurrence: 0,
    };
    let k_tabs = ToolbarItemKey {
        item: ToolbarItem::TabStrip,
        occurrence: 0,
    };
    let keys = [k_back, k_fwd, k_addr, k_tabs];
    // Row 0: Back (0..100, y=0..30), Forward (106..206, y=0..30)
    // Row 1: AddressBar (0..206, y=36..66)
    // Row 2: TabStrip (0..206, y=72..400)
    let bounds = [
        (k_back, 0.0, 0.0, 100.0, 30.0),
        (k_fwd, 106.0, 0.0, 100.0, 30.0),
        (k_addr, 0.0, 36.0, 206.0, 30.0),
        (k_tabs, 0.0, 72.0, 206.0, 328.0),
    ];

    assert_eq!(
        compute_vertical_toolbar_insert_index_by_key(&keys, 20.0, 15.0, &bounds),
        0
    );
    assert_eq!(
        compute_vertical_toolbar_insert_index_by_key(&keys, 120.0, 15.0, &bounds),
        1
    );
    assert_eq!(
        compute_vertical_toolbar_insert_index_by_key(&keys, 80.0, 50.0, &bounds),
        2
    );
    assert_eq!(
        compute_vertical_toolbar_insert_index_by_key(&keys, 150.0, 390.0, &bounds),
        4
    );

    // Dragging AddressBar above row 0 moves it to index 0.
    let (next, new_idx) =
        compute_vertical_toolbar_reorder_by_key(&keys, 2, 40.0, 10.0, &bounds).expect("reorder");
    assert_eq!(new_idx, 0);
    assert_eq!(next[0], k_addr);
}

#[test]
fn customize_scrim_4_edges_excludes_left_and_right_side_panels() {
    use super::super::compute_customize_scrim_geometry_4_edges;
    use crate::fullscreen_anim::PhysicalRect;
    use crate::platform::ModalScrimGeometry;

    let full = ModalScrimGeometry {
        rect: PhysicalRect {
            left: 100,
            top: 50,
            width: 1000,
            height: 800,
        },
        top_radius_px: 8.0,
        bottom_radius_px: 8.0,
    };
    let scrim =
        compute_customize_scrim_geometry_4_edges(full, 120, Some(810), Some(340), Some(900));
    assert_eq!(
        scrim.rect,
        PhysicalRect {
            left: 340,
            top: 120,
            width: 560,
            height: 690,
        }
    );
    assert_eq!(scrim.top_radius_px, 0.0);
    assert_eq!(scrim.bottom_radius_px, 0.0);
}
