use gpui::SpringConfig;
use std::time::{Duration, Instant};
use vetra_core::style::StyleDeclaration;

/// Settling tolerance for normalized `0.0..=1.0` UI spring channels.
pub const SPRING_SETTLE_EPSILON: f32 = 0.005;

/// Resting opacity for a cached site favicon on an unloaded tab.
pub const TAB_UNLOADED_FAVICON_OPACITY: f32 = 0.55;

/// Duration of oneshot popup / dropdown reveal animations.
pub const POPUP_ENTER_DURATION: Duration = Duration::from_millis(140);

/// Duration of oneshot popup / submenu exit animations.
pub const POPUP_EXIT_DURATION: Duration = Duration::from_millis(100);

/// Duration of internal `vetra://...` page and modal dialog entrance animations.
pub const PAGE_ENTER_DURATION: Duration = Duration::from_millis(180);

/// Vertical slide distance (in logical pixels) for modal dialog entrance and exit transitions.
pub const MODAL_SLIDE_OFFSET_PX: f32 = 8.0;

/// Duration of closing-tab collapse animation (fast M3 accelerate exit).
pub const TAB_CLOSE_DURATION: Duration = Duration::from_millis(145);

/// Duration of oneshot icon feedback spins (`Reload`).
pub const ICON_SPIN_DURATION: Duration = Duration::from_millis(280);

/// Duration of cross-morphing icon swaps (`Reload` <-> `Stop`).
pub const ICON_SWAP_DURATION: Duration = Duration::from_millis(190);

/// Sampled transform/opacity channels for a cross-morphing icon swap (`0.0..=1.0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconSwapSample {
    pub out_opacity: f32,
    pub out_scale: f32,
    pub out_rotation_rad: f32,
    pub in_opacity: f32,
    pub in_scale: f32,
    pub in_rotation_rad: f32,
}

/// Sampled transform/opacity channels for a folder disclosure row (`phase` in `0.0..=1.0`):
/// clockwise `0..90 deg` chevron rotation and smooth `Folder` <-> `FolderOpen` cross-morph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FolderIconMorphSample {
    pub closed_opacity: f32,
    pub closed_scale: f32,
    pub open_opacity: f32,
    pub open_scale: f32,
    pub chevron_rotation_rad: f32,
}

/// Evaluates spring-driven channels for folder disclosure (`Folder` <-> `FolderOpen`
/// plus `0..90 deg` clockwise chevron rotation).
#[must_use]
pub fn sample_folder_icon_morph(phase: f32) -> FolderIconMorphSample {
    let t = phase.clamp(0.0, 1.0);
    FolderIconMorphSample {
        closed_opacity: 1.0 - t,
        closed_scale: 1.0 - 0.16 * t,
        open_opacity: t,
        open_scale: 0.84 + 0.16 * t,
        chevron_rotation_rad: t * std::f32::consts::FRAC_PI_2,
    }
}

/// Evaluates overlapping outgoing/incoming channels for a directional icon morph.
#[must_use]
pub fn sample_icon_swap(t: f32, clockwise: bool) -> IconSwapSample {
    let t = t.clamp(0.0, 1.0);
    let dir = if clockwise { 1.0 } else { -1.0 };

    let out_phase = (t / 0.55).clamp(0.0, 1.0);
    let out_e = m3_emphasized_accelerate(out_phase);

    let in_phase = ((t - 0.15) / 0.85).clamp(0.0, 1.0);
    let in_e = m3_emphasized_decelerate(in_phase);

    IconSwapSample {
        out_opacity: 1.0 - out_e,
        out_scale: 1.0 - 0.45 * out_e,
        out_rotation_rad: dir * std::f32::consts::FRAC_PI_2 * out_e,
        in_opacity: in_e,
        in_scale: 0.55 + 0.45 * in_e,
        in_rotation_rad: -dir * std::f32::consts::FRAC_PI_2 * (1.0 - in_e),
    }
}

/// Duration the address-bar text caret remains solid (`alpha = 1.0`) after input activity.
pub const CARET_SOLID_HOLD: Duration = Duration::from_millis(420);

/// Period of smooth address-bar caret breathing once idle.
pub const CARET_BLINK_PERIOD: Duration = Duration::from_millis(1060);

/// Duration of `#chrome` top-down slide reveal when exiting fullscreen.
pub const FULLSCREEN_CHROME_REVEAL_DURATION: Duration = Duration::from_millis(170);

/// Slide-down entrance duration of the floating fullscreen hint pill.
pub const FULLSCREEN_TOAST_ENTER: Duration = Duration::from_millis(180);

/// Steady hold duration of the floating fullscreen hint pill before retracting.
pub const FULLSCREEN_TOAST_HOLD: Duration = Duration::from_millis(2200);

/// Slide-up exit duration of the floating fullscreen hint pill.
pub const FULLSCREEN_TOAST_EXIT: Duration = Duration::from_millis(170);

/// Dwell delay before retracting the fullscreen hint banner after the cursor leaves the top-center zone.
pub const FULLSCREEN_TOAST_HOVER_DISMISS_DELAY: Duration = Duration::from_millis(450);

/// Resting logical distance from the top monitor edge to the fullscreen hint card.
pub const FULLSCREEN_TOAST_TOP_OFFSET_PX: f32 = 12.0;

/// Fixed logical height of the fullscreen hint card (`WindowKind::PopUp` matches this 1:1).
pub const FULLSCREEN_TOAST_HEIGHT_PX: f32 = 40.0;

/// Vertical trigger strip thickness at the top-center edge of a fullscreen monitor.
pub const FULLSCREEN_TOP_TRIGGER_Y_PX: f32 = 6.0;

/// Critically damped ($\zeta = 1.0$, ~105ms settle) spring for hover, press tint, and focus borders.
#[must_use]
pub const fn effects_fast_spring() -> SpringConfig {
    // omega_0 = 70.8 -> settle ~= 7.43 / 70.8 ~= 105ms, c = 2 * 1.0 * 70.8 = 141.6
    SpringConfig::new(5012.64, 141.6, 1.0)
}

/// Critically damped ($\zeta = 1.0$, ~148ms settle) spring for active state and track fills.
#[must_use]
pub const fn effects_standard_spring() -> SpringConfig {
    // omega_0 = 50.2 -> settle ~= 7.43 / 50.2 ~= 148ms, c = 2 * 1.0 * 50.2 = 100.4
    SpringConfig::new(2520.04, 100.4, 1.0)
}

/// Fast spatial spring ($\zeta \approx 0.94$, ~135ms settle) for switch thumbs, chevrons, and press response.
#[must_use]
pub const fn spatial_fast_spring() -> SpringConfig {
    // omega_0 = 49.0, zeta = 0.94 -> k = 2401.0, c = 2 * 0.94 * 49.0 = 92.12
    SpringConfig::new(2401.0, 92.12, 1.0)
}

/// Standard spatial spring ($\zeta \approx 0.94$, ~175ms settle) for tab reveal and panel slide.
#[must_use]
pub const fn spatial_standard_spring() -> SpringConfig {
    // omega_0 = 38.0, zeta = 0.94 -> k = 1444.0, c = 2 * 0.94 * 38.0 = 71.44
    SpringConfig::new(1444.0, 71.44, 1.0)
}

/// Critically damped ($\zeta = 1.0$, ~165ms settle) spring for modal dialog and scrim entrances.
#[must_use]
pub const fn modal_enter_spring() -> SpringConfig {
    // omega_0 = 45.0 -> settle ~= 7.43 / 45.0 ~= 165ms, c = 2 * 1.0 * 45.0 = 90.0
    SpringConfig::new(2025.0, 90.0, 1.0)
}

/// Critically damped ($\zeta = 1.0$, ~125ms settle) spring for crisp modal dialog and scrim exits.
#[must_use]
pub const fn modal_exit_spring() -> SpringConfig {
    // omega_0 = 59.4 -> settle ~= 7.43 / 59.4 ~= 125ms, c = 2 * 1.0 * 59.4 = 118.8
    SpringConfig::new(3528.36, 118.8, 1.0)
}

/// Builds a physical `SpringConfig` calibrated to settle within `duration_ms` at `SPRING_SETTLE_EPSILON`.
/// Returns `None` when `duration_ms == 0` (instant snap).
#[must_use]
pub fn spring_for_duration_ms(duration_ms: u32, damping_ratio: f32) -> Option<SpringConfig> {
    if duration_ms == 0 {
        return None;
    }
    let duration_secs = (vetra_core::num::u32_to_f32(duration_ms) / 1000.0).clamp(0.03, 5.0);
    let zeta = damping_ratio.clamp(0.50, 1.0);
    let settle_factor = if zeta >= 0.999 { 7.43 } else { 6.25 / zeta };
    let omega = settle_factor / duration_secs;
    Some(SpringConfig::new(omega * omega, 2.0 * zeta * omega, 1.0))
}

/// Evaluates a CSS `cubic-bezier(x1, y1, x2, y2)` curve at normalized time `t` (`0.0..=1.0`).
#[must_use]
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let x1 = x1.clamp(0.0, 1.0);
    let x2 = x2.clamp(0.0, 1.0);

    let sample_x = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u
    };
    let sample_slope_x = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
    };
    let sample_y = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
    };

    let mut u = t;
    let mut solved = false;
    for _ in 0..6 {
        let err = sample_x(u) - t;
        if err.abs() < 1e-5 {
            solved = true;
            break;
        }
        let dx = sample_slope_x(u);
        if dx.abs() < 1e-5 {
            break;
        }
        let next = u - err / dx;
        if !(0.0..=1.0).contains(&next) {
            break;
        }
        u = next;
    }

    if !solved {
        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        u = t;
        for _ in 0..12 {
            let x = sample_x(u);
            if (x - t).abs() < 1e-5 {
                break;
            }
            if t > x {
                lo = u;
            } else {
                hi = u;
            }
            u = f32::midpoint(lo, hi);
        }
    }

    sample_y(u)
}

/// Material Design 3 Standard curve: `cubic-bezier(0.2, 0.0, 0.0, 1.0)`.
#[must_use]
pub fn m3_standard(t: f32) -> f32 {
    cubic_bezier(0.2, 0.0, 0.0, 1.0, t)
}

/// Material Design 3 Emphasized Decelerate curve: `cubic-bezier(0.05, 0.7, 0.1, 1.0)`.
#[must_use]
pub fn m3_emphasized_decelerate(t: f32) -> f32 {
    cubic_bezier(0.05, 0.7, 0.1, 1.0, t)
}

/// Material Design 3 Emphasized Accelerate curve: `cubic-bezier(0.3, 0.0, 0.8, 0.15)`.
#[must_use]
pub fn m3_emphasized_accelerate(t: f32) -> f32 {
    cubic_bezier(0.3, 0.0, 0.8, 0.15, t)
}

fn parse_cubic_bezier_params(easing: &str) -> Option<(f32, f32, f32, f32)> {
    let trimmed = easing.trim();
    let lower = trimmed.to_ascii_lowercase();
    let inner = lower
        .strip_prefix("cubic-bezier(")
        .and_then(|s| s.strip_suffix(')'))?;
    let mut nums = inner.split(',').map(|p| p.trim().parse::<f32>().ok());
    let x1 = nums.next()??;
    let y1 = nums.next()??;
    let x2 = nums.next()??;
    let y2 = nums.next()??;
    if nums.next().is_some() {
        return None;
    }
    Some((x1, y1, x2, y2))
}

fn damping_ratio_for_css_easing(easing: &str) -> f32 {
    let e = easing.trim();
    if e.eq_ignore_ascii_case("spring") {
        return 0.88;
    }
    if let Some((_x1, y1, _x2, y2)) = parse_cubic_bezier_params(e) {
        let peak = y1.max(y2);
        if peak > 1.02 {
            return (1.0 - (peak - 1.0) * 0.45).clamp(0.60, 0.92);
        }
    }
    1.0
}

/// Resolves a CSS `transition` rule on `decl` for `property` into a `SpringConfig`.
///
/// - Returns `None` when `transition: none` or `0ms` is declared (instant snap).
/// - Returns `Some(calibrated_spring)` when a CSS transition matches `property` or `all`.
/// - Falls back to `Some(default_spring)` when `decl` leaves `transition` unspecified.
#[must_use]
pub fn spring_from_css_declaration(
    decl: &StyleDeclaration,
    property: &str,
    default_spring: SpringConfig,
) -> Option<SpringConfig> {
    let Some(spec) = decl.effective_transition_for(property) else {
        return Some(default_spring);
    };
    if spec.is_none() || spec.duration_ms == 0 {
        return None;
    }
    let zeta = damping_ratio_for_css_easing(&spec.easing);
    spring_for_duration_ms(spec.duration_ms, zeta)
}

/// Computes the address-bar caret alpha (`0.14..=1.0`), staying solid right after typing/cursor moves
/// and smoothly breathing while idle. Always returns `1.0` when `reduce_motion` is active.
#[must_use]
pub fn caret_blink_alpha(elapsed_since_interaction: Duration, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 1.0;
    }
    let Some(idle) = elapsed_since_interaction.checked_sub(CARET_SOLID_HOLD) else {
        return 1.0;
    };
    let phase = (idle.as_secs_f32() / CARET_BLINK_PERIOD.as_secs_f32()) % 1.0;
    // Cosine wave starting at peak (1.0) at phase=0, dipping smoothly to 0.14 at phase=0.5.
    let wave = f32::midpoint(1.0, (phase * std::f32::consts::TAU).cos());
    0.14 + 0.86 * wave
}

/// Computes `(phase, settled)` in `0.0..=1.0` for sliding `#chrome` smoothly back into view
/// after exiting fullscreen without altering `#chrome`'s outer layout box height.
#[must_use]
pub fn fullscreen_chrome_reveal_phase(
    started_at: Option<Instant>,
    now: Instant,
    reduce_motion: bool,
) -> (f32, bool) {
    let Some(start) = started_at.filter(|_| !reduce_motion) else {
        return (1.0, true);
    };
    let elapsed = now.saturating_duration_since(start);
    if elapsed >= FULLSCREEN_CHROME_REVEAL_DURATION {
        (1.0, true)
    } else {
        let raw = (elapsed.as_secs_f32() / FULLSCREEN_CHROME_REVEAL_DURATION.as_secs_f32())
            .clamp(0.0, 1.0);
        (m3_emphasized_decelerate(raw), false)
    }
}

/// Computes `(phase, should_close)` in `0.0..=1.0` for the floating fullscreen hint capsule
/// (smooth M3 decelerate slide-in -> steady hold -> fast M3 accelerate slide-out).
#[must_use]
pub fn fullscreen_toast_phase(elapsed: Duration, reduce_motion: bool) -> (f32, bool) {
    let exit_start = FULLSCREEN_TOAST_ENTER + FULLSCREEN_TOAST_HOLD;
    if reduce_motion {
        return if elapsed >= exit_start {
            (0.0, true)
        } else {
            (1.0, false)
        };
    }
    if elapsed < FULLSCREEN_TOAST_ENTER {
        let raw = (elapsed.as_secs_f32() / FULLSCREEN_TOAST_ENTER.as_secs_f32()).clamp(0.0, 1.0);
        (m3_emphasized_decelerate(raw), false)
    } else if let Some(exit_elapsed) = elapsed.checked_sub(exit_start) {
        if exit_elapsed >= FULLSCREEN_TOAST_EXIT {
            (0.0, true)
        } else {
            let raw =
                (exit_elapsed.as_secs_f32() / FULLSCREEN_TOAST_EXIT.as_secs_f32()).clamp(0.0, 1.0);
            (1.0 - m3_emphasized_accelerate(raw), false)
        }
    } else {
        (1.0, false)
    }
}

fn fullscreen_top_center_trigger_width(client_width: f32, toast_width: f32) -> f32 {
    (client_width * 0.28)
        .clamp(320.0, 560.0)
        .max(toast_width + 32.0)
        .min(client_width.max(1.0))
}

/// Returns `true` when the cursor hits the top-center edge of a fullscreen monitor to reveal
/// the fullscreen exit banner (ignoring top-left and top-right corners).
#[must_use]
pub fn is_fullscreen_top_center_trigger(
    x: f32,
    y: f32,
    client_width: f32,
    client_height: f32,
    toast_width: f32,
) -> bool {
    if client_width <= 1.0 || client_height <= 1.0 {
        return false;
    }
    if !(-2.0..=FULLSCREEN_TOP_TRIGGER_Y_PX).contains(&y) {
        return false;
    }
    let center_x = client_width * 0.5;
    let half_w = fullscreen_top_center_trigger_width(client_width, toast_width) * 0.5;
    (x - center_x).abs() <= half_w
}

/// Returns `true` while the cursor remains in the padded top-center region spanning from the
/// top bezel down across the fullscreen exit banner (`trigger_zone` is strictly inside this zone).
#[must_use]
pub fn is_fullscreen_toast_keep_zone(
    x: f32,
    y: f32,
    client_width: f32,
    client_height: f32,
    toast_width: f32,
) -> bool {
    if client_width <= 1.0 || client_height <= 1.0 {
        return false;
    }
    let keep_bottom = FULLSCREEN_TOAST_TOP_OFFSET_PX + FULLSCREEN_TOAST_HEIGHT_PX + 18.0;
    if !(-8.0..=keep_bottom).contains(&y) || y > client_height {
        return false;
    }
    let center_x = client_width * 0.5;
    let keep_w = (toast_width + 56.0)
        .max(fullscreen_top_center_trigger_width(
            client_width,
            toast_width,
        ))
        .min(client_width);
    (x - center_x).abs() <= keep_w * 0.5
}
