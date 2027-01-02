use super::super::super::*;

#[test]
fn toolbar_customize_pulse_respects_reduce_motion_and_stays_in_unit_range() {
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
    let ghost = ToolbarFadeGhost::new(ToolbarItem::Menu, 10.0, 4.0, 30.0, 30.0, t0);
    assert!((ghost.opacity(t0, false) - 1.0).abs() < 1e-4);
    assert!((toolbar_crossfade_progress(t0, t0, false) - 0.0).abs() < 1e-4);
    let mid = t0 + TOOLBAR_CROSSFADE_DURATION / 2;
    assert!(ghost.opacity(mid, false) > 0.0 && ghost.opacity(mid, false) < 1.0);
    assert!(toolbar_crossfade_progress(t0, mid, false) > 0.0);
    let end = t0 + TOOLBAR_CROSSFADE_DURATION;
    assert_eq!(ghost.opacity(end, false), 0.0);
    assert!(ghost.is_finished(end, false));
    assert_eq!(toolbar_crossfade_progress(t0, end, false), 1.0);
    assert_eq!(ghost.opacity(t0, true), 0.0);
    assert_eq!(toolbar_crossfade_progress(t0, t0, true), 1.0);
}

#[test]
fn detects_single_moved_toolbar_item_for_same_panel_crossfade() {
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

#[test]
fn compute_toolbar_insert_index_finds_slot_across_panel_bounds() {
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
    let applied_offset_x = 196.0;
    let actual_slot_left = 612.0;
    let painted_x = actual_slot_left + applied_offset_x;

    let recovered_slot_left = resolve_toolbar_item_resting_x(painted_x, applied_offset_x);
    assert!((recovered_slot_left - actual_slot_left).abs() < 1e-4);
}

#[test]
fn palette_lists_repeatable_and_removed_items_with_unique_spacer_keys() {
    use crate::toolbar_drag::build_panel_item_keys;
    use vetra_core::ChromePanelConfig;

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
fn palette_drag_retains_dragged_unique_item_until_drop_preventing_mid_drag_row_jumps() {
    use vetra_core::ChromePanelConfig;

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

#[test]
fn side_panel_seam_hit_testing_covers_left_and_right_viewport_reach() {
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
    use crate::toolbar_drag::hit_test_panel_seam_slot_2d;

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
        compute_vertical_toolbar_insert_index_by_key, compute_vertical_toolbar_reorder_by_key,
    };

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
fn vertical_toolbar_separator_drag_does_not_oscillate_on_horizontal_pointer_motion() {
    use crate::toolbar_drag::{
        compute_vertical_toolbar_insert_index_by_key, compute_vertical_toolbar_reorder_by_key,
    };

    let k_sep = ToolbarItemKey {
        item: ToolbarItem::Separator,
        occurrence: 0,
    };
    let k_menu = ToolbarItemKey {
        item: ToolbarItem::Menu,
        occurrence: 0,
    };
    let k_hist = ToolbarItemKey {
        item: ToolbarItem::History,
        occurrence: 0,
    };
    let k_tabs = ToolbarItemKey {
        item: ToolbarItem::TabStrip,
        occurrence: 0,
    };

    // Layout A: [Separator, Menu | History, TabStrip]
    let keys_a = [k_sep, k_menu, k_hist, k_tabs];
    let bounds_a = [
        (k_sep, 8.0, 8.0, 224.0, 9.0),
        (k_menu, 8.0, 23.0, 109.0, 26.0),
        (k_hist, 123.0, 23.0, 109.0, 26.0),
        (k_tabs, 8.0, 55.0, 224.0, 345.0),
    ];

    // Dragging Separator onto the right half of Menu places it between Menu and History.
    let (keys_b, idx_b) =
        compute_vertical_toolbar_reorder_by_key(&keys_a, 0, 100.0, 30.0, &bounds_a)
            .expect("separator should move between Menu and History");
    assert_eq!(idx_b, 1);
    assert_eq!(keys_b, vec![k_menu, k_sep, k_hist, k_tabs]);

    // Layout B: [Menu, Separator, History, TabStrip] (every item is now alone on its own row).
    let bounds_b = [
        (k_menu, 8.0, 8.0, 224.0, 26.0),
        (k_sep, 8.0, 40.0, 224.0, 9.0),
        (k_hist, 8.0, 55.0, 224.0, 26.0),
        (k_tabs, 8.0, 87.0, 224.0, 313.0),
    ];

    // At the exact same pointer position (and anywhere horizontally along the bottom half of Menu),
    // Separator must stay at index 1 instead of flip-flopping back to index 0.
    for cur_x in [20.0_f32, 100.0, 200.0] {
        assert_eq!(
            compute_vertical_toolbar_reorder_by_key(&keys_b, 1, cur_x, 30.0, &bounds_b),
            None,
            "separator must not oscillate back above Menu at ({cur_x}, 30.0)"
        );
    }

    // Moving vertically into the top half of Menu (even on its right half) moves Separator above Menu.
    let (keys_top, idx_top) =
        compute_vertical_toolbar_reorder_by_key(&keys_b, 1, 180.0, 14.0, &bounds_b)
            .expect("top half of full-width Menu should move separator to index 0");
    assert_eq!(idx_top, 0);
    assert_eq!(keys_top[0], k_sep);

    // Inserting over the top-right half of full-width TabStrip inserts before TabStrip, not after.
    assert_eq!(
        compute_vertical_toolbar_insert_index_by_key(&keys_b, 180.0, 120.0, &bounds_b),
        3
    );
}

#[test]
fn customize_scrim_4_edges_excludes_left_and_right_side_panels() {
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
