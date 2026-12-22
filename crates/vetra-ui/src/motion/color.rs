use gpui::{Background as GpuiBackground, Hsla, Rgba, linear_color_stop, linear_gradient};
use vetra_core::style::{Background, Color, LinearGradient};

use crate::style_bridge::{to_gpui_bg, to_hsla};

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
