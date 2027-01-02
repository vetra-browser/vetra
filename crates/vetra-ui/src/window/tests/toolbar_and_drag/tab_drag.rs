use super::super::super::*;

fn make_test_tab_drag(
    tab_id: vetra_core::TabId,
    grab_offset_x: f32,
    current_x: f32,
) -> TabDragState {
    TabDragState {
        tab_id,
        start_x: 10.0 + grab_offset_x,
        start_y: 20.0,
        grab_offset_x,
        grab_offset_y: 12.0,
        current_x,
        pointer_x: current_x,
        pointer_y: 20.0,
        grab_offset_2d_x: grab_offset_x,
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
