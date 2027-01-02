#[test]
fn tab_bar_layout_caps_at_max_width_shrinks_uniformly_and_overflows_without_oscillation() {
    use super::super::TabBarLayoutInput;
    use crate::tab_layout::compute_tab_bar_layout;

    // 1. Few tabs (3 tabs in 1200px inner bar): each tab stays at max 240px,
    // strip wraps tightly around the 3 tabs (3*240 + 2*6 = 732px) so `+` sits right after tab 3.
    let few = compute_tab_bar_layout(TabBarLayoutInput {
        bar_inner_width_px: 1200.0,
        scale_factor: 1.0,
        live_tab_factors: &[1.0; 3],
        closing_ghosts_width_px: 0.0,
        min_tab_width_px: 80.0,
        max_tab_width_px: 240.0,
        gap_px: 6.0,
        new_tab_btn_width_px: 28.0,
        scroll_btn_width_px: 24.0,
        arrows_phase: None,
    });
    assert!(!few.is_overflowing);
    assert!(!few.show_scroll_buttons);
    assert!((few.base_tab_width_px - 240.0).abs() < 1e-3);
    assert_eq!(few.extra_device_px_tabs, 0);
    assert!((few.strip_viewport_width_px - 732.0).abs() < 1e-3);
    assert_eq!(few.max_scroll_px, 0.0);

    // 2. Medium tab count (8 tabs in 1200px inner bar):
    // avail_without_arrows = 1200 - 28 - 6 = 1166; minus 7*6=42 gaps => 1124 / 8 = 140px base
    // with +1px distributed across the first 4 tabs (4*141 + 4*140 + 42 = 1166px exact).
    let shrunk = compute_tab_bar_layout(TabBarLayoutInput {
        bar_inner_width_px: 1200.0,
        scale_factor: 1.0,
        live_tab_factors: &[1.0; 8],
        closing_ghosts_width_px: 0.0,
        min_tab_width_px: 80.0,
        max_tab_width_px: 240.0,
        gap_px: 6.0,
        new_tab_btn_width_px: 28.0,
        scroll_btn_width_px: 24.0,
        arrows_phase: None,
    });
    assert!(!shrunk.is_overflowing);
    assert!(!shrunk.show_scroll_buttons);
    assert!((shrunk.base_tab_width_px - 140.0).abs() < 1e-3);
    assert_eq!(shrunk.extra_device_px_tabs, 4);
    assert!((shrunk.strip_viewport_width_px - 1166.0).abs() < 1e-3);
    assert_eq!(shrunk.max_scroll_px, 0.0);

    // 3. Overflowing tabs (16 tabs in 1200px inner bar):
    // Clamp at min 80px, show `‹` and `›` scroll buttons, reserve `+` on the right.
    let over = compute_tab_bar_layout(TabBarLayoutInput {
        bar_inner_width_px: 1200.0,
        scale_factor: 1.0,
        live_tab_factors: &[1.0; 16],
        closing_ghosts_width_px: 0.0,
        min_tab_width_px: 80.0,
        max_tab_width_px: 240.0,
        gap_px: 6.0,
        new_tab_btn_width_px: 28.0,
        scroll_btn_width_px: 24.0,
        arrows_phase: None,
    });
    assert!(over.is_overflowing);
    assert!(over.show_scroll_buttons);
    assert!((over.base_tab_width_px - 80.0).abs() < 1e-3);
    // 1166 - 2 * (24 + 6) = 1106px viewport; content = 16*80 + 15*6 = 1370px; max_scroll = 264px.
    assert!((over.strip_viewport_width_px - 1106.0).abs() < 1e-3);
    assert!((over.max_scroll_px - 264.0).abs() < 1e-3);

    // 4. Exact overflow threshold sweep (13 tabs: min content = 13*80 + 12*6 = 1112px;
    // plus `+` 28 + 6 = 1146px): sweeping window width across 1140..=1152 must flip cleanly
    // once with positive `max_scroll_px` whenever `is_overflowing` is true.
    let mut prev_overflow = true;
    let mut transitions = 0;
    for w in 1140..=1152 {
        let l = compute_tab_bar_layout(TabBarLayoutInput {
            bar_inner_width_px: vetra_core::num::i32_to_f32(w),
            scale_factor: 1.0,
            live_tab_factors: &[1.0; 13],
            closing_ghosts_width_px: 0.0,
            min_tab_width_px: 80.0,
            max_tab_width_px: 240.0,
            gap_px: 6.0,
            new_tab_btn_width_px: 28.0,
            scroll_btn_width_px: 24.0,
            arrows_phase: None,
        });
        if l.is_overflowing != prev_overflow {
            transitions += 1;
            prev_overflow = l.is_overflowing;
        }
        if l.is_overflowing {
            assert!(
                l.max_scroll_px > 10.0,
                "expected real scroll range at w={w}"
            );
        } else {
            assert_eq!(l.max_scroll_px, 0.0);
        }
    }
    assert_eq!(transitions, 1, "expected monotonic single threshold flip");

    // 5. Newly opening 16th tab (`factor = 0.25`) keeps `settled_max_scroll_px` at full 16-tab
    // scroll range (264px) even while its live animated width is still expanding.
    let mut opening_factors = [1.0_f32; 16];
    opening_factors[15] = 0.25;
    let opening_over = compute_tab_bar_layout(TabBarLayoutInput {
        bar_inner_width_px: 1200.0,
        scale_factor: 1.0,
        live_tab_factors: &opening_factors,
        closing_ghosts_width_px: 0.0,
        min_tab_width_px: 80.0,
        max_tab_width_px: 240.0,
        gap_px: 6.0,
        new_tab_btn_width_px: 28.0,
        scroll_btn_width_px: 24.0,
        arrows_phase: None,
    });
    assert!((opening_over.settled_max_scroll_px - 264.0).abs() < 1e-3);
}

#[test]
fn reveal_tab_scroll_target_keeps_visible_tabs_steady_and_scrolls_clipped_or_new_tabs_in_view() {
    use crate::tab_layout::compute_reveal_tab_scroll_target;

    // 16 tabs * 80px + 15 * 6px = 1370px content inside 1106px viewport (max_scroll = 264px).
    // Tab 2 (left = 172, right = 252) is already inside [100, 1206] -> no scroll jump.
    assert!(
        (compute_reveal_tab_scroll_target(2, 16, 80.0, 6.0, 1106.0, 100.0) - 100.0).abs() < 1e-3
    );

    // Newly opened tab 15 at end (left = 1290, right = 1370) scrolls flush to right edge (264.0).
    assert!(
        (compute_reveal_tab_scroll_target(15, 16, 80.0, 6.0, 1106.0, 0.0) - 264.0).abs() < 1e-3
    );

    // Activating tab 1 on the left (left = 86) while scrolled to 264 scrolls left to 86.0.
    assert!(
        (compute_reveal_tab_scroll_target(1, 16, 80.0, 6.0, 1106.0, 264.0) - 86.0).abs() < 1e-3
    );
}

#[test]
fn theme_min_tab_width_and_compact_chrome_adapt_to_custom_css_padding_borders_and_gaps() {
    use super::super::resolve_theme_min_tab_width_px;
    use crate::tab_layout::resolve_tab_compact_chrome;
    use vetra_core::style::parse_stylesheet;

    let default_sheet = parse_stylesheet(include_str!("../../../../../assets/default_theme.css"))
        .expect("parse default_theme.css");
    // Default `.tab`: padding 9+6=15px, border 1+1=2px, icon 16px, gap 6px, close 18px => 57px.
    assert_eq!(resolve_theme_min_tab_width_px(&default_sheet), 57);

    // Wide tab (160px, default theme): shows title and close button (no snowflake icon).
    let wide = resolve_tab_compact_chrome(160.0, 17.0, 6.0, 13.0);
    assert!(wide.show_title);

    // Default min width (80px, default theme): title + `×` fit cleanly.
    let default_min = resolve_tab_compact_chrome(80.0, 17.0, 6.0, 13.0);
    assert!(default_min.show_title);

    // At default theme's 57px floor: `×` always stays visible while title hides cleanly so no
    // second 6px gap overflows the tab box.
    let floor_default = resolve_tab_compact_chrome(57.0, 17.0, 6.0, 13.0);
    assert!(!floor_default.show_title);

    // Wide custom theme: padding 20+20=40px, border 2+2=4px, gap 10px => 44 + 16 + 10 + 18 = 88px.
    let wide_sheet = parse_stylesheet(
        ".tab { padding: 6px 20px; border: 2px solid #445566; gap: 10px; font-size: 15px; }",
    )
    .expect("parse wide theme");
    assert_eq!(resolve_theme_min_tab_width_px(&wide_sheet), 88);
    // At 96px in the wide theme, adding a title (+10px second gap + text) would clip `×`, so
    // `show_title` stays false until there is real room (>= 111px).
    let wide_at_96 = resolve_tab_compact_chrome(96.0, 44.0, 10.0, 15.0);
    assert!(!wide_at_96.show_title);
    let wide_at_116 = resolve_tab_compact_chrome(116.0, 44.0, 10.0, 15.0);
    assert!(wide_at_116.show_title);

    // Active-state thicker border is accounted for so activating a min-width tab never clips `×`.
    let active_border_sheet = parse_stylesheet(
        ".tab { padding: 4px 8px; border: 1px solid #222; } .active { border: 3px solid #fff; }",
    )
    .expect("parse active border theme");
    // padding 16px + active border 6px + icon 16px + gap 6px + close 18px = 62px.
    assert_eq!(resolve_theme_min_tab_width_px(&active_border_sheet), 62);

    // Explicit CSS `min-width` raises the floor when larger than icon + close geometry.
    let css_min_sheet =
        parse_stylesheet(".tab { padding: 4px 6px; min-width: 92px; }").expect("css min");
    assert_eq!(resolve_theme_min_tab_width_px(&css_min_sheet), 92);

    // Compact custom theme without `.active` inherits 1px fallback active border (48px),
    // and drops to 46px when `.active` also zeroes its border.
    let compact_fallback_active =
        parse_stylesheet(".tab { padding: 2px 4px; border: 0px solid #000; gap: 4px; }")
            .expect("parse compact theme");
    assert_eq!(resolve_theme_min_tab_width_px(&compact_fallback_active), 48);

    let compact_borderless = parse_stylesheet(
            ".tab { padding: 2px 4px; border: 0px solid #000; gap: 4px; } .active { border: 0px solid #000; }",
        )
        .expect("parse borderless compact theme");
    assert_eq!(resolve_theme_min_tab_width_px(&compact_borderless), 46);

    // User override changing only `.tab` padding/radius also keeps `#new-tab-btn` height-aligned
    // unless `#new-tab-btn` itself was explicitly overridden by the user.
    let custom_tab_pad = vetra_core::style::parse_theme_with_defaults(
        ".tab { padding: 7px 14px; border-radius: 9px; }",
    )
    .expect("layered custom tab padding");
    let aligned_plus = super::super::resolve_new_tab_btn_style(&custom_tab_pad, false).base;
    assert_eq!(aligned_plus.padding, Some(vetra_core::Edges::uniform(7.0)));
    assert_eq!(aligned_plus.border_radius, Some(9.0));

    // Missing or empty `theme.css` on disk still loads the full built-in default theme (57px floor).
    let missing_path =
        std::env::temp_dir().join(format!("vetra-missing-theme-{}.css", std::process::id()));
    let _ = std::fs::remove_file(&missing_path);
    let fallback_sheet = super::super::load_stylesheet_file(&missing_path);
    assert_eq!(resolve_theme_min_tab_width_px(&fallback_sheet), 57);
}

#[test]
fn tab_bar_device_pixel_widths_never_clip_last_tab_across_dpi_scales_and_arrow_animations() {
    use super::super::{TabBarLayoutInput, gpui_round_to_device_px};
    use crate::tab_layout::compute_tab_bar_layout;

    for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for n in [1_usize, 3, 7, 14, 19, 20, 24] {
            let factors = vec![1.0_f32; n];
            // Sweep widths around the exact `66.51px * 20` fractional-rounding trap and beyond.
            for bar_w_step in [760, 985, 1117, 1364, 1365, 1366, 1483, 1620] {
                let bar_inner_width_px =
                    vetra_core::num::i32_to_f32(bar_w_step) / scale_factor.min(1.25);
                for arrows_phase in [0.0_f32, 0.35, 0.75, 1.0] {
                    let layout = compute_tab_bar_layout(TabBarLayoutInput {
                        bar_inner_width_px,
                        scale_factor,
                        live_tab_factors: &factors,
                        closing_ghosts_width_px: 0.0,
                        min_tab_width_px: 66.0,
                        max_tab_width_px: 240.0,
                        gap_px: 6.0,
                        new_tab_btn_width_px: 32.0,
                        scroll_btn_width_px: 24.0,
                        arrows_phase: Some(arrows_phase),
                    });

                    let gap_dp = gpui_round_to_device_px(layout.snapped_gap_px, scale_factor);
                    let viewport_dp =
                        gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                    let content_dp: f32 = (0..n)
                        .map(|idx| {
                            gpui_round_to_device_px(layout.tab_width_for_index(idx), scale_factor)
                        })
                        .sum::<f32>()
                        + vetra_core::num::usize_to_f32(n.saturating_sub(1)) * gap_dp;

                    if !layout.is_scrollable {
                        assert!(
                            (content_dp - viewport_dp).abs() < 1e-3,
                            "non-scrollable tabs overflowed or left a gap at sf={scale_factor}, n={n}, bar={bar_inner_width_px}, phase={arrows_phase}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                        );
                    }

                    let bar_dp = gpui_round_to_device_px(bar_inner_width_px, scale_factor);
                    let new_tab_dp = gpui_round_to_device_px(32.0, scale_factor);
                    let arrow_slots_dp = if layout.show_scroll_buttons {
                        2.0 * gpui_round_to_device_px(layout.arrow_slot_width_px, scale_factor)
                    } else {
                        0.0
                    };
                    assert!(
                        viewport_dp + arrow_slots_dp + gap_dp + new_tab_dp <= bar_dp + 1e-3,
                        "tab bar children exceeded #tab-bar inner width at sf={scale_factor}, n={n}, bar={bar_inner_width_px}, phase={arrows_phase}"
                    );
                }
            }
        }
    }
}

#[test]
fn closing_ghost_keeps_plus_button_stationary_with_exact_device_pixel_budget() {
    use super::super::{TabBarLayoutInput, gpui_round_half_toward_zero, gpui_round_to_device_px};
    use crate::tab_layout::compute_tab_bar_layout;

    for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for n in [7_usize, 11, 14] {
            let factors = vec![1.0_f32; n];
            let bar_inner_width_px = 1100.0;
            let gap_px = 6.0;
            let new_tab_btn_width_px = 28.0;
            let min_tab_width_px = 57.0;
            let max_tab_width_px = 240.0;

            let gap_dp = gpui_round_to_device_px(gap_px, scale_factor);
            let bar_dp = (bar_inner_width_px * scale_factor + 1e-4).floor();
            let new_tab_dp = gpui_round_to_device_px(new_tab_btn_width_px, scale_factor);
            let avail_strip_dp = bar_dp - new_tab_dp - gap_dp;

            for ghost_step in 1..=12 {
                let ghost_dp = gpui_round_half_toward_zero(
                    (vetra_core::num::i32_to_f32(ghost_step) * 9.0) * scale_factor,
                );
                let layout = compute_tab_bar_layout(TabBarLayoutInput {
                    bar_inner_width_px,
                    scale_factor,
                    live_tab_factors: &factors,
                    closing_ghosts_width_px: ghost_dp / scale_factor,
                    min_tab_width_px,
                    max_tab_width_px,
                    gap_px,
                    new_tab_btn_width_px,
                    scroll_btn_width_px: 24.0,
                    arrows_phase: Some(0.0),
                });

                if layout.is_overflowing {
                    continue;
                }
                let max_w_dp = gpui_round_to_device_px(max_tab_width_px, scale_factor);
                let base_dp = gpui_round_to_device_px(layout.base_tab_width_px, scale_factor);
                if base_dp >= max_w_dp {
                    continue;
                }

                let viewport_dp =
                    gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                let content_dp: f32 = (0..n)
                    .map(|idx| {
                        gpui_round_to_device_px(layout.tab_width_for_index(idx), scale_factor)
                    })
                    .sum::<f32>()
                    + vetra_core::num::usize_to_f32(n.saturating_sub(1)) * gap_dp
                    + ghost_dp;

                assert!(
                    (viewport_dp - avail_strip_dp).abs() < 1e-3,
                    "plus button drifted during close animation at sf={scale_factor}, n={n}, ghost_dp={ghost_dp}: viewport_dp={viewport_dp} vs avail_strip_dp={avail_strip_dp}"
                );
                assert!(
                    (content_dp - viewport_dp).abs() < 1e-3,
                    "tab widths + ghost drifted from viewport at sf={scale_factor}, n={n}, ghost_dp={ghost_dp}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                );
            }
        }
    }
}

#[test]
fn opening_tab_keeps_plus_button_stationary_with_exact_device_pixel_budget() {
    use super::super::{TabBarLayoutInput, gpui_round_half_toward_zero, gpui_round_to_device_px};
    use crate::tab_layout::compute_tab_bar_layout;

    for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for n in [7_usize, 11, 14] {
            let bar_inner_width_px = 1100.0;
            let gap_px = 6.0;
            let new_tab_btn_width_px = 28.0;
            let min_tab_width_px = 57.0;
            let max_tab_width_px = 240.0;

            let gap_dp = gpui_round_to_device_px(gap_px, scale_factor);
            let bar_dp = (bar_inner_width_px * scale_factor + 1e-4).floor();
            let new_tab_dp = gpui_round_to_device_px(new_tab_btn_width_px, scale_factor);
            let avail_strip_dp = bar_dp - new_tab_dp - gap_dp;
            let max_w_dp = gpui_round_to_device_px(max_tab_width_px, scale_factor);

            for opening_idx in [0_usize, n / 2, n - 1] {
                for step in 1..=10 {
                    let f = vetra_core::num::i32_to_f32(step) * 0.095;
                    let mut factors = vec![1.0_f32; n];
                    factors[opening_idx] = f;

                    let layout = compute_tab_bar_layout(TabBarLayoutInput {
                        bar_inner_width_px,
                        scale_factor,
                        live_tab_factors: &factors,
                        closing_ghosts_width_px: 0.0,
                        min_tab_width_px,
                        max_tab_width_px,
                        gap_px,
                        new_tab_btn_width_px,
                        scroll_btn_width_px: 24.0,
                        arrows_phase: Some(0.0),
                    });

                    if layout.is_overflowing {
                        continue;
                    }
                    let base_dp = gpui_round_to_device_px(layout.base_tab_width_px, scale_factor);
                    if base_dp >= max_w_dp {
                        continue;
                    }

                    let viewport_dp =
                        gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
                    let mut remaining_extra = layout.extra_device_px_tabs;
                    let mut content_dp =
                        vetra_core::num::usize_to_f32(n.saturating_sub(1)) * gap_dp;
                    for &tab_f in &factors {
                        if tab_f >= 0.999 {
                            let extra = if remaining_extra > 0 {
                                remaining_extra -= 1;
                                1.0
                            } else {
                                0.0
                            };
                            content_dp += base_dp + extra;
                        } else {
                            content_dp += gpui_round_half_toward_zero(base_dp * tab_f);
                            content_dp += gpui_round_half_toward_zero(-gap_dp * (1.0 - tab_f));
                        }
                    }

                    assert!(
                        (viewport_dp - avail_strip_dp).abs() < 1e-3,
                        "plus button drifted during open animation at sf={scale_factor}, n={n}, idx={opening_idx}, f={f:.2}: viewport_dp={viewport_dp} vs avail_strip_dp={avail_strip_dp}"
                    );
                    assert!(
                        (content_dp - viewport_dp).abs() < 1e-3,
                        "tab widths drifted from viewport during open at sf={scale_factor}, n={n}, idx={opening_idx}, f={f:.2}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                    );
                }
            }
        }
    }
}

#[test]
fn clicking_active_tab_keeps_color_steady_without_press_flash() {
    use super::super::configure_tab_motion;
    use crate::motion::{InteractiveMotion, InteractiveMotionState, MotionFrame};
    use crate::style_bridge::{
        apply_animated_interactive_style, resolve_css_motion_springs, resolve_interactive_style,
    };
    use gpui::{Styled, div};
    use std::time::{Duration, Instant};
    use vetra_core::style::parse_stylesheet;

    let sheet = parse_stylesheet(include_str!("../../../../../assets/default_theme.css"))
        .expect("parse default_theme.css");
    let inactive_style = resolve_interactive_style(&sheet, None, &["tab"]);
    let active_style = resolve_interactive_style(&sheet, None, &["tab", "active"]);
    let (hover_spring, active_spring) = resolve_css_motion_springs(&inactive_style.base);

    let mut rest_active_el = apply_animated_interactive_style(
        div(),
        &inactive_style,
        Some(&active_style),
        MotionFrame {
            hover: 1.0,
            press: 0.0,
            active: 1.0,
        },
    );
    let rest_bg = rest_active_el.style().background.clone();
    let rest_text_color = rest_active_el.style().text.color;
    let rest_border = rest_active_el.style().border_color;

    let t0 = Instant::now();
    let tab_motion = configure_tab_motion(
        InteractiveMotion::new(("tab", 1_u64), |_| div()),
        true,
        hover_spring,
        active_spring,
    );
    let mut state = InteractiveMotionState::new(true, t0);

    // Hover onto the already-active tab and settle hover=1.0 across normal 16ms frames.
    assert!(InteractiveMotion::handle_pointer_down(
        false,
        state.flags(),
        true
    ));
    let mut now = t0;
    let mut settled_hover_frame = MotionFrame::default();
    for _ in 0..16 {
        now += Duration::from_millis(16);
        let (f, _) = tab_motion.step_state(&mut state, now, false);
        settled_hover_frame = f;
    }
    assert!((settled_hover_frame.hover - 1.0).abs() < 1e-3);
    assert_eq!(settled_hover_frame.press, 0.0);
    assert!((settled_hover_frame.active - 1.0).abs() < 1e-3);

    // Left-clicking an already-active hovered tab must not trigger press state, extra animation
    // frames, or any background/text/border color shift across mouse-down, hold, and mouse-up.
    let changed_on_down =
        InteractiveMotion::handle_pointer_down(tab_motion.is_pressable(), state.flags(), true);
    assert!(
        !changed_on_down,
        "clicking an already-hovered active tab should not trigger press repaint"
    );

    for step_ms in [16_u64, 32, 64] {
        now += Duration::from_millis(step_ms);
        let (frame, all_settled) = tab_motion.step_state(&mut state, now, false);
        assert_eq!(frame.press, 0.0, "active tab must never accumulate press");
        assert!(
            all_settled,
            "active tab click must stay settled without animation frames"
        );
        let mut el =
            apply_animated_interactive_style(div(), &inactive_style, Some(&active_style), frame);
        assert_eq!(el.style().background, rest_bg);
        assert_eq!(el.style().text.color, rest_text_color);
        assert_eq!(el.style().border_color, rest_border);
    }

    let changed_on_up = InteractiveMotion::handle_pointer_up(state.flags(), true);
    assert!(!changed_on_up);

    // Moving cursor onto or off an active tab without custom `.active:hover` keeps its surface
    // bitwise-identical across intermediate hover spring frames too.
    for hover_t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
        let mut mid_hover_el = apply_animated_interactive_style(
            div(),
            &inactive_style,
            Some(&active_style),
            MotionFrame {
                hover: hover_t,
                press: 0.0,
                active: 1.0,
            },
        );
        assert_eq!(mid_hover_el.style().background, rest_bg);
        assert_eq!(mid_hover_el.style().text.color, rest_text_color);
        assert_eq!(mid_hover_el.style().border_color, rest_border);
    }
}

#[test]
fn inactive_tab_activates_without_press_flash_while_action_buttons_still_press() {
    use super::super::configure_tab_motion;
    use crate::motion::{InteractiveMotion, InteractiveMotionState};
    use crate::style_bridge::{resolve_css_motion_springs, resolve_interactive_style};
    use gpui::div;
    use std::time::{Duration, Instant};
    use vetra_core::style::parse_stylesheet;

    let sheet = parse_stylesheet(include_str!("../../../../../assets/default_theme.css"))
        .expect("parse default_theme.css");
    let inactive_style = resolve_interactive_style(&sheet, None, &["tab"]);
    let (hover_spring, active_spring) = resolve_css_motion_springs(&inactive_style.base);
    let t0 = Instant::now();

    // Clicking an inactive hovered tab activates it smoothly without press-tint overshoot.
    let mut inact_state = InteractiveMotionState::new(false, t0);
    let inact_tab = configure_tab_motion(
        InteractiveMotion::new(("tab", 2_u64), |_| div()),
        false,
        hover_spring,
        active_spring,
    );
    assert!(InteractiveMotion::handle_pointer_down(
        inact_tab.is_pressable(),
        inact_state.flags(),
        true
    ));
    let mut t_inact = t0;
    for _ in 0..16 {
        t_inact += Duration::from_millis(16);
        let _ = inact_tab.step_state(&mut inact_state, t_inact, false);
    }
    // `on_mouse_down` switches `is_active` to true; `press` stays 0.0 throughout activation.
    let activating_tab = configure_tab_motion(
        InteractiveMotion::new(("tab", 2_u64), |_| div()),
        true,
        hover_spring,
        active_spring,
    );
    let (mid_act_frame, mid_act_settled) =
        activating_tab.step_state(&mut inact_state, t_inact + Duration::from_millis(32), false);
    assert_eq!(mid_act_frame.press, 0.0);
    assert!(mid_act_frame.active > 0.05 && mid_act_frame.active < 0.99);
    assert!(!mid_act_settled);

    // Regular chrome action buttons still animate tactile press feedback on click.
    let action_btn = InteractiveMotion::new("nav-reload", |_| div());
    let mut btn_state = InteractiveMotionState::new(false, t0);
    assert!(InteractiveMotion::handle_pointer_down(
        action_btn.is_pressable(),
        btn_state.flags(),
        true
    ));
    let (btn_frame, btn_settled) =
        action_btn.step_state(&mut btn_state, t0 + Duration::from_millis(40), false);
    assert!(btn_frame.press > 0.1, "action button must still press");
    assert!(!btn_settled);
}

struct TabSwitchTestHarness {
    state: vetra_core::BrowserState,
    select_state: crate::widgets::SelectState,
    address_input: vetra_core::TextInputState,
    address_focused: bool,
    address_drag: crate::text_input::TextSelectionDrag,
    pending_reveal_tab: std::cell::Cell<Option<vetra_core::TabId>>,
    engine: super::RecordingEngine,
    script_engine: Option<vetra_core::ScriptEngine>,
}

impl TabSwitchTestHarness {
    fn ctx(&mut self) -> super::super::TabSwitchCtx<'_> {
        super::super::TabSwitchCtx {
            state: &mut self.state,
            select_state: &mut self.select_state,
            address_input: &mut self.address_input,
            address_focused: &mut self.address_focused,
            address_drag: &mut self.address_drag,
            pending_reveal_tab: &self.pending_reveal_tab,
            engine: &self.engine,
            host_attached: true,
            script_engine: &mut self.script_engine,
        }
    }
}

#[test]
fn repeated_click_on_active_tab_and_background_tab_close_skip_redundant_activation() {
    use super::RecordingEngine;
    use crate::widgets::SelectState;
    use std::cell::Cell;
    use vetra_core::{BrowserCommand, BrowserState, ScriptEngine, ScriptLogLevel, TextInputState};

    let mut state = BrowserState::default();
    let t1 = state.open_tab("https://one.example", true);
    let t2 = state.open_tab("https://two.example", false);
    let t3 = state.open_tab("https://three.example", false);
    let mut se = ScriptEngine::new().expect("script engine");
    se.load_script(
        r#"vetra.on("tab_activated", (tabId) => { vetra.log(`Activated tab #${tabId}`); });"#,
    )
    .expect("load custom tab_activated listener");

    let mut h = TabSwitchTestHarness {
        state,
        select_state: SelectState::default(),
        address_input: TextInputState::new("https://one.example"),
        address_focused: false,
        address_drag: crate::text_input::TextSelectionDrag::None,
        pending_reveal_tab: Cell::new(None),
        engine: RecordingEngine::default(),
        script_engine: Some(se),
    };

    // 1. Real switch from Tab 1 to Tab 2 activates Tab 2, updates URL, syncs engine, and emits script event once.
    let out_switch = h.ctx().activate(t2);
    assert!(out_switch.switched);
    assert!(out_switch.needs_notify);
    assert_eq!(h.address_input.text(), "https://two.example");
    assert_eq!(h.pending_reveal_tab.get(), Some(t2));
    assert_eq!(h.engine.ensure_calls.get(), 1);
    assert_eq!(h.engine.set_active_calls.get(), 1);
    assert_eq!(
        out_switch.script_commands,
        vec![BrowserCommand::Log {
            level: ScriptLogLevel::Info,
            message: format!("Activated tab #{}", t2.0)
        }]
    );

    // 2. Unsubmitted draft + click on already-active Tab 2 unfocuses without wiping draft or IPC.
    h.pending_reveal_tab.set(None);
    h.address_input
        .set_text("https://draft.example".to_string());
    h.address_focused = true;
    let out_repeat_with_focus = h.ctx().activate(t2);
    assert!(!out_repeat_with_focus.switched);
    assert!(out_repeat_with_focus.needs_notify);
    assert!(!h.address_focused);
    assert_eq!(h.address_input.text(), "https://draft.example");
    assert_eq!(h.pending_reveal_tab.get(), None);
    assert_eq!(h.engine.ensure_calls.get(), 1);
    assert_eq!(h.engine.set_active_calls.get(), 1);
    assert_eq!(out_repeat_with_focus.script_commands, []);

    // 3. Repeated click on already-active Tab 2 with nothing focused is a pure 0-work no-op.
    let out_idle_repeat = h.ctx().activate(t2);
    assert!(!out_idle_repeat.switched);
    assert!(!out_idle_repeat.needs_notify);
    assert_eq!(h.engine.ensure_calls.get(), 1);
    assert_eq!(h.engine.set_active_calls.get(), 1);
    assert_eq!(out_idle_repeat.script_commands, []);

    // 4. Closing inactive background Tab 1 does not re-activate Tab 2 or wipe address draft.
    let out_bg_close = h.ctx().close_and_sync(t1).expect("tabs remain");
    assert!(!out_bg_close.switched);
    assert!(out_bg_close.needs_notify);
    assert_eq!(h.engine.unload_calls.get(), 1);
    assert_eq!(h.engine.ensure_calls.get(), 1);
    assert_eq!(h.engine.set_active_calls.get(), 1);
    assert_eq!(h.address_input.text(), "https://draft.example");
    assert_eq!(out_bg_close.script_commands, []);

    // 5. Closing active Tab 2 switches cleanly to Tab 3, reveals Tab 3, updates URL, and emits event once.
    let out_active_close = h.ctx().close_and_sync(t2).expect("tab 3 remains");
    assert!(out_active_close.switched);
    assert!(out_active_close.needs_notify);
    assert_eq!(h.state.active_tab, Some(t3));
    assert_eq!(h.pending_reveal_tab.get(), Some(t3));
    assert_eq!(h.address_input.text(), "https://three.example");
    assert_eq!(h.engine.unload_calls.get(), 2);
    assert_eq!(h.engine.ensure_calls.get(), 2);
    assert_eq!(h.engine.set_active_calls.get(), 2);
    assert_eq!(
        out_active_close.script_commands,
        vec![BrowserCommand::Log {
            level: ScriptLogLevel::Info,
            message: format!("Activated tab #{}", t3.0)
        }]
    );
}

#[test]
fn default_init_js_is_silent_and_tab_switch_logs_at_debug_not_info() {
    use super::super::*;
    use super::{FieldCaptureSubscriber, RecordingEngine};

    let mut se = ScriptEngine::new().expect("script engine");
    let startup_cmds = se
        .load_script(include_str!("../../../../../assets/default_init.js"))
        .expect("load default_init.js");
    assert!(
        startup_cmds.is_empty(),
        "default_init.js must not emit startup commands, got {startup_cmds:?}"
    );
    let tab_cmds = se
        .emit_event(BrowserEvent::TabActivated(1))
        .expect("emit tab_activated");
    assert!(
        tab_cmds.is_empty(),
        "default_init.js must not spam script_log on tab_activated, got {tab_cmds:?}"
    );

    let mut state = BrowserState::default();
    let _t1 = state.open_tab("https://one.example", true);
    let t2 = state.open_tab("https://two.example", false);
    let mut select_state = SelectState::default();
    let mut address_input = TextInputState::new("https://one.example");
    let mut address_focused = false;
    let mut address_drag = crate::text_input::TextSelectionDrag::None;
    let pending_reveal_tab = Cell::new(None);
    let engine = RecordingEngine::default();
    let mut script_engine = Some(se);

    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = FieldCaptureSubscriber {
        field_name: "message",
        events: events.clone(),
    };

    tracing::subscriber::with_default(subscriber, || {
        tracing::callsite::rebuild_interest_cache();
        let out = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_drag: &mut address_drag,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate(t2);
        assert!(out.switched);
        assert_eq!(out.script_commands, []);

        let captured = events.lock().expect("events lock").clone();
        assert!(
            !captured.iter().any(|(lvl, _)| *lvl <= tracing::Level::INFO),
            "switching tabs must not emit INFO/WARN/ERROR logs, got {captured:?}"
        );
        assert!(
            captured
                .iter()
                .any(|(lvl, msg)| *lvl == tracing::Level::DEBUG && msg.contains("Activated tab")),
            "switching tabs must emit a DEBUG 'Activated tab' log, got {captured:?}"
        );

        events.lock().expect("events lock").clear();
        let repeat = TabSwitchCtx {
            state: &mut state,
            select_state: &mut select_state,
            address_input: &mut address_input,
            address_focused: &mut address_focused,
            address_drag: &mut address_drag,
            pending_reveal_tab: &pending_reveal_tab,
            engine: &engine,
            host_attached: true,
            script_engine: &mut script_engine,
        }
        .activate(t2);
        assert!(!repeat.switched);
        assert!(
            events.lock().expect("events lock").is_empty(),
            "clicking already-active tab must not emit any log events"
        );
    });
}

#[test]
fn emit_script_log_dispatches_each_script_level_to_matching_tracing_level() {
    use super::super::*;
    use super::FieldCaptureSubscriber;

    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = FieldCaptureSubscriber {
        field_name: "script_log",
        events: events.clone(),
    };

    tracing::subscriber::with_default(subscriber, || {
        tracing::callsite::rebuild_interest_cache();
        emit_script_log(ScriptLogLevel::Trace, "t-msg");
        emit_script_log(ScriptLogLevel::Debug, "d-msg");
        emit_script_log(ScriptLogLevel::Info, "i-msg");
        emit_script_log(ScriptLogLevel::Warn, "w-msg");
        emit_script_log(ScriptLogLevel::Error, "e-msg");
    });

    let captured = events.lock().expect("events lock").clone();
    assert_eq!(
        captured,
        vec![
            (tracing::Level::TRACE, "t-msg".to_string()),
            (tracing::Level::DEBUG, "d-msg".to_string()),
            (tracing::Level::INFO, "i-msg".to_string()),
            (tracing::Level::WARN, "w-msg".to_string()),
            (tracing::Level::ERROR, "e-msg".to_string()),
        ]
    );
}

#[test]
fn pinned_separator_preserves_exact_device_pixel_budget() {
    use super::super::{TabBarLayoutInput, gpui_round_to_device_px, snap_stroke_to_device_px};
    use crate::tab_layout::compute_tab_bar_layout_with_floors_and_separator;

    for scale_factor in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for n in [2_usize, 5, 9, 14] {
            let factors = vec![1.0_f32; n];
            let bar_inner_width_px = 1040.0;
            let gap_px = 6.0;
            let new_tab_btn_width_px = 28.0;
            let min_tab_width_px = 64.0;
            let max_tab_width_px = 240.0;
            let sep_w = snap_stroke_to_device_px(1.0, scale_factor)
                + gpui_round_to_device_px(gap_px, scale_factor) / scale_factor;

            let layout = compute_tab_bar_layout_with_floors_and_separator(
                TabBarLayoutInput {
                    bar_inner_width_px,
                    scale_factor,
                    live_tab_factors: &factors,
                    closing_ghosts_width_px: 0.0,
                    min_tab_width_px,
                    max_tab_width_px,
                    gap_px,
                    new_tab_btn_width_px,
                    scroll_btn_width_px: 24.0,
                    arrows_phase: Some(0.0),
                },
                &[],
                sep_w,
                sep_w,
            );

            let gap_dp = gpui_round_to_device_px(layout.snapped_gap_px, scale_factor);
            let sep_dp = gpui_round_to_device_px(sep_w, scale_factor);
            let viewport_dp = gpui_round_to_device_px(layout.strip_viewport_width_px, scale_factor);
            let content_dp: f32 = (0..n)
                .map(|idx| gpui_round_to_device_px(layout.tab_width_for_index(idx), scale_factor))
                .sum::<f32>()
                + vetra_core::num::usize_to_f32(n.saturating_sub(1)) * gap_dp
                + sep_dp;

            if !layout.is_scrollable {
                assert!(
                    (content_dp - viewport_dp).abs() < 1e-3,
                    "pinned separator drifted tab strip budget at sf={scale_factor}, n={n}: content_dp={content_dp} vs viewport_dp={viewport_dp}"
                );
            }
            let bar_dp = (bar_inner_width_px * scale_factor + 1e-4).floor();
            let new_tab_dp = gpui_round_to_device_px(new_tab_btn_width_px, scale_factor);
            assert!(
                viewport_dp + gap_dp + new_tab_dp <= bar_dp + 1e-3,
                "pinned separator caused overflow past bar_dp at sf={scale_factor}, n={n}"
            );
        }
    }
}

fn setup_pinned_tabs_test_window<'a>(
    cx: &'a mut gpui::TestAppContext,
    prefix: &str,
    settings: vetra_core::AppSettings,
    initial_urls: Vec<String>,
) -> (
    gpui::Entity<super::super::VetraWindow>,
    &'a mut gpui::VisualTestContext,
    std::path::PathBuf,
) {
    use super::super::*;

    let dir = std::env::temp_dir().join(format!(
        "{prefix}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let config = AppConfig {
        theme_path: dir.join("theme.css"),
        script_path: dir.join("init.js"),
        settings_path: dir.join("settings.cfg"),
        session_path: dir.join("session.cfg"),
        app_version: "test".to_string(),
        initial_urls,
    };
    let (view, vcx) = cx
        .add_window_view(move |window, cx| hub::create_test_vetra_window(config, None, window, cx));
    vcx.simulate_resize(size(px(1200.0), px(720.0)));
    vcx.run_until_parked();
    view.update(vcx, |w, cx| {
        w.apply_loaded_settings(settings, cx);
        cx.notify();
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();
    (view, vcx, dir)
}

#[gpui::test]
fn pinned_tabs_render_without_close_button_with_separator_and_middle_click_reopen(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::*;
    use vetra_core::AppSettings;

    let settings = AppSettings {
        animations: false,
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-pinned-horiz-test",
        settings,
        vec![
            "https://one.test".to_string(),
            "https://two.test".to_string(),
            "https://three.test".to_string(),
        ],
    );

    let (t1, t2, t3) = view.read_with(vcx, |w, _| {
        (w.state.tabs[0].id, w.state.tabs[1].id, w.state.tabs[2].id)
    });

    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };

    // Initially no pinned tabs: all tabs have close buttons and no separator.
    assert!(vcx.debug_bounds("tab-pinned-separator").is_none());
    assert!(bounds_of(vcx, format!("tab-close-{}", t1.0)).is_some());
    assert!(bounds_of(vcx, format!("tab-close-{}", t2.0)).is_some());
    assert!(bounds_of(vcx, format!("tab-close-{}", t3.0)).is_some());

    // Pin `t3` -> moves to index 0, loses close button, separator appears between `t3` and `t1`.
    view.update(vcx, |w, cx| w.toggle_tab_pin(t3, cx));
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let order_after_pin: Vec<(TabId, bool)> = view.read_with(vcx, |w, _| {
        w.state.tabs.iter().map(|t| (t.id, t.pinned)).collect()
    });
    assert_eq!(order_after_pin, vec![(t3, true), (t1, false), (t2, false)]);
    assert!(
        bounds_of(vcx, format!("tab-close-{}", t3.0)).is_none(),
        "pinned tab must not render a close button"
    );
    assert!(bounds_of(vcx, format!("tab-close-{}", t1.0)).is_some());
    assert!(bounds_of(vcx, format!("tab-close-{}", t2.0)).is_some());

    let sep_bounds = vcx
        .debug_bounds("tab-pinned-separator")
        .expect("separator must render between pinned and unpinned tabs");
    let t3_bounds = bounds_of(vcx, format!("tab-{}", t3.0)).expect("pinned tab bounds");
    let t1_bounds = bounds_of(vcx, format!("tab-{}", t1.0)).expect("first unpinned tab bounds");
    assert!(
        f32::from(t3_bounds.right()) <= f32::from(sep_bounds.left()) + 0.5
            && f32::from(sep_bounds.right()) <= f32::from(t1_bounds.left()) + 0.5,
        "separator ({sep_bounds:?}) must sit between pinned tab ({t3_bounds:?}) and unpinned tab ({t1_bounds:?})"
    );

    // Middle-click closes the pinned tab, and Ctrl+Shift+T restores it pinned at index 0.
    vcx.simulate_mouse_down(
        t3_bounds.center(),
        gpui::MouseButton::Middle,
        gpui::Modifiers::default(),
    );
    vcx.simulate_mouse_up(
        t3_bounds.center(),
        gpui::MouseButton::Middle,
        gpui::Modifiers::default(),
    );
    vcx.run_until_parked();
    let _ = vcx.refresh();
    assert_eq!(view.read_with(vcx, |w, _| w.state.tabs.len()), 2);
    assert!(vcx.debug_bounds("tab-pinned-separator").is_none());

    view.update(vcx, VetraWindow::reopen_closed_tab_ui);
    vcx.run_until_parked();
    let _ = vcx.refresh();
    let restored: Vec<(String, bool)> = view.read_with(vcx, |w, _| {
        w.state
            .tabs
            .iter()
            .map(|t| (t.url.clone(), t.pinned))
            .collect()
    });
    assert_eq!(
        restored,
        vec![
            ("https://three.test".to_string(), true),
            ("https://one.test".to_string(), false),
            ("https://two.test".to_string(), false),
        ]
    );
    let restored_id = view.read_with(vcx, |w, _| w.state.tabs[0].id);
    assert!(bounds_of(vcx, format!("tab-close-{}", restored_id.0)).is_none());
    assert!(vcx.debug_bounds("tab-pinned-separator").is_some());

    // Bulk close skips pinned tabs, and pinning the last unpinned tab hides the separator.
    view.update(vcx, |w, cx| w.close_other_tabs_ui(t1, cx));
    vcx.run_until_parked();
    let remaining: Vec<(TabId, bool)> = view.read_with(vcx, |w, _| {
        w.state.tabs.iter().map(|t| (t.id, t.pinned)).collect()
    });
    assert_eq!(remaining, vec![(restored_id, true), (t1, false)]);

    view.update(vcx, |w, cx| w.toggle_tab_pin(t1, cx));
    vcx.run_until_parked();
    let _ = vcx.refresh();
    assert!(vcx.debug_bounds("tab-pinned-separator").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn pinned_tabs_render_without_close_button_and_with_separator_in_vertical_strip(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: false,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: false,
                width_px: Some(220),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![
                    ToolbarItem::Back,
                    ToolbarItem::Forward,
                    ToolbarItem::Reload,
                    ToolbarItem::AddressBar,
                    ToolbarItem::Menu,
                    ToolbarItem::WindowControls,
                ],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-pinned-vert-test",
        settings,
        vec!["https://v1.test".to_string(), "https://v2.test".to_string()],
    );

    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };
    let (t1, t2) = view.read_with(vcx, |w, _| (w.state.tabs[0].id, w.state.tabs[1].id));
    assert!(vcx.debug_bounds("vtab-pinned-separator").is_none());
    assert!(bounds_of(vcx, format!("vtab-close-{}", t1.0)).is_some());
    assert!(bounds_of(vcx, format!("vtab-close-{}", t2.0)).is_some());

    // Pin `t2` -> moves to index 0, loses close button, vertical separator sits between `t2` and `t1`.
    view.update(vcx, |w, cx| w.toggle_tab_pin(t2, cx));
    vcx.run_until_parked();
    let _ = vcx.refresh();

    assert!(bounds_of(vcx, format!("vtab-close-{}", t2.0)).is_none());
    assert!(bounds_of(vcx, format!("vtab-close-{}", t1.0)).is_some());
    let sep_bounds = vcx
        .debug_bounds("vtab-pinned-separator")
        .expect("vertical pinned separator must render");
    let t2_bounds = bounds_of(vcx, format!("vtab-{}", t2.0)).expect("vertical pinned tab bounds");
    let t1_bounds = bounds_of(vcx, format!("vtab-{}", t1.0)).expect("vertical unpinned tab bounds");
    assert!(
        f32::from(t2_bounds.bottom()) <= f32::from(sep_bounds.top()) + 0.5
            && f32::from(sep_bounds.bottom()) <= f32::from(t1_bounds.top()) + 0.5,
        "vertical separator ({sep_bounds:?}) must sit between pinned row ({t2_bounds:?}) and unpinned row ({t1_bounds:?})"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tab_width_specs_and_2d_vertical_pinned_drag_helpers() {
    use super::super::*;

    // Fixed compact pinned tabs + flexible regular tabs share bar width without pixel drift.
    let specs = [
        TabWidthSpec::Fixed(PINNED_ICON_ONLY_TAB_WIDTH_PX),
        TabWidthSpec::Fixed(PINNED_ICON_ONLY_TAB_WIDTH_PX),
        TabWidthSpec::Flex { floor_px: 80.0 },
        TabWidthSpec::Flex { floor_px: 80.0 },
    ];
    let layout = compute_tab_bar_layout_with_specs(
        TabBarLayoutInput {
            bar_inner_width_px: 450.0,
            scale_factor: 1.0,
            live_tab_factors: &[1.0; 4],
            closing_ghosts_width_px: 0.0,
            min_tab_width_px: 80.0,
            max_tab_width_px: 240.0,
            gap_px: 6.0,
            new_tab_btn_width_px: 30.0,
            scroll_btn_width_px: 24.0,
            arrows_phase: None,
        },
        &specs,
        7.0,
        7.0,
    );
    let widths: Vec<f32> = specs
        .iter()
        .enumerate()
        .map(|(i, &s)| layout.resolve_tab_width_with_spec_px(i, s))
        .collect();
    assert!((widths[0] - PINNED_ICON_ONLY_TAB_WIDTH_PX).abs() < 0.01);
    assert!((widths[1] - PINNED_ICON_ONLY_TAB_WIDTH_PX).abs() < 0.01);
    assert!(widths[2] > 140.0 && widths[3] > 140.0);
    let sum = widths.iter().sum::<f32>() + 3.0 * layout.snapped_gap_px + 7.0;
    assert!((sum - layout.strip_viewport_width_px).abs() <= 1.0);

    // Vertical grid column count scales with available width (228px -> 6 tiles at 34px + 4px gap).
    assert_eq!(vertical_pinned_grid_columns(228.0, 4.0), 6);
    assert_eq!(vertical_pinned_grid_columns(168.0, 4.0), 4);
    assert_eq!(vertical_pinned_grid_columns(20.0, 4.0), 1);

    // 2D vertical pinned drag targets tiles horizontally and across rows.
    let ids = [TabId(1), TabId(2), TabId(3)];
    let rects = [
        (TabId(1), 0.0, 0.0, 100.0, 34.0),
        (TabId(2), 104.0, 0.0, 100.0, 34.0),
        (TabId(3), 0.0, 38.0, 204.0, 34.0),
    ];
    assert_eq!(
        step_vertical_pinned_2d_drag_reorder(TabId(1), 150.0, 15.0, &ids, &rects),
        Some(1)
    );
    assert_eq!(
        step_vertical_pinned_2d_drag_reorder(TabId(1), 50.0, 50.0, &ids, &rects),
        Some(2)
    );
    assert_eq!(
        step_vertical_pinned_2d_drag_reorder(TabId(1), 50.0, 15.0, &ids, &rects),
        None
    );
}

#[gpui::test]
fn pinned_icon_only_tabs_use_compact_width_toggle_title_and_mute_via_audio_badge(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::*;
    use vetra_core::AppSettings;

    let settings = AppSettings {
        animations: false,
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-pinned-icon-only-horiz-test",
        settings,
        vec![
            "https://one.test".to_string(),
            "https://two.test".to_string(),
        ],
    );
    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };
    let (t1, t2) = view.read_with(vcx, |w, _| (w.state.tabs[0].id, w.state.tabs[1].id));

    // Pin `t1` while `t2` is active: `t1` becomes compact icon-only (`~36px`), `t2` stays wide.
    view.update(vcx, |w, cx| {
        w.activate_tab(t2, cx);
        w.toggle_tab_pin(t1, cx);
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let compact_w = f32::from(
        bounds_of(vcx, format!("tab-{}", t1.0))
            .expect("pinned tab bounds")
            .size
            .width,
    );
    let regular_w = f32::from(
        bounds_of(vcx, format!("tab-{}", t2.0))
            .expect("regular tab bounds")
            .size
            .width,
    );
    assert!(
        (compact_w - PINNED_ICON_ONLY_TAB_WIDTH_PX).abs() <= 1.0,
        "pinned icon-only tab should be ~{PINNED_ICON_ONLY_TAB_WIDTH_PX}px wide, got {compact_w}"
    );
    assert!(regular_w > 120.0);

    // Audible compact pinned tab renders clickable audio badge without changing chip width.
    view.update(vcx, |w, cx| {
        w.state.set_tab_media_state(t1, true, true);
        cx.notify();
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let compact_w_audible = f32::from(
        bounds_of(vcx, format!("tab-{}", t1.0))
            .expect("audible pinned tab bounds")
            .size
            .width,
    );
    assert!(
        (compact_w_audible - compact_w).abs() <= 0.5,
        "audio badge must not resize compact pinned tab ({compact_w} -> {compact_w_audible})"
    );
    let badge_bounds = bounds_of(vcx, format!("tab-audio-badge-{}", t1.0))
        .expect("audio badge must render on audible icon-only pinned tab");

    // Clicking the badge mutes `t1` without stealing active focus from `t2`.
    vcx.simulate_mouse_down(
        badge_bounds.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.simulate_mouse_up(
        badge_bounds.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let (active_after_mute, t1_muted) = view.read_with(vcx, |w, _| {
        (
            w.state.active_tab,
            w.state
                .tabs
                .iter()
                .find(|t| t.id == t1)
                .unwrap()
                .is_audio_muted,
        )
    });
    assert_eq!(active_after_mute, Some(t2));
    assert!(t1_muted);

    // Toggling "Show title" expands the pinned tab to regular width and hides the compact badge.
    view.update(vcx, |w, cx| w.toggle_tab_pinned_show_title(t1, cx));
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let expanded_w = f32::from(
        bounds_of(vcx, format!("tab-{}", t1.0))
            .expect("titled pinned tab bounds")
            .size
            .width,
    );
    assert!(
        expanded_w > 120.0,
        "pinned tab with title should expand to regular width, got {expanded_w}"
    );
    assert!(bounds_of(vcx, format!("tab-audio-badge-{}", t1.0)).is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_icon_only_tabs_pack_into_full_width_rows_broken_by_titled_pinned_tabs(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: false,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: false,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![
                    ToolbarItem::Back,
                    ToolbarItem::Forward,
                    ToolbarItem::Reload,
                    ToolbarItem::AddressBar,
                    ToolbarItem::Menu,
                    ToolbarItem::WindowControls,
                ],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-pinned-vert-grid-test",
        settings,
        vec![
            "https://p1.test".to_string(),
            "https://p2.test".to_string(),
            "https://p3.test".to_string(),
            "https://p4.test".to_string(),
            "https://p5.test".to_string(),
            "https://u1.test".to_string(),
        ],
    );

    let (p1, p2, p3, p4, p5, u1) = view.read_with(vcx, |w, _| {
        (
            w.state.tabs[0].id,
            w.state.tabs[1].id,
            w.state.tabs[2].id,
            w.state.tabs[3].id,
            w.state.tabs[4].id,
            w.state.tabs[5].id,
        )
    });
    view.update(vcx, |w, cx| {
        for id in [p1, p2, p3, p4, p5] {
            w.toggle_tab_pin(id, cx);
        }
        w.toggle_tab_pinned_show_title(p3, cx);
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };
    let b1 = bounds_of(vcx, format!("vtab-{}", p1.0)).expect("p1");
    let b2 = bounds_of(vcx, format!("vtab-{}", p2.0)).expect("p2");
    let b3 = bounds_of(vcx, format!("vtab-{}", p3.0)).expect("p3");
    let b4 = bounds_of(vcx, format!("vtab-{}", p4.0)).expect("p4");
    let b5 = bounds_of(vcx, format!("vtab-{}", p5.0)).expect("p5");
    let bu = bounds_of(vcx, format!("vtab-{}", u1.0)).expect("u1");
    let sep = vcx
        .debug_bounds("vtab-pinned-separator")
        .expect("vertical separator");

    // Row 1: p1 and p2 share the same horizontal row and split full width evenly.
    assert!((f32::from(b1.origin.y) - f32::from(b2.origin.y)).abs() <= 0.5);
    assert!(f32::from(b1.right()) <= f32::from(b2.left()) + 0.5);
    assert!((f32::from(b1.size.width) - f32::from(b2.size.width)).abs() <= 2.0);
    assert!(f32::from(b1.size.width) < f32::from(bu.size.width) * 0.6);

    // Row 2: titled pinned tab p3 breaks the row and spans full width.
    assert!(f32::from(b3.top()) >= f32::from(b1.bottom()) - 0.5);
    assert!((f32::from(b3.size.width) - f32::from(bu.size.width)).abs() <= 2.0);

    // Row 3: p4 and p5 start a fresh horizontal row below p3 and split full width evenly.
    assert!(f32::from(b4.top()) >= f32::from(b3.bottom()) - 0.5);
    assert!((f32::from(b4.origin.y) - f32::from(b5.origin.y)).abs() <= 0.5);
    assert!(f32::from(b4.right()) <= f32::from(b5.left()) + 0.5);
    assert!((f32::from(b4.size.width) - f32::from(b5.size.width)).abs() <= 2.0);

    // Separator sits below row 3 and above unpinned tab u1.
    assert!(f32::from(b4.bottom()) <= f32::from(sep.top()) + 0.5);
    assert!(f32::from(sep.bottom()) <= f32::from(bu.top()) + 0.5);

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_grid_stays_multi_column_even_when_bar_bounds_holds_collapsed_rail_width(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::{Bounds, point, px, size};
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: false,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: false,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![
                    ToolbarItem::Back,
                    ToolbarItem::Forward,
                    ToolbarItem::Reload,
                    ToolbarItem::AddressBar,
                    ToolbarItem::Menu,
                    ToolbarItem::WindowControls,
                ],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-pinned-vert-overlay-jitter-test",
        settings,
        vec![
            "https://p1.test".to_string(),
            "https://p2.test".to_string(),
            "https://u1.test".to_string(),
        ],
    );

    let (p1, p2) = view.read_with(vcx, |w, _| (w.state.tabs[0].id, w.state.tabs[1].id));
    view.update(vcx, |w, cx| {
        w.toggle_tab_pin(p1, cx);
        w.toggle_tab_pin(p2, cx);
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    // Simulate the main window's collapsed auto-hide rail overwriting `bar_bounds`
    // with its ~34px width right before the expanded vertical strip repaints.
    view.update(vcx, |w, cx| {
        w.tab_strip.bar_bounds.set(Some(Bounds::new(
            point(px(4.0), px(40.0)),
            size(px(34.0), px(600.0)),
        )));
        cx.notify();
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };
    let b1 = bounds_of(vcx, format!("vtab-{}", p1.0)).expect("p1");
    let b2 = bounds_of(vcx, format!("vtab-{}", p2.0)).expect("p2");

    assert!(
        (f32::from(b1.origin.y) - f32::from(b2.origin.y)).abs() <= 0.5
            && f32::from(b1.right()) <= f32::from(b2.left()) + 0.5,
        "expanded vertical pinned tabs must stay side-by-side even when bar_bounds was overwritten by collapsed rail (b1={b1:?}, b2={b2:?})"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn collapsed_auto_hide_rail_does_not_overwrite_tab_bounds_while_side_overlay_is_visible(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::{Bounds, point, px, size};
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: false,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: true,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![
                    ToolbarItem::Back,
                    ToolbarItem::Forward,
                    ToolbarItem::Reload,
                    ToolbarItem::AddressBar,
                    ToolbarItem::Menu,
                    ToolbarItem::WindowControls,
                ],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-pinned-vert-rail-bounds-guard-test",
        settings,
        vec![
            "https://p1.test".to_string(),
            "https://p2.test".to_string(),
            "https://u1.test".to_string(),
        ],
    );

    let (p1, p2) = view.read_with(vcx, |w, _| (w.state.tabs[0].id, w.state.tabs[1].id));
    let overlay_bar = Bounds::new(point(px(8.0), px(40.0)), size(px(224.0), px(600.0)));
    let overlay_tile = Bounds::new(point(px(8.0), px(44.0)), size(px(110.0), px(34.0)));
    view.update(vcx, |w, cx| {
        w.toggle_tab_pin(p1, cx);
        w.toggle_tab_pin(p2, cx);
        w.chrome_metrics.left_overlay.visible = true;
        w.tab_strip.bar_bounds.set(Some(overlay_bar));
        w.tab_strip.bounds.borrow_mut().insert(p1, overlay_tile);
        cx.notify();
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let (bar_after, tile_after) = view.read_with(vcx, |w, _| {
        (
            w.tab_strip.bar_bounds.get(),
            w.tab_strip.bounds.borrow().get(&p1).copied(),
        )
    });
    assert_eq!(
        bar_after,
        Some(overlay_bar),
        "hidden collapsed rail must not overwrite expanded overlay bar_bounds"
    );
    assert_eq!(
        tile_after,
        Some(overlay_tile),
        "hidden collapsed rail must not overwrite expanded overlay tab bounds"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn drive_left_panel_to_mid_expand(
    view: &gpui::Entity<crate::window::VetraWindow>,
    vcx: &mut gpui::VisualTestContext,
) {
    view.update(vcx, |w, cx| {
        let now = std::time::Instant::now();
        let t0 = now
            .checked_sub(std::time::Duration::from_millis(64))
            .unwrap_or(now);
        let mut slide = crate::motion::TabBarSlideState::new_with_dynamics(
            false,
            crate::motion::PanelSlideDynamics::SideOverlay,
            t0,
        );
        slide.set_target(true, t0, false);
        for step_ms in [16_u64, 32, 48, 64] {
            let _ = slide.step(t0 + std::time::Duration::from_millis(step_ms), false);
        }
        let mid_phase = slide.phase();
        assert!(
            mid_phase > 0.25 && mid_phase < 0.75,
            "expected mid-expand phase in (0.25, 0.75), got {mid_phase}"
        );
        w.chrome_metrics.pointer_near_left = true;
        w.chrome_metrics
            .side_panels_collapsing_from_customize
            .insert("panel-left".to_string());
        w.chrome_metrics
            .panel_slides
            .insert("panel-left".to_string(), slide);
        cx.notify();
    });
    let _ = vcx.refresh();
}

#[gpui::test]
fn vertical_pinned_tabs_glide_in_2d_at_mid_panel_expand_without_snapping(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: true,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: true,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![
                    ToolbarItem::Back,
                    ToolbarItem::Forward,
                    ToolbarItem::Reload,
                    ToolbarItem::AddressBar,
                    ToolbarItem::Menu,
                    ToolbarItem::WindowControls,
                ],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-pinned-vert-mid-expand-glide-test",
        settings,
        vec![
            "https://p1.test".to_string(),
            "https://p2.test".to_string(),
            "https://u1.test".to_string(),
        ],
    );

    let (p1, p2) = view.read_with(vcx, |w, _| (w.state.tabs[0].id, w.state.tabs[1].id));
    view.update(vcx, |w, cx| {
        w.toggle_tab_pin(p1, cx);
        w.toggle_tab_pin(p2, cx);
    });
    drive_left_panel_to_mid_expand(&view, vcx);

    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };
    let b1 = bounds_of(vcx, format!("vtab-{}", p1.0)).expect("p1");
    let b2 = bounds_of(vcx, format!("vtab-{}", p2.0)).expect("p2");

    let dy = f32::from(b2.origin.y) - f32::from(b1.origin.y);
    let dx = f32::from(b2.origin.x) - f32::from(b1.origin.x);
    assert!(
        dy > 8.0 && dy < 30.0,
        "at expand phase 0.5, second pinned tile must be gliding vertically (not snapped to row 0 or row 1): dy={dy} (b1={b1:?}, b2={b2:?})"
    );
    assert!(
        dx > 8.0,
        "at expand phase 0.5, second pinned tile must be gliding horizontally toward column 1: dx={dx} (b1={b1:?}, b2={b2:?})"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_title_toggle_animates_lower_tabs_from_previous_position(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: true,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: false,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![
                    ToolbarItem::Back,
                    ToolbarItem::Forward,
                    ToolbarItem::Reload,
                    ToolbarItem::AddressBar,
                    ToolbarItem::Menu,
                    ToolbarItem::WindowControls,
                ],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-pinned-vert-title-reflow-test",
        settings,
        vec![
            "https://p1.test".to_string(),
            "https://p2.test".to_string(),
            "https://p3.test".to_string(),
            "https://u1.test".to_string(),
        ],
    );

    let (p1, p2, p3, u1) = view.read_with(vcx, |w, _| {
        (
            w.state.tabs[0].id,
            w.state.tabs[1].id,
            w.state.tabs[2].id,
            w.state.tabs[3].id,
        )
    });
    view.update(vcx, |w, cx| {
        w.toggle_tab_pin(p1, cx);
        w.toggle_tab_pin(p2, cx);
        w.toggle_tab_pin(p3, cx);
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };
    let bu_before = bounds_of(vcx, format!("vtab-{}", u1.0)).expect("u1 before");

    // Showing title on `p2` splits the 1-row pinned grid into 3 rows (+2 rows = +76px).
    // On the immediate next frame, `u1` must start gliding from its previous Y instead of teleporting.
    view.update(vcx, |w, cx| w.toggle_tab_pinned_show_title(p2, cx));
    let _ = vcx.refresh();

    let bu_first_frame = bounds_of(vcx, format!("vtab-{}", u1.0)).expect("u1 first frame");
    let instant_jump = (f32::from(bu_first_frame.origin.y) - f32::from(bu_before.origin.y)).abs();
    assert!(
        instant_jump < 20.0,
        "regular tab below pinned grid must glide smoothly instead of teleporting on title toggle: jump={instant_jump}px (before={bu_before:?}, first_frame={bu_first_frame:?})"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_side_panel_buttons_glide_in_2d_at_mid_panel_expand_without_snapping(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: true,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![
                    ToolbarItem::Menu,
                    ToolbarItem::History,
                    ToolbarItem::TabStrip,
                ],
                auto_hide: true,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![
                    ToolbarItem::Back,
                    ToolbarItem::Forward,
                    ToolbarItem::Reload,
                    ToolbarItem::AddressBar,
                    ToolbarItem::WindowControls,
                ],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-side-panel-btn-mid-expand-glide-test",
        settings,
        vec!["https://u1.test".to_string()],
    );

    drive_left_panel_to_mid_expand(&view, vcx);

    let (b_menu, b_hist) = view.read_with(vcx, |w, _| {
        let menu_key = crate::toolbar_drag::ToolbarItemKey {
            item: ToolbarItem::Menu,
            occurrence: 0,
        };
        let hist_key = crate::toolbar_drag::ToolbarItemKey {
            item: ToolbarItem::History,
            occurrence: 0,
        };
        let b_menu = w
            .toolbar
            .item_bounds
            .get(&menu_key)
            .and_then(|slot| *slot.borrow());
        let b_hist = w
            .toolbar
            .item_bounds
            .get(&hist_key)
            .and_then(|slot| *slot.borrow());
        (b_menu, b_hist)
    });
    let b_menu = b_menu.expect("menu button bounds");
    let b_hist = b_hist.expect("history button bounds");

    let dy = f32::from(b_hist.origin.y) - f32::from(b_menu.origin.y);
    let dx = f32::from(b_hist.origin.x) - f32::from(b_menu.origin.x);
    assert!(
        dy > 5.0 && dy < 25.0,
        "at mid expand phase, second side-panel button must glide vertically instead of snapping to row 0: dy={dy} (menu={b_menu:?}, hist={b_hist:?})"
    );
    assert!(
        dx > 8.0,
        "at mid expand phase, second side-panel button must glide horizontally toward column 1: dx={dx} (menu={b_menu:?}, hist={b_hist:?})"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn side_panel_overlay_is_flushed_by_paint_pump_and_panel_slide_keeps_ui_animating(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: true,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: true,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![ToolbarItem::AddressBar, ToolbarItem::WindowControls],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-side-overlay-paint-pump-test",
        settings,
        vec!["https://a.test".to_string()],
    );

    view.update(vcx, |w, _| {
        w.chrome_metrics.left_overlay.hwnd = 0x1234;
        w.chrome_metrics.left_overlay.visible = true;
        w.chrome_metrics.right_overlay.hwnd = 0x5678;
        w.chrome_metrics.right_overlay.visible = false;

        let now = std::time::Instant::now();
        let mut slide = crate::motion::TabBarSlideState::new_with_dynamics(
            true,
            crate::motion::PanelSlideDynamics::SideOverlay,
            now,
        );
        slide.set_target(false, now, false);
        w.chrome_metrics
            .panel_slides
            .insert("panel-left".to_string(), slide);

        let hwnds = crate::window::hub::collect_active_popup_paint_hwnds(w);
        assert!(
            hwnds.contains(&0x1234),
            "visible left side-panel overlay HWND must be flushed by central paint pump"
        );
        assert!(
            !hwnds.contains(&0x5678),
            "hidden right side-panel overlay HWND must not be flushed"
        );
        assert!(
            w.is_ui_animating(false),
            "unsettled side-panel slide must keep central pump in fast animation pacing"
        );
        assert!(!w.is_ui_animating(true));
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn regular_vertical_tab_drag_locks_horizontal_offset_to_zero(cx: &mut gpui::TestAppContext) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: true,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: false,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![ToolbarItem::AddressBar, ToolbarItem::WindowControls],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-vert-regular-tab-drag-no-x-drift-test",
        settings,
        vec![
            "https://a.test".to_string(),
            "https://b.test".to_string(),
            "https://c.test".to_string(),
        ],
    );

    view.update(vcx, |w, cx| {
        w.chrome_metrics.closing_panels.clear();
        w.chrome_metrics.panel_slides.insert(
            "panel-left".to_string(),
            crate::motion::TabBarSlideState::new(true, std::time::Instant::now()),
        );
        cx.notify();
    });
    let _ = vcx.refresh();

    let t1 = view.read_with(vcx, |w, _| w.state.tabs[0].id);
    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };
    let before = bounds_of(vcx, format!("vtab-{}", t1.0)).expect("t1 before");

    view.update(vcx, |w, cx| {
        let start_x = f32::from(before.origin.x) + 40.0;
        let start_y = f32::from(before.origin.y) + 12.0;
        w.tab_strip.drag = Some(crate::tab_layout::TabDragState {
            tab_id: t1,
            start_x,
            start_y,
            grab_offset_x: 12.0,
            grab_offset_y: 12.0,
            current_x: start_y + 24.0,
            pointer_x: start_x + 40.0,
            pointer_y: start_y + 24.0,
            grab_offset_2d_x: 40.0,
            turn_anchor_left: f32::from(before.origin.y),
            move_dir: 1,
            dragging: true,
            dirty: false,
            origin_host_id: Some(w.host_id.0),
            origin_tab_index: 0,
        });
        cx.notify();
    });
    let _ = vcx.refresh();

    let during = bounds_of(vcx, format!("vtab-{}", t1.0)).expect("t1 during drag");
    let dx = (f32::from(during.origin.x) - f32::from(before.origin.x)).abs();
    let dy = f32::from(during.origin.y) - f32::from(before.origin.y);
    assert!(
        dx < 1.0,
        "regular full-width vertical tab must not drift horizontally during drag: dx={dx} (before={before:?}, during={during:?})"
    );
    assert!(
        dy > 10.0,
        "regular vertical tab must follow vertical drag pointer: dy={dy}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn collapsed_auto_hide_rail_does_not_overwrite_vertical_scroll_while_side_overlay_is_visible(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: true,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![
                    ToolbarItem::Menu,
                    ToolbarItem::History,
                    ToolbarItem::Downloads,
                    ToolbarItem::Back,
                    ToolbarItem::TabStrip,
                ],
                auto_hide: true,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![ToolbarItem::AddressBar, ToolbarItem::WindowControls],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let urls: Vec<String> = (1..=12).map(|i| format!("https://t{i}.test")).collect();
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-vert-scroll-overlay-isolation-test",
        settings,
        urls,
    );

    // Compact window height so the 1-column collapsed rail overflows vertically.
    vcx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(360.0)));
    view.update(vcx, |w, cx| {
        for i in 0..6 {
            let id = w.state.tabs[i].id;
            w.toggle_tab_pin(id, cx);
        }
        w.chrome_metrics.left_overlay.visible = true;
        // Replace with a fresh handle simulating the overlay's own zero-overflow measurement.
        w.tab_strip.vertical_scroll = gpui::ScrollHandle::new();
        cx.notify();
    });
    let _ = vcx.refresh();

    let max_y = view.read_with(vcx, |w, _| {
        f32::from(w.tab_strip.vertical_scroll.max_offset().y)
    });
    assert!(
        max_y <= 0.5,
        "background collapsed rail must not overwrite shared vertical_scroll while side overlay is visible: max_offset.y={max_y}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_tab_strip_hides_scrollbar_gutter_during_mid_panel_expand_animation(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let settings = AppSettings {
        animations: true,
        panels: vec![
            ChromePanelConfig {
                id: "panel-left".to_string(),
                edge: PanelEdge::Left,
                items: vec![ToolbarItem::TabStrip],
                auto_hide: true,
                width_px: Some(240),
                full_height: false,
            },
            ChromePanelConfig {
                id: "url-bar".to_string(),
                edge: PanelEdge::Top,
                items: vec![ToolbarItem::AddressBar, ToolbarItem::WindowControls],
                auto_hide: false,
                width_px: None,
                full_height: false,
            },
        ],
        ..Default::default()
    };
    let urls: Vec<String> = (1..=14).map(|i| format!("https://m{i}.test")).collect();
    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-vert-scroll-mid-expand-gutter-test",
        settings,
        urls,
    );

    vcx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(360.0)));
    let regular_tab_id = view.read_with(vcx, |w, _| w.state.tabs[6].id);
    view.update(vcx, |w, cx| {
        for i in 0..6 {
            let id = w.state.tabs[i].id;
            w.toggle_tab_pin(id, cx);
        }
    });
    // First render collapsed so `vertical_scroll.max_offset().y > 0.5` is populated.
    let _ = vcx.refresh();
    let pre_max_y = view.read_with(vcx, |w, _| {
        f32::from(w.tab_strip.vertical_scroll.max_offset().y)
    });
    assert!(
        pre_max_y > 10.0,
        "expected collapsed rail to overflow vertically for the test, got {pre_max_y}"
    );

    drive_left_panel_to_mid_expand(&view, vcx);

    let bounds_of = |vcx: &mut gpui::VisualTestContext, sel: String| {
        vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
    };
    let strip_b = bounds_of(vcx, "tab-strip".to_string());
    let tab_b = bounds_of(vcx, format!("vtab-{}", regular_tab_id.0)).expect("regular tab bounds");
    let right_gap = if let Some(sb) = strip_b {
        (f32::from(sb.origin.x) + f32::from(sb.size.width))
            - (f32::from(tab_b.origin.x) + f32::from(tab_b.size.width))
    } else {
        let bar_b = view
            .read_with(vcx, |w, _| w.tab_strip.bar_bounds.get())
            .expect("bar_bounds");
        (f32::from(bar_b.origin.x) + f32::from(bar_b.size.width))
            - (f32::from(tab_b.origin.x) + f32::from(tab_b.size.width))
    };
    assert!(
        right_gap < crate::widgets::FLUENT_SCROLLBAR_THICKNESS_PX - 1.0,
        "mid-expand animation must not reserve scrollbar gutter and flicker scrollbar: right_gap={right_gap}px"
    );

    // Active vertical smooth scroll must also keep the central animation pump active.
    view.update(vcx, |w, _| {
        w.tab_strip.vertical_smooth_scroll.borrow_mut().active = true;
        assert!(
            w.is_ui_animating(false),
            "active vertical_smooth_scroll must keep UI animating"
        );
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_tab_drag_reorder_does_not_create_phantom_scrollbar_overflow(
    cx: &mut gpui::TestAppContext,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-vert-drag-phantom-scroll-test",
        AppSettings {
            animations: true,
            panels: vec![
                ChromePanelConfig {
                    id: "panel-left".to_string(),
                    edge: PanelEdge::Left,
                    items: vec![
                        ToolbarItem::Menu,
                        ToolbarItem::History,
                        ToolbarItem::TabStrip,
                    ],
                    auto_hide: false,
                    width_px: Some(240),
                    full_height: false,
                },
                ChromePanelConfig {
                    id: "url-bar".to_string(),
                    edge: PanelEdge::Top,
                    items: vec![ToolbarItem::AddressBar, ToolbarItem::WindowControls],
                    auto_hide: false,
                    width_px: None,
                    full_height: false,
                },
            ],
            ..Default::default()
        },
        (1..=10).map(|i| format!("https://d{i}.test")).collect(),
    );

    vcx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(700.0)));
    view.update(vcx, |w, cx| {
        let p0 = w.state.tabs[0].id;
        let p1 = w.state.tabs[1].id;
        let p2 = w.state.tabs[2].id;
        w.toggle_tab_pin(p0, cx);
        w.toggle_tab_pinned_show_title(p0, cx);
        w.toggle_tab_pin(p1, cx);
        w.toggle_tab_pin(p2, cx);
        cx.notify();
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    let before_max_y = view.read_with(vcx, |w, _| {
        f32::from(w.tab_strip.vertical_scroll.max_offset().y)
    });
    assert!(
        before_max_y <= 0.5,
        "expected no vertical scroll before drag, got max_offset.y={before_max_y}"
    );

    let (drag_id, swap_id, last_id) = view.read_with(vcx, |w, _| {
        (w.state.tabs[6].id, w.state.tabs[5].id, w.state.tabs[9].id)
    });
    let b_drag = vcx
        .debug_bounds(Box::leak(format!("vtab-{}", drag_id.0).into_boxed_str()))
        .expect("drag tab bounds");

    // Simulate dragging `drag_id` up across `swap_id` while the bottom tab also has a
    // positive visual offset (from `slide_offsets` or `vertical_layout_reflow`): the scroll
    // container must measure the unshifted layout height, not shifted relative children.
    view.update(vcx, |w, cx| {
        let start_x = f32::from(b_drag.origin.x) + 40.0;
        let start_y = f32::from(b_drag.origin.y) + 12.0;
        let _ = w.state.move_tab(drag_id, 5);
        w.tab_strip
            .slide_offsets
            .entry(swap_id)
            .or_default()
            .add_delta(-38.0);
        w.tab_strip
            .slide_offsets
            .entry(last_id)
            .or_default()
            .add_delta(12.0);
        w.tab_strip.drag = Some(crate::tab_layout::TabDragState {
            tab_id: drag_id,
            start_x,
            start_y,
            grab_offset_x: 12.0,
            grab_offset_y: 12.0,
            current_x: start_y - 22.0,
            pointer_x: start_x,
            pointer_y: start_y - 22.0,
            grab_offset_2d_x: 40.0,
            turn_anchor_left: f32::from(b_drag.origin.y),
            move_dir: -1,
            dragging: true,
            dirty: true,
            origin_host_id: Some(w.host_id.0),
            origin_tab_index: 6,
        });
        cx.notify();
    });
    let _ = vcx.refresh();

    let during_max_y = view.read_with(vcx, |w, _| {
        f32::from(w.tab_strip.vertical_scroll.max_offset().y)
    });
    assert!(
        during_max_y <= 0.5,
        "dragging/reordering tabs in a non-overflowing vertical strip must not produce phantom scroll overflow: max_offset.y={during_max_y}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn setup_settled_vertical_tab_strip_window<'a>(
    cx: &'a mut gpui::TestAppContext,
    prefix: &str,
    tab_count: usize,
) -> (
    gpui::Entity<super::super::VetraWindow>,
    &'a mut gpui::VisualTestContext,
    std::path::PathBuf,
) {
    use vetra_core::{AppSettings, ChromePanelConfig, PanelEdge, ToolbarItem};

    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        prefix,
        AppSettings {
            animations: true,
            panels: vec![
                ChromePanelConfig {
                    id: "panel-left".to_string(),
                    edge: PanelEdge::Left,
                    items: vec![
                        ToolbarItem::Menu,
                        ToolbarItem::History,
                        ToolbarItem::TabStrip,
                    ],
                    auto_hide: false,
                    width_px: Some(240),
                    full_height: false,
                },
                ChromePanelConfig {
                    id: "url-bar".to_string(),
                    edge: PanelEdge::Top,
                    items: vec![ToolbarItem::AddressBar, ToolbarItem::WindowControls],
                    auto_hide: false,
                    width_px: None,
                    full_height: false,
                },
            ],
            ..Default::default()
        },
        (1..=tab_count)
            .map(|i| format!("https://v{i}.test"))
            .collect(),
    );
    vcx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(700.0)));
    vcx.run_until_parked();
    view.update(vcx, |w, cx| {
        w.chrome_metrics.closing_panels.clear();
        w.chrome_metrics.panel_slides.insert(
            "panel-left".to_string(),
            crate::motion::TabBarSlideState::new(true, std::time::Instant::now()),
        );
        cx.notify();
    });
    let _ = vcx.refresh();
    (view, vcx, dir)
}

#[gpui::test]
fn vertical_tab_drag_reorder_does_not_jitter_untouched_tabs(cx: &mut gpui::TestAppContext) {
    let (view, vcx, dir) =
        setup_settled_vertical_tab_strip_window(cx, "vetra-vert-drag-no-jitter-test", 7);

    let tab_ids: Vec<_> = view.read_with(vcx, |w, _| w.state.tabs.iter().map(|t| t.id).collect());
    let (t0, t1, t2, t3, t4, t5, t6) = (
        tab_ids[0], tab_ids[1], tab_ids[2], tab_ids[3], tab_ids[4], tab_ids[5], tab_ids[6],
    );
    let bounds_of = |vcx: &mut gpui::VisualTestContext, id: vetra_core::TabId| {
        vcx.debug_bounds(Box::leak(format!("vtab-{}", id.0).into_boxed_str()))
            .expect("vtab bounds")
    };
    let (b2, b3, b6_before) = (bounds_of(vcx, t2), bounds_of(vcx, t3), bounds_of(vcx, t6));

    // Recorded resting bounds height must match outer border-box height (including 1px border).
    let recorded_h = view.read_with(vcx, |w, _| {
        f32::from(
            w.tab_strip
                .bounds
                .borrow()
                .get(&t2)
                .expect("t2 bounds")
                .size
                .height,
        )
    });
    assert!(
        (recorded_h - f32::from(b2.size.height)).abs() <= 0.1,
        "recorded vertical tab height ({recorded_h}) must match outer border-box height ({})",
        f32::from(b2.size.height)
    );

    let start_pos = gpui::point(
        b2.origin.x + gpui::px(40.0),
        b2.origin.y + b2.size.height * 0.5,
    );
    let swap_y = f32::from(b3.origin.y + b3.size.height * 0.75);
    vcx.simulate_mouse_down(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    view.update(vcx, |w, cx| {
        let mut drag = w.tab_strip.drag.expect("mouse down must start tab drag");
        drag.dragging = true;
        drag.current_x = swap_y;
        drag.pointer_y = swap_y;
        let vp = w
            .tab_strip
            .viewport_bounds
            .borrow()
            .expect("viewport bounds");
        let vp_start = f32::from(vp.origin.y);
        assert!(w.apply_tab_drag_reorder(
            &mut drag,
            1.0,
            swap_y,
            vp_start,
            vp_start + f32::from(vp.size.height),
            true,
        ));
        w.tab_strip.drag = Some(drag);
        cx.notify();
    });
    let _ = vcx.refresh();

    let (order_after, slides) = view.read_with(vcx, |w, _| {
        let order: Vec<_> = w.state.tabs.iter().map(|t| t.id).collect();
        let slides: Vec<_> = [t0, t1, t3, t4, t5, t6]
            .into_iter()
            .map(|id| (id, w.tab_strip.slide_offsets.get(&id).map_or(0.0, |s| s.x)))
            .collect();
        (order, slides)
    });
    assert_eq!((order_after[2], order_after[3]), (t3, t2));
    for (id, offset) in &slides {
        if *id == t3 {
            assert!(
                offset.abs() > 1.0,
                "swapped t3 should animate smoothly, got {offset}"
            );
        } else {
            assert!(
                offset.abs() <= 0.1,
                "untouched tab {id:?} must not jitter on vertical reorder, got {offset} (all={slides:?})"
            );
        }
    }
    let dy6 = f32::from(bounds_of(vcx, t6).origin.y) - f32::from(b6_before.origin.y);
    assert!(
        dy6.abs() <= 0.5,
        "untouched bottom tab t6 shifted by {dy6}px on swap"
    );

    vcx.simulate_mouse_up(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_tab_drag_renders_hover_shield_over_side_chrome(cx: &mut gpui::TestAppContext) {
    let (view, vcx, dir) =
        setup_settled_vertical_tab_strip_window(cx, "vetra-vert-drag-shield-test", 4);

    assert!(
        vcx.debug_bounds("chrome-side-tab-drag-shield").is_none(),
        "drag shield must not be present before drag starts"
    );

    let tab_id = view.read_with(vcx, |w, _| w.state.tabs[1].id);
    let b = vcx
        .debug_bounds(Box::leak(format!("vtab-{}", tab_id.0).into_boxed_str()))
        .expect("tab bounds");
    let start_pos = gpui::point(
        b.origin.x + gpui::px(40.0),
        b.origin.y + b.size.height * 0.5,
    );
    vcx.simulate_mouse_down(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    view.update(vcx, |w, cx| {
        if let Some(d) = w.tab_strip.drag.as_mut() {
            d.dragging = true;
        }
        cx.notify();
    });
    let _ = vcx.refresh();

    assert!(
        vcx.debug_bounds("chrome-side-tab-drag-shield").is_some(),
        "active vertical tab drag must render an occluding hover shield over side chrome"
    );

    vcx.simulate_mouse_up(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_2d_drag_updates_bounds_without_swap_back_oscillation(
    cx: &mut gpui::TestAppContext,
) {
    let (view, vcx, dir) =
        setup_settled_vertical_tab_strip_window(cx, "vetra-vert-pinned-2d-no-osc-test", 4);

    let (t_google, t_settings, t_bookmarks) = view.read_with(vcx, |w, _| {
        (w.state.tabs[0].id, w.state.tabs[1].id, w.state.tabs[2].id)
    });
    view.update(vcx, |w, cx| {
        w.toggle_tab_pin(t_google, cx);
        w.toggle_tab_pinned_show_title(t_google, cx);
        w.toggle_tab_pin(t_settings, cx);
        w.toggle_tab_pin(t_bookmarks, cx);
        cx.notify();
    });
    let _ = vcx.refresh();

    let (b_settings, b_bookmarks) = view.read_with(vcx, |w, _| {
        let map = w.tab_strip.bounds.borrow();
        (
            *map.get(&t_settings).expect("settings resting bounds"),
            *map.get(&t_bookmarks).expect("bookmarks resting bounds"),
        )
    });
    let start_pos = gpui::point(
        b_settings.origin.x + b_settings.size.width * 0.5,
        b_settings.origin.y + b_settings.size.height * 0.5,
    );
    let over_bookmarks_x = f32::from(b_bookmarks.origin.x + b_bookmarks.size.width * 0.5);
    let over_bookmarks_y = f32::from(b_bookmarks.origin.y + b_bookmarks.size.height * 0.5);

    vcx.simulate_mouse_down(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    view.update(vcx, |w, _| {
        let mut drag = w.tab_strip.drag.expect("drag started");
        drag.dragging = true;
        drag.pointer_x = over_bookmarks_x;
        drag.pointer_y = over_bookmarks_y;
        drag.current_x = over_bookmarks_y;
        let first = w.apply_tab_drag_reorder(&mut drag, 1.0, over_bookmarks_y, 0.0, 700.0, true);
        assert!(first, "dragging settings over bookmarks must swap them");
        assert_eq!(
            (w.state.tabs[1].id, w.state.tabs[2].id),
            (t_bookmarks, t_settings)
        );
        // Simulate the next 8ms poll tick BEFORE GPUI repaints: must NOT oscillate back!
        let second = w.apply_tab_drag_reorder(&mut drag, 1.0, over_bookmarks_y, 0.0, 700.0, true);
        assert!(
            !second,
            "second poll tick at the same pointer before repaint must not oscillate back"
        );
        assert_eq!(
            (w.state.tabs[1].id, w.state.tabs[2].id),
            (t_bookmarks, t_settings)
        );
        w.tab_strip.drag = Some(drag);
    });

    vcx.simulate_mouse_up(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_titled_drag_splits_icon_rows_and_reunites_symmetrically_with_reflow(
    cx: &mut gpui::TestAppContext,
) {
    let (view, vcx, dir, (t_google, t_settings, t_bookmarks, _)) =
        setup_settled_mixed_pinned_vertical_window(cx, "vetra-vert-pinned-titled-row-test");

    let (b_google, b_settings, b_bookmarks) = view.read_with(vcx, |w, _| {
        let map = w.tab_strip.bounds.borrow();
        (
            *map.get(&t_google).expect("google resting bounds"),
            *map.get(&t_settings).expect("settings resting bounds"),
            *map.get(&t_bookmarks).expect("bookmarks resting bounds"),
        )
    });
    let start_pos = gpui::point(
        b_google.origin.x + gpui::px(30.0),
        b_google.origin.y + b_google.size.height * 0.5,
    );
    vcx.simulate_mouse_down(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());

    // 1. Drag `Google` DOWN into `[Settings | Bookmarks]`: splits into `[Settings, Google, Bookmarks]`.
    let split_down_y = f32::from(b_settings.origin.y + b_settings.size.height * 0.55);
    view.update(vcx, |w, cx| {
        let mut drag = w.tab_strip.drag.expect("drag started");
        drag.dragging = true;
        drag.pointer_x = f32::from(b_settings.origin.x + gpui::px(20.0));
        drag.pointer_y = split_down_y;
        drag.current_x = split_down_y;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, split_down_y, 0.0, 700.0, true));
        assert_eq!(
            (w.state.tabs[0].id, w.state.tabs[1].id, w.state.tabs[2].id),
            (t_settings, t_google, t_bookmarks),
            "dragging titled pinned tab into a 2-icon row must insert between the icons"
        );
        assert!(
            !w.apply_tab_drag_reorder(&mut drag, 1.0, split_down_y, 0.0, 700.0, true),
            "must not oscillate on next tick at same position"
        );
        w.tab_strip.drag = Some(drag);
        cx.notify();
    });
    let _ = vcx.refresh();
    assert!(
        view.read_with(vcx, |w, _| {
            w.tab_strip.vertical_layout_reflow.borrow().is_animating()
        }),
        "vertical_layout_reflow must stay enabled when dragging a titled pinned tab"
    );

    // 2. Continue DOWN into row 2 (`Bookmarks`): reunites `[Settings | Bookmarks]` above `Google`.
    let b_bookmarks_row2 = view.read_with(vcx, |w, _| {
        *w.tab_strip
            .bounds
            .borrow()
            .get(&t_bookmarks)
            .expect("bookmarks row 2 bounds")
    });
    let below_all_y = f32::from(b_bookmarks_row2.origin.y + b_bookmarks_row2.size.height * 0.55);
    view.update(vcx, |w, cx| {
        let mut drag = w.tab_strip.drag.expect("drag still active");
        drag.pointer_y = below_all_y;
        drag.current_x = below_all_y;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, below_all_y, 0.0, 700.0, true));
        assert_eq!(
            (w.state.tabs[0].id, w.state.tabs[1].id, w.state.tabs[2].id),
            (t_settings, t_bookmarks, t_google),
        );
        assert!(!w.apply_tab_drag_reorder(&mut drag, 1.0, below_all_y, 0.0, 700.0, true));
        w.tab_strip.drag = Some(drag);
        cx.notify();
    });
    let _ = vcx.refresh();

    // 3. Drag UP into lower half of `[Settings | Bookmarks]`: splits again without jumping over Settings.
    let split_up_y = f32::from(b_google.origin.y + b_google.size.height * 1.05);
    view.update(vcx, |w, cx| {
        let mut drag = w.tab_strip.drag.expect("drag still active");
        drag.pointer_x = f32::from(b_bookmarks.origin.x + gpui::px(20.0));
        drag.pointer_y = split_up_y;
        drag.current_x = split_up_y;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, split_up_y, 0.0, 700.0, true));
        assert_eq!(
            (w.state.tabs[0].id, w.state.tabs[1].id, w.state.tabs[2].id),
            (t_settings, t_google, t_bookmarks),
        );
        assert!(!w.apply_tab_drag_reorder(&mut drag, 1.0, split_up_y, 0.0, 700.0, true));

        // 4. Continue UP into upper half of row 0: reunites `[Settings | Bookmarks]` below `Google`.
        let above_all_y = f32::from(b_google.origin.y + b_google.size.height * 0.5);
        drag.pointer_y = above_all_y;
        drag.current_x = above_all_y;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, above_all_y, 0.0, 700.0, true));
        assert_eq!(
            (w.state.tabs[0].id, w.state.tabs[1].id, w.state.tabs[2].id),
            (t_google, t_settings, t_bookmarks),
        );
        w.tab_strip.drag = Some(drag);
        cx.notify();
    });

    vcx.simulate_mouse_up(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_titled_drag_selects_split_gap_by_horizontal_pointer_position(
    cx: &mut gpui::TestAppContext,
) {
    let (view, vcx, dir) =
        setup_settled_vertical_tab_strip_window(cx, "vetra-vert-pinned-titled-3icon-test", 5);

    let (t_google, t_a, t_b, t_c) = view.read_with(vcx, |w, _| {
        (
            w.state.tabs[0].id,
            w.state.tabs[1].id,
            w.state.tabs[2].id,
            w.state.tabs[3].id,
        )
    });
    view.update(vcx, |w, cx| {
        w.toggle_tab_pin(t_google, cx);
        w.toggle_tab_pinned_show_title(t_google, cx);
        w.toggle_tab_pin(t_a, cx);
        w.toggle_tab_pin(t_b, cx);
        w.toggle_tab_pin(t_c, cx);
        cx.notify();
    });
    let _ = vcx.refresh();

    let (b_google, b_a, b_c) = view.read_with(vcx, |w, _| {
        let map = w.tab_strip.bounds.borrow();
        (
            *map.get(&t_google).expect("google bounds"),
            *map.get(&t_a).expect("a bounds"),
            *map.get(&t_c).expect("c bounds"),
        )
    });
    let start_pos = gpui::point(
        b_google.origin.x + gpui::px(24.0),
        b_google.origin.y + b_google.size.height * 0.5,
    );
    vcx.simulate_mouse_down(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());

    let row1_y = f32::from(b_a.origin.y + b_a.size.height * 0.55);
    let left_x = f32::from(b_a.origin.x + b_a.size.width * 0.4);
    let right_x = f32::from(b_c.origin.x + b_c.size.width * 0.6);

    view.update(vcx, |w, cx| {
        let mut drag = w.tab_strip.drag.expect("drag started");
        drag.dragging = true;
        // Enter `[A | B | C]` on the left half -> `[A] / Google / [B | C]`.
        drag.pointer_x = left_x;
        drag.pointer_y = row1_y;
        drag.current_x = row1_y;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, row1_y, 0.0, 700.0, true));
        assert_eq!(
            (
                w.state.tabs[0].id,
                w.state.tabs[1].id,
                w.state.tabs[2].id,
                w.state.tabs[3].id
            ),
            (t_a, t_google, t_b, t_c)
        );

        // Slide horizontally to the right half at the SAME Y -> `[A | B] / Google / [C]`.
        drag.pointer_x = right_x;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, row1_y, 0.0, 700.0, true));
        assert_eq!(
            (
                w.state.tabs[0].id,
                w.state.tabs[1].id,
                w.state.tabs[2].id,
                w.state.tabs[3].id
            ),
            (t_a, t_b, t_google, t_c)
        );
        assert!(
            !w.apply_tab_drag_reorder(&mut drag, 1.0, row1_y, 0.0, 700.0, true),
            "holding right_x must not oscillate"
        );

        // Slide horizontally back to the left half -> `[A] / Google / [B | C]`.
        drag.pointer_x = left_x;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, row1_y, 0.0, 700.0, true));
        assert_eq!(
            (
                w.state.tabs[0].id,
                w.state.tabs[1].id,
                w.state.tabs[2].id,
                w.state.tabs[3].id
            ),
            (t_a, t_google, t_b, t_c)
        );

        w.tab_strip.drag = Some(drag);
        cx.notify();
    });

    vcx.simulate_mouse_up(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    let _ = std::fs::remove_dir_all(&dir);
}

fn setup_settled_mixed_pinned_vertical_window<'a>(
    cx: &'a mut gpui::TestAppContext,
    prefix: &str,
) -> (
    gpui::Entity<crate::window::VetraWindow>,
    &'a mut gpui::VisualTestContext,
    std::path::PathBuf,
    (
        vetra_core::TabId,
        vetra_core::TabId,
        vetra_core::TabId,
        vetra_core::TabId,
    ),
) {
    let (view, vcx, dir) = setup_settled_vertical_tab_strip_window(cx, prefix, 4);
    let ids = view.read_with(vcx, |w, _| {
        (
            w.state.tabs[0].id,
            w.state.tabs[1].id,
            w.state.tabs[2].id,
            w.state.tabs[3].id,
        )
    });
    view.update(vcx, |w, cx| {
        w.toggle_tab_pin(ids.0, cx);
        w.toggle_tab_pinned_show_title(ids.0, cx);
        w.toggle_tab_pin(ids.1, cx);
        w.toggle_tab_pin(ids.2, cx);
        cx.notify();
    });
    let _ = vcx.refresh();
    view.update(vcx, |w, cx| {
        w.tab_strip
            .vertical_layout_reflow
            .borrow_mut()
            .settle_offsets();
        cx.notify();
    });
    let _ = vcx.refresh();
    (view, vcx, dir, ids)
}

#[gpui::test]
fn vertical_tab_drag_release_does_not_jump_vertically_by_x_y_delta(cx: &mut gpui::TestAppContext) {
    let (view, vcx, dir, (_, _, t_bookmarks, t_regular)) =
        setup_settled_mixed_pinned_vertical_window(cx, "vetra-vert-release-jump-test");

    // Test both a right-column pinned icon tab (x > y) and a lower regular tab (y >> x).
    for target_tab in [t_bookmarks, t_regular] {
        let b = vcx
            .debug_bounds(Box::leak(format!("vtab-{}", target_tab.0).into_boxed_str()))
            .expect("target tab bounds");
        let start_pos = gpui::point(
            b.origin.x + b.size.width * 0.5,
            b.origin.y + b.size.height * 0.5,
        );
        vcx.simulate_mouse_down(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
        view.update(vcx, |w, cx| {
            let mut drag = w.tab_strip.drag.expect("drag started");
            drag.dragging = true;
            drag.pointer_x = f32::from(start_pos.x) + 6.0;
            drag.pointer_y = f32::from(start_pos.y) + 2.0;
            drag.current_x = f32::from(start_pos.y) + 2.0;
            w.tab_strip.drag = Some(drag);
            w.finish_tab_drag(cx);
        });
        vcx.simulate_mouse_up(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());

        let slide_y = view.read_with(vcx, |w, _| {
            w.tab_strip
                .slide_offsets
                .get(&target_tab)
                .map_or(0.0, |s| s.x)
        });
        assert!(
            slide_y.abs() <= 4.0,
            "releasing vertical tab {target_tab:?} 2px from its slot must not kick slide_y by Y-X (got {slide_y})"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_icon_drag_clamps_within_strip_and_avoids_double_swap_across_titled_row(
    cx: &mut gpui::TestAppContext,
) {
    let (view, vcx, dir, (t_google, t_settings, t_bookmarks, _)) =
        setup_settled_mixed_pinned_vertical_window(cx, "vetra-vert-pinned-clamp-test");

    let (strip_left, strip_right) = view.read_with(vcx, |w, _| {
        let vp = w
            .tab_strip
            .viewport_bounds
            .borrow()
            .expect("tab strip viewport bounds");
        (
            f32::from(vp.origin.x),
            f32::from(vp.origin.x + vp.size.width),
        )
    });
    let b_google = vcx
        .debug_bounds(Box::leak(format!("vtab-{}", t_google.0).into_boxed_str()))
        .expect("google bounds");
    let b_bookmarks = vcx
        .debug_bounds(Box::leak(
            format!("vtab-{}", t_bookmarks.0).into_boxed_str(),
        ))
        .expect("bookmarks bounds");
    let start_pos = gpui::point(
        b_bookmarks.origin.x + b_bookmarks.size.width * 0.5,
        b_bookmarks.origin.y + b_bookmarks.size.height * 0.5,
    );
    vcx.simulate_mouse_down(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());

    // 1. Drag `Bookmarks` UP over the right side of `Google` so `Bookmarks` becomes alone in row 0
    //    (full-width). It must stay clamped inside `[strip_left, strip_right]` and not clip right.
    let over_google_right_x = f32::from(b_bookmarks.origin.x + b_bookmarks.size.width * 0.5);
    let over_google_y = f32::from(b_google.origin.y + b_google.size.height * 0.5);
    view.update(vcx, |w, cx| {
        let mut drag = w.tab_strip.drag.expect("drag started");
        drag.dragging = true;
        drag.pointer_x = over_google_right_x;
        drag.pointer_y = over_google_y;
        drag.current_x = over_google_y;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, over_google_y, 0.0, 700.0, true));
        assert_eq!(w.state.tabs[0].id, t_bookmarks);
        w.tab_strip.drag = Some(drag);
        cx.notify();
    });
    let _ = vcx.refresh();

    let dragged_top_bounds = vcx
        .debug_bounds(Box::leak(
            format!("vtab-{}", t_bookmarks.0).into_boxed_str(),
        ))
        .expect("dragged bookmarks bounds");
    assert!(
        f32::from(dragged_top_bounds.origin.x) >= strip_left - 0.5
            && f32::from(dragged_top_bounds.origin.x + dragged_top_bounds.size.width)
                <= strip_right + 0.5,
        "dragged full-width pinned tile must stay within strip [{strip_left}, {strip_right}], got {dragged_top_bounds:?}"
    );

    // 2. Drag `Bookmarks` BACK DOWN over the right side of `Google` (now in row 1): must land
    //    directly on the right of `Settings` (`[Google, Settings, Bookmarks]`) in ONE step without
    //    temporarily placing `Settings` on the right and swapping again on the next tick.
    let google_row1_y = view.read_with(vcx, |w, _| {
        let b = w.tab_strip.bounds.borrow()[&t_google];
        f32::from(b.origin.y + b.size.height * 0.5)
    });
    view.update(vcx, |w, cx| {
        let mut drag = w.tab_strip.drag.expect("drag still active");
        drag.pointer_x = over_google_right_x;
        drag.pointer_y = google_row1_y;
        drag.current_x = google_row1_y;
        assert!(w.apply_tab_drag_reorder(&mut drag, 1.0, google_row1_y, 0.0, 700.0, true));
        assert_eq!(
            (w.state.tabs[0].id, w.state.tabs[1].id, w.state.tabs[2].id),
            (t_google, t_settings, t_bookmarks),
            "dragging down over right side of Google must land directly at [Google, Settings, Bookmarks]"
        );
        // 3. Drag far left while in 2-tile row: tile must stay clamped inside `strip_left`.
        drag.pointer_x = strip_left + 4.0;
        w.tab_strip.drag = Some(drag);
        cx.notify();
    });
    let _ = vcx.refresh();

    let dragged_left_bounds = vcx
        .debug_bounds(Box::leak(
            format!("vtab-{}", t_bookmarks.0).into_boxed_str(),
        ))
        .expect("dragged bookmarks bounds at left edge");
    assert!(
        f32::from(dragged_left_bounds.origin.x) >= strip_left - 0.5,
        "dragged 2-tile pinned tab must not clip past strip_left ({strip_left}), got {dragged_left_bounds:?}"
    );

    vcx.simulate_mouse_up(start_pos, gpui::MouseButton::Left, gpui::Modifiers::none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_tile_width_change_animates_smoothly_via_reflow(cx: &mut gpui::TestAppContext) {
    let (view, vcx, dir, (t_google, t_settings, t_bookmarks, _)) =
        setup_settled_mixed_pinned_vertical_window(cx, "vetra-vert-pinned-width-reflow-test");

    let full_w = f32::from(
        vcx.debug_bounds(Box::leak(format!("vtab-{}", t_google.0).into_boxed_str()))
            .expect("google full width")
            .size
            .width,
    );
    let half_w = f32::from(
        vcx.debug_bounds(Box::leak(format!("vtab-{}", t_settings.0).into_boxed_str()))
            .expect("settings half width")
            .size
            .width,
    );
    assert!(
        full_w > half_w + 40.0,
        "expected full_w ({full_w}) > half_w ({half_w}) + 40"
    );

    // Move `Bookmarks` above `Google` so `Settings` transitions from a 2-tile row (`half_w`) to a
    // 1-tile row (`full_w`). On the immediate next render frame, `Settings` must still be
    // spring-morphing from `half_w` toward `full_w` instead of snapping instantaneously.
    view.update(vcx, |w, cx| {
        w.state.move_tab(t_bookmarks, 0);
        cx.notify();
    });
    let _ = vcx.refresh();

    let morphing_w = f32::from(
        vcx.debug_bounds(Box::leak(format!("vtab-{}", t_settings.0).into_boxed_str()))
            .expect("settings morphing width")
            .size
            .width,
    );
    assert!(
        morphing_w < full_w - 20.0,
        "settings tile width should spring-morph from {half_w} toward {full_w}, not snap immediately to {morphing_w}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn vertical_pinned_tab_redock_preserves_cursor_offset_and_2d_insert(cx: &mut gpui::TestAppContext) {
    let (view, vcx, dir, (t_google, t_settings, t_bookmarks, _)) =
        setup_settled_mixed_pinned_vertical_window(cx, "vetra-vert-pinned-redock-test");

    // Remove `Bookmarks` as if it were torn off into a separate window, then re-dock it into
    // row 1 to the right of `Settings` while holding LMB.
    let b_settings = vcx
        .debug_bounds(Box::leak(format!("vtab-{}", t_settings.0).into_boxed_str()))
        .expect("settings bounds");
    let b_google = vcx
        .debug_bounds(Box::leak(format!("vtab-{}", t_google.0).into_boxed_str()))
        .expect("google bounds");

    let removed_tab = view.update(vcx, |w, cx| {
        let idx = w
            .state
            .tabs
            .iter()
            .position(|t| t.id == t_bookmarks)
            .expect("bookmarks tab present");
        let tab = w.state.tabs.remove(idx);
        w.tab_strip.bounds.borrow_mut().remove(&t_bookmarks);
        cx.notify();
        tab
    });
    let _ = vcx.refresh();

    // Pointer is over the right half of `Settings` in row 1 (`ty` in row 1, `tx` near right edge).
    let pointer_x = f32::from(b_settings.origin.x + b_settings.size.width) + 60.0;
    let pointer_y = f32::from(b_settings.origin.y + b_settings.size.height * 0.5);
    let grab_y = 14.0_f32;
    let detached = super::super::tab_drag::DetachedTabDragState {
        tab_id: t_bookmarks,
        anchor_offset_x_px: 20,
        anchor_offset_y_px: 60,
        grab_offset_x: 16.0,
        grab_offset_y: grab_y,
        tab_width_px: 32.0,
        origin_host_id: None,
        origin_tab_index: 2,
        origin_window_pos_px: None,
    };

    view.update(vcx, |w, cx| {
        // 1. 2D vertical insert index: row 1 right of `Settings` -> index 2 (after Google & Settings),
        //    whereas row 0 above `Google` -> index 0.
        let idx_row0 = w.compute_transferred_tab_insert_index(
            true,
            None,
            Some((
                f32::from(b_google.origin.x) + 10.0,
                f32::from(b_google.origin.y) + 8.0,
            )),
        );
        assert_eq!(
            idx_row0, 0,
            "cursor over row 0 must insert at pinned index 0"
        );

        let idx_row1 =
            w.compute_transferred_tab_insert_index(true, None, Some((pointer_x, pointer_y)));
        assert_eq!(
            idx_row1, 2,
            "cursor over row 1 right of Settings must insert at pinned index 2"
        );

        // 2. Insert tab and seed resumed drag at `(pointer_x, pointer_y)`.
        w.state.tabs.insert(idx_row1, removed_tab);
        w.state.activate_tab(t_bookmarks);
        w.seed_resumed_transferred_tab_drag(t_bookmarks, detached, None, pointer_x, pointer_y);

        let drag = w.tab_strip.drag.expect("resumed drag active");
        assert!(
            (drag.current_x - pointer_y).abs() < 0.5,
            "vertical resumed drag must store cursor Y ({pointer_y}) in current_x, got {}",
            drag.current_x
        );
        assert!(
            (drag.grab_offset_x - grab_y).abs() < 0.5,
            "vertical resumed drag must store grab_y ({grab_y}) in grab_offset_x, got {}",
            drag.grab_offset_x
        );
        cx.notify();
    });
    let _ = vcx.refresh();

    // 3. Visual bounds of the re-docked tile must track the cursor vertically without offset.
    let visual_bounds = vcx
        .debug_bounds(Box::leak(
            format!("vtab-{}", t_bookmarks.0).into_boxed_str(),
        ))
        .expect("re-docked bookmarks bounds");
    let expected_top = pointer_y - grab_y;
    assert!(
        (f32::from(visual_bounds.origin.y) - expected_top).abs() <= 2.5,
        "re-docked vertical pinned tile must align with cursor Y (expected top {expected_top}, got {})",
        f32::from(visual_bounds.origin.y)
    );

    // 4. Detach grab metrics for a vertical pinned tile must read horizontal grab from
    //    `grab_offset_2d_x` (not vertical `grab_offset_x`) and target the vertical strip width.
    view.read_with(vcx, |w, _| {
        let mut drag = w.tab_strip.drag.expect("drag still active");
        drag.grab_offset_x = 6.0; // vertical Y offset
        drag.grab_offset_y = 6.0;
        drag.grab_offset_2d_x = 80.0; // horizontal X offset near right half
        let (src_w, target_w, target_grab_x, target_grab_y) =
            w.resolve_detached_tab_grab_metrics(drag);
        assert!(
            target_grab_x > target_w * 0.5,
            "vertical detach must use grab_offset_2d_x (80/{src_w}) rather than Y grab_offset_x (6): got target_grab_x={target_grab_x} for target_w={target_w}"
        );
        assert!((target_grab_y - 6.0).abs() < 0.1);
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn horizontal_pinned_icon_only_detach_uses_compact_target_width(cx: &mut gpui::TestAppContext) {
    use vetra_core::AppSettings;

    let (view, vcx, dir) = setup_pinned_tabs_test_window(
        cx,
        "vetra-horiz-pinned-detach-test",
        AppSettings::default(),
        vec!["https://a.test".to_string(), "https://b.test".to_string()],
    );
    vcx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(600.0)));
    view.update(vcx, |w, cx| {
        let t0 = w.state.tabs[0].id;
        w.toggle_tab_pin(t0, cx);
        cx.notify();
    });
    vcx.run_until_parked();
    let _ = vcx.refresh();

    view.read_with(vcx, |w, _| {
        let t0 = w.state.tabs[0].id;
        let compact_w = w.resolve_pinned_icon_only_tab_width_px();
        let drag = crate::tab_layout::TabDragState {
            tab_id: t0,
            start_x: 20.0,
            start_y: 16.0,
            grab_offset_x: 16.0,
            grab_offset_y: 14.0,
            current_x: 20.0,
            pointer_x: 20.0,
            pointer_y: 16.0,
            grab_offset_2d_x: 16.0,
            turn_anchor_left: 4.0,
            move_dir: 0,
            dragging: true,
            dirty: false,
            origin_host_id: Some(w.host_id.0),
            origin_tab_index: 0,
        };
        let (_, target_w, target_grab_x, _) = w.resolve_detached_tab_grab_metrics(drag);
        assert!(
            (target_w - compact_w).abs() < 0.5,
            "horizontal icon-only pinned detach must target compact width ({compact_w}), got {target_w}"
        );
        assert!(
            target_grab_x <= compact_w,
            "detached grab_x ({target_grab_x}) must stay inside compact pinned width ({compact_w})"
        );
    });

    let _ = std::fs::remove_dir_all(&dir);
}
