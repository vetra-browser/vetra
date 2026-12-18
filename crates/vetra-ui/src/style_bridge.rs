use gpui::{
    Background as GpuiBackground, Hsla, Length as GpuiLength, Styled, linear_color_stop,
    linear_gradient, px, relative, rgba,
};
use vetra_core::style::{Background, Color, DisplayMode, FlexDirection, Length, StyleDeclaration};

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
