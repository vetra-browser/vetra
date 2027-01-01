use super::*;
use gpui::rgba;
use std::cell::Cell;
use std::time::{Duration, Instant};
use vetra_core::TabId;
use vetra_core::style::{Background, Color, ColorStop, LinearGradient, parse_stylesheet};

#[test]
fn effects_and_spatial_springs_settle_within_desktop_budget_and_effects_never_overshoot() {
    for (name, cfg, min_ms, max_ms) in [
        ("effects_fast", effects_fast_spring(), 70, 145),
        ("effects_standard", effects_standard_spring(), 110, 195),
    ] {
        let mut state = gpui::SpringState {
            position: 0.0,
            velocity: 0.0,
        };
        for ms in 1..=300 {
            state = cfg.step(state, 1.0, 0.001);
            assert!(
                state.position <= 1.0 + 1e-4,
                "{name} overshot 1.0 at {ms}ms: {}",
                state.position
            );
        }
        let settle_ms = cfg
            .settle_time(
                gpui::SpringState {
                    position: 0.0,
                    velocity: 0.0,
                },
                1.0,
                SPRING_SETTLE_EPSILON,
            )
            .as_millis();
        assert!(
            (min_ms..=max_ms).contains(&settle_ms),
            "{name} settle_ms={settle_ms} outside {min_ms}..={max_ms}"
        );
    }

    for (name, cfg, min_ms, max_ms) in [
        ("spatial_fast", spatial_fast_spring(), 95, 175),
        ("spatial_standard", spatial_standard_spring(), 130, 225),
    ] {
        let settle_ms = cfg
            .settle_time(
                gpui::SpringState {
                    position: 0.0,
                    velocity: 0.0,
                },
                1.0,
                SPRING_SETTLE_EPSILON,
            )
            .as_millis();
        assert!(
            (min_ms..=max_ms).contains(&settle_ms),
            "{name} settle_ms={settle_ms} outside {min_ms}..={max_ms}"
        );

        // Retargeting mid-flight must preserve positive forward velocity without snapping.
        let mid = cfg.step(
            gpui::SpringState {
                position: 0.0,
                velocity: 0.0,
            },
            1.0,
            0.035,
        );
        assert!(mid.position > 0.15 && mid.velocity > 1.0);
        let after_reverse = cfg.step(mid, 0.0, 0.002);
        assert!((after_reverse.position - mid.position).abs() < 0.15);
    }
}

#[test]
fn css_transition_specs_map_to_springs_and_honor_none_or_zero_ms() {
    let css = r"
            .fast { transition: background 90ms ease-out; }
            .slow { transition: all 320ms ease; }
            .bouncy { transition: all 200ms cubic-bezier(0.2, 1.25, 0.3, 1.0); }
            .off { transition: none; }
            .zero { transition: background 0ms linear; }
        ";
    let sheet = parse_stylesheet(css).expect("parse css");
    let init = gpui::SpringState {
        position: 0.0,
        velocity: 0.0,
    };

    let fast = spring_from_css_declaration(
        &sheet.resolve(None, &["fast"]),
        "background",
        effects_standard_spring(),
    )
    .expect("fast spring");
    let slow = spring_from_css_declaration(
        &sheet.resolve(None, &["slow"]),
        "background",
        effects_standard_spring(),
    )
    .expect("slow spring");
    assert!(
        slow.settle_time(init, 1.0, SPRING_SETTLE_EPSILON)
            > fast.settle_time(init, 1.0, SPRING_SETTLE_EPSILON) + Duration::from_millis(120)
    );

    let bouncy = spring_from_css_declaration(
        &sheet.resolve(None, &["bouncy"]),
        "background",
        effects_standard_spring(),
    )
    .expect("bouncy spring");
    let (_, damping_ratio) = bouncy.canonical();
    assert!(
        damping_ratio < 0.95,
        "overshooting cubic-bezier should map to underdamped spring, got zeta={damping_ratio}"
    );

    assert!(
        spring_from_css_declaration(
            &sheet.resolve(None, &["off"]),
            "background",
            effects_standard_spring()
        )
        .is_none()
    );
    assert!(
        spring_from_css_declaration(
            &sheet.resolve(None, &["zero"]),
            "background",
            effects_standard_spring()
        )
        .is_none()
    );
}

#[test]
fn m3_cubic_bezier_curves_are_monotonic_and_asymmetric() {
    assert!((m3_standard(0.0)).abs() < 1e-4);
    assert!((m3_standard(1.0) - 1.0).abs() < 1e-4);
    assert!(
        m3_emphasized_decelerate(0.25) > 0.60,
        "decelerate must launch fast, got {}",
        m3_emphasized_decelerate(0.25)
    );
    assert!(
        m3_emphasized_accelerate(0.50) < 0.30,
        "accelerate must start slow and exit fast, got {}",
        m3_emphasized_accelerate(0.50)
    );

    let mut prev = 0.0;
    for i in 1..=20 {
        let t = vetra_core::num::i32_to_f32(i) / 20.0;
        let y = m3_emphasized_decelerate(t);
        assert!(y >= prev - 1e-4, "non-monotonic at t={t}: {y} < {prev}");
        prev = y;
    }
}

#[test]
fn transparent_to_solid_and_solid_to_gradient_interpolation_avoid_dark_halos_and_pops() {
    let hover_bg: gpui::Hsla = rgba(0x3b_82_f6_ff).into();
    let mid = lerp_optional_hsla(None, Some(hover_bg), 0.5).expect("interpolated color");
    assert!(
        (mid.a - 0.5).abs() < 0.02,
        "expected 0.5 alpha, got {}",
        mid.a
    );
    assert!(
        (mid.l - hover_bg.l).abs() < 0.03,
        "transparent->solid must keep target lightness without black halo (got l={}, expected {})",
        mid.l,
        hover_bg.l
    );
    assert!(lerp_optional_hsla(None, Some(hover_bg), 0.0).is_none());

    let solid = Background::Solid(Color::rgb(0x20, 0x24, 0x30));
    let grad = Background::LinearGradient(LinearGradient {
        angle_deg: 135.0,
        stops: vec![
            ColorStop {
                color: Color::rgb(0x33, 0x40, 0x66),
                position: 0.0,
            },
            ColorStop {
                color: Color::rgb(0x27, 0x32, 0x52),
                position: 1.0,
            },
        ],
    });
    let blended = lerp_gpui_background(Some(&solid), Some(&grad), 0.5);
    assert!(blended.is_some(), "expected blended gradient background");
}

#[test]
fn caret_blink_holds_solid_while_typing_then_pulses_smoothly_and_respects_reduce_motion() {
    assert_eq!(caret_blink_alpha(Duration::from_millis(0), false), 1.0);
    assert_eq!(caret_blink_alpha(Duration::from_millis(350), false), 1.0);

    let dimmed = caret_blink_alpha(Duration::from_millis(950), false);
    assert!(
        dimmed < 0.30,
        "expected caret to dim smoothly during idle phase, got {dimmed}"
    );
    assert_eq!(caret_blink_alpha(Duration::from_millis(950), true), 1.0);
}

#[test]
fn tab_bar_slide_expands_cef_immediately_on_reveal_and_defers_cef_collapse_until_hidden() {
    let t0 = Instant::now();
    let mut slide = TabBarSlideState::new(false, t0);
    assert!(!slide.should_render_panel());
    assert!(!slide.cef_reserves_tab_bar());

    // Reveal: CEF reserves space immediately on frame 1 (single SetWindowPos),
    // while GPUI slides `#tab-bar` smoothly from 0.0 -> 1.0.
    slide.set_target(true, t0, false);
    assert!(slide.should_render_panel());
    assert!(slide.cef_reserves_tab_bar());
    let (p_mid, settled_mid) = slide.step(t0 + Duration::from_millis(40), false);
    assert!(p_mid > 0.1 && p_mid < 0.99 && !settled_mid);
    let (p_done, settled_done) = slide.step(t0 + Duration::from_millis(220), false);
    assert!((p_done - 1.0).abs() < 1e-3 && settled_done);

    // Hide: GPUI slides `#tab-bar` up while CEF keeps its offset until slide settles,
    // then CEF collapses in a single SetWindowPos!
    let t1 = t0 + Duration::from_millis(300);
    slide.set_target(false, t1, false);
    let (p_hiding, settled_hiding) = slide.step(t1 + Duration::from_millis(40), false);
    assert!(p_hiding > 0.05 && p_hiding < 0.95 && !settled_hiding);
    assert!(slide.should_render_panel());
    assert!(
        slide.cef_reserves_tab_bar(),
        "CEF must wait for slide-up to finish so child HWND does not clip sliding tab-bar"
    );

    let (p_hidden, settled_hidden) = slide.step(t1 + Duration::from_millis(220), false);
    assert!(p_hidden.abs() < 1e-3 && settled_hidden);
    assert!(!slide.should_render_panel());
    assert!(!slide.cef_reserves_tab_bar());
}

#[test]
fn side_overlay_slide_uses_smooth_s_curve_without_initial_spike() {
    let t0 = Instant::now();
    let mut slide = TabBarSlideState::new_with_dynamics(false, PanelSlideDynamics::SideOverlay, t0);
    slide.set_target(true, t0, false);

    // Even if the first frame arrives after a 50ms stall (e.g. popup creation), first-frame dt
    // capping + ramped lead target must prevent the panel from jumping out on frame 1.
    let (p_first, settled_first) = slide.step(t0 + Duration::from_millis(50), false);
    assert!(
        p_first < 0.08 && !settled_first,
        "expected gentle S-curve start on frame 1, got phase={p_first}"
    );

    // Step at 60fps for ~80ms: should be crisply mid-flight, not sluggish and not snapped to 1.0.
    let mut t = t0 + Duration::from_millis(50);
    let mut p_mid = p_first;
    for _ in 0..5 {
        t += Duration::from_millis(16);
        let (p, _) = slide.step(t, false);
        assert!(p >= p_mid - 1e-5, "open curve must be monotonic");
        p_mid = p;
    }
    assert!(
        p_mid > 0.35 && p_mid < 0.90,
        "expected crisp mid-flight progress after ~80ms, got phase={p_mid}"
    );

    // Step through to settle (~180ms total): reaches 1.0 cleanly with no overshoot.
    let mut settled = false;
    let mut p_last = p_mid;
    for _ in 0..16 {
        t += Duration::from_millis(16);
        let (p, s) = slide.step(t, false);
        assert!(p <= 1.0 + 1e-5);
        p_last = p;
        settled = s;
        if settled {
            break;
        }
    }
    assert!(
        settled && (p_last - 1.0).abs() < 1e-3,
        "expected settled open, got phase={p_last}, settled={settled}"
    );

    // Mid-flight close + reversal back to open must stay continuous and settle cleanly.
    slide.set_target(false, t, false);
    t += Duration::from_millis(16);
    let (p_close_1, s_close_1) = slide.step(t, false);
    assert!(p_close_1 > 0.85 && !s_close_1);
    for _ in 0..3 {
        t += Duration::from_millis(16);
        slide.step(t, false);
    }
    let p_before_reverse = slide.phase();
    assert!(p_before_reverse < 0.90 && p_before_reverse > 0.15);
    slide.set_target(true, t, false);
    for _ in 0..30 {
        t += Duration::from_millis(16);
        let (_, s) = slide.step(t, false);
        if s {
            break;
        }
    }
    assert!(slide.is_settled() && (slide.phase() - 1.0).abs() < 1e-3);

    // Reduced motion snaps immediately.
    slide.set_target(false, t, true);
    assert!(slide.is_settled() && slide.phase().abs() < 1e-5);
}

#[test]
fn closing_tab_ghost_collapses_from_measured_width_and_prunes_when_finished() {
    let t0 = Instant::now();
    let ghost = ClosingTabGhost {
        id: TabId(7),
        visual_index: 1,
        initial_width_px: 160.0,
        gap_px: 6.0,
        started_at: t0,
    };
    let (w0, margin0, op0) = ghost.metrics(t0, false);
    assert!((w0 - 160.0).abs() < 0.1);
    assert!(margin0.abs() < 0.1);
    assert!((op0 - 1.0).abs() < 0.01);

    let (w_mid, margin_mid, op_mid) = ghost.metrics(t0 + Duration::from_millis(75), false);
    assert!(w_mid < 140.0 && w_mid > 5.0);
    assert!((-6.0..0.0).contains(&margin_mid));
    assert!(op_mid < 0.9 && op_mid > 0.05);
    assert!(!ghost.is_finished(t0 + Duration::from_millis(75), false));

    assert!(ghost.is_finished(t0 + Duration::from_millis(180), false));
    assert!(ghost.is_finished(t0, true));
}

#[test]
fn fullscreen_chrome_reveal_slides_in_and_respects_reduce_motion() {
    let t0 = Instant::now();
    assert_eq!(fullscreen_chrome_reveal_phase(None, t0, false), (1.0, true));
    assert_eq!(
        fullscreen_chrome_reveal_phase(Some(t0), t0, true),
        (1.0, true)
    );

    let (p0, s0) = fullscreen_chrome_reveal_phase(Some(t0), t0, false);
    assert!(p0.abs() < 1e-4 && !s0);

    let (p_mid, s_mid) =
        fullscreen_chrome_reveal_phase(Some(t0), t0 + Duration::from_millis(70), false);
    assert!(p_mid > 0.25 && p_mid < 0.99 && !s_mid);

    let (p_end, s_end) =
        fullscreen_chrome_reveal_phase(Some(t0), t0 + Duration::from_millis(200), false);
    assert!((p_end - 1.0).abs() < 1e-4 && s_end);
}

#[test]
fn fullscreen_toast_slides_in_holds_slides_out_and_respects_reduce_motion() {
    let (p0, close0) = fullscreen_toast_phase(Duration::ZERO, false);
    assert!(p0.abs() < 1e-4 && !close0);

    let (p_enter, close_enter) = fullscreen_toast_phase(Duration::from_millis(80), false);
    assert!(p_enter > 0.2 && p_enter < 0.99 && !close_enter);

    let (p_hold, close_hold) = fullscreen_toast_phase(Duration::from_millis(600), false);
    assert!((p_hold - 1.0).abs() < 1e-4 && !close_hold);

    let exit_probe = FULLSCREEN_TOAST_ENTER + FULLSCREEN_TOAST_HOLD + Duration::from_millis(85);
    let (p_exit, close_exit) = fullscreen_toast_phase(exit_probe, false);
    assert!(p_exit > 0.05 && p_exit < 0.95 && !close_exit);

    let after_total = FULLSCREEN_TOAST_ENTER
        + FULLSCREEN_TOAST_HOLD
        + FULLSCREEN_TOAST_EXIT
        + Duration::from_millis(10);
    let (p_done, close_done) = fullscreen_toast_phase(after_total, false);
    assert!(p_done.abs() < 1e-4 && close_done);

    // With `reduce_motion`: static 1.0 during hold, then closes cleanly once hold expires.
    assert_eq!(
        fullscreen_toast_phase(Duration::from_millis(20), true),
        (1.0, false)
    );
    assert_eq!(
        fullscreen_toast_phase(FULLSCREEN_TOAST_ENTER + FULLSCREEN_TOAST_HOLD, true),
        (0.0, true)
    );
}

#[test]
fn fullscreen_toast_motion_supports_enter_hold_hover_pin_and_midflight_reversal() {
    let t0 = Instant::now();
    let mut toast = FullscreenToastMotion::new(false, t0, false);
    let (p0, anim0, close0) = toast.step(t0, false);
    assert!(p0.abs() < 1e-4 && anim0 && !close0);

    let (p_mid, anim_mid, close_mid) = toast.step(t0 + Duration::from_millis(70), false);
    assert!(p_mid > 0.25 && p_mid < 0.99 && anim_mid && !close_mid);

    let t_settled = t0 + Duration::from_millis(260);
    let (p_hold, anim_hold, close_hold) = toast.step(t_settled, false);
    assert!((p_hold - 1.0).abs() < 1e-3 && !anim_hold && !close_hold);
    assert!(toast.auto_hide_deadline().is_some());

    // Once hold expires, it begins sliding back up; entering keep-zone mid-exit reverses smoothly.
    let t_retract = t0 + FULLSCREEN_TOAST_ENTER + FULLSCREEN_TOAST_HOLD + Duration::from_millis(70);
    let (p_retract, anim_retract, close_retract) = toast.step(t_retract, false);
    assert!(p_retract > 0.05 && p_retract < 0.90 && anim_retract && !close_retract);

    assert!(toast.set_cursor_pinned(true, t_retract, false));
    assert!(toast.auto_hide_deadline().is_none());
    let (p_rev, _anim_rev, close_rev) = toast.step(t_retract + Duration::from_millis(90), false);
    assert!(
        p_rev > p_retract && !close_rev,
        "re-entering keep-zone must reverse upward retraction back down, got {p_retract} -> {p_rev}"
    );

    // Stays open indefinitely while cursor remains pinned in keep-zone.
    let t_pinned_long = t_retract + Duration::from_secs(5);
    let (p_pinned, anim_pinned, close_pinned) = toast.step(t_pinned_long, false);
    assert!((p_pinned - 1.0).abs() < 1e-3 && !anim_pinned && !close_pinned);

    // Leaving keep-zone schedules short hover-dismiss delay, then slides up and closes.
    assert!(toast.set_cursor_pinned(false, t_pinned_long, false));
    let t_after_leave =
        t_pinned_long + FULLSCREEN_TOAST_HOVER_DISMISS_DELAY + Duration::from_millis(260);
    let _ = toast.step(
        t_pinned_long + FULLSCREEN_TOAST_HOVER_DISMISS_DELAY + Duration::from_millis(20),
        false,
    );
    let (p_closed, anim_closed, close_closed) = toast.step(t_after_leave, false);
    assert!(p_closed.abs() < 1e-3 && !anim_closed && close_closed);

    // Hover-opened toast with `reduce_motion` snaps to 1.0 and closes cleanly after unpin delay.
    let mut instant_toast = FullscreenToastMotion::new(true, t0, true);
    assert_eq!(instant_toast.step(t0, true), (1.0, false, false));
    assert_eq!(
        instant_toast.step(t0 + Duration::from_secs(10), true),
        (1.0, false, false)
    );
    assert!(instant_toast.set_cursor_pinned(false, t0 + Duration::from_secs(10), true));
    assert_eq!(
        instant_toast.step(
            t0 + Duration::from_secs(10) + FULLSCREEN_TOAST_HOVER_DISMISS_DELAY,
            true
        ),
        (0.0, false, true)
    );
}

#[test]
fn fullscreen_toast_motion_dismiss_overrides_cursor_pin_and_slides_out() {
    let t0 = Instant::now();
    let mut toast = FullscreenToastMotion::new(true, t0, false);
    let t_open = t0 + Duration::from_millis(260);
    let (p_open, anim_open, close_open) = toast.step(t_open, false);
    assert!((p_open - 1.0).abs() < 1e-3 && !anim_open && !close_open);

    // User clicks `×` while cursor is hovering directly over the plaque.
    toast.dismiss(t_open, false);
    assert!(!toast.set_cursor_pinned(true, t_open + Duration::from_millis(16), false));

    let (p_mid, anim_mid, close_mid) = toast.step(t_open + Duration::from_millis(70), false);
    assert!(
        p_mid > 0.05 && p_mid < 0.90 && anim_mid && !close_mid,
        "expected smooth upward slide after dismiss, got ({p_mid}, {anim_mid}, {close_mid})"
    );

    let (p_end, anim_end, close_end) = toast.step(t_open + Duration::from_millis(260), false);
    assert!(p_end.abs() < 1e-3 && !anim_end && close_end);

    // With `reduce_motion`, dismiss closes immediately.
    let mut instant = FullscreenToastMotion::new(true, t0, true);
    instant.dismiss(t0, true);
    assert!(!instant.set_cursor_pinned(true, t0, true));
    assert_eq!(instant.step(t0, true), (0.0, false, true));
}

#[test]
fn fullscreen_top_center_trigger_is_centered_and_strictly_inside_keep_zone() {
    let w = 1920.0;
    let h = 1080.0;
    let toast_w = 280.0;

    // Top-center triggers; top-left, top-right, and lower screen do not.
    assert!(is_fullscreen_top_center_trigger(960.0, 0.0, w, h, toast_w));
    assert!(is_fullscreen_top_center_trigger(960.0, 5.0, w, h, toast_w));
    assert!(!is_fullscreen_top_center_trigger(120.0, 1.0, w, h, toast_w));
    assert!(!is_fullscreen_top_center_trigger(
        1820.0, 1.0, w, h, toast_w
    ));
    assert!(!is_fullscreen_top_center_trigger(
        960.0, 24.0, w, h, toast_w
    ));

    // Moving down from y=0 onto the toast at y=12..52 stays inside keep-zone.
    assert!(is_fullscreen_toast_keep_zone(960.0, 0.0, w, h, toast_w));
    assert!(is_fullscreen_toast_keep_zone(960.0, 32.0, w, h, toast_w));
    assert!(is_fullscreen_toast_keep_zone(960.0, 64.0, w, h, toast_w));
    assert!(!is_fullscreen_toast_keep_zone(960.0, 120.0, w, h, toast_w));

    // Every trigger point must be inside keep-zone so toast can never oscillate open/close.
    for x_step in 0..=192 {
        let x = vetra_core::num::i32_to_f32(x_step) * 10.0;
        for y in [-2.0_f32, 0.0, 3.0, 6.0] {
            if is_fullscreen_top_center_trigger(x, y, w, h, toast_w) {
                assert!(
                    is_fullscreen_toast_keep_zone(x, y, w, h, toast_w),
                    "trigger point ({x}, {y}) escaped keep-zone"
                );
            }
        }
    }
}

#[test]
fn tab_scroll_buttons_state_animates_entrance_exit_midflight_reversal_and_edge_opacity() {
    let t0 = Instant::now();
    let mut state = TabScrollButtonsState::new(t0);
    assert_eq!(state.reveal_phase(), 0.0);
    assert!(!state.should_render());
    assert!(state.is_settled());

    // Enter overflow: starts smoothly from 0.0 without instant pop, animates to 1.0.
    let p_start = state.step_reveal(true, t0, false);
    assert_eq!(p_start, 0.0);
    assert!(state.should_render());
    assert!(!state.is_settled());

    let t_mid = t0 + Duration::from_millis(55);
    let p_mid = state.step_reveal(true, t_mid, false);
    assert!(
        p_mid > 0.08 && p_mid < 0.96,
        "expected smooth scroll-button reveal at 55ms, got {p_mid}"
    );
    assert!(!state.is_settled());

    // Enabled/disabled edge opacities interpolate smoothly between 0.38 and 1.0 without overshoot.
    let (left_op_0, right_op_0) = state.step_enabled(false, true, t_mid, false);
    assert!((left_op_0 - 0.38).abs() < 1e-3);
    assert!((0.38..=1.0).contains(&right_op_0));

    let t_open = t0 + Duration::from_millis(220);
    let p_open = state.step_reveal(true, t_open, false);
    let (left_op_open, right_op_open) = state.step_enabled(false, true, t_open, false);
    assert!((p_open - 1.0).abs() < 1e-3);
    assert!((left_op_open - 0.38).abs() < 1e-3);
    assert!((right_op_open - 1.0).abs() < 1e-3);
    assert!(state.is_settled());

    // Scroll away from left edge: left arrow smoothly brightens from 0.38 -> 1.0.
    let _ = state.step_enabled(true, true, t_open, false);
    let (left_op_mid, _) =
        state.step_enabled(true, true, t_open + Duration::from_millis(40), false);
    assert!(
        left_op_mid > 0.42 && left_op_mid < 0.99,
        "expected smooth left-arrow opacity ramp, got {left_op_mid}"
    );
    let (left_op_done, _) =
        state.step_enabled(true, true, t_open + Duration::from_millis(180), false);
    assert!((left_op_done - 1.0).abs() < 1e-3);

    // Exit overflow with mid-flight check: collapses smoothly to 0.0 and stops rendering once settled.
    let t_close_0 = t_open + Duration::from_millis(180);
    let _ = state.step_reveal(false, t_close_0, false);
    let p_closing = state.step_reveal(false, t_close_0 + Duration::from_millis(55), false);
    assert!(
        p_closing > 0.04 && p_closing < 0.92 && state.should_render(),
        "expected smooth scroll-button collapse at 55ms, got {p_closing}"
    );
    let p_closed = state.step_reveal(false, t_close_0 + Duration::from_millis(220), false);
    assert_eq!(p_closed, 0.0);
    assert!(!state.should_render());
    assert!(state.is_settled());

    // `reduce_motion` snaps immediately with zero intermediate frames.
    let mut reduced = TabScrollButtonsState::new(t0);
    assert_eq!(reduced.step_reveal(true, t0, true), 1.0);
    assert_eq!(reduced.step_enabled(true, false, t0, true), (1.0, 0.38));
    assert!(reduced.is_settled());
    assert_eq!(reduced.step_reveal(false, t0, true), 0.0);
    assert!(!reduced.should_render());
    assert!(reduced.is_settled());
}

#[test]
fn reconcile_stationary_pointer_highlights_next_close_button_and_clears_stuck_press() {
    let flags = Cell::new(PointerFlags::default());

    // Next tab's close button slides under stationary in-window cursor after closing a tab:
    // flips `hovered` to true and requests one animation frame.
    assert!(reconcile_stationary_pointer(&flags, true, true, true));
    assert!(flags.get().hovered);
    // Subsequent settled frames with stationary cursor do not request redundant frames.
    assert!(!reconcile_stationary_pointer(&flags, true, true, true));

    // Element scrolls away from stationary cursor while pressed: clears `hovered`, keeps `pressed`.
    flags.set(PointerFlags {
        hovered: true,
        pressed: true,
    });
    assert!(reconcile_stationary_pointer(&flags, true, false, true));
    assert_eq!(
        flags.get(),
        PointerFlags {
            hovered: false,
            pressed: true,
        }
    );

    // Cursor outside window never triggers hover even if coordinates match.
    assert!(!reconcile_stationary_pointer(&flags, false, true, true));
    assert!(!flags.get().hovered);

    // If `WM_LBUTTONUP` was consumed by Win32's NC tracking loop or a child CEF HWND,
    // releasing the physical primary button clears `pressed` even without a `MouseUpEvent`.
    assert!(reconcile_stationary_pointer(&flags, true, false, false));
    assert_eq!(
        flags.get(),
        PointerFlags {
            hovered: false,
            pressed: false,
        }
    );

    // Dragging off a pressed button and releasing also clears `pressed` on the next move event.
    flags.set(PointerFlags {
        hovered: true,
        pressed: true,
    });
    assert!(InteractiveMotion::handle_pointer_move(&flags, false, true));
    assert_eq!(
        flags.get(),
        PointerFlags {
            hovered: false,
            pressed: true,
        }
    );
    assert!(InteractiveMotion::handle_pointer_move(&flags, false, false));
    assert_eq!(
        flags.get(),
        PointerFlags {
            hovered: false,
            pressed: false,
        }
    );
}

#[test]
fn tab_favicon_opacity_starts_steady_for_cached_tabs_and_springs_between_loaded_and_unloaded() {
    let t0 = Instant::now();
    let spring = Some(effects_standard_spring());

    // Restored unloaded background tab with cached favicon starts settled at 0.55 (no boot flash).
    let mut cached_unloaded = TabFaviconOpacityState::new_settled(true, t0);
    let (op0, settled0) = cached_unloaded.step(true, spring, t0, false);
    assert!((op0 - TAB_UNLOADED_FAVICON_OPACITY).abs() < 1e-4);
    assert!(settled0);

    // Activating it springs smoothly from 0.55 -> 1.0 and settles with zero idle frames.
    let (op_mid, settled_mid) =
        cached_unloaded.step(false, spring, t0 + Duration::from_millis(32), false);
    assert!(op_mid > TAB_UNLOADED_FAVICON_OPACITY + 0.05 && op_mid < 0.99);
    assert!(!settled_mid);

    let mut now = t0 + Duration::from_millis(32);
    let mut final_settled = false;
    let mut final_op = op_mid;
    for _ in 0..20 {
        now += Duration::from_millis(16);
        let (op, s) = cached_unloaded.step(false, spring, now, false);
        final_op = op;
        final_settled = s;
    }
    assert!((final_op - 1.0).abs() < 1e-4);
    assert!(final_settled);

    // Unloading the live tab springs smoothly from 1.0 -> 0.55.
    let (unload_mid, unload_settled) =
        cached_unloaded.step(true, spring, now + Duration::from_millis(32), false);
    assert!(unload_mid < 0.95 && unload_mid > TAB_UNLOADED_FAVICON_OPACITY + 0.01);
    assert!(!unload_settled);

    // Freshly downloaded favicon on a live tab fades in from 0.0 -> 1.0, while `reduce_motion` snaps.
    let mut fresh = TabFaviconOpacityState::new_entering(false, t0, false);
    let (f0, f_settled) = fresh.step(false, spring, t0, false);
    assert!(f0 < 0.01);
    assert!(!f_settled);

    let mut reduced = TabFaviconOpacityState::new_entering(true, t0, true);
    assert_eq!(
        reduced.step(true, spring, t0, true),
        (TAB_UNLOADED_FAVICON_OPACITY, true)
    );
    assert_eq!(reduced.step(false, spring, t0, true), (1.0, true));
}

#[test]
fn interactive_motion_first_frame_after_long_idle_does_not_skip_animation() {
    let t0 = Instant::now();
    let mut state = InteractiveMotionState::new(false, t0);
    // Settle idle frame at t0.
    let idle_motion = InteractiveMotion::new("spoiler-header", |_| gpui::div()).active(false);
    let (_, settled0) = idle_motion.step_state(&mut state, t0, false);
    assert!(settled0);

    // User reads the page for 5 seconds, then clicks to activate.
    let click_at = t0 + Duration::from_secs(5);
    let active_motion = InteractiveMotion::new("spoiler-header", |_| gpui::div()).active(true);
    let (first_frame, settled_first) = active_motion.step_state(&mut state, click_at, false);
    assert!(
        !settled_first,
        "first frame after 5s idle must remain unsettled"
    );
    assert!(
        first_frame.active < 0.35,
        "first frame after 5s idle must start smoothly near 0, got {}",
        first_frame.active
    );
}

#[test]
fn collapse_motion_animates_both_expand_and_collapse_and_preserves_mid_flight_velocity() {
    let t0 = Instant::now();
    let mut state = CollapseMotionState::new(false, t0);
    assert_eq!(
        state.step(false, None, t0, false),
        CollapseFrame {
            phase: 0.0,
            content_opacity: 0.0,
            slide_offset_px: 0.0,
            settled: true,
            should_render: false,
            explicit_extent_px: Some(0.0),
        }
    );

    // Expand after 3s idle: frame 0 mounts at 0px to measure natural height without flash.
    let open_t = t0 + Duration::from_secs(3);
    let f0 = state.step(true, None, open_t, false);
    assert!(f0.should_render);
    assert!(!f0.settled);
    assert_eq!(f0.explicit_extent_px, Some(0.0));

    // Frame 1 (+16ms) receives measured 400px height and advances smoothly.
    let f1 = state.step(true, Some(400.0), open_t + Duration::from_millis(16), false);
    assert!(f1.should_render && !f1.settled);
    let h1 = f1
        .explicit_extent_px
        .expect("animating open uses explicit height");
    assert!(
        h1 > 5.0 && h1 < 220.0,
        "expected smooth open step, got {h1}"
    );

    // Settle open over ~450ms -> releases explicit height (`None` = natural auto height).
    let mut now = open_t + Duration::from_millis(16);
    let mut last = f1;
    for _ in 0..32 {
        now += Duration::from_millis(16);
        last = state.step(true, Some(400.0), now, false);
    }
    assert!(last.settled);
    assert_eq!(last.phase, 1.0);
    assert_eq!(last.explicit_extent_px, None);

    // Collapse after 2s idle: must stay mounted (`should_render = true`) and shrink smoothly!
    let close_t = now + Duration::from_secs(2);
    let c0 = state.step(false, Some(400.0), close_t, false);
    assert!(
        c0.should_render && !c0.settled,
        "collapsing spoiler must stay mounted and animate down instead of vanishing instantly"
    );
    let hc0 = c0
        .explicit_extent_px
        .expect("collapsing spoiler uses explicit height");
    assert!(
        hc0 > 240.0 && hc0 < 400.0,
        "expected smooth first collapse step, got {hc0}"
    );

    // Mid-flight reversal: click to re-open halfway through closing.
    let c_mid = state.step(
        false,
        Some(400.0),
        close_t + Duration::from_millis(48),
        false,
    );
    let h_mid = c_mid.explicit_extent_px.unwrap();
    assert!(h_mid > 40.0 && h_mid < hc0);
    let reopen = state.step(
        true,
        Some(400.0),
        close_t + Duration::from_millis(64),
        false,
    );
    let h_reopen = reopen.explicit_extent_px.unwrap();
    assert!(h_reopen > 20.0 && h_reopen < 395.0 && !reopen.settled);

    // Settle closed completely -> unmounts (`should_render = false`).
    let mut t_end = close_t + Duration::from_millis(64);
    let mut closed = reopen;
    for _ in 0..30 {
        t_end += Duration::from_millis(16);
        closed = state.step(false, Some(400.0), t_end, false);
    }
    assert!(closed.settled);
    assert!(!closed.should_render);
    assert_eq!(closed.explicit_extent_px, Some(0.0));
}

#[test]
fn collapse_motion_settles_to_subpixel_accuracy_on_tall_spoilers() {
    let t0 = Instant::now();
    let tall_h = 4000.0_f32;
    let mut state = CollapseMotionState::new(true, t0);
    let _ = state.step(true, Some(tall_h), t0, false);

    // Step closing at 240Hz (4ms) and record the last pre-settle pixel height: on a 4000px
    // spoiler, `0.005 * 4000 = 20px` would snap 20px to 0px in one frame unless the settle
    // threshold scales to subpixel accuracy!
    let mut now = t0 + Duration::from_secs(1);
    let mut prev_h = tall_h;
    let mut settled = false;
    for _ in 0..160 {
        now += Duration::from_millis(4);
        let f = state.step(false, Some(tall_h), now, false);
        if f.settled {
            settled = true;
            break;
        }
        prev_h = f.explicit_extent_px.unwrap_or(0.0);
    }
    assert!(
        settled,
        "tall spoiler must still settle cleanly within ~640ms"
    );
    assert!(
        prev_h <= 1.0,
        "tall spoiler must glide smoothly through the bottom-corner zone down to <= 1px before settling, last pre-settle height was {prev_h}px"
    );
}

#[test]
fn collapse_motion_spoiler_expands_with_gentle_s_curve_vertical_glide_and_extent_aware_fade() {
    let t0 = Instant::now();
    let spoiler_h = 590.0_f32;
    let mut state = CollapseMotionState::new(false, t0);

    // Frame 0 mounts at 0px to measure extent.
    let open_t = t0 + Duration::from_secs(2);
    let f0 = state.step(true, None, open_t, false);
    assert_eq!(f0.explicit_extent_px, Some(0.0));
    assert!(!f0.settled);

    // Frame 1 (+16ms) and Frame 2 (+32ms) must gently lift off (unrounding the 9px corners)
    // instead of blasting past 80..220px in 1-2 frames!
    let f1 = state.step(
        true,
        Some(spoiler_h),
        open_t + Duration::from_millis(16),
        false,
    );
    let h1 = f1.explicit_extent_px.expect("frame 1 explicit height");
    assert!(
        h1 > 0.5 && h1 < 16.0,
        "frame 1 (+16ms) on 590px spoiler must start gently (< 16px), got {h1}px"
    );
    assert!(
        f1.slide_offset_px > 18.0 && f1.slide_offset_px <= 22.0,
        "expected ~20..22px initial upward content offset for downward glide, got {}",
        f1.slide_offset_px
    );

    let f2 = state.step(
        true,
        Some(spoiler_h),
        open_t + Duration::from_millis(32),
        false,
    );
    let h2 = f2.explicit_extent_px.expect("frame 2 explicit height");
    assert!(
        h2 > h1 && h2 < 32.0,
        "frame 2 (+32ms) on 590px spoiler must remain smooth (< 32px instead of ~220px jump), got {h2}px"
    );

    // At +100ms, the expanding bottom border must still be visibly sweeping across the top
    // ~80..170px viewport under the header, while uncovered rows fade rapidly toward crisp
    // legibility and continue sliding downward.
    let mut now = open_t + Duration::from_millis(32);
    let mut f_100 = f2;
    for _ in 0..4 {
        now += Duration::from_millis(17);
        f_100 = state.step(true, Some(spoiler_h), now, false);
    }
    let h_100 = f_100.explicit_extent_px.expect("100ms explicit height");
    assert!(
        h_100 > 75.0 && h_100 < 175.0,
        "at ~100ms on 590px spoiler, bottom border must still be inside visible viewport (75..175px), got {h_100}px"
    );
    assert!(
        f_100.content_opacity > f_100.phase + 0.30,
        "uncovered rows on tall spoilers must reach readable opacity faster than raw height phase ({} vs phase {})",
        f_100.content_opacity,
        f_100.phase
    );
    assert!(
        f_100.slide_offset_px > 10.0 && f_100.slide_offset_px < f1.slide_offset_px,
        "rows must still be actively gliding downward at ~100ms, got {}px",
        f_100.slide_offset_px
    );

    // Even at +200ms, the spoiler is still visibly gliding open (around mid-travel), not done!
    for _ in 0..6 {
        now += Duration::from_millis(17);
        f_100 = state.step(true, Some(spoiler_h), now, false);
    }
    let h_200 = f_100.explicit_extent_px.expect("200ms explicit height");
    assert!(
        !f_100.settled && h_200 > 240.0 && h_200 < 430.0,
        "at ~200ms on 590px spoiler, reveal must still be mid-glide (240..430px), got {h_200}px"
    );

    // Settles cleanly to natural height (`None`), opacity 1.0, slide 0.0 around ~420ms.
    let mut last = f_100;
    for _ in 0..20 {
        now += Duration::from_millis(16);
        last = state.step(true, Some(spoiler_h), now, false);
    }
    assert!(last.settled);
    assert_eq!(last.explicit_extent_px, None);
    assert_eq!(last.content_opacity, 1.0);
    assert_eq!(last.slide_offset_px, 0.0);

    // Giant 4000px spoiler (`vetra://credits` "All Rust crates") also lifts off smoothly
    // (< 25px on Frame 1 instead of jumping 550+px off-screen in 1 frame!).
    let mut giant = CollapseMotionState::new(false, t0);
    let _ = giant.step(true, None, open_t, false);
    let g1 = giant.step(
        true,
        Some(4000.0),
        open_t + Duration::from_millis(16),
        false,
    );
    let gh1 = g1.explicit_extent_px.expect("giant frame 1 height");
    assert!(
        gh1 > 1.0 && gh1 < 25.0,
        "4000px spoiler frame 1 must start smoothly (< 25px), got {gh1}px"
    );

    // Inline horizontal mode (`AnimatedHorizontalReveal` for `+` / `↻` buttons) keeps zero
    // vertical slide and crisp ~190ms response.
    let mut inline = CollapseMotionState::new_inline(false, t0);
    let _ = inline.step(true, None, open_t, false);
    let i1 = inline.step(true, Some(34.0), open_t + Duration::from_millis(16), false);
    assert_eq!(i1.slide_offset_px, 0.0);
}

#[test]
fn auto_height_spring_mounts_at_natural_height_then_holds_and_springs_on_wrap_and_unwrap() {
    let t0 = Instant::now();
    let mut state = AutoHeightSpringState::new(t0);

    // 1. Initial mount before `prepaint` has measured (`None`) lays out at natural `auto`
    //    height (`None`) with zero idle frames.
    assert_eq!(state.step(None, t0, false), (None, true));
    assert_eq!(state.target_height_px(), None);
    assert!(!AutoHeightSpringState::needs_reframe(
        None,
        Some(30.0),
        false
    ));

    // 2. Once `prepaint` has recorded 30.0px (1-line chip row), the next layout locks onto
    //    `Some(30.0)` while settled so any subsequent `flex_wrap` line break never flashes
    //    a 1-frame jump before springing.
    let t1 = t0 + Duration::from_millis(500);
    assert_eq!(state.step(Some(30.0), t1, false), (Some(30.0), true));
    assert_eq!(state.target_height_px(), Some(30.0));
    assert!(!AutoHeightSpringState::needs_reframe(
        state.target_height_px(),
        Some(30.0),
        false
    ));
    assert!(AutoHeightSpringState::needs_reframe(
        state.target_height_px(),
        Some(64.0),
        false
    ));

    // 3. After a 5s idle pause, wrapping to 2 lines (64.0px) caps wake-up `dt <= 1/60s` and
    //    interpolates smoothly upward without overshoot.
    let t_wrap = t1 + Duration::from_secs(5);
    let (h_first, settled_first) = state.step(Some(64.0), t_wrap, false);
    let h1 = h_first.expect("wrapping row must drive explicit spring height");
    assert!(
        !settled_first && h1 > 30.5 && h1 < 38.0,
        "first frame after wrap must step smoothly from 30px without snapping to 64px, got ({h1}, {settled_first})"
    );

    let mut now = t_wrap;
    let mut h_mid = h1;
    for _ in 0..3 {
        now += Duration::from_millis(16);
        let (h_opt, s) = state.step(Some(64.0), now, false);
        let h = h_opt.expect("mid-flight spring height");
        assert!(!s && h > h_mid && h <= 64.05);
        h_mid = h;
    }
    assert!(h_mid > 42.0 && h_mid < 62.0);

    // 4. Mid-flight reversal (unwrapping back to 30.0px while still expanding) preserves
    //    momentum without snapping and settles cleanly back to 30.0px.
    now += Duration::from_millis(16);
    let (h_rev_opt, s_rev) = state.step(Some(30.0), now, false);
    let h_rev = h_rev_opt.expect("reversal must stay spring-controlled");
    assert!(
        !s_rev && (h_rev - h_mid).abs() < 10.0,
        "mid-flight reversal must preserve continuous position from {h_mid}, got {h_rev}"
    );
    let mut last = (h_rev_opt, s_rev);
    for _ in 0..24 {
        now += Duration::from_millis(16);
        last = state.step(Some(30.0), now, false);
    }
    assert_eq!(last, (Some(30.0), true));

    // 5. Settle at 2-line height (64.0px), then after idle unwrap back to 30.0px smoothly.
    for _ in 0..24 {
        now += Duration::from_millis(16);
        last = state.step(Some(64.0), now, false);
    }
    assert_eq!(last, (Some(64.0), true));

    let t_unwrap = now + Duration::from_secs(3);
    let (hu0_opt, su0) = state.step(Some(30.0), t_unwrap, false);
    let hu0 = hu0_opt.expect("unwrapping row must drive explicit spring height");
    assert!(
        !su0 && hu0 < 63.5 && hu0 > 56.0,
        "first frame after unwrap must shrink smoothly from 64px without snapping to 30px, got ({hu0}, {su0})"
    );
    now = t_unwrap;
    for _ in 0..24 {
        now += Duration::from_millis(16);
        last = state.step(Some(30.0), now, false);
    }
    assert_eq!(last, (Some(30.0), true));

    // 6. `reduce_motion` bypasses explicit height holding and never requests animation frames.
    assert_eq!(state.step(Some(64.0), now, true), (None, true));
    assert!(!AutoHeightSpringState::needs_reframe(
        Some(30.0),
        Some(64.0),
        true
    ));
}

#[test]
fn modal_motion_state_animates_entrance_settles_zero_idle_and_animates_exit() {
    let t0 = Instant::now();
    let mut modal = ModalMotionState::new(t0, false);
    let f0 = modal.step(t0, false);
    assert!(f0.phase.abs() < 1e-4);
    assert!((f0.y_offset_px - MODAL_SLIDE_OFFSET_PX).abs() < 1e-3);
    assert!(f0.animating && !f0.should_close);

    let mut now = t0;
    for _ in 0..3 {
        now += Duration::from_millis(16);
        let _ = modal.step(now, false);
    }
    let f_mid = modal.step(now, false);
    assert!(
        f_mid.phase > 0.35 && f_mid.phase < 0.95 && f_mid.animating && !f_mid.should_close,
        "expected mid-entrance modal frame, got {f_mid:?}"
    );
    assert!(f_mid.y_offset_px > 0.2 && f_mid.y_offset_px < MODAL_SLIDE_OFFSET_PX);

    for _ in 0..16 {
        now += Duration::from_millis(16);
        let _ = modal.step(now, false);
    }
    let f_open = modal.step(now, false);
    assert!((f_open.phase - 1.0).abs() < 1e-4);
    assert!(f_open.y_offset_px.abs() < 1e-4);
    assert!(!f_open.animating && !f_open.should_close);

    // Sitting idle for 8 seconds before closing must cap first-frame wake `dt` and animate out
    // smoothly rather than snapping straight to 0.0 on the first frame.
    let t_idle = now + Duration::from_secs(8);
    assert!(modal.begin_close(t_idle, false));
    assert!(!modal.begin_close(t_idle, false));
    assert!(modal.is_closing());

    let f_exit_first = modal.step(t_idle + Duration::from_millis(32), false);
    assert!(
        f_exit_first.phase > 0.45
            && f_exit_first.phase < 0.95
            && f_exit_first.animating
            && !f_exit_first.should_close,
        "first exit frame after idle pause must not snap closed, got {f_exit_first:?}"
    );

    now = t_idle + Duration::from_millis(32);
    let mut f_last = f_exit_first;
    for _ in 0..16 {
        now += Duration::from_millis(16);
        f_last = modal.step(now, false);
    }
    assert!(
        f_last.phase.abs() < 1e-4
            && (f_last.y_offset_px - MODAL_SLIDE_OFFSET_PX).abs() < 1e-3
            && !f_last.animating
            && f_last.should_close,
        "expected settled closed modal frame, got {f_last:?}"
    );
}

#[test]
fn modal_motion_state_reverses_smoothly_when_closed_mid_entrance_and_honors_reduce_motion() {
    let t0 = Instant::now();
    let mut modal = ModalMotionState::new(t0, false);
    let mut now = t0;
    for _ in 0..3 {
        now += Duration::from_millis(16);
        let _ = modal.step(now, false);
    }
    let mid = modal.step(now, false);
    assert!(mid.phase > 0.3 && mid.phase < 0.85);

    assert!(modal.begin_close(now, false));
    now += Duration::from_millis(16);
    let rev = modal.step(now, false);
    assert!(
        (rev.phase - mid.phase).abs() < 0.28 && rev.animating && !rev.should_close,
        "mid-flight close must reverse smoothly without jumping to 0 or 1: mid={mid:?}, rev={rev:?}"
    );

    let mut last = rev;
    for _ in 0..16 {
        now += Duration::from_millis(16);
        last = modal.step(now, false);
    }
    assert!(last.phase.abs() < 1e-4 && !last.animating && last.should_close);

    let mut instant = ModalMotionState::new(t0, true);
    let fi = instant.step(t0, true);
    assert_eq!(fi.phase, 1.0);
    assert_eq!(fi.y_offset_px, 0.0);
    assert!(!fi.animating && !fi.should_close);

    assert!(instant.begin_close(t0, true));
    let fc = instant.step(t0, true);
    assert_eq!(fc.phase, 0.0);
    assert_eq!(fc.y_offset_px, MODAL_SLIDE_OFFSET_PX);
    assert!(!fc.animating && fc.should_close);
}

#[test]
fn modal_motion_restart_entrance_resets_hidden_pre_show_frames() {
    let t0 = Instant::now();
    let mut modal = ModalMotionState::new(t0, false);

    // Simulate hidden `WindowKind::PopUp` draw/resize frames before `attach_host` reveals the HWND.
    let pre = modal.step(t0 + Duration::from_millis(24), false);
    assert!(pre.phase > 0.1, "expected pre-show step to advance spring");

    // Re-anchoring entrance when the modal actually attaches and shows must start cleanly from
    // `phase == 0.0` and `y_offset_px == MODAL_SLIDE_OFFSET_PX` rather than jumping mid-curve.
    let t_show = t0 + Duration::from_millis(40);
    modal.restart_entrance(t_show, false);
    let f_first = modal.step(t_show, false);
    assert!(
        f_first.phase.abs() < 1e-4
            && (f_first.y_offset_px - MODAL_SLIDE_OFFSET_PX).abs() < 1e-3
            && f_first.animating,
        "restart_entrance must reset pre-show spring progress to Frame 0, got {f_first:?}"
    );
}

#[test]
fn modal_motion_reopen_keeps_settled_open_modal_flicker_free_and_reverses_mid_exit() {
    let t0 = Instant::now();
    let mut modal = ModalMotionState::new(t0, false);
    let mut now = t0;
    for _ in 0..24 {
        now += Duration::from_millis(16);
        let _ = modal.step(now, false);
    }
    let settled = modal.step(now, false);
    assert!((settled.phase - 1.0).abs() < 1e-4 && !settled.animating);

    // Switching from one tab with an open dialog to another tab with an open dialog must keep
    // phase at 1.0 and y_offset_px at 0.0 with zero dip or flicker.
    now += Duration::from_millis(50);
    modal.reopen(now, false);
    assert!((modal.current_phase() - 1.0).abs() < 1e-4);
    let after_swap = modal.step(now, false);
    assert_eq!(after_swap.phase, 1.0);
    assert_eq!(after_swap.y_offset_px, 0.0);
    assert!(!after_swap.animating && !after_swap.should_close);

    // Starting exit (switching to a tab without a dialog) and then switching back mid-fade
    // must smoothly reverse back toward 1.0 from the current mid-exit phase without dropping to 0.
    assert!(modal.begin_close(now, false));
    for _ in 0..2 {
        now += Duration::from_millis(16);
        let _ = modal.step(now, false);
    }
    let mid_exit = modal.step(now, false);
    assert!(
        mid_exit.phase > 0.20 && mid_exit.phase < 0.90 && mid_exit.animating,
        "expected mid-exit phase, got {mid_exit:?}"
    );

    modal.reopen(now, false);
    assert!(!modal.is_closing());
    assert!(
        (modal.current_phase() - mid_exit.phase).abs() < 1e-3,
        "reopen must preserve exact mid-exit phase without resetting to 0"
    );
    let mut prev_phase = mid_exit.phase;
    for _ in 0..24 {
        now += Duration::from_millis(16);
        let f = modal.step(now, false);
        assert!(
            f.phase >= prev_phase - 0.05 && !f.should_close,
            "reopen must rebound smoothly without dipping to 0: prev={prev_phase}, cur={f:?}"
        );
        prev_phase = f.phase;
    }
    let reopened = modal.step(now, false);
    assert!((reopened.phase - 1.0).abs() < 1e-4 && !reopened.animating && !reopened.should_close);
}

#[test]
fn inline_width_spring_mounts_at_target_then_morphs_smoothly_across_label_changes() {
    let mut now = Instant::now();
    let mut ws = InlineWidthSpringState::new();

    // First appearance while opening locks immediately onto target width (`52.0`) so
    // `AnimatedHorizontalReveal` handles the `0 -> width` entrance without double-springing.
    assert_eq!(ws.step(52.0, now, false), (52.0, true));

    // After an idle pause, stepping from "90%" (`52.0`) to "110%" (`59.0`) caps first-frame `dt`
    // and smoothly interpolates toward `59.0` without overshoot.
    now += Duration::from_secs(3);
    let (w1, settled1) = ws.step(59.0, now, false);
    assert!(
        !settled1 && w1 > 52.0 && w1 < 59.0,
        "expected smooth first step between 52 and 59, got w1={w1}, settled={settled1}"
    );
    let mut prev = w1;
    let mut final_settled = false;
    for _ in 0..24 {
        now += Duration::from_millis(16);
        let (w, settled) = ws.step(59.0, now, false);
        assert!(
            w >= prev - 0.01 && w <= 59.05,
            "width must increase monotonically without overshoot: prev={prev}, cur={w}"
        );
        prev = w;
        if settled {
            final_settled = true;
            assert!((w - 59.0).abs() < 1e-3);
            break;
        }
    }
    assert!(
        final_settled,
        "InlineWidthSpringState must settle within ~380ms"
    );

    // Resetting when the pill finishes closing allows the next open at a different width (`64.0`)
    // to mount cleanly at `64.0` without sliding from the old `59.0`.
    ws.reset();
    now += Duration::from_secs(1);
    assert_eq!(ws.step(64.0, now, false), (64.0, true));
}

#[test]
fn popup_motion_state_caps_first_frame_dt_across_swapchain_stalls_on_enter_and_exit() {
    let t0 = Instant::now();
    let mut motion = PopupMotionState::new(true);
    assert_eq!(motion.opacity(), 0.0);
    assert!(!motion.is_closing());

    motion.begin_enter(t0);
    // Simulate a 50ms DXGI swapchain/window setup delay before Frame 0 paints: Frame 0 must NOT
    // leap straight to ~80% opacity (`m3_standard(50/140)`), preventing the 1-frame pop-in flash.
    let f0 = motion.step(t0 + Duration::from_millis(50));
    assert!(
        f0.phase > 0.0 && f0.phase < 0.16 && f0.animating && !f0.should_close,
        "first enter frame after setup stall must stay near start of curve, got {f0:?}"
    );

    let mut now = t0 + Duration::from_millis(50);
    let mut prev = f0.phase;
    let mut entered_settled = false;
    for _ in 0..16 {
        now += Duration::from_millis(16);
        let f = motion.step(now);
        assert!(
            f.phase >= prev - 1e-4 && f.phase <= 1.0,
            "enter phase must advance monotonically: prev={prev}, cur={f:?}"
        );
        prev = f.phase;
        if !f.animating {
            entered_settled = true;
            assert!((f.phase - 1.0).abs() < 1e-4);
            break;
        }
    }
    assert!(entered_settled, "popup entrance must settle to 1.0");

    // Simulate closing while opening a sibling popup blocks the UI thread for 45ms in `open_window`:
    // the exiting popup must NOT skip half its 100ms fade-out before painting its first exit frame.
    assert!(motion.begin_exit(now));
    let e0 = motion.step(now + Duration::from_millis(45));
    assert!(
        e0.phase > 0.90 && e0.phase < 1.0 && e0.animating && !e0.should_close,
        "first exit frame after sibling open_window stall must start near 1.0, got {e0:?}"
    );

    now += Duration::from_millis(45);
    let mut prev_exit = e0.phase;
    let mut exited = false;
    for _ in 0..14 {
        now += Duration::from_millis(16);
        let f = motion.step(now);
        assert!(
            f.phase <= prev_exit + 1e-4 && f.phase >= 0.0,
            "exit phase must decay monotonically: prev={prev_exit}, cur={f:?}"
        );
        prev_exit = f.phase;
        if f.should_close {
            exited = true;
            assert!(f.phase.abs() < 1e-4 && !f.animating);
            break;
        }
    }
    assert!(exited, "popup exit must reach 0.0 and signal should_close");

    // Mid-enter exit must decay smoothly from the partial phase without snapping to 1.0 or 0.0.
    let mut mid = PopupMotionState::new(true);
    mid.begin_enter(now);
    let _ = mid.step(now + Duration::from_millis(8));
    let m1 = mid.step(now + Duration::from_millis(24));
    assert!(m1.phase > 0.20 && m1.phase < 0.75);
    assert!(mid.begin_exit(now + Duration::from_millis(24)));
    let me0 = mid.step(now + Duration::from_millis(32));
    assert!(
        me0.phase < m1.phase && me0.phase > m1.phase * 0.80 && !me0.should_close,
        "mid-enter exit must start from partial phase {}, got {me0:?}",
        m1.phase
    );
}

#[gpui::test]
fn interactive_motion_suppresses_hover_during_external_file_drag(cx: &mut gpui::TestAppContext) {
    use gpui::{
        Context, ExternalPaths, FileDropEvent, IntoElement, ParentElement, Render, Styled, Window,
        div, point, px,
    };
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;

    struct HoverProbeView {
        max_hover: Rc<Cell<f32>>,
    }

    impl Render for HoverProbeView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let max_hover = self.max_hover.clone();
            div()
                .size_full()
                .child(InteractiveMotion::new("drag-hover-probe", move |frame| {
                    if frame.hover > max_hover.get() {
                        max_hover.set(frame.hover);
                    }
                    div().w(px(120.0)).h(px(32.0))
                }))
        }
    }

    let max_hover = Rc::new(Cell::new(0.0_f32));
    let max_hover_view = max_hover.clone();
    let window = cx.add_window(move |_window, _cx| HoverProbeView {
        max_hover: max_hover_view,
    });
    cx.run_until_parked();

    let drag_pos = point(px(40.0), px(16.0));
    window
        .update(cx, |_, window, cx| {
            let _ = window.dispatch_event(
                gpui::PlatformInput::FileDrop(FileDropEvent::Entered {
                    position: drag_pos,
                    paths: ExternalPaths(vec![PathBuf::from("demo.png")].into()),
                }),
                cx,
            );
            let _ = window.dispatch_event(
                gpui::PlatformInput::FileDrop(FileDropEvent::Pending { position: drag_pos }),
                cx,
            );
        })
        .expect("dispatch file drag");
    cx.run_until_parked();

    assert!(
        max_hover.get() < 0.01,
        "hover must stay suppressed during external file drag, got {}",
        max_hover.get()
    );
}

#[test]
fn address_url_reveal_springs_on_focus_and_blur_and_snaps_on_text_change() {
    let t0 = Instant::now();
    let url = "https://www.example.com/docs/page";
    let mut anim = AddressUrlRevealState::new(t0);

    // Initial unfocused frame starts settled at 0.0.
    let f0 = anim.step(url, AddressUrlRevealTarget::Unfocused, true, t0, false);
    assert_eq!(f0.reveal_t, 0.0);
    assert_eq!(f0.color_t, 0.0);
    assert!(f0.settled);

    // Pressing on an unfocused address bar brightens dimmed text immediately while holding reveal at 0.0.
    let mut t = t0 + Duration::from_secs(10);
    let f_hold_start = anim.step(url, AddressUrlRevealTarget::BrightenedOnly, true, t, false);
    assert_eq!(f_hold_start.reveal_t, 0.0);
    assert!(f_hold_start.color_t < 0.5 && !f_hold_start.settled);
    for _ in 0..3 {
        t += Duration::from_millis(16);
        let f = anim.step(url, AddressUrlRevealTarget::BrightenedOnly, true, t, false);
        assert_eq!(f.reveal_t, 0.0);
        assert!(f.color_t > 0.05);
    }

    // Releasing starts the reveal spring from 0.0 -> 1.0 while color continues smoothly.
    t += Duration::from_millis(16);
    let f_focus_start = anim.step(url, AddressUrlRevealTarget::Revealed, true, t, false);
    assert!(f_focus_start.reveal_t < 0.5 && !f_focus_start.settled);

    // Mid-flight after ~45ms is strictly between 0 and 1.
    let mut v_mid = f_focus_start.reveal_t;
    for _ in 0..3 {
        t += Duration::from_millis(16);
        let f = anim.step(url, AddressUrlRevealTarget::Revealed, true, t, false);
        v_mid = f.reveal_t;
    }
    assert!(
        v_mid > 0.1 && v_mid < 0.99,
        "expected mid-flight, got {v_mid}"
    );

    // Mid-flight blur reverses smoothly instead of snapping to 0.0.
    t += Duration::from_millis(16);
    let f_rev = anim.step(url, AddressUrlRevealTarget::Unfocused, true, t, false);
    assert!(
        f_rev.reveal_t > 0.05 && !f_rev.settled,
        "expected smooth reversal, got {}",
        f_rev.reveal_t
    );

    // Eventually settles at 0.0 when unfocused.
    let mut last = f_rev;
    for _ in 0..40 {
        t += Duration::from_millis(16);
        last = anim.step(url, AddressUrlRevealTarget::Unfocused, true, t, false);
        if last.settled {
            break;
        }
    }
    assert_eq!(last.reveal_t, 0.0);
    assert_eq!(last.color_t, 0.0);
    assert!(last.settled);

    // Changing text (tab switch or typing) snaps immediately to target without replaying animation.
    let f_edit = anim.step(
        "https://rust-lang.org",
        AddressUrlRevealTarget::Revealed,
        true,
        t,
        false,
    );
    assert_eq!(f_edit.reveal_t, 1.0);
    assert_eq!(f_edit.color_t, 1.0);
    assert!(f_edit.settled);

    // reduce_motion snaps immediately on focus/blur transitions.
    let f_rm = anim.step(
        "https://rust-lang.org",
        AddressUrlRevealTarget::Unfocused,
        true,
        t + Duration::from_millis(16),
        true,
    );
    assert_eq!(f_rm.reveal_t, 0.0);
    assert_eq!(f_rm.color_t, 0.0);
    assert!(f_rm.settled);
}

#[test]
fn folder_icon_morph_and_animated_phase_transition_smoothly_and_honor_reduce_motion() {
    let closed = sample_folder_icon_morph(0.0);
    assert!((closed.closed_opacity - 1.0).abs() < 1e-5);
    assert!((closed.closed_scale - 1.0).abs() < 1e-5);
    assert!(closed.open_opacity.abs() < 1e-5);
    assert!(closed.chevron_rotation_rad.abs() < 1e-5);

    let mid = sample_folder_icon_morph(0.5);
    assert!((mid.closed_opacity - 0.5).abs() < 1e-5);
    assert!((mid.open_opacity - 0.5).abs() < 1e-5);
    assert!(mid.closed_scale < 1.0 && mid.open_scale < 1.0);
    assert!((mid.chevron_rotation_rad - std::f32::consts::FRAC_PI_4).abs() < 1e-5);

    let open = sample_folder_icon_morph(1.0);
    assert!(open.closed_opacity.abs() < 1e-5);
    assert!((open.open_opacity - 1.0).abs() < 1e-5);
    assert!((open.open_scale - 1.0).abs() < 1e-5);
    assert!((open.chevron_rotation_rad - std::f32::consts::FRAC_PI_2).abs() < 1e-5);

    let mut t = Instant::now();
    let mut st = AnimatedPhaseState::new(0.0, t);
    let (p0, settled0) = st.step(0.0, Some(spatial_fast_spring()), t, false);
    assert_eq!(p0, 0.0);
    assert!(settled0);

    t += Duration::from_millis(16);
    let (p1, settled1) = st.step(1.0, Some(spatial_fast_spring()), t, false);
    assert!(p1 > 0.05 && p1 < 0.95 && !settled1);

    let mut p_end = p1;
    let mut settled_end = false;
    for _ in 0..30 {
        t += Duration::from_millis(16);
        let (p, s) = st.step(1.0, Some(spatial_fast_spring()), t, false);
        p_end = p;
        settled_end = s;
        if s {
            break;
        }
    }
    assert_eq!(p_end, 1.0);
    assert!(settled_end);

    t += Duration::from_millis(16);
    let (p_rm, settled_rm) = st.step(0.0, Some(spatial_fast_spring()), t, true);
    assert_eq!(p_rm, 0.0);
    assert!(settled_rm);
}
