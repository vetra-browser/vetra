use gpui::{
    Background as GpuiBackground, Hsla, Length as GpuiLength, SpringConfig, Styled,
    linear_color_stop, linear_gradient, px, relative, rgba,
};
use vetra_core::style::{
    Background, BorderSide, Color, ColorStop, DisplayMode, FlexDirection, Length, LinearGradient,
    StyleDeclaration, StyleSheet,
};

use crate::motion::{
    MotionFrame, apply_press_tint, effects_fast_spring, effects_standard_spring,
    lerp_gpui_background, lerp_optional_hsla, spring_from_css_declaration,
};

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedInteractiveStyle {
    pub base: StyleDeclaration,
    pub hover: StyleDeclaration,
}

fn default_active_surface() -> StyleDeclaration {
    StyleDeclaration {
        background: Some(Background::LinearGradient(LinearGradient {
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
        })),
        color: Some(Color::rgb(0xff, 0xff, 0xff)),
        border: Some(BorderSide {
            width: 1.0,
            color: Color::rgb(0x4e, 0x64, 0xa3),
        }),
        ..StyleDeclaration::default()
    }
}

fn copy_surface_overrides(dst: &mut StyleDeclaration, src: &StyleDeclaration) {
    if src.background.is_some() {
        dst.background.clone_from(&src.background);
    }
    if src.color.is_some() {
        dst.color = src.color;
    }
    if src.border.is_some() {
        dst.border = src.border;
    }
    if src.border_color.is_some() {
        dst.border_color = src.border_color;
    }
}

fn resolve_shared_active_surface(stylesheet: &StyleSheet) -> StyleDeclaration {
    let shared = stylesheet.resolve(None, &["active"]);
    if shared.background.is_some()
        || shared.color.is_some()
        || shared.border.is_some()
        || shared.border_color.is_some()
    {
        return shared;
    }

    // Legacy theme compatibility: derive active surface from `.tab.active` if `.active` is absent.
    let tab_base = stylesheet.resolve(None, &["tab"]);
    let tab_active = stylesheet.resolve(None, &["tab", "active"]);
    if tab_active != tab_base {
        let mut surface = StyleDeclaration::default();
        if tab_active.background != tab_base.background {
            surface.background = tab_active.background;
        }
        if tab_active.color != tab_base.color {
            surface.color = tab_active.color;
        }
        if tab_active.border != tab_base.border {
            surface.border = tab_active.border;
        }
        if tab_active.border_color != tab_base.border_color {
            surface.border_color = tab_active.border_color;
        }
        if surface != StyleDeclaration::default() {
            return surface;
        }
    }

    default_active_surface()
}

/// Resolves base and `:hover` styles for interactive chrome controls (tabs, nav buttons, toggles).
///
/// - Applies the shared `.active` surface fallback when `"active"` is present but the stylesheet
///   doesn't define an explicit rule for it (e.g. an older `profile/theme.css`).
/// - Suppresses plain inactive `:hover` rules when active so hovering an active control does not
///   overwrite its active surface unless an explicit `.active:hover` rule is defined.
pub fn resolve_interactive_style(
    stylesheet: &StyleSheet,
    id: Option<&str>,
    classes: &[&str],
) -> ResolvedInteractiveStyle {
    let mut base = stylesheet.resolve(id, classes);
    let mut hover = stylesheet.resolve_hover(id, classes);

    if classes.contains(&"active") {
        let inactive_classes: Vec<&str> =
            classes.iter().copied().filter(|c| *c != "active").collect();
        let inactive_base = stylesheet.resolve(id, &inactive_classes);
        if base == inactive_base {
            let surface = resolve_shared_active_surface(stylesheet);
            copy_surface_overrides(&mut base, &surface);
        }

        let inactive_hover = stylesheet.resolve_hover(id, &inactive_classes);
        if hover == inactive_hover {
            hover = StyleDeclaration::default();
        }
    }

    ResolvedInteractiveStyle { base, hover }
}

pub fn to_hsla(c: Color) -> Hsla {
    rgba(c.to_rgba_u32()).into()
}

pub fn to_gpui_bg(bg: &Background) -> GpuiBackground {
    match bg {
        Background::Solid(c) => to_hsla(*c).into(),
        Background::LinearGradient(grad) => {
            let first = grad
                .stops
                .first()
                .map(|s| linear_color_stop(to_hsla(s.color), s.position))
                .unwrap_or_else(|| linear_color_stop(to_hsla(Color::rgb(32, 36, 48)), 0.0));
            let last = grad
                .stops
                .last()
                .map(|s| linear_color_stop(to_hsla(s.color), s.position))
                .unwrap_or_else(|| linear_color_stop(to_hsla(Color::rgb(24, 28, 38)), 1.0));
            linear_gradient(grad.angle_deg, first, last)
        }
    }
}

fn to_gpui_length(len: Length) -> GpuiLength {
    match len {
        Length::Px(v) => px(v).into(),
        Length::Percent(p) => relative(p / 100.0).into(),
        Length::Auto => gpui::Length::Auto,
    }
}

pub fn apply_style<E: Styled>(mut el: E, decl: &StyleDeclaration) -> E {
    match decl.display {
        Some(DisplayMode::Flex) => el = el.flex(),
        Some(DisplayMode::Grid) => el = el.grid(),
        Some(DisplayMode::None) => el = el.hidden(),
        None => {}
    }

    match decl.flex_direction {
        Some(FlexDirection::Row) => el = el.flex_row(),
        Some(FlexDirection::Column) => el = el.flex_col(),
        Some(FlexDirection::RowReverse) => el = el.flex_row_reverse(),
        Some(FlexDirection::ColumnReverse) => el = el.flex_col_reverse(),
        None => {}
    }

    if let Some(gap) = decl.gap {
        el = el.gap(px(gap));
    }
    if let Some(w) = decl.width {
        el = el.w(to_gpui_length(w));
    }
    if let Some(h) = decl.height {
        el = el.h(to_gpui_length(h));
    }
    if let Some(w) = decl.min_width {
        el = el.min_w(to_gpui_length(w));
    }
    if let Some(w) = decl.max_width {
        el = el.max_w(to_gpui_length(w));
    }
    if let Some(h) = decl.min_height {
        el = el.min_h(to_gpui_length(h));
    }
    if let Some(h) = decl.max_height {
        el = el.max_h(to_gpui_length(h));
    }

    if let Some(pad) = decl.padding {
        el = el
            .pt(px(pad.top))
            .pr(px(pad.right))
            .pb(px(pad.bottom))
            .pl(px(pad.left));
    }
    if let Some(m) = decl.margin {
        el = el
            .mt(px(m.top))
            .mr(px(m.right))
            .mb(px(m.bottom))
            .ml(px(m.left));
    }

    if let Some(ref bg) = decl.background {
        el = el.bg(to_gpui_bg(bg));
    }
    if let Some(c) = decl.color {
        el = el.text_color(to_hsla(c));
    }

    if let Some(b) = decl.border {
        el = el.border(px(b.width)).border_color(to_hsla(b.color));
    }
    if let Some(b) = decl.border_top {
        el = el.border_t(px(b.width)).border_color(to_hsla(b.color));
    }
    if let Some(b) = decl.border_right {
        el = el.border_r(px(b.width)).border_color(to_hsla(b.color));
    }
    if let Some(b) = decl.border_bottom {
        el = el.border_b(px(b.width)).border_color(to_hsla(b.color));
    }
    if let Some(b) = decl.border_left {
        el = el.border_l(px(b.width)).border_color(to_hsla(b.color));
    }
    if let Some(c) = decl.border_color {
        el = el.border_color(to_hsla(c));
    }
    if let Some(r) = decl.border_radius {
        el = el.rounded(px(r));
    }
    if let Some(op) = decl.opacity {
        el = el.opacity(op);
    }
    if let Some(fs) = decl.font_size {
        el = el.text_size(px(fs));
    }

    el
}

pub fn apply_hover(
    mut style: gpui::StyleRefinement,
    hover: &StyleDeclaration,
) -> gpui::StyleRefinement {
    if let Some(ref bg) = hover.background {
        style = style.bg(to_gpui_bg(bg));
    }
    if let Some(c) = hover.color {
        style = style.text_color(to_hsla(c));
    }
    if let Some(b) = hover.border {
        style = style.border(px(b.width)).border_color(to_hsla(b.color));
    }
    if let Some(c) = hover.border_color {
        style = style.border_color(to_hsla(c));
    }
    if let Some(op) = hover.opacity {
        style = style.opacity(op);
    }
    style
}

fn decl_border_color(decl: &StyleDeclaration) -> Option<Hsla> {
    decl.border_color
        .or_else(|| decl.border.map(|b| b.color))
        .map(to_hsla)
}

fn press_shifted_background(bg: &Background, press_t: f32) -> Background {
    if press_t <= 1e-3 {
        return bg.clone();
    }
    let shift_color = |c: Color| -> Color {
        let shifted = gpui::Rgba::from(apply_press_tint(to_hsla(c), press_t));
        Color::rgba(
            (shifted.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (shifted.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (shifted.b.clamp(0.0, 1.0) * 255.0).round() as u8,
            (shifted.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    };
    match bg {
        Background::Solid(c) => Background::Solid(shift_color(*c)),
        Background::LinearGradient(grad) => Background::LinearGradient(LinearGradient {
            angle_deg: grad.angle_deg,
            stops: grad
                .stops
                .iter()
                .map(|s| ColorStop {
                    color: shift_color(s.color),
                    position: s.position,
                })
                .collect(),
        }),
    }
}

/// Resolves hover and active-state `SpringConfig`s from CSS `transition` rules on `decl`,
/// falling back to Vetra's M3-hybrid effects springs when `transition` is omitted.
pub fn resolve_css_motion_springs(
    decl: &StyleDeclaration,
) -> (Option<SpringConfig>, Option<SpringConfig>) {
    let hover = spring_from_css_declaration(decl, "background", effects_fast_spring());
    let active = spring_from_css_declaration(decl, "background", effects_standard_spring());
    (hover, active)
}

/// Applies layout styles from `inactive.base` / `active.base` and smoothly interpolates
/// background (including `Solid <-> LinearGradient`), text color, border color, opacity, and
/// tactile press feedback across `(frame.hover, frame.press, frame.active)`.
pub fn apply_animated_interactive_style<E: Styled>(
    el: E,
    inactive: &ResolvedInteractiveStyle,
    active: Option<&ResolvedInteractiveStyle>,
    frame: MotionFrame,
) -> E {
    let layout_decl = match active {
        Some(act) if frame.active >= 0.5 => &act.base,
        _ => &inactive.base,
    };
    let mut el = apply_style(el, layout_decl);

    let hover_t = frame.hover.clamp(0.0, 1.0);
    let press_t = frame.press.clamp(0.0, 1.0);
    let active_t = if active.is_some() {
        frame.active.clamp(0.0, 1.0)
    } else {
        0.0
    };

    // Resolve inactive hovered background/colors, then blend toward active surface by `active_t`.
    let inactive_hover_bg = inactive
        .hover
        .background
        .as_ref()
        .or(inactive.base.background.as_ref());
    let inactive_bg_pressed_base = inactive.base.background.as_ref().map(|b| {
        if press_t > 1e-3 {
            press_shifted_background(b, press_t)
        } else {
            b.clone()
        }
    });
    let inactive_bg_pressed_hover = inactive_hover_bg.map(|b| {
        if press_t > 1e-3 {
            press_shifted_background(b, press_t)
        } else {
            b.clone()
        }
    });

    if let Some(act) = active
        && active_t > 1e-3
    {
        let act_hover_bg = act
            .hover
            .background
            .as_ref()
            .or(act.base.background.as_ref());
        let act_bg = if hover_t > 1e-3 {
            act_hover_bg
        } else {
            act.base.background.as_ref()
        }
        .map(|b| press_shifted_background(b, press_t));

        let inact_effective = if hover_t >= 0.999 {
            inactive_bg_pressed_hover.as_ref()
        } else if hover_t <= 1e-3 {
            inactive_bg_pressed_base.as_ref()
        } else {
            // Interpolate inactive base->hover first if solid, else pick blended endpoint.
            inactive_bg_pressed_hover.as_ref()
        };

        // When inactive is mid-hover and transitioning active, blend cleanly across all states.
        let blended_bg = if active_t >= 0.999 {
            lerp_gpui_background(
                act.base
                    .background
                    .as_ref()
                    .map(|b| press_shifted_background(b, press_t))
                    .as_ref(),
                act_hover_bg
                    .map(|b| press_shifted_background(b, press_t))
                    .as_ref(),
                hover_t,
            )
        } else if hover_t <= 1e-3 || inactive_bg_pressed_base == inactive_bg_pressed_hover {
            lerp_gpui_background(inactive_bg_pressed_base.as_ref(), act_bg.as_ref(), active_t)
        } else {
            lerp_gpui_background(inact_effective, act_bg.as_ref(), active_t)
        };
        if let Some(bg) = blended_bg {
            el = el.bg(bg);
        }

        let inact_fg = lerp_optional_hsla(
            inactive.base.color.map(to_hsla),
            inactive.hover.color.or(inactive.base.color).map(to_hsla),
            hover_t,
        );
        let act_fg = lerp_optional_hsla(
            act.base.color.map(to_hsla),
            act.hover.color.or(act.base.color).map(to_hsla),
            hover_t,
        );
        if let Some(fg) = lerp_optional_hsla(inact_fg, act_fg, active_t) {
            el = el.text_color(fg);
        }

        let inact_border = lerp_optional_hsla(
            decl_border_color(&inactive.base),
            decl_border_color(&inactive.hover).or_else(|| decl_border_color(&inactive.base)),
            hover_t,
        );
        let act_border = lerp_optional_hsla(
            decl_border_color(&act.base),
            decl_border_color(&act.hover).or_else(|| decl_border_color(&act.base)),
            hover_t,
        );
        if let Some(bc) = lerp_optional_hsla(inact_border, act_border, active_t) {
            el = el.border_color(bc);
        }
    } else {
        if let Some(bg) = lerp_gpui_background(
            inactive_bg_pressed_base.as_ref(),
            inactive_bg_pressed_hover.as_ref(),
            hover_t,
        ) {
            el = el.bg(bg);
        }
        if let Some(fg) = lerp_optional_hsla(
            inactive.base.color.map(to_hsla),
            inactive.hover.color.or(inactive.base.color).map(to_hsla),
            hover_t,
        ) {
            el = el.text_color(fg);
        }
        if let Some(bc) = lerp_optional_hsla(
            decl_border_color(&inactive.base),
            decl_border_color(&inactive.hover).or_else(|| decl_border_color(&inactive.base)),
            hover_t,
        ) {
            el = el.border_color(bc);
        }
    }

    let base_op = layout_decl.opacity.unwrap_or(1.0);
    let hover_op = match active {
        Some(act) if active_t >= 0.5 => act.hover.opacity.or(act.base.opacity).unwrap_or(base_op),
        _ => inactive
            .hover
            .opacity
            .or(inactive.base.opacity)
            .unwrap_or(base_op),
    };
    let op = base_op + (hover_op - base_op) * hover_t;
    if (op - 1.0).abs() > 1e-3 {
        el = el.opacity(op.clamp(0.0, 1.0));
    }

    el
}

#[cfg(test)]
mod tests {
    use super::*;
    use vetra_core::style::parse_stylesheet;

    #[test]
    fn shared_active_style_matches_tabs_and_nav_buttons_and_preserves_active_on_hover() {
        let sheet = parse_stylesheet(include_str!("../../../assets/default_theme.css"))
            .expect("parse default_theme.css");

        let active_tab = resolve_interactive_style(&sheet, None, &["tab", "active"]);
        let active_menu =
            resolve_interactive_style(&sheet, Some("nav-menu"), &["nav-btn", "active"]);

        assert_eq!(active_tab.base.background, active_menu.base.background);
        assert_eq!(active_tab.base.color, active_menu.base.color);
        assert_eq!(active_tab.base.border, active_menu.base.border);
        assert_eq!(active_tab.hover, StyleDeclaration::default());
        assert_eq!(active_menu.hover, StyleDeclaration::default());
    }

    #[test]
    fn legacy_theme_without_shared_active_rule_falls_back_to_tab_active_surface() {
        let legacy_css = r"
            .tab { background: #202430; color: #b4bccd; border: 1px solid #2c3142; padding: 6px 12px; }
            .tab.active { background: #334066; color: #ffffff; border: 1px solid #4e64a3; }
            .nav-btn { background: #202430; color: #cbd2e1; border: 1px solid #2d3345; padding: 5px 10px; }
            .nav-btn:hover { background: #2e3548; color: #ffffff; }
        ";
        let sheet = parse_stylesheet(legacy_css).expect("parse legacy css");

        let nav_base = sheet.resolve(None, &["nav-btn"]);
        let active_tab = resolve_interactive_style(&sheet, None, &["tab", "active"]);
        let active_menu =
            resolve_interactive_style(&sheet, Some("nav-menu"), &["nav-btn", "active"]);

        assert_eq!(active_menu.base.background, active_tab.base.background);
        assert_eq!(active_menu.base.color, active_tab.base.color);
        assert_eq!(active_menu.base.border, active_tab.base.border);
        assert_eq!(active_menu.base.padding, nav_base.padding);
        assert_eq!(active_menu.hover, StyleDeclaration::default());
    }
}
