use super::DEFAULT_THEME_CSS;
use super::migrate::expand_single_selector_slots;
use super::parser::parse_stylesheet;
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
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[must_use]
    pub fn to_rgba_u32(self) -> u32 {
        (u32::from(self.r) << 24)
            | (u32::from(self.g) << 16)
            | (u32::from(self.b) << 8)
            | u32::from(self.a)
    }

    #[must_use]
    pub fn to_rgb_u32(self) -> u32 {
        (u32::from(self.r) << 16) | (u32::from(self.g) << 8) | u32::from(self.b)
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
    #[must_use]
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
    #[must_use]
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
            self.background.clone_from(&other.background);
        }
        if other.color.is_some() {
            self.color = other.color;
        }
        if other.border.is_some() {
            self.border = other.border;
            self.border_top = None;
            self.border_right = None;
            self.border_bottom = None;
            self.border_left = None;
            self.border_color = None;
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
            self.transitions.clone_from(&other.transitions);
        }
    }

    #[must_use]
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
    pub fn canonical_classes(&self) -> Vec<&str> {
        let mut cls: Vec<&str> = self.classes.iter().map(String::as_str).collect();
        cls.sort_unstable();
        cls.dedup();
        cls
    }

    #[must_use]
    pub fn same_target(&self, other: &Self) -> bool {
        self.hover == other.hover
            && self.id == other.id
            && self.canonical_classes() == other.canonical_classes()
    }

    #[must_use]
    pub fn specificity(&self) -> (u8, u8, u8) {
        let id_score = u8::from(self.id.is_some());
        let class_score =
            u8::try_from(self.classes.len()).unwrap_or(u8::MAX) + u8::from(self.hover);
        (id_score, class_score, 0)
    }

    #[must_use]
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
    /// Returns the built-in standard browser theme compiled from `assets/default_theme.css`.
    #[must_use]
    pub fn default_theme() -> Self {
        parse_stylesheet(DEFAULT_THEME_CSS).unwrap_or_default()
    }

    /// Layers user `theme.css` overrides on top of this base stylesheet while preserving
    /// relative state-rule ordering (so overriding `.tab` does not clobber `.active` highlights,
    /// and overriding `.tab` vertical padding/radius keeps `#new-tab-btn` aligned unless
    /// `#new-tab-btn` itself was explicitly overridden).
    #[must_use]
    pub fn with_overrides(&self, overrides: &StyleSheet) -> Self {
        let mut slots = expand_single_selector_slots(self);
        let tab_sel = Selector {
            id: None,
            classes: vec!["tab".to_string()],
            hover: false,
        };
        let new_tab_sel = Selector {
            id: Some("new-tab-btn".to_string()),
            classes: Vec::new(),
            hover: false,
        };

        let mut user_tab_padding = None;
        let mut user_tab_radius = None;
        let mut user_set_new_tab_padding = false;
        let mut user_set_new_tab_radius = false;

        for rule in &overrides.rules {
            for sel in &rule.selectors {
                if sel.same_target(&tab_sel) {
                    if rule.declarations.padding.is_some() {
                        user_tab_padding = rule.declarations.padding;
                    }
                    if rule.declarations.border_radius.is_some() {
                        user_tab_radius = rule.declarations.border_radius;
                    }
                }
                if sel.same_target(&new_tab_sel) {
                    if rule.declarations.padding.is_some() {
                        user_set_new_tab_padding = true;
                    }
                    if rule.declarations.border_radius.is_some() {
                        user_set_new_tab_radius = true;
                    }
                }

                if let Some((_, existing_decl)) = slots.iter_mut().find(|(s, _)| s.same_target(sel))
                {
                    existing_decl.merge_from(&rule.declarations);
                } else {
                    slots.push((sel.clone(), rule.declarations.clone()));
                }
            }
        }

        if let Some((_, plus_decl)) = slots.iter_mut().find(|(s, _)| s.same_target(&new_tab_sel)) {
            if let Some(tab_pad) = user_tab_padding
                && !user_set_new_tab_padding
            {
                plus_decl.padding = Some(Edges {
                    top: tab_pad.top,
                    right: tab_pad.top,
                    bottom: tab_pad.bottom,
                    left: tab_pad.bottom,
                });
            }
            if let Some(tab_rad) = user_tab_radius
                && !user_set_new_tab_radius
            {
                plus_decl.border_radius = Some(tab_rad);
            }
        }

        Self {
            rules: slots
                .into_iter()
                .map(|(sel, declarations)| StyleRule {
                    selectors: vec![sel],
                    declarations,
                })
                .collect(),
        }
    }

    /// Resolves base (non-hover) style for an element with optional `#id` and `.class` list.
    #[must_use]
    pub fn resolve(&self, id: Option<&str>, classes: &[&str]) -> StyleDeclaration {
        self.resolve_for_state(id, classes, false)
    }

    /// Resolves `:hover`-only overrides for an element so GPUI `.hover(|s| ...)` can apply them.
    #[must_use]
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
