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
#[must_use]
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

#[must_use]
pub fn to_hsla(c: Color) -> Hsla {
    rgba(c.to_rgba_u32()).into()
}

#[must_use]
pub fn to_gpui_bg(bg: &Background) -> GpuiBackground {
    match bg {
        Background::Solid(c) => to_hsla(*c).into(),
        Background::LinearGradient(grad) => {
            let first = grad.stops.first().map_or_else(
                || linear_color_stop(to_hsla(Color::rgb(32, 36, 48)), 0.0),
                |s| linear_color_stop(to_hsla(s.color), s.position),
            );
            let last = grad.stops.last().map_or_else(
                || linear_color_stop(to_hsla(Color::rgb(24, 28, 38)), 1.0),
                |s| linear_color_stop(to_hsla(s.color), s.position),
            );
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

#[must_use]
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
        .or_else(|| decl.border_top.map(|b| b.color))
        .or_else(|| decl.border_right.map(|b| b.color))
        .or_else(|| decl.border_bottom.map(|b| b.color))
        .or_else(|| decl.border_left.map(|b| b.color))
        .map(to_hsla)
}

fn decl_border_side_widths(decl: &StyleDeclaration) -> (f32, f32, f32, f32) {
    let base = decl.border.map_or(0.0, |b| b.width);
    (
        decl.border_top.map_or(base, |b| b.width),
        decl.border_right.map_or(base, |b| b.width),
        decl.border_bottom.map_or(base, |b| b.width),
        decl.border_left.map_or(base, |b| b.width),
    )
}

fn apply_stable_border_widths<E: Styled>(
    mut el: E,
    inactive: &StyleDeclaration,
    active: Option<&StyleDeclaration>,
) -> (E, bool) {
    let (it, ir, ib, il) = decl_border_side_widths(inactive);
    let (at, ar, ab, al) = active.map_or((0.0, 0.0, 0.0, 0.0), decl_border_side_widths);
    let (t, r, b, l) = (it.max(at), ir.max(ar), ib.max(ab), il.max(al));
    let has_border = t > 0.0 || r > 0.0 || b > 0.0 || l > 0.0;
    if !has_border {
        return (el, false);
    }
    if (t - r).abs() <= 1e-4 && (t - b).abs() <= 1e-4 && (t - l).abs() <= 1e-4 {
        el = el.border(px(t));
    } else {
        if t > 0.0 {
            el = el.border_t(px(t));
        }
        if r > 0.0 {
            el = el.border_r(px(r));
        }
        if b > 0.0 {
            el = el.border_b(px(b));
        }
        if l > 0.0 {
            el = el.border_l(px(l));
        }
    }
    (el, true)
}

fn press_shifted_background(bg: &Background, press_t: f32) -> Background {
    if press_t <= 1e-3 {
        return bg.clone();
    }
    let shift_color = |c: Color| -> Color {
        let shifted = gpui::Rgba::from(apply_press_tint(to_hsla(c), press_t));
        Color::rgba(
            vetra_core::num::f32_to_u8((shifted.r.clamp(0.0, 1.0) * 255.0).round()),
            vetra_core::num::f32_to_u8((shifted.g.clamp(0.0, 1.0) * 255.0).round()),
            vetra_core::num::f32_to_u8((shifted.b.clamp(0.0, 1.0) * 255.0).round()),
            vetra_core::num::f32_to_u8((shifted.a.clamp(0.0, 1.0) * 255.0).round()),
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
#[must_use]
pub fn resolve_css_motion_springs(
    decl: &StyleDeclaration,
) -> (Option<SpringConfig>, Option<SpringConfig>) {
    let hover = spring_from_css_declaration(decl, "background", effects_fast_spring());
    let active = spring_from_css_declaration(decl, "background", effects_standard_spring());
    (hover, active)
}

fn resolve_blended_background(
    inactive: &ResolvedInteractiveStyle,
    active: Option<&ResolvedInteractiveStyle>,
    hover_t: f32,
    press_t: f32,
    active_t: f32,
) -> Option<gpui::Background> {
    let shift = |bg: &vetra_core::style::Background| {
        if press_t > 1e-3 {
            press_shifted_background(bg, press_t)
        } else {
            bg.clone()
        }
    };
    let inactive_hover_bg = inactive
        .hover
        .background
        .as_ref()
        .or(inactive.base.background.as_ref());
    let inactive_base = inactive.base.background.as_ref().map(shift);
    let inactive_hover = inactive_hover_bg.map(shift);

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

        if active_t >= 0.999 {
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
        } else if hover_t <= 1e-3 || inactive_base == inactive_hover {
            lerp_gpui_background(inactive_base.as_ref(), act_bg.as_ref(), active_t)
        } else {
            lerp_gpui_background(inactive_hover.as_ref(), act_bg.as_ref(), active_t)
        }
    } else {
        lerp_gpui_background(inactive_base.as_ref(), inactive_hover.as_ref(), hover_t)
    }
}

fn resolve_blended_hsla<F>(
    inactive: &ResolvedInteractiveStyle,
    active: Option<&ResolvedInteractiveStyle>,
    hover_t: f32,
    active_t: f32,
    pick: F,
) -> Option<Hsla>
where
    F: Fn(&vetra_core::StyleDeclaration) -> Option<Hsla>,
{
    let inact = lerp_optional_hsla(
        pick(&inactive.base),
        pick(&inactive.hover).or_else(|| pick(&inactive.base)),
        hover_t,
    );
    if let Some(act) = active
        && active_t > 1e-3
    {
        let act_color = lerp_optional_hsla(
            pick(&act.base),
            pick(&act.hover).or_else(|| pick(&act.base)),
            hover_t,
        );
        lerp_optional_hsla(inact, act_color, active_t)
    } else {
        inact
    }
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
    let (mut el, has_border) = apply_stable_border_widths(
        apply_style(el, layout_decl),
        &inactive.base,
        active.map(|act| &act.base),
    );

    let hover_t = frame.hover.clamp(0.0, 1.0);
    let press_t = frame.press.clamp(0.0, 1.0);
    let active_t = if active.is_some() {
        frame.active.clamp(0.0, 1.0)
    } else {
        0.0
    };

    if let Some(bg) = resolve_blended_background(inactive, active, hover_t, press_t, active_t) {
        el = el.bg(bg);
    }
    if let Some(fg) = resolve_blended_hsla(inactive, active, hover_t, active_t, |d| {
        d.color.map(to_hsla)
    }) {
        el = el.text_color(fg);
    }
    if let Some(bc) = resolve_blended_hsla(inactive, active, hover_t, active_t, decl_border_color) {
        el = el.border_color(bc);
    } else if has_border {
        el = el.border_color(gpui::transparent_black());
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

    #[test]
    fn default_theme_bookmark_item_matches_active_border_width() {
        let sheet = parse_stylesheet(include_str!("../../../assets/default_theme.css"))
            .expect("parse default_theme.css");

        for classes in [&["bookmark-item"][..], &["bookmark-item", "anonymous"][..]] {
            let mut active_classes = classes.to_vec();
            active_classes.push("active");
            let inactive = resolve_interactive_style(&sheet, None, classes);
            let active = resolve_interactive_style(&sheet, None, &active_classes);

            let inactive_border = inactive
                .base
                .border
                .expect("bookmark-item must reserve a resting border matching .active");
            let active_border = active
                .base
                .border
                .expect("bookmark-item.active must define a border");
            assert_eq!(inactive_border.width, active_border.width);
            assert_eq!(inactive_border.color.a, 0);
        }
    }

    #[test]
    fn apply_animated_interactive_style_keeps_border_widths_stable_when_only_active_has_border() {
        let custom_css = r"
            .bookmark-item { padding: 3px 7px; color: #cbd2e1; }
            .active { background: #334066; color: #ffffff; border: 1px solid #4e64a3; }
        ";
        let sheet = parse_stylesheet(custom_css).expect("parse custom css");
        let inactive = resolve_interactive_style(&sheet, None, &["bookmark-item"]);
        let active = resolve_interactive_style(&sheet, None, &["bookmark-item", "active"]);

        let eval = |active_phase: f32| {
            let frame = MotionFrame {
                active: active_phase,
                ..Default::default()
            };
            apply_animated_interactive_style(
                gpui::StyleRefinement::default(),
                &inactive,
                Some(&active),
                frame,
            )
        };

        let at_0 = eval(0.0);
        let at_quarter = eval(0.25);
        let at_half = eval(0.5);
        let at_1 = eval(1.0);

        let expected_widths = gpui::EdgesRefinement {
            top: Some(px(1.0).into()),
            right: Some(px(1.0).into()),
            bottom: Some(px(1.0).into()),
            left: Some(px(1.0).into()),
        };
        assert_eq!(at_0.border_widths, expected_widths);
        assert_eq!(at_quarter.border_widths, expected_widths);
        assert_eq!(at_half.border_widths, expected_widths);
        assert_eq!(at_1.border_widths, expected_widths);
        assert_eq!(at_0.border_color, Some(gpui::transparent_black()));
        assert!(
            at_quarter
                .border_color
                .is_some_and(|c| c.a > 0.1 && c.a < 0.5)
        );
        assert_eq!(
            at_1.border_color,
            Some(to_hsla(Color::rgb(0x4e, 0x64, 0xa3)))
        );
    }
}
