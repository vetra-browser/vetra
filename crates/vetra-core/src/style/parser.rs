use super::types::{
    Background, BorderSide, Color, ColorStop, DisplayMode, Edges, FlexDirection, Length,
    LinearGradient, Selector, StyleDeclaration, StyleError, StyleRule, StyleSheet, TransitionSpec,
};
use cssparser::{ParseError, Parser, SourcePosition, Token};

/// Parses a Vetra theme CSS subset string into a [`StyleSheet`].
///
/// # Errors
///
/// Currently never returns an error (malformed rules and declarations are skipped),
/// keeping `Result<StyleSheet, StyleError>` for forward-compatible diagnostics.
pub fn parse_stylesheet(css: &str) -> Result<StyleSheet, StyleError> {
    let mut parser = Parser::new(css);
    let mut rules = Vec::new();

    while !parser.is_exhausted() {
        parser.skip_whitespace();
        if parser.is_exhausted() {
            break;
        }
        let start = parser.position();
        let mut selectors = Vec::new();
        let mut current = Selector {
            id: None,
            classes: Vec::new(),
            hover: false,
        };
        let mut has_part = false;
        let mut found_block = false;

        while let Ok(token) = parser.next_including_whitespace() {
            match token {
                Token::CurlyBracketBlock => {
                    if has_part {
                        selectors.push(current);
                    }
                    found_block = true;
                    break;
                }
                Token::Comma => {
                    if has_part {
                        selectors.push(current);
                        current = Selector {
                            id: None,
                            classes: Vec::new(),
                            hover: false,
                        };
                        has_part = false;
                    }
                }
                Token::IDHash(name) => {
                    current.id = Some(name.as_ref().to_string());
                    has_part = true;
                }
                Token::Delim('.') => {
                    if let Ok(Token::Ident(cls)) = parser.next() {
                        current.classes.push(cls.as_ref().to_string());
                        has_part = true;
                    }
                }
                Token::Colon => {
                    if let Ok(Token::Ident(pseudo)) = parser.next()
                        && pseudo.eq_ignore_ascii_case("hover")
                    {
                        current.hover = true;
                        has_part = true;
                    }
                }
                _ => {}
            }
        }

        if !found_block {
            if parser.position() == start {
                break;
            }
            continue;
        }

        let decl = parser
            .parse_nested_block(|block| Ok::<_, ParseError<()>>(parse_declaration_block(block)))
            .unwrap_or_default();

        if !selectors.is_empty() {
            rules.push(StyleRule {
                selectors,
                declarations: decl,
            });
        }
    }

    Ok(StyleSheet { rules })
}

fn parse_declaration_block(parser: &mut Parser<'_>) -> StyleDeclaration {
    let mut out = StyleDeclaration::default();

    while !parser.is_exhausted() {
        parser.skip_whitespace();
        if parser.is_exhausted() {
            break;
        }
        let prop_name: String = match parser.next() {
            Ok(Token::Ident(name)) => name.as_ref().to_ascii_lowercase(),
            Ok(Token::Semicolon) => continue,
            _ => {
                skip_until_semicolon(parser);
                continue;
            }
        };

        if parser.expect_colon().is_err() {
            skip_until_semicolon(parser);
            continue;
        }

        let value_start = parser.position();
        let raw_value = collect_value_slice(parser, value_start);
        apply_property(&mut out, &prop_name, raw_value.trim());
    }

    out
}

fn skip_until_semicolon(parser: &mut Parser<'_>) {
    while let Ok(tok) = parser.next() {
        if matches!(tok, Token::Semicolon) {
            break;
        }
    }
}

fn collect_value_slice(parser: &mut Parser<'_>, start: SourcePosition) -> String {
    loop {
        let before = parser.position();
        match parser.next() {
            Ok(Token::Semicolon) => return parser.slice(start..before).to_string(),
            Ok(Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock) => {
                let _ = parser.parse_nested_block(|nested| {
                    while nested.next().is_ok() {}
                    Ok::<_, ParseError<()>>(())
                });
            }
            Ok(_) => {}
            Err(_) => return parser.slice(start..parser.position()).to_string(),
        }
    }
}

fn apply_property(out: &mut StyleDeclaration, name: &str, value: &str) {
    match name {
        "display" => {
            out.display = match value.to_ascii_lowercase().as_str() {
                "flex" => Some(DisplayMode::Flex),
                "grid" => Some(DisplayMode::Grid),
                "none" => Some(DisplayMode::None),
                _ => out.display,
            };
        }
        "flex-direction" => {
            out.flex_direction = match value.to_ascii_lowercase().as_str() {
                "row" => Some(FlexDirection::Row),
                "column" => Some(FlexDirection::Column),
                "row-reverse" => Some(FlexDirection::RowReverse),
                "column-reverse" => Some(FlexDirection::ColumnReverse),
                _ => out.flex_direction,
            };
        }
        "gap" => {
            if let Some(v) = parse_px(value) {
                out.gap = Some(v);
            }
        }
        "width" => out.width = parse_length(value).or(out.width),
        "height" => out.height = parse_length(value).or(out.height),
        "min-width" => out.min_width = parse_length(value).or(out.min_width),
        "max-width" => out.max_width = parse_length(value).or(out.max_width),
        "min-height" => out.min_height = parse_length(value).or(out.min_height),
        "max-height" => out.max_height = parse_length(value).or(out.max_height),
        "padding" => out.padding = parse_edges(value).or(out.padding),
        "margin" => out.margin = parse_edges(value).or(out.margin),
        "background" | "background-color" => {
            if let Some(bg) = parse_background(value) {
                out.background = Some(bg);
            }
        }
        "color" => {
            if let Some(c) = parse_color(value) {
                out.color = Some(c);
            }
        }
        "border" => {
            if let Some(b) = parse_border(value) {
                out.border = Some(b);
            }
        }
        "border-top" => {
            if let Some(b) = parse_border(value) {
                out.border_top = Some(b);
            }
        }
        "border-right" => {
            if let Some(b) = parse_border(value) {
                out.border_right = Some(b);
            }
        }
        "border-bottom" => {
            if let Some(b) = parse_border(value) {
                out.border_bottom = Some(b);
            }
        }
        "border-left" => {
            if let Some(b) = parse_border(value) {
                out.border_left = Some(b);
            }
        }
        "border-color" => {
            if let Some(c) = parse_color(value) {
                out.border_color = Some(c);
            }
        }
        "border-radius" => {
            if let Some(r) = parse_px(value) {
                out.border_radius = Some(r);
            }
        }
        "order" => {
            if let Ok(n) = value.parse::<i32>() {
                out.order = Some(n);
            }
        }
        "opacity" => {
            if let Ok(v) = value.parse::<f32>() {
                out.opacity = Some(v.clamp(0.0, 1.0));
            }
        }
        "font-size" => {
            if let Some(px) = parse_px(value) {
                out.font_size = Some(px);
            }
        }
        "transition" => {
            let specs = parse_transitions(value);
            if !specs.is_empty() {
                out.transitions = specs;
            }
        }
        _ => {}
    }
}

fn parse_px(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(num) = s.strip_suffix("px") {
        return num.trim().parse::<f32>().ok();
    }
    if s == "0" {
        return Some(0.0);
    }
    s.parse::<f32>().ok()
}

fn parse_length(s: &str) -> Option<Length> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("auto") {
        return Some(Length::Auto);
    }
    if let Some(pct) = s.strip_suffix('%') {
        return pct.trim().parse::<f32>().ok().map(Length::Percent);
    }
    parse_px(s).map(Length::Px)
}

fn parse_edges(input: &str) -> Option<Edges> {
    let vals: Vec<f32> = input.split_whitespace().filter_map(parse_px).collect();
    match vals.as_slice() {
        [all] => Some(Edges::uniform(*all)),
        [vertical, horizontal] => Some(Edges {
            top: *vertical,
            right: *horizontal,
            bottom: *vertical,
            left: *horizontal,
        }),
        [top, horizontal, bottom] => Some(Edges {
            top: *top,
            right: *horizontal,
            bottom: *bottom,
            left: *horizontal,
        }),
        [top, right, bottom, left] => Some(Edges {
            top: *top,
            right: *right,
            bottom: *bottom,
            left: *left,
        }),
        _ => None,
    }
}

fn parse_background(s: &str) -> Option<Background> {
    let trimmed = s.trim();
    if trimmed.to_ascii_lowercase().starts_with("linear-gradient(") && trimmed.ends_with(')') {
        let inner = &trimmed["linear-gradient(".len()..trimmed.len() - 1];
        return parse_linear_gradient(inner).map(Background::LinearGradient);
    }
    parse_color(trimmed).map(Background::Solid)
}

fn parse_linear_gradient(inner: &str) -> Option<LinearGradient> {
    let parts = split_top_level_commas(inner);
    if parts.len() < 2 {
        return None;
    }

    let mut angle_deg = 180.0_f32;
    let mut start_idx = 0;
    let first = parts[0].trim();
    if let Some(deg) = first.strip_suffix("deg") {
        if let Ok(a) = deg.trim().parse::<f32>() {
            angle_deg = a;
            start_idx = 1;
        }
    } else if first.eq_ignore_ascii_case("to right") {
        angle_deg = 90.0;
        start_idx = 1;
    } else if first.eq_ignore_ascii_case("to left") {
        angle_deg = 270.0;
        start_idx = 1;
    } else if first.eq_ignore_ascii_case("to bottom") {
        angle_deg = 180.0;
        start_idx = 1;
    } else if first.eq_ignore_ascii_case("to top") {
        angle_deg = 0.0;
        start_idx = 1;
    }

    let stop_parts = &parts[start_idx..];
    if stop_parts.len() < 2 {
        return None;
    }

    let mut stops = Vec::with_capacity(stop_parts.len());
    let total = stop_parts.len();
    for (idx, raw) in stop_parts.iter().enumerate() {
        let raw = raw.trim();
        let (color_str, pos) = split_color_and_percent(raw);
        let color = parse_color(color_str)?;
        let position = pos
            .unwrap_or_else(|| crate::num::usize_to_f32(idx) / crate::num::usize_to_f32(total - 1));
        stops.push(ColorStop { color, position });
    }

    Some(LinearGradient { angle_deg, stops })
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut last = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&s[last..idx]);
                last = idx + 1;
            }
            _ => {}
        }
    }
    out.push(&s[last..]);
    out
}

fn split_color_and_percent(s: &str) -> (&str, Option<f32>) {
    if let Some(space) = s.rfind(' ') {
        let tail = s[space + 1..].trim();
        if let Some(pct) = tail.strip_suffix('%')
            && let Ok(v) = pct.parse::<f32>()
        {
            return (s[..space].trim(), Some((v / 100.0).clamp(0.0, 1.0)));
        }
    }
    (s, None)
}

fn parse_border(s: &str) -> Option<BorderSide> {
    let trimmed = s.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(BorderSide {
            width: 0.0,
            color: Color::rgba(0, 0, 0, 0),
        });
    }
    let mut width = 1.0_f32;
    let mut saw_width = false;
    let mut color = None;
    for part in trimmed.split_whitespace() {
        if let Some(px) = parse_px(part) {
            width = px;
            saw_width = true;
        } else if let Some(c) = parse_color(part) {
            color = Some(c);
        }
    }
    if saw_width && width == 0.0 && color.is_none() {
        return Some(BorderSide {
            width: 0.0,
            color: Color::rgba(0, 0, 0, 0),
        });
    }
    Some(BorderSide {
        width,
        color: color?,
    })
}

fn split_top_level(s: &str, sep: Option<char>) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;

    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => {
                if start.is_none() {
                    start = Some(idx);
                }
                depth = depth.saturating_add(1);
            }
            ')' => {
                if start.is_none() {
                    start = Some(idx);
                }
                depth = depth.saturating_sub(1);
            }
            c if depth == 0
                && match sep {
                    Some(d) => c == d,
                    None => c.is_whitespace(),
                } =>
            {
                if let Some(st) = start.take() {
                    let slice = s[st..idx].trim();
                    if !slice.is_empty() {
                        out.push(slice);
                    }
                }
            }
            c => {
                if start.is_none() && (sep.is_some() || !c.is_whitespace()) {
                    start = Some(idx);
                }
            }
        }
    }

    if let Some(st) = start {
        let slice = s[st..].trim();
        if !slice.is_empty() {
            out.push(slice);
        }
    }
    out
}

fn parse_transitions(s: &str) -> Vec<TransitionSpec> {
    let mut out = Vec::new();
    for item in split_top_level(s, Some(',')) {
        let parts = split_top_level(item, None);
        if parts.is_empty() {
            continue;
        }
        let property = parts[0].to_string();
        if property.eq_ignore_ascii_case("none") {
            out.push(TransitionSpec {
                property: "none".to_string(),
                duration_ms: 0,
                easing: "linear".to_string(),
            });
            continue;
        }
        let duration_ms = parts
            .get(1)
            .and_then(|d| parse_duration_ms(d))
            .unwrap_or(150);
        let easing = parts.get(2).copied().unwrap_or("ease").to_string();
        out.push(TransitionSpec {
            property,
            duration_ms,
            easing,
        });
    }
    out
}

fn parse_duration_ms(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(ms) = s.strip_suffix("ms") {
        return ms.parse::<f32>().ok().map(crate::num::f32_to_u32);
    }
    if let Some(sec) = s.strip_suffix('s') {
        return sec
            .parse::<f32>()
            .ok()
            .map(|v| crate::num::f32_to_u32(v.max(0.0) * 1000.0));
    }
    None
}

pub fn parse_color(input: &str) -> Option<Color> {
    let trimmed = input.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let nums: Vec<&str> = inner.split(',').map(str::trim).collect();
        if nums.len() == 4 {
            let red = nums[0].parse::<u8>().ok()?;
            let green = nums[1].parse::<u8>().ok()?;
            let blue = nums[2].parse::<u8>().ok()?;
            let alpha_f = nums[3].parse::<f32>().ok()?;
            let alpha = crate::num::f32_to_u8((alpha_f.clamp(0.0, 1.0) * 255.0).round());
            return Some(Color::rgba(red, green, blue, alpha));
        }
    }
    if let Some(inner) = lower
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let nums: Vec<&str> = inner.split(',').map(str::trim).collect();
        if nums.len() == 3 {
            let red = nums[0].parse::<u8>().ok()?;
            let green = nums[1].parse::<u8>().ok()?;
            let blue = nums[2].parse::<u8>().ok()?;
            return Some(Color::rgb(red, green, blue));
        }
    }
    match lower.as_str() {
        "transparent" => Some(Color::rgba(0, 0, 0, 0)),
        "white" => Some(Color::rgb(255, 255, 255)),
        "black" => Some(Color::rgb(0, 0, 0)),
        "red" => Some(Color::rgb(255, 0, 0)),
        "green" => Some(Color::rgb(0, 128, 0)),
        "blue" => Some(Color::rgb(0, 0, 255)),
        _ => None,
    }
}

fn parse_hex_color(hex: &str) -> Option<Color> {
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(Color::rgb(r, g, b))
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Color::rgb(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(Color::rgba(r, g, b, a))
        }
        _ => None,
    }
}
