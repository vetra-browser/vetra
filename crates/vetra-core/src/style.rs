use std::path::Path;

use cssparser::{CowRcStr, ParseError, Parser, SourcePosition, Token};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEFAULT_THEME_CSS: &str = include_str!("../../../assets/default_theme.css");

const USER_THEME_HEADER_PREFIX: &str = "/* Vetra user theme overrides";
const USER_THEME_HEADER: &str = "\
/* Vetra user theme overrides — edit live with hot-reload.\n\
 * The built-in default theme is always active and updates automatically with the browser.\n\
 * Write custom rules here or uncomment any block below to override specific properties.\n\
 */\n";
const USER_THEME_REFERENCE_DIVIDER: &str =
    "/* --- Built-in default theme reference (commented out) --- */";
const LEGACY_SEEDED_THEME_PREFIX: &str = "/* Vetra default theme";

const LEGACY_DEFAULT_THEME_V1: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 4px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 6px 12px;
    border-radius: 8px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}

#status-bar {
    display: flex;
    flex-direction: row;
    padding: 3px 10px;
    background: #14161c;
    color: #828ca3;
    border-top: 1px solid #252a38;
}
";

const LEGACY_DEFAULT_THEME_V2: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 4px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 6px 12px;
    border-radius: 8px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V3: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 6px 8px 4px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 6px 12px;
    border-radius: 8px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V4: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 3px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V5: &str = "\
/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 3px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.discarded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
";

const LEGACY_DEFAULT_THEME_V6: &str = r#"/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 3px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 8px;
    padding: 4px 8px 6px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 5px 10px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 5px 12px;
    border-radius: 7px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
"#;

const LEGACY_DEFAULT_THEME_V7: &str = r#"/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 8px 8px 4px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 8px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 4px 8px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 13px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
"#;

const LEGACY_DEFAULT_THEME_V8: &str = r#"/* Vetra default theme — edit live with hot-reload */

#root {
    display: flex;
    flex-direction: column;
    background: #14161c;
    color: #e6e9f2;
}

#chrome {
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);
    border-bottom: 1px solid #2b3040;
}

#tab-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 8px 8px 0px 8px;
    order: 1;
}

#url-bar {
    display: flex;
    flex-direction: row;
    gap: 6px;
    padding: 4px 8px 4px 8px;
    order: 2;
}

.tab {
    display: flex;
    flex-direction: row;
    padding: 4px 6px 4px 9px;
    border-radius: 6px;
    font-size: 13px;
    background: #202430;
    color: #b4bccd;
    border: 1px solid #2c3142;
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;
}

#new-tab-btn {
    padding: 4px;
    border-radius: 6px;
}

.tab:hover {
    background: #2a3040;
    color: #eef2ff;
}

.tab.unloaded {
    background: #191c24;
    color: #6b7285;
    border: 1px solid #232734;
}

.nav-btn {
    padding: 4px 8px;
    border-radius: 6px;
    background: #202430;
    color: #cbd2e1;
    border: 1px solid #2d3345;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
}

.nav-btn:hover {
    background: #2e3548;
    color: #ffffff;
}

/* Shared active state for tabs, nav buttons, and toggleable chrome controls */
.active {
    background: linear-gradient(135deg, #334066 0%, #273252 100%);
    color: #ffffff;
    border: 1px solid #4e64a3;
}

#address-input {
    padding: 4px 10px;
    border-radius: 7px;
    font-size: 13px;
    background: #11131a;
    color: #f0f3fa;
    border: 1px solid #30374c;
    transition: border-color 120ms ease, background 120ms ease;
}

#address-input:hover {
    border: 1px solid #4c5a82;
}
"#;

const LEGACY_DEFAULT_THEMES: &[&str] = &[
    LEGACY_DEFAULT_THEME_V1,
    LEGACY_DEFAULT_THEME_V2,
    LEGACY_DEFAULT_THEME_V3,
    LEGACY_DEFAULT_THEME_V4,
    LEGACY_DEFAULT_THEME_V5,
    LEGACY_DEFAULT_THEME_V6,
    LEGACY_DEFAULT_THEME_V7,
    LEGACY_DEFAULT_THEME_V8,
    DEFAULT_THEME_CSS,
];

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
    pub fn canonical_classes(&self) -> Vec<&str> {
        let mut cls: Vec<&str> = self.classes.iter().map(String::as_str).collect();
        cls.sort_unstable();
        cls.dedup();
        cls
    }

    pub fn same_target(&self, other: &Self) -> bool {
        self.hover == other.hover
            && self.id == other.id
            && self.canonical_classes() == other.canonical_classes()
    }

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
    /// Returns the built-in standard browser theme compiled from `assets/default_theme.css`.
    pub fn default_theme() -> Self {
        parse_stylesheet(DEFAULT_THEME_CSS).unwrap_or_default()
    }

    /// Layers user `theme.css` overrides on top of this base stylesheet while preserving
    /// relative state-rule ordering (so overriding `.tab` does not clobber `.active` highlights,
    /// and overriding `.tab` vertical padding/radius keeps `#new-tab-btn` aligned unless
    /// `#new-tab-btn` itself was explicitly overridden).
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

/// Parses user override CSS and layers it on top of `StyleSheet::default_theme()`.
pub fn parse_theme_with_defaults(user_css: &str) -> Result<StyleSheet, StyleError> {
    let overrides = parse_stylesheet(user_css)?;
    Ok(StyleSheet::default_theme().with_overrides(&overrides))
}

/// Builds the default `profile/theme.css` template containing no active rules and a
/// per-block commented cheat-sheet generated directly from `DEFAULT_THEME_CSS`.
pub fn default_user_theme_template() -> String {
    format!(
        "{USER_THEME_HEADER}\n{}",
        build_commented_reference_section()
    )
}

/// Seeds a missing `profile/theme.css`, refreshes an untouched reference block, or migrates
/// a legacy full-dump `profile/theme.css` (from older builds that copied `default_theme.css`
/// verbatim into the profile) into an overrides-only file preserving any real user edits.
///
/// Returns `Some(new_contents)` when `theme.css` on disk should be written/updated, or `None`
/// when the existing file on disk is already current and must be left untouched.
pub fn migrate_or_seed_user_theme_css(existing: Option<&str>) -> Option<String> {
    let Some(raw) = existing else {
        return Some(default_user_theme_template());
    };

    let without_bom = raw.trim_start_matches('\u{feff}');
    let normalized = without_bom.replace("\r\n", "\n");
    let trimmed_start = normalized.trim_start();

    if trimmed_start.starts_with(USER_THEME_HEADER_PREFIX) {
        if let Some(div_idx) = normalized.find(USER_THEME_REFERENCE_DIVIDER) {
            let above = &normalized[..div_idx];
            let below = &normalized[div_idx + USER_THEME_REFERENCE_DIVIDER.len()..];
            if let Ok(parsed_below) = parse_stylesheet(below)
                && parsed_below.rules.is_empty()
            {
                let refreshed = format!("{above}{}", build_commented_reference_section());
                if refreshed != normalized {
                    return Some(refreshed);
                }
            }
        }
        return None;
    }

    if !trimmed_start.starts_with(LEGACY_SEEDED_THEME_PREFIX) {
        return None;
    }

    if LEGACY_DEFAULT_THEMES
        .iter()
        .any(|legacy| legacy.trim() == normalized.trim())
    {
        return Some(default_user_theme_template());
    }

    let user_sheet = parse_stylesheet(&normalized).ok()?;
    let mut best: Option<(usize, Vec<StyleRule>)> = None;

    for legacy_css in LEGACY_DEFAULT_THEMES {
        let Ok(base_sheet) = parse_stylesheet(legacy_css) else {
            continue;
        };
        let (distance, diff_rules) = diff_legacy_stylesheet(&base_sheet, &user_sheet);
        let replace = match &best {
            None => true,
            Some((best_dist, _)) => distance < *best_dist,
        };
        if replace {
            best = Some((distance, diff_rules));
        }
    }

    let (_, diff_rules) = best?;
    if diff_rules.is_empty() {
        return Some(default_user_theme_template());
    }

    let formatted_overrides = format_style_rules(&diff_rules);
    Some(format!(
        "{USER_THEME_HEADER}\n{formatted_overrides}\n\n{}",
        build_commented_reference_section()
    ))
}

/// Ensures `path` exists as a modern overrides-only `theme.css` (migrating legacy seeded copies
/// in place when needed). Returns `Ok(true)` if the file was created or updated.
pub fn ensure_user_theme_file(path: &Path) -> std::io::Result<bool> {
    let existing = match std::fs::read_to_string(path) {
        Ok(contents) => Some(contents),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    if let Some(updated) = migrate_or_seed_user_theme_css(existing.as_deref()) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, updated)?;
        return Ok(true);
    }
    Ok(false)
}

fn build_commented_reference_section() -> String {
    let mut out = String::from(USER_THEME_REFERENCE_DIVIDER);
    out.push('\n');

    let mut in_rule = false;
    let mut current_rule = String::new();
    for (line_idx, raw_line) in DEFAULT_THEME_CSS.lines().enumerate() {
        let trimmed = raw_line.trim();
        if line_idx == 0 && trimmed.starts_with(LEGACY_SEEDED_THEME_PREFIX) {
            continue;
        }
        if !in_rule {
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with("/*") && trimmed.ends_with("*/") {
                out.push('\n');
                out.push_str(trimmed);
                continue;
            }
            in_rule = true;
            current_rule.clear();
            current_rule.push_str(raw_line.trim_end());
            current_rule.push('\n');
            if trimmed.ends_with('}') {
                out.push_str("\n/*\n");
                out.push_str(&current_rule);
                out.push_str("*/\n");
                in_rule = false;
            }
        } else {
            current_rule.push_str(raw_line.trim_end());
            current_rule.push('\n');
            if trimmed.ends_with('}') {
                out.push_str("\n/*\n");
                out.push_str(&current_rule);
                out.push_str("*/\n");
                in_rule = false;
            }
        }
    }

    if in_rule && !current_rule.trim().is_empty() {
        out.push_str("\n/*\n");
        out.push_str(&current_rule);
        out.push_str("*/\n");
    }

    out
}

fn expand_single_selector_slots(sheet: &StyleSheet) -> Vec<(Selector, StyleDeclaration)> {
    let mut slots: Vec<(Selector, StyleDeclaration)> = Vec::new();
    for rule in &sheet.rules {
        for sel in &rule.selectors {
            if let Some((_, existing)) = slots.iter_mut().find(|(s, _)| s.same_target(sel)) {
                existing.merge_from(&rule.declarations);
            } else {
                slots.push((sel.clone(), rule.declarations.clone()));
            }
        }
    }
    slots
}

fn diff_legacy_stylesheet(
    base_sheet: &StyleSheet,
    user_sheet: &StyleSheet,
) -> (usize, Vec<StyleRule>) {
    let base_slots = expand_single_selector_slots(base_sheet);
    let user_slots = expand_single_selector_slots(user_sheet);

    let mut distance = 0usize;
    let mut rules = Vec::new();

    for (base_sel, _) in &base_slots {
        if !user_slots.iter().any(|(s, _)| s.same_target(base_sel)) {
            distance += 1;
        }
    }

    for (user_sel, user_decl) in &user_slots {
        if let Some((_, base_decl)) = base_slots.iter().find(|(s, _)| s.same_target(user_sel)) {
            let (prop_diffs, diff_decl) = diff_declaration(base_decl, user_decl);
            distance += prop_diffs;
            if diff_decl != StyleDeclaration::default() {
                rules.push(StyleRule {
                    selectors: vec![user_sel.clone()],
                    declarations: diff_decl,
                });
            }
        } else {
            let (prop_count, _) = diff_declaration(&StyleDeclaration::default(), user_decl);
            distance += prop_count.max(1);
            if *user_decl != StyleDeclaration::default() {
                rules.push(StyleRule {
                    selectors: vec![user_sel.clone()],
                    declarations: user_decl.clone(),
                });
            }
        }
    }

    (distance, rules)
}

fn diff_declaration(base: &StyleDeclaration, user: &StyleDeclaration) -> (usize, StyleDeclaration) {
    let mut count = 0usize;
    let mut out = StyleDeclaration::default();

    macro_rules! diff_opt {
        ($field:ident) => {
            if user.$field != base.$field {
                count += 1;
                if user.$field.is_some() {
                    out.$field = user.$field.clone();
                }
            }
        };
    }

    diff_opt!(display);
    diff_opt!(flex_direction);
    diff_opt!(gap);
    diff_opt!(width);
    diff_opt!(height);
    diff_opt!(min_width);
    diff_opt!(max_width);
    diff_opt!(min_height);
    diff_opt!(max_height);
    diff_opt!(padding);
    diff_opt!(margin);

    if user.background != base.background {
        count += 1;
        out.background = match (&user.background, &base.background) {
            (Some(bg), _) => Some(bg.clone()),
            (None, Some(_)) => Some(Background::Solid(Color::rgba(0, 0, 0, 0))),
            (None, None) => None,
        };
    }

    diff_opt!(color);

    if user.border != base.border {
        count += 1;
        out.border = match (user.border, base.border) {
            (Some(b), _) => Some(b),
            (None, Some(_)) => Some(BorderSide {
                width: 0.0,
                color: Color::rgba(0, 0, 0, 0),
            }),
            (None, None) => None,
        };
    }

    diff_opt!(border_top);
    diff_opt!(border_right);
    diff_opt!(border_bottom);
    diff_opt!(border_left);
    diff_opt!(border_color);
    diff_opt!(border_radius);
    diff_opt!(order);
    diff_opt!(opacity);
    diff_opt!(font_size);

    if user.transitions != base.transitions {
        count += 1;
        if !user.transitions.is_empty() {
            out.transitions = user.transitions.clone();
        } else if !base.transitions.is_empty() {
            out.transitions = vec![TransitionSpec {
                property: "none".to_string(),
                duration_ms: 0,
                easing: "linear".to_string(),
            }];
        }
    }

    (count, out)
}

fn format_style_rules(rules: &[StyleRule]) -> String {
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
        format!("{}", v.round() as i32)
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

    #[test]
    fn default_user_theme_template_has_no_active_rules_and_layers_on_default_theme() {
        let tmpl = default_user_theme_template();
        let parsed_raw = parse_stylesheet(&tmpl).expect("template must parse cleanly as CSS");
        assert!(
            parsed_raw.rules.is_empty(),
            "fresh user theme template must have 0 active rules, got {:?}",
            parsed_raw.rules
        );

        let effective = parse_theme_with_defaults(&tmpl).expect("layered default theme");
        assert_eq!(effective, StyleSheet::default_theme());
    }

    #[test]
    fn theme_cascade_merges_overrides_without_clobbering_active_state_or_border_none() {
        let sheet = parse_theme_with_defaults(
            r#"
            .tab {
                background: #101520;
                border: none;
            }
            "#,
        )
        .expect("parse overrides");

        let inactive_tab = sheet.resolve(None, &["tab"]);
        assert_eq!(
            inactive_tab.background,
            Some(Background::Solid(Color::rgb(0x10, 0x15, 0x20)))
        );
        assert_eq!(
            inactive_tab.padding,
            Some(Edges {
                top: 4.0,
                right: 6.0,
                bottom: 4.0,
                left: 9.0,
            }),
            "unspecified .tab properties must come from current default theme"
        );
        assert_eq!(inactive_tab.border.map(|b| b.width), Some(0.0));

        // Active tabs must still get the built-in `.active` highlight rather than being
        // overwritten by user `.tab` background of equal `(0, 1, 0)` specificity.
        let active_tab = sheet.resolve(None, &["tab", "active"]);
        let default_active = StyleSheet::default_theme().resolve(None, &["tab", "active"]);
        assert_eq!(active_tab.background, default_active.background);
        assert_eq!(active_tab.color, default_active.color);
        assert_eq!(active_tab.border, default_active.border);
    }

    #[test]
    fn migrates_untouched_and_edited_legacy_seeded_themes_without_staying_stuck_on_old_defaults() {
        let legacy_v3_crlf = "\
/* Vetra default theme — edit live with hot-reload */\r\n\
\r\n\
#root {\r\n\
    display: flex;\r\n\
    flex-direction: column;\r\n\
    background: #14161c;\r\n\
    color: #e6e9f2;\r\n\
}\r\n\
\r\n\
#chrome {\r\n\
    display: flex;\r\n\
    flex-direction: column;\r\n\
    background: linear-gradient(180deg, #1b1e28 0%, #161922 100%);\r\n\
    border-bottom: 1px solid #2b3040;\r\n\
}\r\n\
\r\n\
#tab-bar {\r\n\
    display: flex;\r\n\
    flex-direction: row;\r\n\
    gap: 6px;\r\n\
    padding: 6px 8px 4px 8px;\r\n\
    order: 1;\r\n\
}\r\n\
\r\n\
#url-bar {\r\n\
    display: flex;\r\n\
    flex-direction: row;\r\n\
    gap: 8px;\r\n\
    padding: 4px 8px 6px 8px;\r\n\
    order: 2;\r\n\
}\r\n\
\r\n\
.tab {\r\n\
    display: flex;\r\n\
    flex-direction: row;\r\n\
    padding: 6px 12px;\r\n\
    border-radius: 8px;\r\n\
    background: #202430;\r\n\
    color: #b4bccd;\r\n\
    border: 1px solid #2c3142;\r\n\
    transition: background 140ms ease, color 140ms ease, border-color 140ms ease;\r\n\
}\r\n\
\r\n\
.tab:hover {\r\n\
    background: #2a3040;\r\n\
    color: #eef2ff;\r\n\
}\r\n\
\r\n\
.tab.discarded {\r\n\
    background: #191c24;\r\n\
    color: #6b7285;\r\n\
    border: 1px solid #232734;\r\n\
}\r\n\
\r\n\
.nav-btn {\r\n\
    padding: 5px 10px;\r\n\
    border-radius: 6px;\r\n\
    background: #202430;\r\n\
    color: #cbd2e1;\r\n\
    border: 1px solid #2d3345;\r\n\
    transition: background 120ms ease;\r\n\
}\r\n\
\r\n\
.nav-btn:hover {\r\n\
    background: #2e3548;\r\n\
    color: #ffffff;\r\n\
}\r\n\
\r\n\
/* Shared active state for tabs, nav buttons, and toggleable chrome controls */\r\n\
.active {\r\n\
    background: linear-gradient(135deg, #334066 0%, #273252 100%);\r\n\
    color: #ffffff;\r\n\
    border: 1px solid #4e64a3;\r\n\
}\r\n\
\r\n\
#address-input {\r\n\
    padding: 5px 12px;\r\n\
    border-radius: 7px;\r\n\
    background: #11131a;\r\n\
    color: #f0f3fa;\r\n\
    border: 1px solid #30374c;\r\n\
}\r\n\
\r\n\
#address-input:hover {\r\n\
    border: 1px solid #4c5a82;\r\n\
}\r\n";

        // 1. Untouched old seeded theme migrates cleanly to the empty overrides template.
        let migrated_clean = migrate_or_seed_user_theme_css(Some(legacy_v3_crlf))
            .expect("legacy untouched copy must migrate");
        assert_eq!(migrated_clean, default_user_theme_template());
        assert_eq!(
            migrate_or_seed_user_theme_css(Some(&migrated_clean)),
            None,
            "already-migrated template must be idempotent"
        );

        // 2. Edited old seeded theme keeps ONLY the user's real customizations while dropping
        // stale untouched defaults like `padding: 6px 12px; border-radius: 8px;`.
        let edited_legacy = format!(
            "{}\n#nav-back {{\n    border-radius: 12px;\n}}\n",
            legacy_v3_crlf
                .replace("background: #14161c;", "background: #0b0d12;")
                .replace("color: #b4bccd;", "color: #ffe082;")
        );
        let migrated_edited = migrate_or_seed_user_theme_css(Some(&edited_legacy))
            .expect("edited legacy copy must migrate to overrides");
        assert_eq!(
            migrate_or_seed_user_theme_css(Some(&migrated_edited)),
            None,
            "migrated user overrides file must never be rewritten again"
        );

        let effective =
            parse_theme_with_defaults(&migrated_edited).expect("parse migrated user overrides");
        assert_eq!(
            effective.resolve(Some("root"), &[]).background,
            Some(Background::Solid(Color::rgb(0x0b, 0x0d, 0x12)))
        );
        let tab = effective.resolve(None, &["tab"]);
        assert_eq!(tab.color, Some(Color::rgb(0xff, 0xe0, 0x82)));
        assert_eq!(
            tab.padding,
            Some(Edges {
                top: 4.0,
                right: 6.0,
                bottom: 4.0,
                left: 9.0,
            }),
            "untouched legacy 6px 12px tab padding must upgrade to current 4px 6px 4px 9px default"
        );
        assert_eq!(tab.border_radius, Some(6.0));
        assert_eq!(
            effective
                .resolve(Some("nav-back"), &["nav-btn"])
                .border_radius,
            Some(12.0)
        );

        // 3. Hand-written overrides file without legacy header is left untouched on disk.
        let manual_overrides = ".tab { padding: 6px 12px; }\n";
        assert_eq!(migrate_or_seed_user_theme_css(Some(manual_overrides)), None);
    }

    #[test]
    fn default_theme_uses_tab_unloaded_without_discarded_selector() {
        assert!(
            DEFAULT_THEME_CSS.contains(".tab.unloaded"),
            "default_theme.css must style .tab.unloaded"
        );
        assert!(
            !DEFAULT_THEME_CSS.contains(".tab.discarded"),
            "default_theme.css must not contain .tab.discarded"
        );
        let prev_template =
            default_user_theme_template().replace(".tab.unloaded", ".tab.discarded");
        assert_eq!(
            migrate_or_seed_user_theme_css(Some(&prev_template)).as_deref(),
            Some(default_user_theme_template().as_str()),
            "previous untouched user theme reference comment must refresh to .tab.unloaded"
        );
    }
}
