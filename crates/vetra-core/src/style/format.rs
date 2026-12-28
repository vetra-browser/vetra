use super::types::{
    Background, BorderSide, Color, DisplayMode, Edges, FlexDirection, Length, Selector,
    StyleDeclaration, StyleRule,
};

pub(super) fn format_style_rules(rules: &[StyleRule]) -> String {
    let mut blocks = Vec::with_capacity(rules.len());
    for rule in rules {
        let selectors = rule
            .selectors
            .iter()
            .map(format_selector)
            .collect::<Vec<_>>()
            .join(", ");
        let lines = format_declaration_lines(&rule.declarations);
        if selectors.is_empty() || lines.is_empty() {
            continue;
        }
        let mut block = format!("{selectors} {{\n");
        for line in lines {
            block.push_str("    ");
            block.push_str(&line);
            block.push('\n');
        }
        block.push('}');
        blocks.push(block);
    }
    blocks.join("\n\n")
}

fn format_selector(sel: &Selector) -> String {
    let mut out = String::new();
    if let Some(ref id) = sel.id {
        out.push('#');
        out.push_str(id);
    }
    for cls in &sel.classes {
        out.push('.');
        out.push_str(cls);
    }
    if sel.hover {
        out.push_str(":hover");
    }
    out
}

fn format_declaration_lines(d: &StyleDeclaration) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(mode) = d.display {
        let s = match mode {
            DisplayMode::Flex => "flex",
            DisplayMode::Grid => "grid",
            DisplayMode::None => "none",
        };
        lines.push(format!("display: {s};"));
    }
    if let Some(dir) = d.flex_direction {
        let s = match dir {
            FlexDirection::Row => "row",
            FlexDirection::Column => "column",
            FlexDirection::RowReverse => "row-reverse",
            FlexDirection::ColumnReverse => "column-reverse",
        };
        lines.push(format!("flex-direction: {s};"));
    }
    if let Some(v) = d.gap {
        lines.push(format!("gap: {}px;", format_num(v)));
    }
    if let Some(v) = d.width {
        lines.push(format!("width: {};", format_length(v)));
    }
    if let Some(v) = d.height {
        lines.push(format!("height: {};", format_length(v)));
    }
    if let Some(v) = d.min_width {
        lines.push(format!("min-width: {};", format_length(v)));
    }
    if let Some(v) = d.max_width {
        lines.push(format!("max-width: {};", format_length(v)));
    }
    if let Some(v) = d.min_height {
        lines.push(format!("min-height: {};", format_length(v)));
    }
    if let Some(v) = d.max_height {
        lines.push(format!("max-height: {};", format_length(v)));
    }
    if let Some(e) = d.padding {
        lines.push(format!("padding: {};", format_edges(e)));
    }
    if let Some(e) = d.margin {
        lines.push(format!("margin: {};", format_edges(e)));
    }
    if let Some(ref bg) = d.background {
        lines.push(format!("background: {};", format_background(bg)));
    }
    if let Some(c) = d.color {
        lines.push(format!("color: {};", format_color(c)));
    }
    if let Some(b) = d.border {
        lines.push(format!("border: {};", format_border(b)));
    }
    if let Some(b) = d.border_top {
        lines.push(format!("border-top: {};", format_border(b)));
    }
    if let Some(b) = d.border_right {
        lines.push(format!("border-right: {};", format_border(b)));
    }
    if let Some(b) = d.border_bottom {
        lines.push(format!("border-bottom: {};", format_border(b)));
    }
    if let Some(b) = d.border_left {
        lines.push(format!("border-left: {};", format_border(b)));
    }
    if let Some(c) = d.border_color {
        lines.push(format!("border-color: {};", format_color(c)));
    }
    if let Some(r) = d.border_radius {
        lines.push(format!("border-radius: {}px;", format_num(r)));
    }
    if let Some(o) = d.order {
        lines.push(format!("order: {o};"));
    }
    if let Some(op) = d.opacity {
        lines.push(format!("opacity: {};", format_num(op)));
    }
    if let Some(fs) = d.font_size {
        lines.push(format!("font-size: {}px;", format_num(fs)));
    }
    if !d.transitions.is_empty() {
        let joined = d
            .transitions
            .iter()
            .map(|t| {
                if t.is_none() {
                    "none".to_string()
                } else {
                    format!("{} {}ms {}", t.property, t.duration_ms, t.easing)
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("transition: {joined};"));
    }
    lines
}

fn format_num(v: f32) -> String {
    if (v - v.round()).abs() < 1e-4 {
        format!("{}", crate::num::f32_to_i32(v.round()))
    } else {
        format!("{v}")
    }
}

fn format_length(len: Length) -> String {
    match len {
        Length::Px(v) => format!("{}px", format_num(v)),
        Length::Percent(p) => format!("{}%", format_num(p)),
        Length::Auto => "auto".to_string(),
    }
}

fn format_edges(e: Edges) -> String {
    if (e.top - e.right).abs() < 1e-4
        && (e.top - e.bottom).abs() < 1e-4
        && (e.top - e.left).abs() < 1e-4
    {
        format!("{}px", format_num(e.top))
    } else if (e.top - e.bottom).abs() < 1e-4 && (e.right - e.left).abs() < 1e-4 {
        format!("{}px {}px", format_num(e.top), format_num(e.right))
    } else {
        format!(
            "{}px {}px {}px {}px",
            format_num(e.top),
            format_num(e.right),
            format_num(e.bottom),
            format_num(e.left)
        )
    }
}

fn format_color(c: Color) -> String {
    if c.a == 0 && c.r == 0 && c.g == 0 && c.b == 0 {
        "transparent".to_string()
    } else if c.a == 255 {
        format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
    }
}

fn format_background(bg: &Background) -> String {
    match bg {
        Background::Solid(c) => format_color(*c),
        Background::LinearGradient(g) => {
            let stops = g
                .stops
                .iter()
                .map(|s| {
                    format!(
                        "{} {}%",
                        format_color(s.color),
                        format_num(s.position * 100.0)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("linear-gradient({}deg, {stops})", format_num(g.angle_deg))
        }
    }
}

fn format_border(b: BorderSide) -> String {
    if b.width == 0.0 && b.color == Color::rgba(0, 0, 0, 0) {
        "none".to_string()
    } else {
        format!("{}px solid {}", format_num(b.width), format_color(b.color))
    }
}
