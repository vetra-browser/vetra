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
    assert!(deltas.is_empty());
    assert_eq!(vp_delta, -206.0);
}

#[test]
fn toolbar_sync_slide_deltas_only_animates_same_panel_reorders() {
    use super::super::{ToolbarItemKey, compute_toolbar_sync_slide_deltas};
    use vetra_core::ToolbarItem;

    let k_back = ToolbarItemKey {
        item: ToolbarItem::Back,
        occurrence: 0,
    };
    let k_fwd = ToolbarItemKey {
        item: ToolbarItem::Forward,
        occurrence: 0,
    };
    let k_reload = ToolbarItemKey {
        item: ToolbarItem::Reload,
        occurrence: 0,
    };
    let k_menu = ToolbarItemKey {
        item: ToolbarItem::Menu,
        occurrence: 0,
    };
    let k_addr = ToolbarItemKey {
        item: ToolbarItem::AddressBar,
        occurrence: 0,
    };
    let k_strip = ToolbarItemKey {
        item: ToolbarItem::TabStrip,
        occurrence: 0,
    };
    let k_spacer = ToolbarItemKey {
        item: ToolbarItem::Spacer,
        occurrence: 0,
    };
    let old_keys = vec![k_back, k_fwd, k_reload];
    let old_bounds = vec![
        (k_back, 8.0, 32.0),
        (k_fwd, 46.0, 32.0),
        (k_reload, 84.0, 32.0),
    ];

    // Unchanged order produces no deltas.
    assert!(
        compute_toolbar_sync_slide_deltas(&old_keys, &old_bounds, &old_keys, &[], 6.0).is_empty()
    );

    // Same-panel reorder produces exact old_left - new_left deltas only for moved items.
    let reordered = vec![k_fwd, k_back, k_reload];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(&old_keys, &old_bounds, &reordered, &[], 6.0),
        vec![(k_fwd, 38.0), (k_back, -38.0)]
    );

    // Cross-panel removal of Menu between Reload and flex AddressBar shifts AddressBar left.
    let url_with_menu = vec![k_reload, k_menu, k_addr];
    let url_without_menu = vec![k_reload, k_addr];
    let url_bounds = vec![
        (k_reload, 8.0, 32.0),
        (k_menu, 46.0, 32.0),
        (k_addr, 84.0, 600.0),
    ];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(&url_with_menu, &url_bounds, &url_without_menu, &[], 6.0),
        vec![(k_addr, 38.0)]
    );

    // Cross-panel insertion of Menu before flex TabStrip shifts TabStrip right using Menu's
    // width from the source panel.
    let tab_old = vec![k_strip];
    let tab_next = vec![k_menu, k_strip];
    let tab_bounds = vec![(k_strip, 8.0, 700.0)];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(&tab_old, &tab_bounds, &tab_next, &[(k_menu, 32.0)], 6.0),
        vec![(k_strip, -38.0)]
    );

    // Adding Spacer after Menu (right of flex AddressBar) shifts Menu left without touching
    // items on the left of AddressBar.
    let url_right_old = vec![k_reload, k_addr, k_menu];
    let url_right_next = vec![k_reload, k_addr, k_menu, k_spacer];
    let url_right_bounds = vec![
        (k_reload, 8.0, 32.0),
        (k_addr, 46.0, 614.0),
        (k_menu, 666.0, 32.0),
    ];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &url_right_old,
            &url_right_bounds,
            &url_right_next,
            &[(k_spacer, 28.0)],
            6.0
        ),
        vec![(k_menu, 34.0)]
    );

    // Removing Menu to the right of flex TabStrip does not shift TabStrip's left edge.
    let tab_right_old = vec![k_strip, k_menu];
    let tab_right_next = vec![k_strip];
    let tab_right_bounds = vec![(k_strip, 8.0, 652.0), (k_menu, 666.0, 32.0)];
    assert!(
        compute_toolbar_sync_slide_deltas(
            &tab_right_old,
            &tab_right_bounds,
            &tab_right_next,
            &[],
            6.0
        )
        .is_empty()
    );

    // Hidden items (absent from old_bounds, e.g. Back/Forward on vetra://settings) must not
    // prevent visible siblings from animating when reordered within the same panel.
    let with_hidden_old = vec![k_back, k_fwd, k_menu, k_reload];
    let with_hidden_next = vec![k_back, k_fwd, k_reload, k_menu];
    let visible_only_bounds = vec![(k_menu, 8.0, 32.0), (k_reload, 46.0, 32.0)];
    assert_eq!(
        compute_toolbar_sync_slide_deltas(
            &with_hidden_old,
            &visible_only_bounds,
            &with_hidden_next,
            &[],
            6.0
        ),
        vec![(k_reload, 38.0), (k_menu, -38.0)]
    );
}

#[test]
fn tab_drag_helpers_clamp_reorder_predict_and_autoscroll() {
    use super::super::{
        TAB_DRAG_AUTOSCROLL_EDGE_PX, TabDragState, compute_tab_drag_autoscroll_delta,
        compute_tab_drag_visual_dx, predict_tab_slot_lefts, step_tab_drag_reorder,
    };
    use vetra_core::TabId;

    let t1 = TabId(1);
    let t2 = TabId(2);
    let t3 = TabId(3);
    let vp_left = 10.0;
    let vp_right = 322.0;
    let initial_bounds = vec![(t1, 10.0, 100.0), (t2, 116.0, 100.0), (t3, 222.0, 100.0)];

    // Grab t1 at x=50 (grab_offset=40). Clamps cleanly inside [10, 322].
    let mut clamp_drag = TabDragState {
        tab_id: t1,
        start_x: 50.0,
        start_y: 20.0,
        grab_offset_x: 40.0,
        grab_offset_y: 12.0,
        current_x: -50.0,
        turn_anchor_left: 10.0,
        move_dir: 0,
        dragging: true,
        dirty: false,
        origin_host_id: None,
        origin_tab_index: 0,
    };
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

    // Full round-trip simulation across arbitrary grab offsets (left edge, center, near close X):
    // forward 35% -> anti-tremor -> enter slot 1 -> reverse 35% -> anti-tremor -> enter slot 0.
    for grab_offset in [8.0_f32, 45.0, 92.0] {
        let mut order = vec![t1, t2, t3];
        let mut bounds = initial_bounds.clone();
        let mut drag = TabDragState {
            tab_id: t1,
            start_x: 10.0 + grab_offset,
            start_y: 20.0,
            grab_offset_x: grab_offset,
            grab_offset_y: 12.0,
            current_x: 10.0 + grab_offset,
            turn_anchor_left: 10.0,
            move_dir: 0,
            dragging: true,
            dirty: false,
            origin_host_id: None,
            origin_tab_index: 0,
        };

        // 1. Move right to 34% overlap onto t2 (t2=[116, 216], 35% threshold=151 -> left=50): no swap.
        drag.current_x = 50.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None,
            "34% rightward overlap must not swap yet (grab_offset={grab_offset})"
        );

        // 2. Move right to 36% overlap onto t2 (left=52, right=152 > 151): swaps to index 1.
        drag.current_x = 52.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(1),
            "36% rightward overlap must swap to slot 1 (grab_offset={grab_offset})"
        );
        order = vec![t2, t1, t3];
        bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);

        // 3. Hand tremor 4px left right after swap (left=48): must NOT bounce back.
        drag.current_x = 48.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None,
            "small 4px leftward tremor right after rightward swap must not bounce back"
        );

        // 4. Continue dragging t1 fully into slot 1 (left=116).
        drag.current_x = 116.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None
        );

        // 5. Drag back left to 34% overlap onto t2 ([10, 110], 35% threshold=75 -> left=76): no swap.
        drag.current_x = 76.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None,
            "34% leftward overlap must not swap yet (grab_offset={grab_offset})"
        );

        // 6. Drag back left to 36% overlap onto t2 (left=74 < 75): swaps symmetrically at 35%!
        drag.current_x = 74.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(0),
            "36% leftward overlap after entering slot 1 must swap back symmetrically (grab_offset={grab_offset})"
        );
        order = vec![t1, t2, t3];
        bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);

        // 7. Hand tremor 4px right right after leftward swap (left=78): must NOT bounce back.
        drag.current_x = 78.0 + grab_offset;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            None,
            "small 4px rightward tremor right after leftward swap must not bounce back"
        );
    }

    // Immediate deliberate pullback (>= 6px) right after crossing 36% swaps back without
    // forcing the user to travel to the far end of the slot first.
    {
        let mut order = vec![t1, t2, t3];
        let mut bounds = initial_bounds.clone();
        let mut drag = TabDragState {
            tab_id: t1,
            start_x: 50.0,
            start_y: 20.0,
            grab_offset_x: 40.0,
            grab_offset_y: 12.0,
            current_x: 92.0, // visual_left = 52 (36% into t2)
            turn_anchor_left: 10.0,
            move_dir: 0,
            dragging: true,
            dirty: false,
            origin_host_id: None,
            origin_tab_index: 0,
        };
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(1)
        );
        order = vec![t2, t1, t3];
        bounds = predict_tab_slot_lefts(&order, &bounds, 6.0);
        // Pull back 7px left (visual_left = 45): reverses direction and swaps back to slot 0.
        drag.current_x = 85.0;
        assert_eq!(
            step_tab_drag_reorder(&mut drag, &order, &bounds, vp_left, vp_right),
            Some(0)
        );
    }

    // Auto-scroll kicks in only inside edge zones.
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
fn tab_drag_detach_dock_helpers_hysteresis_and_insert_index() {
    use super::super::{
        TAB_DETACH_THRESHOLD_DOWN_PX, TAB_DETACH_THRESHOLD_UP_PX, compute_detached_tab_grab_x,
        compute_tab_dock_insert_index, exceeds_tab_drag_threshold, is_point_in_tab_strip_dock_zone,
        should_detach_tab_from_strip,
    };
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
    use super::super::{DetachedDragHoverRaise, TAB_DRAG_HOVER_RAISE_DELAY};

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
fn window_controls_drag_stays_glued_across_side_flip() {
    use super::super::{WINDOW_CONTROLS_TOTAL_WIDTH_PX, compute_window_controls_drag_dx};
    use vetra_core::WindowControlsSide;

    let vp_w = 1000.0;
    let max_left = vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX;
    // Grab controls near their center (offset = 68px from left edge).
    let grab_offset_x = 68.0;

    // Just before crossing midpoint (side = Right, anchor = max_left).
    let cur_before = 501.0;
    let dx_before =
        compute_window_controls_drag_dx(WindowControlsSide::Right, vp_w, cur_before, grab_offset_x);
    let visual_before = max_left + dx_before;

    // Just after crossing midpoint (side flips to Left, anchor = 0).
    let cur_after = 499.0;
    let dx_after =
        compute_window_controls_drag_dx(WindowControlsSide::Left, vp_w, cur_after, grab_offset_x);
    let visual_after = 0.0 + dx_after;

    // Visual left tracks the cursor 1:1 across the anchor flip with zero teleport.
    assert!((visual_before - (cur_before - grab_offset_x)).abs() < 1e-4);
    assert!((visual_after - (cur_after - grab_offset_x)).abs() < 1e-4);
    assert!((visual_before - visual_after - 2.0).abs() < 1e-4);
}

#[test]
fn tab_bar_vertical_padding_swaps_cleanly_when_below_url_bar() {
    use super::super::resolve_tab_bar_vertical_padding;
    use vetra_core::style::Edges;

    let tab_pad = Some(Edges {
        top: 8.0,
        right: 8.0,
        bottom: 0.0,
        left: 8.0,
    });
    let url_pad = Some(Edges {
        top: 6.0,
        right: 8.0,
        bottom: 6.0,
        left: 8.0,
    });

    assert_eq!(
        resolve_tab_bar_vertical_padding(tab_pad, url_pad, true),
        (8.0, 0.0)
    );
    assert_eq!(
        resolve_tab_bar_vertical_padding(tab_pad, url_pad, false),
        (0.0, 6.0)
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
    use super::super::{ToolbarItemKey, available_palette_items, build_panel_item_keys};
    use vetra_core::ToolbarItem;

    let tab_items = vec![ToolbarItem::TabStrip, ToolbarItem::Spacer];
    let url_items = vec![
        ToolbarItem::AddressBar,
        ToolbarItem::Spacer,
        ToolbarItem::Spacer,
    ];

    let palette = available_palette_items(&tab_items, &url_items);
    assert!(palette.contains(&ToolbarItem::Spacer));
    assert!(palette.contains(&ToolbarItem::Back));
    assert!(palette.contains(&ToolbarItem::Forward));
    assert!(palette.contains(&ToolbarItem::Reload));
    assert!(palette.contains(&ToolbarItem::Menu));
    assert!(!palette.contains(&ToolbarItem::TabStrip));
    assert!(!palette.contains(&ToolbarItem::AddressBar));

    let url_keys = build_panel_item_keys(&url_items);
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
        ]
    );
}

#[test]
fn window_controls_rect_excludes_clicks_from_empty_area_drag() {
    use super::super::{WINDOW_CONTROLS_TOTAL_WIDTH_PX, window_controls_rect_contains_point};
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
