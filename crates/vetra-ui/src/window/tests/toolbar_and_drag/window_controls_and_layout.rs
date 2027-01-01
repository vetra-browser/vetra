use super::super::super::*;

#[test]
fn window_controls_rect_excludes_clicks_from_empty_area_drag() {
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
    use super::super::super::render_chrome::{
        WINDOW_CONTROL_PILL_WIDTH_PX, window_control_pill_margins,
    };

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
    use super::super::super::render_chrome::panel_allows_window_drag_and_zoom;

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
    use super::super::super::render_chrome::{
        build_separator_box, compute_separator_device_metrics,
    };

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

#[derive(Clone)]
struct FlexRowLayoutProbe {
    specs: Vec<(
        &'static str,
        super::super::super::render_chrome::ToolbarSlotFlex,
    )>,
    widths: std::rc::Rc<std::cell::RefCell<std::collections::HashMap<&'static str, f32>>>,
}

impl gpui::Render for FlexRowLayoutProbe {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use super::super::super::render_chrome::ToolbarSlotFlex;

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
    specs: Vec<(
        &'static str,
        super::super::super::render_chrome::ToolbarSlotFlex,
    )>,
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
    use super::super::super::render_chrome::{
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
    use super::super::super::render_chrome::{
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
