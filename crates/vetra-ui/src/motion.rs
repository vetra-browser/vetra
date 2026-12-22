//! Vetra unified motion system: M3 Expressive tokens + GPUI physical springs.
//!
//! Motion hierarchy:
//! - **Effects** (`effects_fast_spring`, `effects_standard_spring`): critically damped
//!   ($\zeta = 1.0$) springs for colors, gradients, borders, and opacity — zero overshoot.
//! - **Spatial** (`spatial_fast_spring`, `spatial_standard_spring`): fast responsive
//!   ($\zeta \approx 0.94$) springs for movement, thumb travel, chevron rotation, and layout.
//! - **Asymmetric M3 curves** (`m3_standard`, `m3_emphasized_decelerate`, `m3_emphasized_accelerate`):
//!   deterministic entrance/exit easings for popups, dropdowns, closing tabs, and pages.

use gpui::{
    AnyElement, App, Background as GpuiBackground, Bounds, DispatchPhase, Element, ElementId,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Rgba, SharedString,
    SpringConfig, SpringState, Window, linear_color_stop, linear_gradient,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vetra_core::TabId;
use vetra_core::style::{Background, Color, LinearGradient, StyleDeclaration};

use crate::style_bridge::{to_gpui_bg, to_hsla};

/// Settling tolerance for normalized `0.0..=1.0` UI spring channels.
pub const SPRING_SETTLE_EPSILON: f32 = 0.005;

/// Resting opacity for a cached site favicon on an unloaded tab.
pub const TAB_UNLOADED_FAVICON_OPACITY: f32 = 0.55;

/// Spring-driven opacity tracker for a tab's cached site favicon:
/// - Restored/pre-cached tabs start settled (`0.55` when unloaded, `1.0` when live) with zero boot flash.
/// - Freshly downloaded favicons fade in smoothly from `0.0 -> target`.
/// - Unloading or activating a tab smoothly springs opacity between `1.0` and `0.55` with zero idle frames.
#[derive(Clone, Copy, Debug)]
pub struct TabFaviconOpacityState {
    target: f32,
    spring: SpringState,
    settled: bool,
    updated_at: Instant,
}

impl TabFaviconOpacityState {
    fn opacity_for(is_unloaded: bool) -> f32 {
        if is_unloaded {
            TAB_UNLOADED_FAVICON_OPACITY
        } else {
            1.0
        }
    }

    pub fn new_settled(is_unloaded: bool, now: Instant) -> Self {
        let target = Self::opacity_for(is_unloaded);
        Self {
            target,
            spring: SpringState {
                position: target,
                velocity: 0.0,
            },
            settled: true,
            updated_at: now,
        }
    }

    pub fn new_entering(is_unloaded: bool, now: Instant, reduce_motion: bool) -> Self {
        let target = Self::opacity_for(is_unloaded);
        let initial = if reduce_motion { target } else { 0.0 };
        Self {
            target,
            spring: SpringState {
                position: initial,
                velocity: 0.0,
            },
            settled: reduce_motion,
            updated_at: now,
        }
    }

    pub fn current_opacity(&self) -> f32 {
        self.spring.position.clamp(0.0, 1.0)
    }

    pub fn step(
        &mut self,
        is_unloaded: bool,
        spring_cfg: Option<SpringConfig>,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, bool) {
        let target = Self::opacity_for(is_unloaded);
        let dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .min(0.1);
        self.updated_at = now;

        if (self.target - target).abs() > 1e-5 {
            self.target = target;
            if !reduce_motion && spring_cfg.is_some() {
                self.settled = false;
            }
        }

        if reduce_motion || spring_cfg.is_none() {
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            return (target, true);
        }

        let cfg = spring_cfg.unwrap_or_else(effects_standard_spring);
        if dt > 0.0 && !self.settled {
            self.spring = cfg.step(self.spring, target, dt);
            if cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.settled = true;
            }
        }
        (self.spring.position.clamp(0.0, 1.0), self.settled)
    }
}

/// Duration of oneshot popup / dropdown reveal animations.
pub const POPUP_ENTER_DURATION: Duration = Duration::from_millis(140);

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

/// Evaluates overlapping outgoing/incoming channels for a directional icon morph.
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
pub const fn effects_fast_spring() -> SpringConfig {
    // omega_0 = 70.8 -> settle ~= 7.43 / 70.8 ~= 105ms, c = 2 * 1.0 * 70.8 = 141.6
    SpringConfig::new(5012.64, 141.6, 1.0)
}

/// Critically damped ($\zeta = 1.0$, ~148ms settle) spring for active state and track fills.
pub const fn effects_standard_spring() -> SpringConfig {
    // omega_0 = 50.2 -> settle ~= 7.43 / 50.2 ~= 148ms, c = 2 * 1.0 * 50.2 = 100.4
    SpringConfig::new(2520.04, 100.4, 1.0)
}

/// Fast spatial spring ($\zeta \approx 0.94$, ~135ms settle) for switch thumbs, chevrons, and press response.
pub const fn spatial_fast_spring() -> SpringConfig {
    // omega_0 = 49.0, zeta = 0.94 -> k = 2401.0, c = 2 * 0.94 * 49.0 = 92.12
    SpringConfig::new(2401.0, 92.12, 1.0)
}

/// Standard spatial spring ($\zeta \approx 0.94$, ~175ms settle) for tab reveal and panel slide.
pub const fn spatial_standard_spring() -> SpringConfig {
    // omega_0 = 38.0, zeta = 0.94 -> k = 1444.0, c = 2 * 0.94 * 38.0 = 71.44
    SpringConfig::new(1444.0, 71.44, 1.0)
}

/// Critically damped ($\zeta = 1.0$, ~165ms settle) spring for modal dialog and scrim entrances.
pub const fn modal_enter_spring() -> SpringConfig {
    // omega_0 = 45.0 -> settle ~= 7.43 / 45.0 ~= 165ms, c = 2 * 1.0 * 45.0 = 90.0
    SpringConfig::new(2025.0, 90.0, 1.0)
}

/// Critically damped ($\zeta = 1.0$, ~125ms settle) spring for crisp modal dialog and scrim exits.
pub const fn modal_exit_spring() -> SpringConfig {
    // omega_0 = 59.4 -> settle ~= 7.43 / 59.4 ~= 125ms, c = 2 * 1.0 * 59.4 = 118.8
    SpringConfig::new(3528.36, 118.8, 1.0)
}

/// Builds a physical `SpringConfig` calibrated to settle within `duration_ms` at `SPRING_SETTLE_EPSILON`.
/// Returns `None` when `duration_ms == 0` (instant snap).
pub fn spring_for_duration_ms(duration_ms: u32, damping_ratio: f32) -> Option<SpringConfig> {
    if duration_ms == 0 {
        return None;
    }
    let duration_s = (duration_ms as f32 / 1000.0).clamp(0.03, 5.0);
    let zeta = damping_ratio.clamp(0.50, 1.0);
    let settle_factor = if zeta >= 0.999 { 7.43 } else { 6.25 / zeta };
    let omega = settle_factor / duration_s;
    Some(SpringConfig::new(omega * omega, 2.0 * zeta * omega, 1.0))
}

/// Evaluates a CSS `cubic-bezier(x1, y1, x2, y2)` curve at normalized time `t` (`0.0..=1.0`).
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
    let sample_dx = |u: f32| -> f32 {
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
        let dx = sample_dx(u);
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
            u = 0.5 * (lo + hi);
        }
    }

    sample_y(u)
}

/// Material Design 3 Standard curve: `cubic-bezier(0.2, 0.0, 0.0, 1.0)`.
pub fn m3_standard(t: f32) -> f32 {
    cubic_bezier(0.2, 0.0, 0.0, 1.0, t)
}

/// Material Design 3 Emphasized Decelerate curve: `cubic-bezier(0.05, 0.7, 0.1, 1.0)`.
pub fn m3_emphasized_decelerate(t: f32) -> f32 {
    cubic_bezier(0.05, 0.7, 0.1, 1.0, t)
}

/// Material Design 3 Emphasized Accelerate curve: `cubic-bezier(0.3, 0.0, 0.8, 0.15)`.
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

/// Interpolates two `Hsla` colors in RGBA space while preserving visible RGB channels when
/// transitioning from/to fully transparent colors (eliminating dark halos on ghost controls).
pub fn lerp_hsla(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    if from == to || t <= 0.0 {
        return from;
    }
    if t >= 1.0 {
        return to;
    }
    let a = Rgba::from(from);
    let b = Rgba::from(to);
    if a.a <= 1e-4 && b.a <= 1e-4 {
        return Hsla::from(Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        });
    }
    if a.a <= 1e-4 {
        return Hsla::from(Rgba {
            r: b.r,
            g: b.g,
            b: b.b,
            a: (b.a * t).clamp(0.0, 1.0),
        });
    }
    if b.a <= 1e-4 {
        return Hsla::from(Rgba {
            r: a.r,
            g: a.g,
            b: a.b,
            a: (a.a * (1.0 - t)).clamp(0.0, 1.0),
        });
    }
    Hsla::from(Rgba {
        r: (a.r + (b.r - a.r) * t).clamp(0.0, 1.0),
        g: (a.g + (b.g - a.g) * t).clamp(0.0, 1.0),
        b: (a.b + (b.b - a.b) * t).clamp(0.0, 1.0),
        a: (a.a + (b.a - a.a) * t).clamp(0.0, 1.0),
    })
}

/// Interpolates optional `Hsla` values, fading alpha cleanly when one side is `None` (transparent).
pub fn lerp_optional_hsla(from: Option<Hsla>, to: Option<Hsla>, t: f32) -> Option<Hsla> {
    let t = t.clamp(0.0, 1.0);
    match (from, to) {
        (None, None) => None,
        (Some(a), Some(b)) => Some(lerp_hsla(a, b, t)),
        (None, Some(b)) => {
            if t <= 1e-3 {
                None
            } else {
                Some(lerp_hsla(b.opacity(0.0), b, t))
            }
        }
        (Some(a), None) => {
            if t >= 1.0 - 1e-3 {
                None
            } else {
                Some(lerp_hsla(a, a.opacity(0.0), t))
            }
        }
    }
}

/// Applies a subtle tactile press-state lightness/alpha shift (`press_t` in `0.0..=1.0`).
pub fn apply_press_tint(color: Hsla, press_t: f32) -> Hsla {
    let p = press_t.clamp(0.0, 1.0);
    if p <= 1e-3 {
        return color;
    }
    let delta_l = if color.l > 0.55 { -0.06 } else { 0.055 };
    let target = Hsla {
        h: color.h,
        s: color.s,
        l: (color.l + delta_l).clamp(0.0, 1.0),
        a: (color.a + 0.06 * (1.0 - color.a)).clamp(0.0, 1.0),
    };
    lerp_hsla(color, target, p)
}

fn gradient_endpoints(grad: &LinearGradient) -> ((Hsla, f32), (Hsla, f32)) {
    let first = grad
        .stops
        .first()
        .map(|s| (to_hsla(s.color), s.position))
        .unwrap_or_else(|| (to_hsla(Color::rgb(32, 36, 48)), 0.0));
    let last = grad
        .stops
        .last()
        .map(|s| (to_hsla(s.color), s.position))
        .unwrap_or_else(|| (to_hsla(Color::rgb(24, 28, 38)), 1.0));
    (first, last)
}

/// Interpolates CSS `Background` values (`Solid <-> Solid`, `LinearGradient <-> LinearGradient`,
/// `Solid <-> LinearGradient`, and `None <-> Some`) without visual pops.
pub fn lerp_gpui_background(
    from: Option<&Background>,
    to: Option<&Background>,
    t: f32,
) -> Option<GpuiBackground> {
    if from == to {
        return from.map(to_gpui_bg);
    }
    let t = t.clamp(0.0, 1.0);
    match (from, to) {
        (None, None) => None,
        (Some(Background::Solid(a)), Some(Background::Solid(b))) => {
            Some(lerp_hsla(to_hsla(*a), to_hsla(*b), t).into())
        }
        (None, Some(Background::Solid(b))) => {
            lerp_optional_hsla(None, Some(to_hsla(*b)), t).map(Into::into)
        }
        (Some(Background::Solid(a)), None) => {
            lerp_optional_hsla(Some(to_hsla(*a)), None, t).map(Into::into)
        }
        (Some(Background::LinearGradient(ga)), Some(Background::LinearGradient(gb))) => {
            let ((c1a, p1a), (c2a, p2a)) = gradient_endpoints(ga);
            let ((c1b, p1b), (c2b, p2b)) = gradient_endpoints(gb);
            let angle = ga.angle_deg + (gb.angle_deg - ga.angle_deg) * t;
            Some(linear_gradient(
                angle,
                linear_color_stop(lerp_hsla(c1a, c1b, t), p1a + (p1b - p1a) * t),
                linear_color_stop(lerp_hsla(c2a, c2b, t), p2a + (p2b - p2a) * t),
            ))
        }
        (Some(Background::Solid(a)), Some(Background::LinearGradient(gb))) => {
            let ca = to_hsla(*a);
            let ((c1b, p1b), (c2b, p2b)) = gradient_endpoints(gb);
            Some(linear_gradient(
                gb.angle_deg,
                linear_color_stop(lerp_hsla(ca, c1b, t), p1b),
                linear_color_stop(lerp_hsla(ca, c2b, t), p2b),
            ))
        }
        (Some(Background::LinearGradient(ga)), Some(Background::Solid(b))) => {
            let cb = to_hsla(*b);
            let ((c1a, p1a), (c2a, p2a)) = gradient_endpoints(ga);
            Some(linear_gradient(
                ga.angle_deg,
                linear_color_stop(lerp_hsla(c1a, cb, t), p1a),
                linear_color_stop(lerp_hsla(c2a, cb, t), p2a),
            ))
        }
        (None, Some(Background::LinearGradient(gb))) => {
            if t <= 1e-3 {
                None
            } else {
                let ((c1b, p1b), (c2b, p2b)) = gradient_endpoints(gb);
                Some(linear_gradient(
                    gb.angle_deg,
                    linear_color_stop(lerp_hsla(c1b.opacity(0.0), c1b, t), p1b),
                    linear_color_stop(lerp_hsla(c2b.opacity(0.0), c2b, t), p2b),
                ))
            }
        }
        (Some(Background::LinearGradient(ga)), None) => {
            if t >= 1.0 - 1e-3 {
                None
            } else {
                let ((c1a, p1a), (c2a, p2a)) = gradient_endpoints(ga);
                Some(linear_gradient(
                    ga.angle_deg,
                    linear_color_stop(lerp_hsla(c1a, c1a.opacity(0.0), t), p1a),
                    linear_color_stop(lerp_hsla(c2a, c2a.opacity(0.0), t), p2a),
                ))
            }
        }
    }
}

/// Computes the address-bar caret alpha (`0.14..=1.0`), staying solid right after typing/cursor moves
/// and smoothly breathing while idle. Always returns `1.0` when `reduce_motion` is active.
pub fn caret_blink_alpha(elapsed_since_interaction: Duration, reduce_motion: bool) -> f32 {
    if reduce_motion || elapsed_since_interaction < CARET_SOLID_HOLD {
        return 1.0;
    }
    let idle = elapsed_since_interaction - CARET_SOLID_HOLD;
    let phase = (idle.as_secs_f32() / CARET_BLINK_PERIOD.as_secs_f32()) % 1.0;
    // Cosine wave starting at peak (1.0) at phase=0, dipping smoothly to 0.14 at phase=0.5.
    let wave = 0.5 * (1.0 + (phase * std::f32::consts::TAU).cos());
    0.14 + 0.86 * wave
}

/// Computes `(phase, settled)` in `0.0..=1.0` for sliding `#chrome` smoothly back into view
/// after exiting fullscreen without altering `#chrome`'s outer layout box height.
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
    } else if elapsed < exit_start {
        (1.0, false)
    } else {
        let exit_elapsed = elapsed - exit_start;
        if exit_elapsed >= FULLSCREEN_TOAST_EXIT {
            (0.0, true)
        } else {
            let raw =
                (exit_elapsed.as_secs_f32() / FULLSCREEN_TOAST_EXIT.as_secs_f32()).clamp(0.0, 1.0);
            (1.0 - m3_emphasized_accelerate(raw), false)
        }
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

/// Sampled frame channels for an animated modal dialog card and its backdrop dimming scrim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalMotionFrame {
    /// Normalized visibility (`0.0..=1.0`) driving card opacity and backdrop scrim alpha factor.
    pub phase: f32,
    /// Downward vertical slide offset in logical pixels (`MODAL_SLIDE_OFFSET_PX -> 0.0` on enter).
    pub y_offset_px: f32,
    /// `true` while `window.request_animation_frame()` must continue ticking.
    pub animating: bool,
    /// `true` once a closing modal has settled at `0.0` and its window/scrim can be destroyed.
    pub should_close: bool,
}

/// Asymmetric critically damped spring controller for modal dialogs and their backdrop scrims,
/// supporting zero-flash entrance, zero idle frames while open, first-frame `dt` capping after
/// long user reading pauses, smooth mid-flight reversal, and `reduce_motion`.
#[derive(Clone, Debug)]
pub struct ModalMotionState {
    target_open: bool,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl ModalMotionState {
    pub fn new(now: Instant, reduce_motion: bool) -> Self {
        let initial = if reduce_motion { 1.0 } else { 0.0 };
        Self {
            target_open: true,
            spring: SpringState {
                position: initial,
                velocity: 0.0,
            },
            settled: reduce_motion,
            was_animating: false,
            updated_at: now,
        }
    }

    pub fn is_closing(&self) -> bool {
        !self.target_open
    }

    /// Re-anchors the entrance timestamp right when the hidden `WindowKind::PopUp` is revealed on
    /// screen so swapchain/window setup time does not eat the initial frames of the entrance curve.
    pub fn restart_entrance(&mut self, now: Instant, reduce_motion: bool) {
        if !self.target_open {
            return;
        }
        self.updated_at = now;
        if reduce_motion {
            self.spring = SpringState {
                position: 1.0,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
        }
    }

    /// Transitions the modal toward its closed state (`0.0`). Returns `true` on the first close
    /// transition and `false` if already closing.
    pub fn begin_close(&mut self, now: Instant, reduce_motion: bool) -> bool {
        if !self.target_open {
            return false;
        }
        if !reduce_motion && !self.settled {
            let _ = self.step(now, false);
        }
        let was_midflight = !self.settled && self.was_animating;
        self.target_open = false;
        self.updated_at = now;
        if reduce_motion || self.spring.position <= SPRING_SETTLE_EPSILON {
            self.spring = SpringState {
                position: 0.0,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
        } else {
            self.settled = false;
            self.was_animating = was_midflight;
        }
        true
    }

    pub fn step(&mut self, now: Instant, reduce_motion: bool) -> ModalMotionFrame {
        let target = if self.target_open { 1.0 } else { 0.0 };
        if reduce_motion {
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return ModalMotionFrame {
                phase: target,
                y_offset_px: (1.0 - target) * MODAL_SLIDE_OFFSET_PX,
                animating: false,
                should_close: !self.target_open,
            };
        }

        let raw_dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .min(0.05);
        let dt = if self.was_animating {
            raw_dt
        } else {
            raw_dt.min(1.0 / 60.0)
        };
        self.updated_at = now;

        if dt > 0.0 && !self.settled {
            let cfg = if self.target_open {
                modal_enter_spring()
            } else {
                modal_exit_spring()
            };
            self.spring = cfg.step(self.spring, target, dt);
            if cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.settled = true;
            }
        }
        self.was_animating = !self.settled && dt > 0.0;

        let phase = self.spring.position.clamp(0.0, 1.0);
        ModalMotionFrame {
            phase,
            y_offset_px: (1.0 - phase) * MODAL_SLIDE_OFFSET_PX,
            animating: !self.settled,
            should_close: !self.target_open && self.settled,
        }
    }
}

/// Spring-driven slide & hold controller for the fullscreen exit banner, supporting automatic
/// enter hold, top-center cursor pinning, mid-flight reversal, and `reduce_motion`.
#[derive(Clone, Debug)]
pub struct FullscreenToastMotion {
    target_visible: bool,
    dismissed: bool,
    pinned_by_cursor: bool,
    auto_hide_at: Option<Instant>,
    spring: SpringState,
    settled: bool,
    last_step: Instant,
}

impl FullscreenToastMotion {
    pub fn new(opened_by_cursor: bool, now: Instant, reduce_motion: bool) -> Self {
        let auto_hide_at = if opened_by_cursor {
            None
        } else {
            Some(now + FULLSCREEN_TOAST_ENTER + FULLSCREEN_TOAST_HOLD)
        };
        Self {
            target_visible: true,
            dismissed: false,
            pinned_by_cursor: opened_by_cursor,
            auto_hide_at,
            spring: SpringState {
                position: if reduce_motion { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            settled: reduce_motion,
            last_step: now,
        }
    }

    pub fn auto_hide_deadline(&self) -> Option<Instant> {
        if self.pinned_by_cursor || !self.target_visible {
            None
        } else {
            self.auto_hide_at
        }
    }

    fn set_target(&mut self, visible: bool, now: Instant, reduce_motion: bool) {
        if self.target_visible == visible {
            return;
        }
        let _ = self.step_spring_only(now, reduce_motion);
        self.target_visible = visible;
        self.last_step = now;
        if reduce_motion {
            self.spring = SpringState {
                position: if visible { 1.0 } else { 0.0 },
                velocity: 0.0,
            };
            self.settled = true;
        } else {
            self.settled = false;
        }
    }

    /// Explicitly dismisses the banner (e.g. via the `×` close button), smoothly sliding it up
    /// even while the cursor remains over the banner.
    pub fn dismiss(&mut self, now: Instant, reduce_motion: bool) {
        if self.dismissed {
            return;
        }
        self.dismissed = true;
        self.pinned_by_cursor = false;
        self.auto_hide_at = None;
        self.set_target(false, now, reduce_motion);
    }

    /// Updates cursor keep-zone pinning, returning `true` when visibility target or deadline changed.
    pub fn set_cursor_pinned(&mut self, pinned: bool, now: Instant, reduce_motion: bool) -> bool {
        if self.dismissed {
            return false;
        }
        if pinned {
            let changed =
                !self.pinned_by_cursor || !self.target_visible || self.auto_hide_at.is_some();
            self.pinned_by_cursor = true;
            self.auto_hide_at = None;
            self.set_target(true, now, reduce_motion);
            changed
        } else if self.pinned_by_cursor {
            self.pinned_by_cursor = false;
            let hover_deadline = now + FULLSCREEN_TOAST_HOVER_DISMISS_DELAY;
            self.auto_hide_at = Some(
                self.auto_hide_at
                    .map_or(hover_deadline, |prev| prev.max(hover_deadline)),
            );
            true
        } else {
            false
        }
    }

    fn step_spring_only(&mut self, now: Instant, reduce_motion: bool) -> (f32, bool) {
        let target = if self.target_visible { 1.0 } else { 0.0 };
        if reduce_motion {
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            self.last_step = now;
            return (target, true);
        }

        let dt = now
            .saturating_duration_since(self.last_step)
            .as_secs_f32()
            .min(1.0);
        self.last_step = now;
        if dt > 0.0 && !self.settled {
            let cfg = spring_for_duration_ms(175, 1.0).unwrap_or_else(effects_standard_spring);
            self.spring = cfg.step(self.spring, target, dt);
            if cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.settled = true;
            }
        }
        (self.spring.position.clamp(0.0, 1.0), self.settled)
    }

    /// Advances toast motion to `now`, returning `(phase, animating, should_close)`.
    pub fn step(&mut self, now: Instant, reduce_motion: bool) -> (f32, bool, bool) {
        if !self.pinned_by_cursor
            && self.target_visible
            && let Some(deadline) = self.auto_hide_at
            && now >= deadline
        {
            self.auto_hide_at = None;
            self.set_target(false, deadline, reduce_motion);
        }

        let (phase, settled) = self.step_spring_only(now, reduce_motion);
        let should_close = !self.target_visible && settled;
        let animating = !settled && !reduce_motion;
        (phase, animating, should_close)
    }
}

/// Coordinates smooth GPUI slide/opacity animation of `#tab-bar` with single-shot native CEF
/// child-HWND viewport updates (avoiding 120Hz `SetWindowPos` Chromium reflow thrashing).
#[derive(Clone, Debug)]
pub struct TabBarSlideState {
    target_visible: bool,
    spring: SpringState,
    settled: bool,
    last_step: Instant,
}

impl TabBarSlideState {
    pub fn new(initial_visible: bool, now: Instant) -> Self {
        Self {
            target_visible: initial_visible,
            spring: SpringState {
                position: if initial_visible { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            settled: true,
            last_step: now,
        }
    }

    pub fn target_visible(&self) -> bool {
        self.target_visible
    }

    pub fn phase(&self) -> f32 {
        self.spring.position.clamp(0.0, 1.0)
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn set_target(&mut self, visible: bool, now: Instant, reduce_motion: bool) {
        if self.target_visible == visible {
            return;
        }
        let _ = self.step(now, reduce_motion);
        self.target_visible = visible;
        self.last_step = now;
        if reduce_motion {
            self.spring = SpringState {
                position: if visible { 1.0 } else { 0.0 },
                velocity: 0.0,
            };
            self.settled = true;
        } else {
            self.settled = false;
        }
    }

    /// Steps the slide spring to `now`, returning `(clamped_phase, settled)`.
    pub fn step(&mut self, now: Instant, reduce_motion: bool) -> (f32, bool) {
        let target = if self.target_visible { 1.0 } else { 0.0 };
        if reduce_motion {
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            self.last_step = now;
            return (target, true);
        }

        let dt = now
            .saturating_duration_since(self.last_step)
            .as_secs_f32()
            .min(0.1);
        self.last_step = now;
        if dt > 0.0 && !self.settled {
            let cfg = spatial_fast_spring();
            self.spring = cfg.step(self.spring, target, dt);
            if cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.settled = true;
            }
        }
        (self.spring.position.clamp(0.0, 1.0), self.settled)
    }

    /// Whether the GPUI `#tab-bar` node should remain mounted in the layout tree.
    pub fn should_render_panel(&self) -> bool {
        self.target_visible || !self.settled || self.spring.position > SPRING_SETTLE_EPSILON
    }

    /// Whether the native CEF child `HWND` should reserve top space for the expanded `#tab-bar`.
    ///
    /// - Expands immediately when revealing (`target_visible == true`) so CEF steps down once and
    ///   never clips the sliding-down GPUI `#tab-bar`.
    /// - Holds the expanded offset while hiding (`!settled`) so CEF never clips the sliding-up
    ///   `#tab-bar`, then collapses in a single `SetWindowPos` once settled at `0.0`.
    pub fn cef_reserves_tab_bar(&self) -> bool {
        self.target_visible || self.should_render_panel()
    }
}

/// Visual snapshot of a closed tab collapsing smoothly in `#tab-bar` after `BrowserState` has
/// already closed the tab synchronously.
#[derive(Clone, Debug)]
pub struct ClosingTabGhost {
    pub id: TabId,
    pub visual_index: usize,
    pub initial_width_px: f32,
    pub gap_px: f32,
    pub started_at: Instant,
}

impl ClosingTabGhost {
    pub fn progress(&self, now: Instant, reduce_motion: bool) -> f32 {
        if reduce_motion {
            return 1.0;
        }
        let elapsed = now.saturating_duration_since(self.started_at).as_secs_f32();
        let raw = (elapsed / TAB_CLOSE_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        m3_emphasized_accelerate(raw)
    }

    pub fn is_finished(&self, now: Instant, reduce_motion: bool) -> bool {
        if reduce_motion {
            return true;
        }
        now.saturating_duration_since(self.started_at) >= TAB_CLOSE_DURATION
    }

    /// Returns `(current_width_px, right_margin_compensation_px, opacity)`.
    pub fn metrics(&self, now: Instant, reduce_motion: bool) -> (f32, f32, f32) {
        let p = self.progress(now, reduce_motion);
        let remain = (1.0 - p).clamp(0.0, 1.0);
        let width_px = (self.initial_width_px * remain).max(0.0);
        let margin_right_px = -self.gap_px * p;
        let opacity = (1.0 - p * 1.15).clamp(0.0, 1.0);
        (width_px, margin_right_px, opacity)
    }
}

/// Snapshot returned on each frame by [`CollapseMotionState::step`] (used for both vertical
/// height expand/collapse and horizontal width reveal/collapse).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollapseFrame {
    pub phase: f32,
    pub content_opacity: f32,
    pub slide_offset_px: f32,
    pub settled: bool,
    pub should_render: bool,
    pub explicit_extent_px: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CollapseDynamicsKind {
    VerticalSpoiler,
    InlineHorizontal,
    FastFilter,
}

/// Physical expand/collapse motion state for vertical spoilers (`DisclosureCard`, `AnimatedCollapse`)
/// and inline horizontal action reveals (`AnimatedHorizontalReveal`).
///
/// Vertical spoilers use a jerk-limited ramped spring (smooth S-curve ease-in, steady readable
/// sweep across the visible viewport, and critically damped landing with extent-adaptive open/close
/// durations, upward-to-resting content glide, and front-loaded legibility fade), while inline
/// horizontal buttons keep a crisp direct critically damped spring.
#[derive(Clone, Debug)]
pub struct CollapseMotionState {
    kind: CollapseDynamicsKind,
    target_open: bool,
    lead_target: f32,
    pending_kick: bool,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    measured_extent_px: Option<f32>,
    updated_at: Instant,
}

impl CollapseMotionState {
    pub fn new(initial_open: bool, now: Instant) -> Self {
        Self::with_kind(CollapseDynamicsKind::VerticalSpoiler, initial_open, now)
    }

    pub fn new_inline(initial_open: bool, now: Instant) -> Self {
        Self::with_kind(CollapseDynamicsKind::InlineHorizontal, initial_open, now)
    }

    pub fn new_fast(initial_open: bool, now: Instant) -> Self {
        Self::with_kind(CollapseDynamicsKind::FastFilter, initial_open, now)
    }

    fn with_kind(kind: CollapseDynamicsKind, initial_open: bool, now: Instant) -> Self {
        let pos = if initial_open { 1.0 } else { 0.0 };
        Self {
            kind,
            target_open: initial_open,
            lead_target: pos,
            pending_kick: false,
            spring: SpringState {
                position: pos,
                velocity: 0.0,
            },
            settled: true,
            was_animating: false,
            measured_extent_px: None,
            updated_at: now,
        }
    }

    pub fn measured_extent_px(&self) -> Option<f32> {
        self.measured_extent_px
    }

    pub fn step(
        &mut self,
        open: bool,
        measured_extent_px: Option<f32>,
        now: Instant,
        reduce_motion: bool,
    ) -> CollapseFrame {
        if let Some(ext) = measured_extent_px
            && ext > 0.5
        {
            self.measured_extent_px = Some(ext);
        }

        let target = if open { 1.0 } else { 0.0 };
        if reduce_motion {
            self.target_open = open;
            self.lead_target = target;
            self.pending_kick = false;
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return CollapseFrame {
                phase: target,
                content_opacity: target,
                slide_offset_px: 0.0,
                settled: true,
                should_render: open,
                explicit_extent_px: if open { None } else { Some(0.0) },
            };
        }

        if self.target_open != open {
            let from_rest = self.settled || self.spring.velocity.abs() < 0.05;
            self.target_open = open;
            self.lead_target = self.spring.position.clamp(0.0, 1.0);
            self.pending_kick = from_rest;
            self.settled = false;
        }

        let raw_dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .min(0.05);
        let dt = if !self.settled {
            if self.was_animating {
                raw_dt
            } else if self.measured_extent_px.is_some() {
                raw_dt.min(1.0 / 60.0)
            } else {
                // First-ever expand frame mounts at 0px so `prepaint` measures the exact natural
                // extent without guessing or flashing, then begins moving on the very next frame.
                0.0
            }
        } else {
            0.0
        };
        self.updated_at = now;

        let settle_eps = match self.measured_extent_px {
            Some(ext) if ext > 1.0 => (0.35 / ext).clamp(0.00002, SPRING_SETTLE_EPSILON),
            _ => SPRING_SETTLE_EPSILON,
        };

        if !self.settled && dt > 0.0 {
            match self.kind {
                CollapseDynamicsKind::InlineHorizontal => {
                    self.pending_kick = false;
                    self.lead_target = target;
                    let cfg =
                        spring_for_duration_ms(190, 1.0).unwrap_or_else(effects_standard_spring);
                    self.spring = cfg.step(self.spring, target, dt);
                    if cfg.is_settled(self.spring, target, settle_eps) {
                        self.spring = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        self.settled = true;
                    }
                }
                CollapseDynamicsKind::FastFilter => {
                    self.pending_kick = false;
                    self.lead_target = target;
                    let cfg = spring_for_duration_ms(135, 1.0).unwrap_or_else(effects_fast_spring);
                    self.spring = cfg.step(self.spring, target, dt);
                    if cfg.is_settled(self.spring, target, settle_eps) {
                        self.spring = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        self.settled = true;
                    }
                }
                CollapseDynamicsKind::VerticalSpoiler => {
                    let ext = self.measured_extent_px.unwrap_or(240.0).max(1.0);
                    if self.pending_kick {
                        self.pending_kick = false;
                        let kick = (28.0 / ext).clamp(0.010, 0.075);
                        if self.target_open {
                            self.lead_target = (self.lead_target + kick).min(1.0);
                        } else {
                            self.lead_target = (self.lead_target - kick).max(0.0);
                        }
                    }

                    let scale_ln = (ext / 150.0).max(1.0).ln();
                    let (ramp_s, follow_ms) = if self.target_open {
                        ((0.220 + 0.065 * scale_ln).clamp(0.220, 0.420), 143)
                    } else {
                        ((0.145 + 0.032 * scale_ln).clamp(0.145, 0.240), 135)
                    };
                    let cfg = spring_for_duration_ms(follow_ms, 1.0)
                        .unwrap_or_else(effects_standard_spring);

                    let substeps = ((dt / 0.004).ceil() as u32).clamp(1, 16);
                    let sub_dt = dt / substeps as f32;
                    let max_lead_delta = sub_dt / ramp_s;
                    for _ in 0..substeps {
                        let diff = target - self.lead_target;
                        if diff.abs() <= max_lead_delta {
                            self.lead_target = target;
                        } else {
                            self.lead_target += diff.signum() * max_lead_delta;
                        }
                        self.spring = cfg.step(self.spring, self.lead_target, sub_dt);
                    }

                    if (self.lead_target - target).abs() <= 1e-6
                        && cfg.is_settled(self.spring, target, settle_eps)
                    {
                        self.lead_target = target;
                        self.spring = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        self.settled = true;
                    }
                }
            }
        }
        self.was_animating = !self.settled && dt > 0.0;

        let phase = self.spring.position.clamp(0.0, 1.0);
        let should_render = self.target_open || !self.settled || phase > settle_eps;
        let explicit_extent_px = if !should_render {
            Some(0.0)
        } else if self.target_open && self.settled {
            None
        } else {
            Some((self.measured_extent_px.unwrap_or(0.0) * phase).max(0.0))
        };

        let (content_opacity, slide_offset_px) = if !should_render {
            (0.0, 0.0)
        } else if self.settled && self.target_open {
            (1.0, 0.0)
        } else {
            match (self.kind, self.measured_extent_px) {
                (CollapseDynamicsKind::VerticalSpoiler, Some(ext)) if ext > 0.5 => {
                    let current_px = (ext * phase).max(0.0);
                    let fade_span_px = ext.clamp(1.0, 160.0);
                    let opacity = (current_px / fade_span_px).clamp(0.0, 1.0);
                    let max_slide_px = ((ext - 4.0).max(0.0) * 0.28).clamp(0.0, 22.0);
                    let slide_px = (max_slide_px * (1.0 - phase)).max(0.0);
                    (opacity, slide_px)
                }
                _ => (phase, 0.0),
            }
        };

        CollapseFrame {
            phase,
            content_opacity,
            slide_offset_px,
            settled: self.settled,
            should_render,
            explicit_extent_px,
        }
    }
}

const AUTO_HEIGHT_CHANGE_THRESHOLD_PX: f32 = 0.35;
const AUTO_HEIGHT_SETTLE_POS_EPSILON_PX: f32 = 0.35;
const AUTO_HEIGHT_SETTLE_VEL_EPSILON_PX: f32 = 4.0;

/// Critically damped physical spring state for containers whose natural height changes dynamically
/// (such as multi-line `flex_wrap` shortcut chip rows wrapping onto a new line or unwrapping).
#[derive(Clone, Debug)]
pub struct AutoHeightSpringState {
    target_height_px: Option<f32>,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl AutoHeightSpringState {
    pub fn new(now: Instant) -> Self {
        Self {
            target_height_px: None,
            spring: SpringState::default(),
            settled: true,
            was_animating: false,
            updated_at: now,
        }
    }

    pub fn target_height_px(&self) -> Option<f32> {
        self.target_height_px
    }

    pub fn needs_reframe(
        active_target_height_px: Option<f32>,
        measured_height_px: Option<f32>,
        reduce_motion: bool,
    ) -> bool {
        if reduce_motion {
            return false;
        }
        match (active_target_height_px, measured_height_px) {
            (Some(target_h), Some(measured_h)) if measured_h > 0.5 => {
                (measured_h - target_h).abs() > AUTO_HEIGHT_CHANGE_THRESHOLD_PX
            }
            _ => false,
        }
    }

    pub fn step(
        &mut self,
        measured_height_px: Option<f32>,
        now: Instant,
        reduce_motion: bool,
    ) -> (Option<f32>, bool) {
        if reduce_motion {
            if let Some(h) = measured_height_px
                && h > 0.5
            {
                self.target_height_px = Some(h);
                self.spring = SpringState {
                    position: h,
                    velocity: 0.0,
                };
            }
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (None, true);
        }

        let Some(prev_target) = self.target_height_px else {
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            if let Some(h) = measured_height_px
                && h > 0.5
            {
                self.target_height_px = Some(h);
                self.spring = SpringState {
                    position: h,
                    velocity: 0.0,
                };
                return (Some(h), true);
            }
            return (None, true);
        };

        if let Some(h) = measured_height_px
            && h > 0.5
        {
            if (h - prev_target).abs() > AUTO_HEIGHT_CHANGE_THRESHOLD_PX {
                self.target_height_px = Some(h);
                self.settled = false;
            } else {
                self.target_height_px = Some(h);
                if self.settled {
                    self.spring.position = h;
                }
            }
        }

        let target_h = self.target_height_px.unwrap_or(prev_target);
        if !self.settled {
            let raw_dt = now
                .saturating_duration_since(self.updated_at)
                .as_secs_f32()
                .min(0.05);
            let dt = if self.was_animating {
                raw_dt
            } else {
                raw_dt.min(1.0 / 60.0)
            };
            self.updated_at = now;
            let cfg = spring_for_duration_ms(190, 1.0).unwrap_or_else(effects_standard_spring);
            if dt > 0.0 {
                self.spring = cfg.step(self.spring, target_h, dt);
            }
            if dt > 0.0
                && (self.spring.position - target_h).abs() <= AUTO_HEIGHT_SETTLE_POS_EPSILON_PX
                && self.spring.velocity.abs() <= AUTO_HEIGHT_SETTLE_VEL_EPSILON_PX
            {
                self.spring = SpringState {
                    position: target_h,
                    velocity: 0.0,
                };
                self.settled = true;
                self.was_animating = false;
                return (Some(target_h), true);
            }
            self.was_animating = true;
            return (Some(self.spring.position.max(1.0)), false);
        }

        self.updated_at = now;
        self.was_animating = false;
        (Some(target_h), true)
    }
}

/// Instantaneous spring channels supplied to an [`InteractiveMotion`] element builder.
const SCROLL_BTN_DISABLED_OPACITY: f32 = 0.38;

/// Coordinates smooth entrance/exit of the `#tab-bar` overflow scroll buttons (`‹` / `›`)
/// and smooth opacity transitions (`0.38 <-> 1.0`) when reaching or leaving scroll bounds.
#[derive(Clone, Debug)]
pub struct TabScrollButtonsState {
    target_visible: bool,
    reveal_spring: SpringState,
    reveal_settled: bool,
    reveal_last_step: Instant,
    left_enabled_target: Option<bool>,
    left_enabled_spring: SpringState,
    left_settled: bool,
    right_enabled_target: Option<bool>,
    right_enabled_spring: SpringState,
    right_settled: bool,
    enabled_last_step: Instant,
}

impl TabScrollButtonsState {
    pub fn new(now: Instant) -> Self {
        Self {
            target_visible: false,
            reveal_spring: SpringState::default(),
            reveal_settled: true,
            reveal_last_step: now,
            left_enabled_target: None,
            left_enabled_spring: SpringState::default(),
            left_settled: true,
            right_enabled_target: None,
            right_enabled_spring: SpringState::default(),
            right_settled: true,
            enabled_last_step: now,
        }
    }

    pub fn reveal_phase(&self) -> f32 {
        if self.reveal_settled && !self.target_visible {
            0.0
        } else {
            self.reveal_spring.position.clamp(0.0, 1.0)
        }
    }

    pub fn should_render(&self) -> bool {
        self.target_visible
            || !self.reveal_settled
            || self.reveal_spring.position > SPRING_SETTLE_EPSILON
    }

    pub fn is_settled(&self) -> bool {
        self.reveal_settled && self.left_settled && self.right_settled
    }

    pub fn snap_to_targets(&mut self, now: Instant) {
        let rev_target = if self.target_visible { 1.0 } else { 0.0 };
        self.reveal_spring = SpringState {
            position: rev_target,
            velocity: 0.0,
        };
        self.reveal_settled = true;
        self.reveal_last_step = now;

        if let Some(left) = self.left_enabled_target {
            self.left_enabled_spring = SpringState {
                position: if left { 1.0 } else { 0.0 },
                velocity: 0.0,
            };
        }
        self.left_settled = true;

        if let Some(right) = self.right_enabled_target {
            self.right_enabled_spring = SpringState {
                position: if right { 1.0 } else { 0.0 },
                velocity: 0.0,
            };
        }
        self.right_settled = true;
        self.enabled_last_step = now;
    }

    fn advance_reveal_only(&mut self, now: Instant, reduce_motion: bool) {
        let target = if self.target_visible { 1.0 } else { 0.0 };
        if reduce_motion {
            self.reveal_spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.reveal_settled = true;
            self.reveal_last_step = now;
            return;
        }
        let dt = now
            .saturating_duration_since(self.reveal_last_step)
            .as_secs_f32()
            .min(0.1);
        self.reveal_last_step = now;
        if dt > 0.0 && !self.reveal_settled {
            let cfg = spatial_fast_spring();
            self.reveal_spring = cfg.step(self.reveal_spring, target, dt);
            if cfg.is_settled(self.reveal_spring, target, SPRING_SETTLE_EPSILON) {
                self.reveal_spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.reveal_settled = true;
            }
        }
    }

    /// Updates visibility target (`wants_scroll_buttons`) and advances the reveal spring (`0.0..=1.0`).
    pub fn step_reveal(&mut self, visible: bool, now: Instant, reduce_motion: bool) -> f32 {
        if self.target_visible != visible {
            self.advance_reveal_only(now, reduce_motion);
            self.target_visible = visible;
            self.reveal_last_step = now;
            if reduce_motion {
                self.reveal_spring = SpringState {
                    position: if visible { 1.0 } else { 0.0 },
                    velocity: 0.0,
                };
                self.reveal_settled = true;
            } else {
                self.reveal_settled = false;
            }
        } else {
            self.advance_reveal_only(now, reduce_motion);
        }

        if !self.should_render() {
            self.left_enabled_target = None;
            self.right_enabled_target = None;
            self.left_settled = true;
            self.right_settled = true;
        }
        self.reveal_phase()
    }

    /// Advances enabled/disabled opacity springs for `‹` and `›`, returning `(left_opacity, right_opacity)`.
    pub fn step_enabled(
        &mut self,
        can_scroll_left: bool,
        can_scroll_right: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, f32) {
        let dt = now
            .saturating_duration_since(self.enabled_last_step)
            .as_secs_f32()
            .min(0.1);
        self.enabled_last_step = now;

        let step_one = |slot_target: &mut Option<bool>,
                        spring: &mut SpringState,
                        settled: &mut bool,
                        enabled: bool|
         -> f32 {
            let target_val = if enabled { 1.0 } else { 0.0 };
            match *slot_target {
                None => {
                    *slot_target = Some(enabled);
                    *spring = SpringState {
                        position: target_val,
                        velocity: 0.0,
                    };
                    *settled = true;
                }
                Some(prev) => {
                    if prev != enabled {
                        *slot_target = Some(enabled);
                        if reduce_motion {
                            *spring = SpringState {
                                position: target_val,
                                velocity: 0.0,
                            };
                            *settled = true;
                        } else {
                            *settled = false;
                        }
                    }
                    if reduce_motion {
                        *spring = SpringState {
                            position: target_val,
                            velocity: 0.0,
                        };
                        *settled = true;
                    } else if dt > 0.0 && !*settled {
                        let cfg = effects_fast_spring();
                        *spring = cfg.step(*spring, target_val, dt);
                        if cfg.is_settled(*spring, target_val, SPRING_SETTLE_EPSILON) {
                            *spring = SpringState {
                                position: target_val,
                                velocity: 0.0,
                            };
                            *settled = true;
                        }
                    }
                }
            }
            let t = spring.position.clamp(0.0, 1.0);
            SCROLL_BTN_DISABLED_OPACITY + (1.0 - SCROLL_BTN_DISABLED_OPACITY) * t
        };

        let left_op = step_one(
            &mut self.left_enabled_target,
            &mut self.left_enabled_spring,
            &mut self.left_settled,
            can_scroll_left,
        );
        let right_op = step_one(
            &mut self.right_enabled_target,
            &mut self.right_enabled_spring,
            &mut self.right_settled,
            can_scroll_right,
        );
        (left_op, right_op)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MotionFrame {
    pub hover: f32,
    pub press: f32,
    pub active: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PointerFlags {
    hovered: bool,
    pressed: bool,
}

fn reconcile_stationary_hover(
    flags: &Cell<PointerFlags>,
    cursor_in_window: bool,
    hitbox_hovered: bool,
) -> bool {
    let hovered_now = cursor_in_window && hitbox_hovered;
    let mut cur = flags.get();
    if cur.hovered != hovered_now {
        cur.hovered = hovered_now;
        flags.set(cur);
        true
    } else {
        false
    }
}

pub(crate) struct InteractiveMotionState {
    flags: Rc<Cell<PointerFlags>>,
    hover_spring: SpringState,
    press_spring: SpringState,
    active_spring: SpringState,
    was_animating: bool,
    updated_at: Instant,
}

impl InteractiveMotionState {
    pub(crate) fn new(is_active: bool, now: Instant) -> Self {
        Self {
            flags: Rc::new(Cell::new(PointerFlags::default())),
            hover_spring: SpringState::default(),
            press_spring: SpringState::default(),
            active_spring: SpringState {
                position: if is_active { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            was_animating: false,
            updated_at: now,
        }
    }

    #[cfg(test)]
    pub(crate) fn flags(&self) -> &Cell<PointerFlags> {
        &self.flags
    }
}

fn step_channel(
    spring: &mut SpringState,
    target: f32,
    cfg: Option<SpringConfig>,
    dt: f32,
    reduce_motion: bool,
) -> bool {
    let Some(cfg) = cfg.filter(|_| !reduce_motion) else {
        *spring = SpringState {
            position: target,
            velocity: 0.0,
        };
        return true;
    };
    if dt > 0.0 {
        *spring = cfg.step(*spring, target, dt);
    }
    if cfg.is_settled(*spring, target, SPRING_SETTLE_EPSILON) {
        *spring = SpringState {
            position: target,
            velocity: 0.0,
        };
        true
    } else {
        false
    }
}

/// Stateful GPUI element wrapper driving continuous `hover`, `press`, and `active` springs
/// with automatic velocity preservation on mid-flight interruption and `reduce_motion` support.
pub struct InteractiveMotion {
    motion_id: ElementId,
    is_active: bool,
    disabled: bool,
    pressable: bool,
    hover_spring: Option<SpringConfig>,
    press_spring: Option<SpringConfig>,
    active_spring: Option<SpringConfig>,
    on_bounds: Option<Box<dyn Fn(Bounds<Pixels>)>>,
    builder: Option<Box<dyn FnOnce(MotionFrame) -> AnyElement>>,
}

impl InteractiveMotion {
    pub fn new<E: IntoElement + 'static>(
        base_id: impl Into<ElementId>,
        builder: impl FnOnce(MotionFrame) -> E + 'static,
    ) -> Self {
        let base: ElementId = base_id.into();
        let motion_id = ElementId::NamedChild(Arc::new(base), SharedString::from("motion"));
        Self {
            motion_id,
            is_active: false,
            disabled: false,
            pressable: true,
            hover_spring: Some(effects_fast_spring()),
            press_spring: Some(spatial_fast_spring()),
            active_spring: Some(effects_standard_spring()),
            on_bounds: None,
            builder: Some(Box::new(move |frame| builder(frame).into_any_element())),
        }
    }

    pub fn active(mut self, is_active: bool) -> Self {
        self.is_active = is_active;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn pressable(mut self, pressable: bool) -> Self {
        self.pressable = pressable;
        self
    }

    pub fn hover_spring(mut self, spring: Option<SpringConfig>) -> Self {
        self.hover_spring = spring;
        self
    }

    pub fn press_spring(mut self, spring: Option<SpringConfig>) -> Self {
        self.press_spring = spring;
        self
    }

    pub fn active_spring(mut self, spring: Option<SpringConfig>) -> Self {
        self.active_spring = spring;
        self
    }

    pub fn on_bounds(mut self, probe: impl Fn(Bounds<Pixels>) + 'static) -> Self {
        self.on_bounds = Some(Box::new(probe));
        self
    }

    pub(crate) fn handle_pointer_down(
        pressable: bool,
        flags: &Cell<PointerFlags>,
        hovered: bool,
    ) -> bool {
        if !hovered {
            return false;
        }
        let mut cur = flags.get();
        let next_pressed = cur.pressed || pressable;
        if !cur.hovered || cur.pressed != next_pressed {
            cur.hovered = true;
            cur.pressed = next_pressed;
            flags.set(cur);
            true
        } else {
            false
        }
    }

    pub(crate) fn handle_pointer_up(flags: &Cell<PointerFlags>, hovered: bool) -> bool {
        let mut cur = flags.get();
        if cur.pressed || cur.hovered != hovered {
            cur.pressed = false;
            cur.hovered = hovered;
            flags.set(cur);
            true
        } else {
            false
        }
    }

    pub(crate) fn step_state(
        &self,
        state: &mut InteractiveMotionState,
        now: Instant,
        reduce_motion: bool,
    ) -> (MotionFrame, bool) {
        let active_target = if self.is_active { 1.0 } else { 0.0 };
        if self.disabled {
            state.flags.set(PointerFlags::default());
        } else if !self.pressable {
            let mut cur = state.flags.get();
            if cur.pressed {
                cur.pressed = false;
                state.flags.set(cur);
            }
        }
        let flags = state.flags.get();
        let hover_target = if flags.hovered { 1.0 } else { 0.0 };
        let press_target = if self.pressable && flags.pressed {
            1.0
        } else {
            0.0
        };
        let raw_dt = now
            .saturating_duration_since(state.updated_at)
            .as_secs_f32()
            .min(0.05);
        let dt = if state.was_animating {
            raw_dt
        } else {
            raw_dt.min(1.0 / 60.0)
        };
        state.updated_at = now;

        let hover_settled = step_channel(
            &mut state.hover_spring,
            hover_target,
            self.hover_spring,
            dt,
            reduce_motion,
        );
        let press_settled = step_channel(
            &mut state.press_spring,
            press_target,
            self.press_spring,
            dt,
            reduce_motion,
        );
        let active_settled = step_channel(
            &mut state.active_spring,
            active_target,
            self.active_spring,
            dt,
            reduce_motion,
        );
        let all_settled = hover_settled && press_settled && active_settled;
        state.was_animating = !all_settled;

        let frame = MotionFrame {
            hover: state.hover_spring.position.clamp(0.0, 1.0),
            press: state.press_spring.position.clamp(0.0, 1.15),
            active: state.active_spring.position.clamp(0.0, 1.0),
        };
        (frame, all_settled)
    }

    #[cfg(test)]
    pub(crate) fn is_pressable(&self) -> bool {
        self.pressable
    }
}

pub struct MotionLayoutState {
    inner: AnyElement,
    flags: Rc<Cell<PointerFlags>>,
}

impl Element for InteractiveMotion {
    type RequestLayoutState = MotionLayoutState;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.motion_id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let reduce_motion = cx.reduce_motion();
        let is_active = self.is_active;

        window.with_element_state(
            global_id.expect("InteractiveMotion has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state =
                    state.unwrap_or_else(|| InteractiveMotionState::new(is_active, now));
                let (frame, all_settled) = self.step_state(&mut state, now, reduce_motion);

                let builder = self
                    .builder
                    .take()
                    .expect("InteractiveMotion::request_layout called once");
                let mut inner = builder(frame);
                let layout_id = inner.request_layout(window, cx);

                if !all_settled {
                    window.request_animation_frame();
                }

                (
                    (
                        layout_id,
                        MotionLayoutState {
                            inner,
                            flags: state.flags.clone(),
                        },
                    ),
                    state,
                )
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(ref probe) = self.on_bounds {
            probe(bounds);
        }
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        layout_state.inner.prepaint(window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.disabled {
            let current_view = window.current_view();
            let flags = &layout_state.flags;

            // `gpui_platform_windows` suppresses synthetic `WM_MOUSEMOVE` events when the cursor
            // coordinates have not changed, while `window.mouse_hit_test` is recomputed right
            // before `paint()`. Reconciling `hovered` here ensures controls that slide or mount
            // under a stationary cursor (such as the next tab's `×` after closing a tab, or tabs
            // scrolling past the pointer) highlight immediately without wiggling the mouse.
            let cursor_in_window = if cfg!(test) {
                window.is_window_hovered()
                    || f32::from(window.mouse_position().x) > 0.5
                    || f32::from(window.mouse_position().y) > 0.5
            } else {
                window.is_window_hovered()
            };
            if reconcile_stationary_hover(flags, cursor_in_window, hitbox.is_hovered(window)) {
                window.request_animation_frame();
            }

            // Register BEFORE `inner.paint` so any nested child calling `cx.stop_propagation()`
            // in `DispatchPhase::Bubble` (which iterates listeners in reverse paint order)
            // suppresses parent `pressed` state cleanly (e.g. `#tab-close` inside `.tab`).
            let hb_move = hitbox.clone();
            let flags_move = flags.clone();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let hovered = hb_move.is_hovered(window);
                    let mut cur = flags_move.get();
                    if cur.hovered != hovered {
                        cur.hovered = hovered;
                        flags_move.set(cur);
                        cx.notify(current_view);
                    }
                }
            });

            let pressable = self.pressable;
            let hb_down = hitbox.clone();
            let flags_down = flags.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    let hovered = hb_down.is_hovered(window);
                    if Self::handle_pointer_down(pressable, &flags_down, hovered) {
                        cx.notify(current_view);
                    }
                }
            });

            let hb_up = hitbox.clone();
            let flags_up = flags.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    let hovered = hb_up.is_hovered(window);
                    if Self::handle_pointer_up(&flags_up, hovered) {
                        cx.notify(current_view);
                    }
                }
            });
        }

        layout_state.inner.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::rgba;
    use vetra_core::style::{ColorStop, parse_stylesheet};

    #[test]
    fn effects_and_spatial_springs_settle_within_desktop_budget_and_effects_never_overshoot() {
        for (name, cfg, min_ms, max_ms) in [
            ("effects_fast", effects_fast_spring(), 70, 145),
            ("effects_standard", effects_standard_spring(), 110, 195),
        ] {
            let mut state = SpringState {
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
                    SpringState {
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
                    SpringState {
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
                SpringState {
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
        let css = r#"
            .fast { transition: background 90ms ease-out; }
            .slow { transition: all 320ms ease; }
            .bouncy { transition: all 200ms cubic-bezier(0.2, 1.25, 0.3, 1.0); }
            .off { transition: none; }
            .zero { transition: background 0ms linear; }
        "#;
        let sheet = parse_stylesheet(css).expect("parse css");
        let init = SpringState {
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
            let t = i as f32 / 20.0;
            let y = m3_emphasized_decelerate(t);
            assert!(y >= prev - 1e-4, "non-monotonic at t={t}: {y} < {prev}");
            prev = y;
        }
    }

    #[test]
    fn transparent_to_solid_and_solid_to_gradient_interpolation_avoid_dark_halos_and_pops() {
        let hover_bg: Hsla = rgba(0x3b82f6ff).into();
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
        let t_retract =
            t0 + FULLSCREEN_TOAST_ENTER + FULLSCREEN_TOAST_HOLD + Duration::from_millis(70);
        let (p_retract, anim_retract, close_retract) = toast.step(t_retract, false);
        assert!(p_retract > 0.05 && p_retract < 0.90 && anim_retract && !close_retract);

        assert!(toast.set_cursor_pinned(true, t_retract, false));
        assert!(toast.auto_hide_deadline().is_none());
        let (p_rev, _anim_rev, close_rev) =
            toast.step(t_retract + Duration::from_millis(90), false);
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
            let x = x_step as f32 * 10.0;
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
    fn reconcile_stationary_hover_highlights_next_close_button_without_mouse_move() {
        let flags = Cell::new(PointerFlags::default());

        // Next tab's close button slides under stationary in-window cursor after closing a tab:
        // flips `hovered` to true and requests one animation frame.
        assert!(reconcile_stationary_hover(&flags, true, true));
        assert!(flags.get().hovered);
        // Subsequent settled frames with stationary cursor do not request redundant frames.
        assert!(!reconcile_stationary_hover(&flags, true, true));

        // Element scrolls away from stationary cursor while pressed: clears `hovered`, keeps `pressed`.
        flags.set(PointerFlags {
            hovered: true,
            pressed: true,
        });
        assert!(reconcile_stationary_hover(&flags, true, false));
        assert_eq!(
            flags.get(),
            PointerFlags {
                hovered: false,
                pressed: true,
            }
        );

        // Cursor outside window never triggers hover even if coordinates match.
        assert!(!reconcile_stationary_hover(&flags, false, true));
        assert!(!flags.get().hovered);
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
        use super::{MODAL_SLIDE_OFFSET_PX, ModalMotionState};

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
        use super::{MODAL_SLIDE_OFFSET_PX, ModalMotionState};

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
}
