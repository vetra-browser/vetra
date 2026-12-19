use cssparser::{CowRcStr, ParseError, Parser, SourcePosition, Token};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StyleError {
    #[error("CSS parse error: {0}")]
    Parse(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn to_rgba_u32(self) -> u32 {
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | (self.a as u32)
    }

    pub fn to_rgb_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorStop {
    pub color: Color,
    /// Position in 0.0..=1.0
    pub position: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearGradient {
    /// Angle in degrees (CSS convention: 0deg = to top, 180deg = to bottom).
    pub angle_deg: f32,
    pub stops: Vec<ColorStop>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Background {
    Solid(Color),
    LinearGradient(LinearGradient),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum DisplayMode {
    Flex,
    Grid,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum FlexDirection {
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Length {
    Px(f32),
    Percent(f32),
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const fn uniform(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BorderSide {
    pub width: f32,
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionSpec {
    pub property: String,
    pub duration_ms: u32,
    pub easing: String,
}

impl TransitionSpec {
    pub fn is_none(&self) -> bool {
        self.property.eq_ignore_ascii_case("none")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleDeclaration {
    pub display: Option<DisplayMode>,
    pub flex_direction: Option<FlexDirection>,
    pub gap: Option<f32>,
    pub width: Option<Length>,
    pub height: Option<Length>,
    pub min_width: Option<Length>,
    pub max_width: Option<Length>,
    pub min_height: Option<Length>,
    pub max_height: Option<Length>,
    pub padding: Option<Edges>,
    pub margin: Option<Edges>,
    pub background: Option<Background>,
    pub color: Option<Color>,
    pub border: Option<BorderSide>,
    pub border_top: Option<BorderSide>,
    pub border_right: Option<BorderSide>,
    pub border_bottom: Option<BorderSide>,
    pub border_left: Option<BorderSide>,
    pub border_color: Option<Color>,
    pub border_radius: Option<f32>,
    pub order: Option<i32>,
    pub opacity: Option<f32>,
    pub font_size: Option<f32>,
    pub transitions: Vec<TransitionSpec>,
}

impl StyleDeclaration {
    pub fn merge_from(&mut self, other: &StyleDeclaration) {
        if other.display.is_some() {
            self.display = other.display;
        }
        if other.flex_direction.is_some() {
            self.flex_direction = other.flex_direction;
        }
        if other.gap.is_some() {
            self.gap = other.gap;
        }
        if other.width.is_some() {
            self.width = other.width;
        }
        if other.height.is_some() {
            self.height = other.height;
        }
        if other.min_width.is_some() {
            self.min_width = other.min_width;
        }
        if other.max_width.is_some() {
            self.max_width = other.max_width;
        }
        if other.min_height.is_some() {
            self.min_height = other.min_height;
        }
        if other.max_height.is_some() {
            self.max_height = other.max_height;
        }
        if other.padding.is_some() {
            self.padding = other.padding;
        }
        if other.margin.is_some() {
            self.margin = other.margin;
        }
        if other.background.is_some() {
            self.background = other.background.clone();
        }
        if other.color.is_some() {
            self.color = other.color;
        }
        if other.border.is_some() {
            self.border = other.border;
        }
        if other.border_top.is_some() {
            self.border_top = other.border_top;
        }
        if other.border_right.is_some() {
            self.border_right = other.border_right;
        }
        if other.border_bottom.is_some() {
            self.border_bottom = other.border_bottom;
        }
        if other.border_left.is_some() {
            self.border_left = other.border_left;
        }
        if let Some(color) = other.border_color {
            self.border_color = Some(color);
            if let Some(ref mut b) = self.border {
                b.color = color;
            }
        }
        if other.border_radius.is_some() {
            self.border_radius = other.border_radius;
        }
        if other.order.is_some() {
            self.order = other.order;
        }
        if other.opacity.is_some() {
            self.opacity = other.opacity;
        }
        if other.font_size.is_some() {
            self.font_size = other.font_size;
        }
        if !other.transitions.is_empty() {
            self.transitions = other.transitions.clone();
        }
    }

    pub fn effective_transition_for(&self, property: &str) -> Option<&TransitionSpec> {
        if let Some(none_spec) = self.transitions.iter().rev().find(|t| t.is_none()) {
            return Some(none_spec);
        }
        let target = canonical_transition_property(property);
        if let Some(exact) = self
            .transitions
            .iter()
            .rev()
            .find(|t| canonical_transition_property(&t.property) == target)
        {
            return Some(exact);
        }
        self.transitions
            .iter()
            .rev()
            .find(|t| t.property.eq_ignore_ascii_case("all"))
    }
}

fn canonical_transition_property(prop: &str) -> &str {
    if prop.eq_ignore_ascii_case("background-color") || prop.eq_ignore_ascii_case("background") {
        "background"
    } else if prop.eq_ignore_ascii_case("border-color") || prop.eq_ignore_ascii_case("border") {
        "border-color"
    } else if prop.eq_ignore_ascii_case("color") {
        "color"
    } else if prop.eq_ignore_ascii_case("opacity") {
        "opacity"
    } else {
        prop
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selector {
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub hover: bool,
}

impl Selector {
    pub fn specificity(&self) -> (u8, u8, u8) {
        let id_score = if self.id.is_some() { 1 } else { 0 };
        let class_score = self.classes.len() as u8 + if self.hover { 1 } else { 0 };
        (id_score, class_score, 0)
    }

    pub fn matches(&self, id: Option<&str>, classes: &[&str], hovered: bool) -> bool {
        if self.hover != hovered {
            return false;
        }
        if let Some(ref sel_id) = self.id
            && id != Some(sel_id.as_str())
        {
            return false;
        }
        for c in &self.classes {
            if !classes.contains(&c.as_str()) {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleRule {
    pub selectors: Vec<Selector>,
    pub declarations: StyleDeclaration,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleSheet {
    pub rules: Vec<StyleRule>,
}

impl StyleSheet {
    /// Resolves base (non-hover) style for an element with optional `#id` and `.class` list.
    pub fn resolve(&self, id: Option<&str>, classes: &[&str]) -> StyleDeclaration {
        self.resolve_for_state(id, classes, false)
    }

    /// Resolves `:hover`-only overrides for an element so GPUI `.hover(|s| ...)` can apply them.
    pub fn resolve_hover(&self, id: Option<&str>, classes: &[&str]) -> StyleDeclaration {
        self.resolve_for_state(id, classes, true)
    }

    fn resolve_for_state(
        &self,
        id: Option<&str>,
        classes: &[&str],
        hovered: bool,
    ) -> StyleDeclaration {
        let mut matched: Vec<((u8, u8, u8), usize, &StyleDeclaration)> = Vec::new();
        for (rule_idx, rule) in self.rules.iter().enumerate() {
            for sel in &rule.selectors {
                if sel.matches(id, classes, hovered) {
                    matched.push((sel.specificity(), rule_idx, &rule.declarations));
                }
            }
        }
        matched.sort_by_key(|(spec, idx, _)| (*spec, *idx));
        let mut out = StyleDeclaration::default();
        for (_, _, decl) in matched {
            out.merge_from(decl);
        }
        out
    }
}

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
                Token::WhiteSpace(_) | Token::Comment(_) => {}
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
            Ok(Token::Function(_))
            | Ok(Token::ParenthesisBlock)
            | Ok(Token::SquareBracketBlock) => {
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

fn parse_edges(s: &str) -> Option<Edges> {
    let vals: Vec<f32> = s.split_whitespace().filter_map(parse_px).collect();
    match vals.as_slice() {
        [a] => Some(Edges::uniform(*a)),
        [v, h] => Some(Edges {
            top: *v,
            right: *h,
            bottom: *v,
            left: *h,
        }),
        [t, h, b] => Some(Edges {
            top: *t,
            right: *h,
            bottom: *b,
            left: *h,
        }),
        [t, r, b, l] => Some(Edges {
            top: *t,
            right: *r,
            bottom: *b,
            left: *l,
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
        let position = pos.unwrap_or_else(|| idx as f32 / (total - 1) as f32);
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
    let mut width = 1.0_f32;
    let mut color = None;
    for part in s.split_whitespace() {
        if let Some(px) = parse_px(part) {
            width = px;
        } else if let Some(c) = parse_color(part) {
            color = Some(c);
        }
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
                } else if sep.is_some() {
                    // Empty comma segment; skip.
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
        return ms.parse::<f32>().ok().map(|v| v.max(0.0) as u32);
    }
    if let Some(sec) = s.strip_suffix('s') {
        return sec
            .parse::<f32>()
            .ok()
            .map(|v| (v.max(0.0) * 1000.0) as u32);
    }
    None
}

pub fn parse_color(s: &str) -> Option<Color> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .and_then(|x| x.strip_suffix(')'))
    {
        let nums: Vec<&str> = inner.split(',').map(str::trim).collect();
        if nums.len() == 4 {
            let r = nums[0].parse::<u8>().ok()?;
            let g = nums[1].parse::<u8>().ok()?;
            let b = nums[2].parse::<u8>().ok()?;
            let a_f = nums[3].parse::<f32>().ok()?;
            let a = (a_f.clamp(0.0, 1.0) * 255.0).round() as u8;
            return Some(Color::rgba(r, g, b, a));
        }
    }
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
        let nums: Vec<&str> = inner.split(',').map(str::trim).collect();
        if nums.len() == 3 {
            let r = nums[0].parse::<u8>().ok()?;
            let g = nums[1].parse::<u8>().ok()?;
            let b = nums[2].parse::<u8>().ok()?;
            return Some(Color::rgb(r, g, b));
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

#[allow(dead_code)]
fn _unused_cow(_: CowRcStr<'_>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_theme_rules_gradients_hover_and_transitions() {
        let css = r#"
            #tab-bar {
                display: flex;
                flex-direction: row;
                gap: 6px;
                padding: 6px 8px 4px 8px;
                order: 2;
            }
            .tab {
                background: #202430;
                color: #b4bccd;
                border-radius: 8px;
                transition: background 140ms ease, color 120ms linear;
            }
            .tab:hover {
                background: #2a3040;
            }
            .tab.active {
                background: linear-gradient(135deg, #334066 0%, #273252 100%);
                color: #ffffff;
            }
        "#;

        let sheet = parse_stylesheet(css).expect("stylesheet must parse");
        let bar = sheet.resolve(Some("tab-bar"), &[]);
        assert_eq!(bar.display, Some(DisplayMode::Flex));
        assert_eq!(bar.flex_direction, Some(FlexDirection::Row));
        assert_eq!(bar.gap, Some(6.0));
        assert_eq!(bar.order, Some(2));
        assert_eq!(
            bar.padding,
            Some(Edges {
                top: 6.0,
                right: 8.0,
                bottom: 4.0,
                left: 8.0
            })
        );

        let active_tab = sheet.resolve(None, &["tab", "active"]);
        assert_eq!(active_tab.color, Some(Color::rgb(255, 255, 255)));
        assert_eq!(active_tab.transitions.len(), 2);
        match active_tab.background {
            Some(Background::LinearGradient(g)) => {
                assert_eq!(g.angle_deg, 135.0);
                assert_eq!(g.stops.len(), 2);
            }
            other => panic!("expected linear gradient, got {other:?}"),
        }

        let hover_tab = sheet.resolve_hover(None, &["tab"]);
        assert_eq!(
            hover_tab.background,
            Some(Background::Solid(Color::rgb(0x2a, 0x30, 0x40)))
        );
    }

    #[test]
    fn parses_cubic_bezier_with_spaces_none_and_resolves_effective_transition() {
        let css = r#"
            .tab {
                transition: all 160ms cubic-bezier(0.2, 0, 0, 1), border-color 110ms ease-out;
            }
            .instant {
                transition: none;
            }
        "#;
        let sheet = parse_stylesheet(css).expect("stylesheet must parse");
        let tab = sheet.resolve(None, &["tab"]);
        assert_eq!(tab.transitions.len(), 2);
        assert_eq!(tab.transitions[0].property, "all");
        assert_eq!(tab.transitions[0].duration_ms, 160);
        assert_eq!(tab.transitions[0].easing, "cubic-bezier(0.2, 0, 0, 1)");
        assert_eq!(tab.transitions[1].property, "border-color");
        assert_eq!(tab.transitions[1].duration_ms, 110);
        assert_eq!(tab.transitions[1].easing, "ease-out");

        let border_tr = tab
            .effective_transition_for("border-color")
            .expect("border-color transition");
        assert_eq!(border_tr.duration_ms, 110);
        let bg_tr = tab
            .effective_transition_for("background")
            .expect("fallback to `all` transition");
        assert_eq!(bg_tr.duration_ms, 160);

        let instant = sheet.resolve(None, &["instant"]);
        assert_eq!(instant.transitions.len(), 1);
        assert!(instant.transitions[0].is_none());
        assert_eq!(instant.transitions[0].duration_ms, 0);
        assert!(
            instant
                .effective_transition_for("background")
                .expect("none spec returned so caller knows transition is disabled")
                .is_none()
        );
    }
}
