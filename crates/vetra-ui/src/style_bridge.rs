use gpui::{
    Background as GpuiBackground, Hsla, Length as GpuiLength, Styled, linear_color_stop,
    linear_gradient, px, relative, rgba,
};
use vetra_core::style::{
    Background, BorderSide, Color, ColorStop, DisplayMode, FlexDirection, Length, LinearGradient,
    StyleDeclaration, StyleSheet,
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
        dst.background = src.background.clone();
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
        let inactive_classes: Vec<&str> = classes
            .iter()
            .copied()
            .filter(|c| *c != "active")
            .collect();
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

#[cfg(test)]
mod tests {
    use super::*;
    use vetra_core::style::parse_stylesheet;

    #[test]
    fn shared_active_style_matches_tabs_and_nav_buttons_and_preserves_active_on_hover() {
        let sheet = parse_stylesheet(include_str!("../../../assets/default_theme.css"))
            .expect("parse default_theme.css");

        let active_tab = resolve_interactive_style(&sheet, None, &["tab", "active"]);
        let active_menu = resolve_interactive_style(&sheet, Some("nav-menu"), &["nav-btn", "active"]);

        assert_eq!(active_tab.base.background, active_menu.base.background);
        assert_eq!(active_tab.base.color, active_menu.base.color);
        assert_eq!(active_tab.base.border, active_menu.base.border);
        assert_eq!(active_tab.hover, StyleDeclaration::default());
        assert_eq!(active_menu.hover, StyleDeclaration::default());
    }

    #[test]
    fn legacy_theme_without_shared_active_rule_falls_back_to_tab_active_surface() {
        let legacy_css = r#"
            .tab { background: #202430; color: #b4bccd; border: 1px solid #2c3142; padding: 6px 12px; }
            .tab.active { background: #334066; color: #ffffff; border: 1px solid #4e64a3; }
            .nav-btn { background: #202430; color: #cbd2e1; border: 1px solid #2d3345; padding: 5px 10px; }
            .nav-btn:hover { background: #2e3548; color: #ffffff; }
        "#;
        let sheet = parse_stylesheet(legacy_css).expect("parse legacy css");

        let nav_base = sheet.resolve(None, &["nav-btn"]);
        let active_tab = resolve_interactive_style(&sheet, None, &["tab", "active"]);
        let active_menu = resolve_interactive_style(&sheet, Some("nav-menu"), &["nav-btn", "active"]);

        assert_eq!(active_menu.base.background, active_tab.base.background);
        assert_eq!(active_menu.base.color, active_tab.base.color);
        assert_eq!(active_menu.base.border, active_tab.base.border);
        assert_eq!(active_menu.base.padding, nav_base.padding);
        assert_eq!(active_menu.hover, StyleDeclaration::default());
    }
}
