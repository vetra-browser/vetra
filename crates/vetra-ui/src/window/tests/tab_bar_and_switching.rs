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
