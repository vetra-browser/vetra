//! Reusable native GPUI widget kit for Vetra dialogs, menus, and panels.
//!
//! Design invariants baked into every interactive primitive:
//! - Standard OS arrow cursor on desktop controls (buttons, toggles, menu items),
//!   with pointing-hand cursor reserved for explicit hyperlinks (`TextLink`).
//! - Stable `ElementId` (`Stateful<Div>`) on every interactive control so GPUI tracks
//!   `hover_state` (instant hover repaint on enter/leave) and enforces press+release
//!   `on_click` semantics (dragging from one control to another never misfires).
//! - Explicit Flexbox sizing guards (`flex_shrink_0` on fixed controls/icons,
//!   `flex_1` + `min_w(px(0.0))` on text columns) so long localized strings wrap
//!   or truncate cleanly without crushing adjacent indicators.
//! - Crisp DPI-independent vector icons via GPUI `Window::paint_svg` (zero icon-font dependencies).

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClickEvent, Corners, DevicePixels,
    DispatchPhase, Element, ElementId, FocusHandle, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, IntoElement, KeyDownEvent, LayoutId, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, RenderImage,
    RenderOnce, ScrollHandle, SharedString, Size, SpringState, Style, SvgRenderer, SvgSize,
    TextLayout, TransformationMatrix, Window, anchored, bounds, canvas, deferred, div, fill, img,
    point, prelude::*, px, relative, rgba, size,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use vetra_core::StyleSheet;
use vetra_core::style::Background;

use crate::motion::{
    InteractiveMotion, PAGE_ENTER_DURATION, POPUP_ENTER_DURATION, SPRING_SETTLE_EPSILON,
    apply_press_tint, effects_fast_spring, lerp_hsla, lerp_optional_hsla, m3_emphasized_decelerate,
    spatial_fast_spring,
};
use crate::style_bridge::to_hsla;

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type DismissHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type KeyDownHandler = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

/// Off-window cursor coordinate used to clear GPUI's cached `mouse_position` and
/// every stateful element's `hover_state` when the pointer leaves a window (`WM_MOUSELEAVE`).
pub const OFF_WINDOW_CURSOR_COORD: f32 = -10_000.0;

/// Clears stale GPUI hover highlights whenever the pointer is no longer over `window`.
///
/// On Windows, `gpui_platform_windows` handles `WM_MOUSELEAVE` by setting
/// `window.is_window_hovered() == false` and calling `window.refresh()`, without ever
/// dispatching `MouseExited` or resetting `Window::mouse_position`. Calling this from a
/// window's root `render()` detects that state and defers a single off-window `MouseMove`
/// to reset `mouse_hit_test` and every stateful element's `hover_state`.
pub fn sync_window_hover_state(window: &mut Window, cx: &mut App) {
    if !window.is_window_hovered() {
        let off = point(px(OFF_WINDOW_CURSOR_COORD), px(OFF_WINDOW_CURSOR_COORD));
        if window.mouse_position() != off {
            window.defer(cx, move |window, cx| {
                if !window.is_window_hovered() && window.mouse_position() != off {
                    window.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: off,
                            pressed_button: None,
                            modifiers: Modifiers::default(),
                        }),
                        cx,
                    );
                }
            });
        }
    }
}

pub const MENU_POPUP_DEFAULT_WIDTH: f32 = 176.0;
pub const MENU_POPUP_BORDER_PX: f32 = 1.0;
pub const MENU_POPUP_PADDING_PX: f32 = 4.0;
pub const MENU_ITEM_HEIGHT_PX: f32 = 32.0;
pub const MENU_DIVIDER_MARGIN_Y_PX: f32 = 3.0;
pub const MENU_DIVIDER_HEIGHT_PX: f32 = 1.0;

pub const SELECT_DEFAULT_WIDTH_PX: f32 = 180.0;
pub const SELECT_TRIGGER_HEIGHT_PX: f32 = 34.0;
pub const SELECT_MAX_VISIBLE_ITEMS: usize = 8;

/// Exact outer pixel height for a `PopupShell` containing `items` menu rows and `dividers`.
pub const fn menu_popup_height(items: usize, dividers: usize) -> f32 {
    2.0 * MENU_POPUP_BORDER_PX
        + 2.0 * MENU_POPUP_PADDING_PX
        + (items as f32) * MENU_ITEM_HEIGHT_PX
        + (dividers as f32) * (2.0 * MENU_DIVIDER_MARGIN_Y_PX + MENU_DIVIDER_HEIGHT_PX)
}

/// Exact outer pixel height for a `Select` dropdown menu capped at `SELECT_MAX_VISIBLE_ITEMS`.
pub const fn select_popup_height(items: usize) -> f32 {
    let visible = if items > SELECT_MAX_VISIBLE_ITEMS {
        SELECT_MAX_VISIBLE_ITEMS
    } else {
        items
    };
    menu_popup_height(visible, 0)
}

/// Shared color tokens for dialogs, popups, and reusable widgets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiPalette {
    pub window_bg: Hsla,
    pub popup_bg: Hsla,
    pub popup_border: Hsla,
    pub popup_item_hover_bg: Hsla,
    pub card_bg: Hsla,
    pub card_hover_bg: Hsla,
    pub card_border: Hsla,
    pub card_hover_border: Hsla,
    pub control_bg: Hsla,
    pub control_hover_bg: Hsla,
    pub control_border: Hsla,
    pub accent_bg: Hsla,
    pub accent_hover_bg: Hsla,
    pub accent_border: Hsla,
    pub danger_bg: Hsla,
    pub danger_hover_bg: Hsla,
    pub danger_border: Hsla,
    pub danger_text: Hsla,
    pub divider: Hsla,
    pub text_strong: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub text_subtle: Hsla,
    pub link: Hsla,
    pub link_hover: Hsla,
}

impl Default for UiPalette {
    fn default() -> Self {
        Self::dark()
    }
}

impl UiPalette {
    pub fn dark() -> Self {
        Self {
            window_bg: rgba(0x14171fff).into(),
            popup_bg: rgba(0x1b1f2aff).into(),
            popup_border: rgba(0x32394dff).into(),
            popup_item_hover_bg: rgba(0x2a3142ff).into(),
            card_bg: rgba(0x1f2431ff).into(),
            card_hover_bg: rgba(0x262c3cff).into(),
            card_border: rgba(0x2d3447ff).into(),
            card_hover_border: rgba(0x3d465eff).into(),
            control_bg: rgba(0x252b3aff).into(),
            control_hover_bg: rgba(0x31394eff).into(),
            control_border: rgba(0x384158ff).into(),
            accent_bg: rgba(0x3b82f6ff).into(),
            accent_hover_bg: rgba(0x2563ebff).into(),
            accent_border: rgba(0x60a5faff).into(),
            danger_bg: rgba(0x7f1d1dff).into(),
            danger_hover_bg: rgba(0x991b1bff).into(),
            danger_border: rgba(0xdc2626ff).into(),
            danger_text: rgba(0xfca5a5ff).into(),
            divider: rgba(0x2b3245ff).into(),
            text_strong: rgba(0xffffffff).into(),
            text_primary: rgba(0xe6e9f2ff).into(),
            text_secondary: rgba(0x9ca6baff).into(),
            text_muted: rgba(0x8892a8ff).into(),
            text_subtle: rgba(0x737d92ff).into(),
            link: rgba(0x60a5faff).into(),
            link_hover: rgba(0x93c5fdff).into(),
        }
    }

    /// Adapts widget tokens to solid colors defined in the user's `theme.css`,
    /// falling back to `UiPalette::dark()` defaults for unspecified or gradient tokens.
    pub fn from_stylesheet(sheet: &StyleSheet) -> Self {
        let mut p = Self::dark();

        let root = sheet.resolve(Some("root"), &[]);
        if let Some(Background::Solid(bg)) = root.background {
            p.window_bg = to_hsla(bg);
        }
        if let Some(fg) = root.color {
            p.text_primary = to_hsla(fg);
        }

        let chrome = sheet.resolve(Some("chrome"), &[]);
        if let Some(Background::Solid(bg)) = chrome.background {
            p.popup_bg = to_hsla(bg);
        }
        if let Some(border) = chrome.border_bottom.or(chrome.border) {
            p.popup_border = to_hsla(border.color);
            p.divider = to_hsla(border.color);
        }

        let tab = sheet.resolve(None, &["tab"]);
        if let Some(Background::Solid(bg)) = tab.background {
            p.card_bg = to_hsla(bg);
        }
        if let Some(border) = tab.border {
            p.card_border = to_hsla(border.color);
        }

        let tab_hover = sheet.resolve_hover(None, &["tab"]);
        if let Some(Background::Solid(bg)) = tab_hover.background {
            p.card_hover_bg = to_hsla(bg);
            p.popup_item_hover_bg = to_hsla(bg);
        }
        if let Some(border_color) = tab_hover.border_color.or(tab_hover.border.map(|b| b.color)) {
            p.card_hover_border = to_hsla(border_color);
        }

        let nav_btn = sheet.resolve(None, &["nav-btn"]);
        if let Some(Background::Solid(bg)) = nav_btn.background {
            p.control_bg = to_hsla(bg);
        }
        if let Some(border) = nav_btn.border {
            p.control_border = to_hsla(border.color);
        }

        let nav_hover = sheet.resolve_hover(None, &["nav-btn"]);
        if let Some(Background::Solid(bg)) = nav_hover.background {
            p.control_hover_bg = to_hsla(bg);
        }

        let active_tab = sheet.resolve(None, &["tab", "active"]);
        if let Some(Background::Solid(bg)) = active_tab.background {
            p.accent_bg = to_hsla(bg);
            p.accent_hover_bg = to_hsla(bg);
        }

        if p.window_bg.l > 0.55 {
            p.link = rgba(0x2563ebff).into();
            p.link_hover = rgba(0x1d4ed8ff).into();
        }

        p
    }
}

/// Built-in crisp Lucide vector icons rasterized via GPUI's `SvgRenderer` (`resvg` 2x supersampled GPU atlas).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconGlyph {
    ArrowLeft,
    ArrowRight,
    RotateCw,
    Plus,
    Close,
    Menu,
    Snowflake,
    Globe,
    Settings,
    Info,
    LoaderCircle,
    Check,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    FileText,
}

impl IconGlyph {
    pub const ALL: &[Self] = &[
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::RotateCw,
        Self::Plus,
        Self::Close,
        Self::Menu,
        Self::Snowflake,
        Self::Globe,
        Self::Settings,
        Self::Info,
        Self::LoaderCircle,
        Self::Check,
        Self::ChevronRight,
        Self::ChevronDown,
        Self::ChevronUp,
        Self::FileText,
    ];

    pub const fn cache_key(self) -> &'static str {
        match self {
            Self::ArrowLeft => "vetra://icons/arrow-left.svg",
            Self::ArrowRight => "vetra://icons/arrow-right.svg",
            Self::RotateCw => "vetra://icons/rotate-cw.svg",
            Self::Plus => "vetra://icons/plus.svg",
            Self::Close => "vetra://icons/close.svg",
            Self::Menu => "vetra://icons/menu.svg",
            Self::Snowflake => "vetra://icons/snowflake.svg",
            Self::Globe => "vetra://icons/globe.svg",
            Self::Settings => "vetra://icons/settings.svg",
            Self::Info => "vetra://icons/info.svg",
            Self::LoaderCircle => "vetra://icons/loader-circle.svg",
            Self::Check => "vetra://icons/check.svg",
            Self::ChevronRight => "vetra://icons/chevron-right.svg",
            Self::ChevronDown => "vetra://icons/chevron-down.svg",
            Self::ChevronUp => "vetra://icons/chevron-up.svg",
            Self::FileText => "vetra://icons/file-text.svg",
        }
    }

    pub const fn svg_bytes(self) -> &'static [u8] {
        match self {
            Self::ArrowLeft => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 19-7-7 7-7"/><path d="M19 12H5"/></svg>"##,
            Self::ArrowRight => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="m12 5 7 7-7 7"/></svg>"##,
            Self::RotateCw => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/></svg>"##,
            Self::Plus => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"##,
            Self::Close => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"##,
            Self::Menu => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" x2="20" y1="6" y2="6"/><line x1="4" x2="20" y1="12" y2="12"/><line x1="4" x2="20" y1="18" y2="18"/></svg>"##,
            Self::Snowflake => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><line x1="2" x2="22" y1="12" y2="12"/><line x1="12" x2="12" y1="2" y2="22"/><path d="m20 16-4-4 4-4"/><path d="m4 8 4 4-4 4"/><path d="m16 4-4 4-4-4"/><path d="m8 20 4-4 4 4"/></svg>"##,
            Self::Globe => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M2 12h20"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>"##,
            Self::Settings => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"##,
            Self::Info => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"##,
            Self::LoaderCircle => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9" stroke-opacity="0.24"/><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>"##,
            Self::Check => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"##,
            Self::ChevronRight => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"##,
            Self::ChevronDown => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"##,
            Self::ChevronUp => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"##,
            Self::FileText => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>"##,
        }
    }
}

#[derive(IntoElement)]
pub struct VectorIcon {
    glyph: IconGlyph,
    size_px: f32,
    color: Option<Hsla>,
    rotation_rad: f32,
}

impl VectorIcon {
    pub fn new(glyph: IconGlyph) -> Self {
        Self {
            glyph,
            size_px: 16.0,
            color: None,
            rotation_rad: 0.0,
        }
    }

    pub fn size(mut self, size_px: f32) -> Self {
        self.size_px = size_px;
        self
    }

    pub fn stroke_width(self, _stroke_width: f32) -> Self {
        self
    }

    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }

    pub fn rotate(mut self, angle_rad: f32) -> Self {
        self.rotation_rad = angle_rad;
        self
    }
}

impl RenderOnce for VectorIcon {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let glyph = self.glyph;
        let explicit_color = self.color;
        let rotation_rad = self.rotation_rad;

        div()
            .w(px(self.size_px))
            .h(px(self.size_px))
            .flex_shrink_0()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let color = explicit_color.unwrap_or_else(|| window.text_style().color);
                        let transformation = icon_rotation_matrix(
                            bounds.center(),
                            window.scale_factor(),
                            rotation_rad,
                        );
                        let _ = window.paint_svg(
                            bounds,
                            SharedString::from(glyph.cache_key()),
                            Some(glyph.svg_bytes()),
                            transformation,
                            color,
                            cx,
                        );
                    },
                )
                .size_full(),
            )
    }
}

pub const ABOUT_APP_ICON_SIZE_PX: f32 = 64.0;
const APP_ICON_SVG: &[u8] = include_bytes!("../../../assets/icon.svg");
const MAX_CACHED_APP_ICON_SCALES: usize = 8;

/// Crisp DPI-aware full-color brand icon rasterized at exact device-pixel dimensions from `assets/icon.svg`.
#[derive(IntoElement)]
pub struct AppIcon {
    size_px: f32,
}

impl AppIcon {
    pub const fn new(size_px: f32) -> Self {
        Self { size_px }
    }

    pub const fn size_px(&self) -> f32 {
        self.size_px
    }

    pub fn rasterize(
        &self,
        scale_factor: f32,
        svg_renderer: &SvgRenderer,
    ) -> Option<Arc<RenderImage>> {
        static CACHE: OnceLock<Mutex<HashMap<i32, Arc<RenderImage>>>> = OnceLock::new();

        if !self.size_px.is_finite() || self.size_px <= 0.0 {
            return None;
        }
        let safe_scale = if scale_factor.is_finite() {
            scale_factor.max(0.25)
        } else {
            1.0
        };
        let device_px = (self.size_px * safe_scale).round().clamp(1.0, 2048.0) as i32;
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

        if let Ok(guard) = cache.lock()
            && let Some(existing) = guard.get(&device_px)
        {
            return Some(Arc::clone(existing));
        }

        let parsed = svg_renderer.parse_svg(APP_ICON_SVG).ok()?;
        let target_size =
            SvgSize::ExactSize(size(DevicePixels(device_px), DevicePixels(device_px)));
        let rendered = svg_renderer.render_parsed(&parsed, target_size).ok()?;

        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= MAX_CACHED_APP_ICON_SCALES && !guard.contains_key(&device_px) {
                guard.clear();
            }
            let entry = guard
                .entry(device_px)
                .or_insert_with(|| Arc::clone(&rendered));
            return Some(Arc::clone(entry));
        }

        Some(rendered)
    }
}

impl RenderOnce for AppIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let render_img = self.rasterize(window.scale_factor(), &cx.svg_renderer());
        let size_px = self.size_px;
        div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .when_some(render_img, |slot, image| {
                slot.child(img(image).w(px(size_px)).h(px(size_px)).flex_shrink_0())
            })
    }
}

/// Builds a physical-pixel 2D rotation matrix around `center` for `Window::paint_svg`.
pub fn icon_rotation_matrix(
    center: Point<Pixels>,
    scale_factor: f32,
    angle_rad: f32,
) -> TransformationMatrix {
    if angle_rad.abs() <= f32::EPSILON {
        return TransformationMatrix::unit();
    }
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let cx_phys = f32::from(center.x) * scale_factor;
    let cy_phys = f32::from(center.y) * scale_factor;
    TransformationMatrix {
        rotation_scale: [[cos_a, -sin_a], [sin_a, cos_a]],
        translation: [
            cx_phys * (1.0 - cos_a) + cy_phys * sin_a,
            cy_phys * (1.0 - cos_a) - cx_phys * sin_a,
        ],
    }
}

/// Computes the vertical offset (`delta_y`) needed so GPUI's `ShapedLine::paint` aligns a
/// single-line UI control label's optical glyph height (weighted `2:1` between `cap_height`
/// and `x_height`) with the geometric vertical center of its line box.
pub fn optical_baseline_delta(
    ascent: Pixels,
    descent: Pixels,
    cap_height: Pixels,
    x_height: Pixels,
) -> Pixels {
    if cap_height <= px(0.0) {
        return px(0.0);
    }
    let optical_height = if x_height > px(0.0) && x_height <= cap_height {
        (cap_height * 2.0 + x_height) / 3.0
    } else {
        cap_height
    };
    (optical_height - (ascent - descent)) * 0.5
}

/// Resolves `cap_height` and `x_height` for a shaped line's primary font (or the active
/// `window.text_style()` fallback) and returns [`optical_baseline_delta`].
pub fn resolve_optical_baseline_delta(
    ascent: Pixels,
    descent: Pixels,
    font_size: Pixels,
    first_run_font_id: Option<gpui::FontId>,
    window: &Window,
) -> Pixels {
    let font_id = first_run_font_id.unwrap_or_else(|| {
        window
            .text_system()
            .resolve_font(&window.text_style().font())
    });
    let cap_height = window.text_system().cap_height(font_id, font_size);
    let x_height = window.text_system().x_height(font_id, font_size);
    optical_baseline_delta(ascent, descent, cap_height, x_height)
}

/// Single-line label element for tabs, buttons, dropdown triggers, and menu items.
///
/// Preserves GPUI's exact `TextLayout` measurement, truncation, and `:hover` color inheritance
/// while shifting the painted baseline from DirectWrite's `ascent - descent` box center to the
/// font's optical `cap_height` / `x_height` center.
pub struct UiLabel {
    text: SharedString,
}

impl UiLabel {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }

    pub fn shift_bounds(bounds: Bounds<Pixels>, delta_y: Pixels) -> Bounds<Pixels> {
        Bounds::new(
            point(bounds.origin.x, bounds.origin.y + delta_y),
            bounds.size,
        )
    }
}

impl Element for UiLabel {
    type RequestLayoutState = TextLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        <SharedString as Element>::request_layout(&mut self.text, id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        text_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let delta_y = text_layout
            .line_layout_for_index(0)
            .map(|line| {
                resolve_optical_baseline_delta(
                    line.ascent(),
                    line.descent(),
                    line.font_size(),
                    line.runs().first().map(|run| run.font_id),
                    window,
                )
            })
            .unwrap_or(px(0.0));
        let shifted = Self::shift_bounds(bounds, delta_y);
        <SharedString as Element>::prepaint(
            &mut self.text,
            id,
            inspector_id,
            shifted,
            text_layout,
            window,
            cx,
        )
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        text_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        <SharedString as Element>::paint(
            &mut self.text,
            id,
            inspector_id,
            bounds,
            text_layout,
            prepaint,
            window,
            cx,
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Secondary,
    Primary,
    Ghost,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    Sm,
    Md,
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<IconGlyph>,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            variant: ButtonVariant::Secondary,
            size: ButtonSize::Md,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }

    pub fn ghost(mut self) -> Self {
        self.variant = ButtonVariant::Ghost;
        self
    }

    pub fn danger(mut self) -> Self {
        self.variant = ButtonVariant::Danger;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn icon(mut self, icon: IconGlyph) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let (px_val, py_val, text_px, radius_px) = match self.size {
            ButtonSize::Sm => (10.0, 4.0, 12.0, 5.0),
            ButtonSize::Md => (14.0, 6.0, 13.0, 6.0),
        };

        let (bg, hover_bg, border, hover_border, fg, hover_fg) = match self.variant {
            ButtonVariant::Secondary => (
                Some(p.control_bg),
                p.control_hover_bg,
                Some(p.control_border),
                Some(p.card_hover_border),
                p.text_primary,
                p.text_strong,
            ),
            ButtonVariant::Primary => (
                Some(p.accent_bg),
                p.accent_hover_bg,
                Some(p.accent_border),
                Some(p.accent_border),
                p.text_strong,
                p.text_strong,
            ),
            ButtonVariant::Ghost => (
                None,
                p.control_hover_bg,
                None,
                None,
                p.text_primary,
                p.text_strong,
            ),
            ButtonVariant::Danger => (
                Some(p.danger_bg),
                p.danger_hover_bg,
                Some(p.danger_border),
                Some(p.danger_border),
                p.text_strong,
                p.text_strong,
            ),
        };

        let id = self.id;
        let icon = self.icon;
        let label = self.label;
        let disabled = self.disabled;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let cur_fg = lerp_hsla(fg, hover_fg, frame.hover);
            let cur_bg = lerp_optional_hsla(bg, Some(hover_bg), frame.hover)
                .map(|c| apply_press_tint(c, frame.press));
            let cur_border = lerp_optional_hsla(border, hover_border, frame.hover);

            let mut el = div()
                .id(id)
                .px(px(px_val))
                .py(px(py_val))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .rounded(px(radius_px))
                .text_size(px(text_px))
                .line_height(px(text_px + 5.0))
                .text_color(cur_fg);

            if let Some(bg_color) = cur_bg {
                el = el.bg(bg_color);
            }
            if let Some(border_color) = cur_border {
                el = el.border_1().border_color(border_color);
            }

            if let Some(glyph) = icon {
                el = el.child(VectorIcon::new(glyph).size(text_px));
            }
            el = el.child(UiLabel::new(label));

            if disabled {
                el.opacity(0.45)
            } else if let Some(handler) = on_click {
                el.on_click(handler)
            } else {
                el
            }
        })
        .disabled(disabled)
    }
}

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    glyph: IconGlyph,
    box_size_px: f32,
    icon_size_px: f32,
    ghost: bool,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, glyph: IconGlyph) -> Self {
        Self {
            id: id.into(),
            glyph,
            box_size_px: 28.0,
            icon_size_px: 14.0,
            ghost: false,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn box_size(mut self, box_size_px: f32) -> Self {
        self.box_size_px = box_size_px;
        self
    }

    pub fn icon_size(mut self, icon_size_px: f32) -> Self {
        self.icon_size_px = icon_size_px;
        self
    }

    pub fn ghost(mut self) -> Self {
        self.ghost = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let glyph = self.glyph;
        let box_size_px = self.box_size_px;
        let icon_size_px = self.icon_size_px;
        let ghost = self.ghost;
        let disabled = self.disabled;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let base_bg = if ghost { None } else { Some(p.control_bg) };
            let cur_bg = lerp_optional_hsla(base_bg, Some(p.control_hover_bg), frame.hover)
                .map(|c| apply_press_tint(c, frame.press));
            let cur_fg = lerp_hsla(p.text_primary, p.text_strong, frame.hover);

            let mut el = div()
                .id(id)
                .w(px(box_size_px))
                .h(px(box_size_px))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .text_color(cur_fg)
                .child(VectorIcon::new(glyph).size(icon_size_px));

            if let Some(bg_color) = cur_bg {
                el = el.bg(bg_color);
            }
            if !ghost {
                let border_color = lerp_hsla(p.control_border, p.card_hover_border, frame.hover);
                el = el.border_1().border_color(border_color);
            }

            if disabled {
                el.opacity(0.45)
            } else if let Some(handler) = on_click {
                el.on_click(handler)
            } else {
                el
            }
        })
        .disabled(disabled)
    }
}

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let checked = self.checked;
        let disabled = self.disabled;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let unchecked_bg = lerp_hsla(p.control_bg, p.control_hover_bg, frame.hover);
            let checked_bg = lerp_hsla(p.accent_bg, p.accent_hover_bg, frame.hover);
            let bg = apply_press_tint(
                lerp_hsla(unchecked_bg, checked_bg, frame.active),
                frame.press,
            );
            let unchecked_border = lerp_hsla(p.control_border, p.card_hover_border, frame.hover);
            let border = lerp_hsla(unchecked_border, p.accent_border, frame.active);

            let mut el = div()
                .id(id)
                .w(px(20.0))
                .h(px(20.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .bg(bg)
                .border_1()
                .border_color(border);

            if frame.active > 0.02 {
                let icon_size = 10.0 + 5.0 * frame.active;
                el = el.child(
                    VectorIcon::new(IconGlyph::Check)
                        .size(icon_size)
                        .stroke_width(2.0)
                        .color(p.text_strong.opacity(frame.active)),
                );
            }

            if disabled {
                el.opacity(0.45)
            } else if let Some(handler) = on_click {
                el.on_click(handler)
            } else {
                el
            }
        })
        .active(checked)
        .active_spring(Some(spatial_fast_spring()))
        .disabled(disabled)
    }
}

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let checked = self.checked;
        let disabled = self.disabled;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let unchecked_bg = lerp_hsla(p.control_bg, p.control_hover_bg, frame.hover);
            let checked_bg = lerp_hsla(p.accent_bg, p.accent_hover_bg, frame.hover);
            let track_bg = apply_press_tint(
                lerp_hsla(unchecked_bg, checked_bg, frame.active),
                frame.press,
            );
            let unchecked_border = lerp_hsla(p.control_border, p.card_hover_border, frame.hover);
            let track_border = lerp_hsla(unchecked_border, p.accent_border, frame.active);

            // M3 tactile thumb stretch while pressed (14px -> 16.5px inside 30px inner track).
            let thumb_w = 14.0 + 2.5 * frame.press.clamp(0.0, 1.0);
            let max_travel = (30.0 - thumb_w).max(0.0);
            let thumb_offset = max_travel * frame.active;

            let thumb = div()
                .w(px(thumb_w))
                .h(px(14.0))
                .ml(px(thumb_offset))
                .flex_shrink_0()
                .rounded(px(99.0))
                .bg(p.text_strong);

            let el = div()
                .id(id)
                .w(px(36.0))
                .h(px(20.0))
                .px(px(2.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_start()
                .rounded(px(99.0))
                .bg(track_bg)
                .border_1()
                .border_color(track_border)
                .child(thumb);

            if disabled {
                el.opacity(0.45)
            } else if let Some(handler) = on_click {
                el.on_click(handler)
            } else {
                el
            }
        })
        .active(checked)
        .active_spring(Some(spatial_fast_spring()))
        .disabled(disabled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleKind {
    Checkbox,
    Switch,
}

#[derive(IntoElement)]
pub struct SettingToggleRow {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    checked: bool,
    kind: ToggleKind,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl SettingToggleRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            checked,
            kind: ToggleKind::Checkbox,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn kind(mut self, kind: ToggleKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn as_switch(mut self) -> Self {
        self.kind = ToggleKind::Switch;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for SettingToggleRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let indicator_id =
            ElementId::NamedChild(Arc::new(id.clone()), SharedString::from("indicator"));
        let checked = self.checked;
        let kind = self.kind;
        let title = self.title;
        let description = self.description;
        let disabled = self.disabled;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let indicator: AnyElement = match kind {
                ToggleKind::Checkbox => Checkbox::new(indicator_id, checked)
                    .palette(p)
                    .into_any_element(),
                ToggleKind::Switch => Switch::new(indicator_id, checked)
                    .palette(p)
                    .into_any_element(),
            };

            let mut text_col = div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .text_color(p.text_strong)
                        .child(title),
                );

            if let Some(desc) = description {
                text_col = text_col.child(
                    div()
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(p.text_secondary)
                        .child(desc),
                );
            }

            let row_bg = apply_press_tint(
                lerp_hsla(p.card_bg, p.card_hover_bg, frame.hover),
                frame.press * 0.65,
            );
            let row_border = lerp_hsla(p.card_border, p.card_hover_border, frame.hover);

            let mut row = div()
                .id(id)
                .w_full()
                .px(px(16.0))
                .py(px(14.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .rounded(px(10.0))
                .bg(row_bg)
                .border_1()
                .border_color(row_border);

            row = match kind {
                ToggleKind::Checkbox => row.child(indicator).child(text_col),
                ToggleKind::Switch => row.child(text_col).child(indicator),
            };

            if disabled {
                row.opacity(0.45)
            } else if let Some(handler) = on_click {
                row.on_click(handler)
            } else {
                row
            }
        })
        .disabled(disabled)
    }
}

/// Tracks which `Select` dropdown (if any) is currently expanded within a view or dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectState {
    open_id: Option<ElementId>,
}

impl SelectState {
    pub fn new() -> Self {
        Self { open_id: None }
    }

    pub fn is_open(&self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.open_id.as_ref() == Some(&id)
    }

    pub fn has_open(&self) -> bool {
        self.open_id.is_some()
    }

    /// Toggles `id` open/closed (closing any other open select) and returns the new open state for `id`.
    pub fn toggle(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        if self.open_id.as_ref() == Some(&id) {
            self.open_id = None;
            false
        } else {
            self.open_id = Some(id);
            true
        }
    }

    /// Closes any currently open select, returning `true` if one was open.
    pub fn dismiss(&mut self) -> bool {
        self.open_id.take().is_some()
    }
}

pub struct SelectOption {
    id: ElementId,
    label: SharedString,
    selected: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl SelectOption {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            selected,
            disabled: false,
            on_click: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    placeholder: SharedString,
    options: Vec<SelectOption>,
    open: bool,
    width_px: f32,
    disabled: bool,
    palette: UiPalette,
    on_toggle: Option<ClickHandler>,
    on_dismiss: Option<DismissHandler>,
}

impl Select {
    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self {
            id: id.into(),
            placeholder: SharedString::default(),
            options: Vec::new(),
            open,
            width_px: SELECT_DEFAULT_WIDTH_PX,
            disabled: false,
            palette: UiPalette::default(),
            on_toggle: None,
            on_dismiss: None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn option(mut self, option: SelectOption) -> Self {
        self.options.push(option);
        self
    }

    pub fn width(mut self, width_px: f32) -> Self {
        self.width_px = width_px;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }

    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }

    pub fn selected_label(&self) -> SharedString {
        self.options
            .iter()
            .find(|opt| opt.selected)
            .map(|opt| opt.label.clone())
            .unwrap_or_else(|| self.placeholder.clone())
    }
}

impl RenderOnce for Select {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let is_open = self.open && !self.disabled && !self.options.is_empty();
        let current_label = self.selected_label();
        let trigger_id = self.id.clone();
        let width_px = self.width_px;
        let disabled = self.disabled;
        let on_toggle = self.on_toggle;

        let trigger = InteractiveMotion::new(trigger_id.clone(), move |frame| {
            let emph = frame.hover.max(frame.active);
            let trigger_bg = apply_press_tint(
                lerp_hsla(p.control_bg, p.control_hover_bg, emph),
                frame.press,
            );
            let closed_border = lerp_hsla(p.control_border, p.card_hover_border, frame.hover);
            let trigger_border = lerp_hsla(closed_border, p.accent_border, frame.active);
            let trigger_fg = lerp_hsla(p.text_primary, p.text_strong, emph);
            let chevron_color = lerp_hsla(p.text_secondary, p.text_primary, emph);
            let chevron_angle = frame.active * std::f32::consts::PI;

            let mut el = div()
                .id(trigger_id)
                .w(px(width_px))
                .h(px(SELECT_TRIGGER_HEIGHT_PX))
                .px(px(12.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .rounded(px(7.0))
                .bg(trigger_bg)
                .border_1()
                .border_color(trigger_border)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(trigger_fg)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(UiLabel::new(current_label)),
                )
                .child(
                    VectorIcon::new(IconGlyph::ChevronDown)
                        .size(15.0)
                        .color(chevron_color)
                        .rotate(chevron_angle),
                );

            if disabled {
                el = el.opacity(0.45);
            } else if let Some(handler) = on_toggle {
                el = el.on_click(handler);
            }
            el
        })
        .active(is_open)
        .active_spring(Some(spatial_fast_spring()))
        .disabled(disabled);

        let mut wrapper = div()
            .relative()
            .w(px(self.width_px))
            .flex_shrink_0()
            .child(trigger);

        if is_open {
            let menu_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), SharedString::from("menu"));
            let menu_anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), SharedString::from("menu-enter"));
            let max_h = select_popup_height(SELECT_MAX_VISIBLE_ITEMS);
            let needs_scroll = self.options.len() > SELECT_MAX_VISIBLE_ITEMS;

            let mut menu_panel = div()
                .id(menu_id)
                .occlude()
                .w(px(self.width_px))
                .max_h(px(max_h))
                .p(px(MENU_POPUP_PADDING_PX))
                .flex()
                .flex_col()
                .bg(p.popup_bg)
                .border_1()
                .border_color(p.popup_border)
                .rounded(px(8.0));

            menu_panel = if needs_scroll {
                menu_panel.overflow_y_scroll()
            } else {
                menu_panel.overflow_hidden()
            };

            if let Some(on_dismiss) = self.on_dismiss {
                menu_panel = menu_panel.on_mouse_down_out(move |event, window, cx| {
                    cx.stop_propagation();
                    on_dismiss(event, window, cx);
                });
            }

            for opt in self.options {
                let row_fg = if opt.selected {
                    p.text_strong
                } else {
                    p.text_primary
                };
                let hover_bg = p.popup_item_hover_bg;
                let hover_fg = p.text_strong;
                let opt_id = opt.id;
                let opt_label = opt.label;
                let opt_selected = opt.selected;
                let opt_disabled = opt.disabled;
                let opt_click = opt.on_click;
                let link_color = p.link;

                let row = InteractiveMotion::new(opt_id.clone(), move |frame| {
                    let check_slot: AnyElement = if opt_selected {
                        VectorIcon::new(IconGlyph::Check)
                            .size(14.0)
                            .color(link_color)
                            .into_any_element()
                    } else {
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .flex_shrink_0()
                            .into_any_element()
                    };

                    let cur_fg = lerp_hsla(row_fg, hover_fg, frame.hover);
                    let cur_bg = lerp_optional_hsla(None, Some(hover_bg), frame.hover)
                        .map(|c| apply_press_tint(c, frame.press));

                    let mut r = div()
                        .id(opt_id)
                        .w_full()
                        .h(px(MENU_ITEM_HEIGHT_PX))
                        .px(px(8.0))
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .rounded(px(5.0))
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(cur_fg)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .child(UiLabel::new(opt_label)),
                        )
                        .child(check_slot);

                    if let Some(bg_c) = cur_bg {
                        r = r.bg(bg_c);
                    }
                    if opt_disabled {
                        r = r.opacity(0.45);
                    } else if let Some(handler) = opt_click {
                        r = r.on_click(handler);
                    }
                    r
                })
                .disabled(opt_disabled);

                menu_panel = menu_panel.child(row);
            }

            let animated_panel = menu_panel.with_animation(
                menu_anim_id,
                Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                |panel, t| panel.opacity(t).mt(px(-6.0 * (1.0 - t))),
            );

            wrapper = wrapper.child(
                div().absolute().left_0().bottom_0().child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.0))
                            .offset(point(px(0.0), px(4.0)))
                            .child(animated_panel),
                    )
                    .with_priority(10),
                ),
            );
        }

        wrapper
    }
}

#[derive(IntoElement)]
pub struct SettingRow {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    control: AnyElement,
    palette: UiPalette,
}

impl SettingRow {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            control: control.into_any_element(),
            palette: UiPalette::default(),
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;

        let mut text_col = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .text_color(p.text_strong)
                    .child(self.title),
            );

        if let Some(desc) = self.description {
            text_col = text_col.child(
                div()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(p.text_secondary)
                    .child(desc),
            );
        }

        div()
            .id(self.id)
            .w_full()
            .px(px(16.0))
            .py(px(14.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(14.0))
            .rounded(px(10.0))
            .bg(p.card_bg)
            .border_1()
            .border_color(p.card_border)
            .child(text_col)
            .child(div().flex_shrink_0().child(self.control))
    }
}

#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    hint: Option<SharedString>,
    icon: Option<IconGlyph>,
    danger: bool,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
            icon: None,
            danger: false,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn icon(mut self, icon: IconGlyph) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let fg = if self.danger {
            p.danger_text
        } else {
            p.text_primary
        };
        let hover_bg = if self.danger {
            p.danger_bg
        } else {
            p.popup_item_hover_bg
        };
        let hover_fg = p.text_strong;
        let id = self.id;
        let icon = self.icon;
        let label = self.label;
        let hint = self.hint;
        let disabled = self.disabled;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let cur_fg = lerp_hsla(fg, hover_fg, frame.hover);
            let cur_bg = lerp_optional_hsla(None, Some(hover_bg), frame.hover)
                .map(|c| apply_press_tint(c, frame.press));

            let mut row = div()
                .id(id)
                .w_full()
                .h(px(MENU_ITEM_HEIGHT_PX))
                .px(px(10.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .rounded(px(5.0))
                .text_size(px(13.0))
                .line_height(px(18.0))
                .text_color(cur_fg);

            if let Some(bg_c) = cur_bg {
                row = row.bg(bg_c);
            }

            if let Some(glyph) = icon {
                row = row.child(VectorIcon::new(glyph).size(13.0));
            }

            row = row.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(UiLabel::new(label)),
            );

            if let Some(hint_str) = hint {
                row = row.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.0))
                        .text_color(p.text_subtle)
                        .child(UiLabel::new(hint_str)),
                );
            }

            if disabled {
                row.opacity(0.45)
            } else if let Some(handler) = on_click {
                row.on_click(handler)
            } else {
                row
            }
        })
        .disabled(disabled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerScope {
    Dialog,
    Menu,
}

#[derive(IntoElement)]
pub struct Divider {
    scope: DividerScope,
    palette: UiPalette,
}

impl Divider {
    pub fn dialog() -> Self {
        Self {
            scope: DividerScope::Dialog,
            palette: UiPalette::default(),
        }
    }

    pub fn menu() -> Self {
        Self {
            scope: DividerScope::Menu,
            palette: UiPalette::default(),
        }
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for Divider {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        match self.scope {
            DividerScope::Dialog => div()
                .w_full()
                .h(px(1.0))
                .flex_shrink_0()
                .bg(self.palette.divider),
            DividerScope::Menu => div()
                .mx(px(6.0))
                .my(px(MENU_DIVIDER_MARGIN_Y_PX))
                .h(px(MENU_DIVIDER_HEIGHT_PX))
                .flex_shrink_0()
                .bg(self.palette.divider),
        }
    }
}

#[derive(IntoElement)]
pub struct SectionHeader {
    title: SharedString,
    palette: UiPalette,
}

impl SectionHeader {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            palette: UiPalette::default(),
        }
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for SectionHeader {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .text_size(px(15.0))
            .line_height(px(22.0))
            .text_color(self.palette.text_secondary)
            .child(self.title)
    }
}

#[derive(IntoElement)]
pub struct TextLink {
    id: ElementId,
    label: SharedString,
    text_size_px: Option<f32>,
    optical_baseline: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl TextLink {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            text_size_px: None,
            optical_baseline: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn text_size(mut self, text_size_px: f32) -> Self {
        self.text_size_px = Some(text_size_px);
        self
    }

    pub fn optical_baseline(mut self) -> Self {
        self.optical_baseline = true;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for TextLink {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let label = self.label;
        let text_size_px = self.text_size_px;
        let optical_baseline = self.optical_baseline;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let cur_fg =
                apply_press_tint(lerp_hsla(p.link, p.link_hover, frame.hover), frame.press);
            let mut el = div()
                .id(id)
                .min_w(px(0.0))
                .cursor_pointer()
                .text_color(cur_fg)
                .underline();

            if optical_baseline {
                el = el.flex_shrink_0();
            }
            if let Some(sz) = text_size_px {
                el = el.text_size(px(sz));
            }
            if let Some(handler) = on_click {
                el = el.on_click(handler);
            }

            if optical_baseline {
                el.child(UiLabel::new(label))
            } else {
                el.child(label)
            }
        })
    }
}

#[derive(IntoElement)]
pub struct KeyValueRow {
    label: SharedString,
    value: SharedString,
    label_width_px: f32,
    palette: UiPalette,
    link: Option<(ElementId, ClickHandler)>,
}

impl KeyValueRow {
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            label_width_px: 108.0,
            palette: UiPalette::default(),
            link: None,
        }
    }

    pub fn label_width(mut self, label_width_px: f32) -> Self {
        self.label_width_px = label_width_px;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn link(
        mut self,
        id: impl Into<ElementId>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.link = Some((id.into(), Box::new(handler)));
        self
    }
}

impl RenderOnce for KeyValueRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let value_el: AnyElement = if let Some((id, handler)) = self.link
            && !self.value.is_empty()
        {
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .child(TextLink {
                    id,
                    label: self.value,
                    text_size_px: None,
                    optical_baseline: false,
                    palette: p,
                    on_click: Some(handler),
                })
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_color(p.text_primary)
                .child(self.value)
                .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(10.0))
            .text_size(px(15.0))
            .line_height(px(22.0))
            .child(
                div()
                    .w(px(self.label_width_px))
                    .flex_shrink_0()
                    .text_color(p.text_muted)
                    .child(self.label),
            )
            .child(value_el)
    }
}

#[derive(IntoElement)]
pub struct CaptionText {
    text: SharedString,
    palette: UiPalette,
}

impl CaptionText {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            palette: UiPalette::default(),
        }
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for CaptionText {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(self.palette.text_muted)
            .child(self.text)
    }
}

/// Framed outer container for `WindowKind::PopUp` menus.
#[derive(IntoElement)]
pub struct PopupShell {
    focus_handle: FocusHandle,
    close_on_escape: bool,
    palette: UiPalette,
    on_key_down: Option<KeyDownHandler>,
    children: Vec<AnyElement>,
}

impl PopupShell {
    pub fn new(focus_handle: FocusHandle) -> Self {
        Self {
            focus_handle,
            close_on_escape: true,
            palette: UiPalette::default(),
            on_key_down: None,
            children: Vec::new(),
        }
    }

    pub fn close_on_escape(mut self, enabled: bool) -> Self {
        self.close_on_escape = enabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_key_down(
        mut self,
        handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_key_down = Some(Box::new(handler));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for PopupShell {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let close_on_escape = self.close_on_escape;
        let extra_handler = self.on_key_down;

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .children(self.children)
            .with_animation(
                "popup-shell-content-enter",
                Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                |el, t| el.mt(px(-4.0 * (1.0 - t))),
            );

        div()
            .size_full()
            .p(px(MENU_POPUP_PADDING_PX))
            .flex()
            .flex_col()
            .bg(p.popup_bg)
            .border_1()
            .border_color(p.popup_border)
            .rounded(px(8.0))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(move |event, window, cx| {
                if close_on_escape && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.remove_window();
                    return;
                }
                if let Some(ref handler) = extra_handler {
                    handler(event, window, cx);
                }
            })
            .child(content)
            .with_animation(
                "popup-shell-enter",
                Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                |el, t| el.opacity(t),
            )
    }
}

/// Framed full-window container for modal/utility dialogs ("Settings", "About", etc.).
#[derive(IntoElement)]
pub struct DialogShell {
    focus_handle: FocusHandle,
    title: SharedString,
    subtitle: Option<SharedString>,
    title_size_px: f32,
    body_gap_px: f32,
    close_on_escape: bool,
    palette: UiPalette,
    on_key_down: Option<KeyDownHandler>,
    body: Vec<AnyElement>,
    footer: Vec<AnyElement>,
}

impl DialogShell {
    pub fn new(focus_handle: FocusHandle, title: impl Into<SharedString>) -> Self {
        Self {
            focus_handle,
            title: title.into(),
            subtitle: None,
            title_size_px: 18.0,
            body_gap_px: 14.0,
            close_on_escape: true,
            palette: UiPalette::default(),
            on_key_down: None,
            body: Vec::new(),
            footer: Vec::new(),
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn title_size(mut self, title_size_px: f32) -> Self {
        self.title_size_px = title_size_px;
        self
    }

    pub fn body_gap(mut self, body_gap_px: f32) -> Self {
        self.body_gap_px = body_gap_px;
        self
    }

    pub fn close_on_escape(mut self, enabled: bool) -> Self {
        self.close_on_escape = enabled;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_key_down(
        mut self,
        handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_key_down = Some(Box::new(handler));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.body.push(child.into_any_element());
        self
    }

    pub fn footer_action(mut self, action: impl IntoElement) -> Self {
        self.footer.push(action.into_any_element());
        self
    }
}

impl RenderOnce for DialogShell {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let close_on_escape = self.close_on_escape;
        let extra_handler = self.on_key_down;

        let header = if let Some(subtitle) = self.subtitle {
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(self.title_size_px))
                        .text_color(p.text_strong)
                        .child(self.title),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(p.text_secondary)
                        .child(subtitle),
                )
        } else {
            div()
                .text_size(px(self.title_size_px))
                .text_color(p.text_strong)
                .child(self.title)
        };

        let mut root = div()
            .size_full()
            .p(px(20.0))
            .flex()
            .flex_col()
            .justify_between()
            .bg(p.window_bg)
            .text_color(p.text_primary)
            .track_focus(&self.focus_handle)
            .on_key_down(move |event, window, cx| {
                if close_on_escape && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.remove_window();
                    return;
                }
                if let Some(ref handler) = extra_handler {
                    handler(event, window, cx);
                }
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(self.body_gap_px))
                    .child(header)
                    .children(self.body),
            );

        if !self.footer.is_empty() {
            root = root.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.0))
                    .children(self.footer),
            );
        }

        root.with_animation(
            "dialog-shell-enter",
            Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
            |el, t| el.opacity(t).mt(px(6.0 * (1.0 - t))),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarThumbMetrics {
    pub thumb_top_offset_px: f32,
    pub thumb_height_px: f32,
    pub travel_px: f32,
}

pub fn compute_scrollbar_thumb(
    viewport_height_px: f32,
    max_scroll_px: f32,
    current_scroll_px: f32,
    track_pad_px: f32,
) -> Option<ScrollbarThumbMetrics> {
    if max_scroll_px <= 0.5 || viewport_height_px <= track_pad_px * 2.0 + 8.0 {
        return None;
    }
    let track_h = (viewport_height_px - track_pad_px * 2.0).max(1.0);
    let content_h = viewport_height_px + max_scroll_px;
    let min_thumb_h = 32.0_f32.min(track_h);
    let thumb_height_px = ((viewport_height_px / content_h) * track_h).clamp(min_thumb_h, track_h);
    let travel_px = (track_h - thumb_height_px).max(0.0);
    let progress = (-current_scroll_px / max_scroll_px).clamp(0.0, 1.0);
    let thumb_top_offset_px = track_pad_px + travel_px * progress;
    Some(ScrollbarThumbMetrics {
        thumb_top_offset_px,
        thumb_height_px,
        travel_px,
    })
}

const SCROLLBAR_STRIP_WIDTH_PX: f32 = 14.0;
const SCROLLBAR_TRACK_PAD_PX: f32 = 4.0;

#[derive(Clone, Copy, Default)]
struct ScrollbarInteractionFlags {
    hovered: bool,
    drag_anchor: Option<(f32, f32)>,
}

struct ScrollbarElementState {
    flags: Rc<Cell<ScrollbarInteractionFlags>>,
    emph_spring: SpringState,
    updated_at: Instant,
}

struct VerticalScrollbarTrack {
    id: ElementId,
    scroll_handle: ScrollHandle,
    palette: UiPalette,
}

struct ScrollbarLayoutState {
    flags: Rc<Cell<ScrollbarInteractionFlags>>,
    emph: f32,
}

struct ScrollbarPrepaintState {
    hitbox: Option<Hitbox>,
    metrics: Option<ScrollbarThumbMetrics>,
    max_scroll_px: f32,
}

impl Element for VerticalScrollbarTrack {
    type RequestLayoutState = ScrollbarLayoutState;
    type PrepaintState = ScrollbarPrepaintState;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let reduce_motion = cx.reduce_motion();
        window.with_element_state(
            global_id.expect("VerticalScrollbarTrack has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state = state.unwrap_or_else(|| ScrollbarElementState {
                    flags: Rc::new(Cell::new(ScrollbarInteractionFlags::default())),
                    emph_spring: SpringState::default(),
                    updated_at: now,
                });
                let flags = state.flags.get();
                let target = if flags.hovered || flags.drag_anchor.is_some() {
                    1.0
                } else {
                    0.0
                };
                let dt = now
                    .saturating_duration_since(state.updated_at)
                    .as_secs_f32()
                    .min(0.1);
                state.updated_at = now;

                let settled = if reduce_motion {
                    state.emph_spring = SpringState {
                        position: target,
                        velocity: 0.0,
                    };
                    true
                } else {
                    let cfg = effects_fast_spring();
                    if dt > 0.0 {
                        state.emph_spring = cfg.step(state.emph_spring, target, dt);
                    }
                    if cfg.is_settled(state.emph_spring, target, SPRING_SETTLE_EPSILON) {
                        state.emph_spring = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        true
                    } else {
                        false
                    }
                };

                if !settled {
                    window.request_animation_frame();
                }

                let style = Style {
                    size: Size {
                        width: relative(1.0).into(),
                        height: relative(1.0).into(),
                    },
                    ..Default::default()
                };
                let layout_id = window.request_layout(style, [], cx);
                (
                    (
                        layout_id,
                        ScrollbarLayoutState {
                            flags: state.flags.clone(),
                            emph: state.emph_spring.position.clamp(0.0, 1.0),
                        },
                    ),
                    state,
                )
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout_state: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let view_h = f32::from(bounds.size.height);
        let max_scroll_px = f32::from(self.scroll_handle.max_offset().y);
        let cur_scroll_px = f32::from(self.scroll_handle.offset().y);
        let metrics =
            compute_scrollbar_thumb(view_h, max_scroll_px, cur_scroll_px, SCROLLBAR_TRACK_PAD_PX);
        let hitbox = metrics
            .is_some()
            .then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal));
        ScrollbarPrepaintState {
            hitbox,
            metrics,
            max_scroll_px,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let (Some(hitbox), Some(metrics)) = (prepaint.hitbox.clone(), prepaint.metrics) else {
            let mut cur = layout_state.flags.get();
            if cur.hovered || cur.drag_anchor.is_some() {
                cur.hovered = false;
                cur.drag_anchor = None;
                layout_state.flags.set(cur);
            }
            return;
        };

        let p = self.palette;
        let emph = layout_state.emph;
        let thumb_w = 5.0 + 2.5 * emph;
        let right_inset = 3.0;
        let thumb_x =
            f32::from(bounds.origin.x) + f32::from(bounds.size.width) - right_inset - thumb_w;
        let thumb_y = f32::from(bounds.origin.y) + metrics.thumb_top_offset_px;
        let thumb_bounds = bounds_from_xywh(thumb_x, thumb_y, thumb_w, metrics.thumb_height_px);
        let thumb_color = lerp_hsla(
            p.text_subtle.opacity(0.45),
            p.text_secondary.opacity(0.82),
            emph,
        );
        window.paint_quad(
            fill(thumb_bounds, thumb_color).corner_radii(Corners::all(px(thumb_w * 0.5))),
        );

        let current_view = window.current_view();
        let max_scroll_px = prepaint.max_scroll_px;
        let origin_y = f32::from(bounds.origin.y);

        let hb_move = hitbox.clone();
        let flags_move = layout_state.flags.clone();
        let handle_move = self.scroll_handle.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                let hovered = hb_move.is_hovered(window);
                let mut cur = flags_move.get();
                let mut changed = false;
                if cur.hovered != hovered {
                    cur.hovered = hovered;
                    changed = true;
                }
                if let Some((grab_y, start_scroll)) = cur.drag_anchor
                    && metrics.travel_px > 0.0
                {
                    let delta_y = f32::from(event.position.y) - grab_y;
                    let next_scroll = (start_scroll
                        + (delta_y / metrics.travel_px) * max_scroll_px)
                        .clamp(0.0, max_scroll_px);
                    handle_move.set_offset(point(px(0.0), px(-next_scroll)));
                    changed = true;
                }
                if changed {
                    flags_move.set(cur);
                    cx.notify(current_view);
                }
            }
        });

        let hb_down = hitbox.clone();
        let flags_down = layout_state.flags.clone();
        let handle_down = self.scroll_handle.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && hb_down.is_hovered(window)
            {
                cx.stop_propagation();
                let mouse_y = f32::from(event.position.y);
                let thumb_top = origin_y + metrics.thumb_top_offset_px;
                let thumb_bottom = thumb_top + metrics.thumb_height_px;
                let start_scroll = if mouse_y >= thumb_top && mouse_y <= thumb_bottom {
                    (-f32::from(handle_down.offset().y)).clamp(0.0, max_scroll_px)
                } else if metrics.travel_px > 0.0 {
                    let target_top =
                        mouse_y - origin_y - SCROLLBAR_TRACK_PAD_PX - metrics.thumb_height_px * 0.5;
                    let ratio = (target_top / metrics.travel_px).clamp(0.0, 1.0);
                    let jumped = ratio * max_scroll_px;
                    handle_down.set_offset(point(px(0.0), px(-jumped)));
                    jumped
                } else {
                    0.0
                };
                let mut cur = flags_down.get();
                cur.hovered = true;
                cur.drag_anchor = Some((mouse_y, start_scroll));
                flags_down.set(cur);
                cx.notify(current_view);
            }
        });

        let hb_up = hitbox;
        let flags_up = layout_state.flags.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                let hovered = hb_up.is_hovered(window);
                let mut cur = flags_up.get();
                if cur.drag_anchor.is_some() || cur.hovered != hovered {
                    cur.drag_anchor = None;
                    cur.hovered = hovered;
                    flags_up.set(cur);
                    cx.notify(current_view);
                }
            }
        });
    }
}

fn bounds_from_xywh(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    bounds(point(px(x), px(y)), size(px(w), px(h)))
}

#[derive(IntoElement)]
pub struct VerticalScrollbar {
    id: ElementId,
    scroll_handle: ScrollHandle,
    palette: UiPalette,
}

impl VerticalScrollbar {
    pub fn new(id: impl Into<ElementId>, scroll_handle: ScrollHandle) -> Self {
        Self {
            id: id.into(),
            scroll_handle,
            palette: UiPalette::default(),
        }
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for VerticalScrollbar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(px(SCROLLBAR_STRIP_WIDTH_PX))
            .child(VerticalScrollbarTrack {
                id: self.id,
                scroll_handle: self.scroll_handle,
                palette: self.palette,
            })
    }
}

#[derive(IntoElement)]
pub struct LicenseNoticeBox {
    text: SharedString,
    palette: UiPalette,
}

impl LicenseNoticeBox {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            palette: UiPalette::default(),
        }
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for LicenseNoticeBox {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let paragraphs: Vec<AnyElement> = self
            .text
            .split("\n\n")
            .map(str::trim_end)
            .filter(|para| !para.is_empty())
            .map(|para| {
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .child(SharedString::from(para.to_string()))
                    .into_any_element()
            })
            .collect();

        div()
            .w_full()
            .px(px(14.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .rounded(px(8.0))
            .bg(p.window_bg)
            .border_1()
            .border_color(p.divider)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(p.text_secondary)
            .children(paragraphs)
    }
}

#[derive(IntoElement)]
pub struct DisclosureCard {
    id: ElementId,
    title: SharedString,
    badge: Option<SharedString>,
    expanded: bool,
    palette: UiPalette,
    on_toggle: Option<ClickHandler>,
    body: Option<AnyElement>,
}

impl DisclosureCard {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, expanded: bool) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            badge: None,
            expanded,
            palette: UiPalette::default(),
            on_toggle: None,
            body: None,
        }
    }

    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }

    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.body = Some(body.into_any_element());
        self
    }
}

impl RenderOnce for DisclosureCard {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let base_id = self.id;
        let header_id =
            ElementId::NamedChild(Arc::new(base_id.clone()), SharedString::from("header"));
        let reveal_id =
            ElementId::NamedChild(Arc::new(base_id.clone()), SharedString::from("reveal"));
        let expanded = self.expanded;
        let title = self.title;
        let badge = self.badge;
        let on_toggle = self.on_toggle;

        let header = InteractiveMotion::new(header_id.clone(), move |frame| {
            let emph = frame.hover.max(frame.active * 0.35);
            let header_bg = apply_press_tint(
                lerp_hsla(p.card_bg, p.card_hover_bg, emph),
                frame.press * 0.65,
            );
            let chevron_color = lerp_hsla(p.text_secondary, p.text_strong, frame.hover);
            let chevron_angle = frame.active * std::f32::consts::PI;

            let mut row = div()
                .id(header_id)
                .w_full()
                .px(px(16.0))
                .py(px(13.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .bg(header_bg)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(p.text_strong)
                        .child(title),
                );

            if let Some(badge_str) = badge {
                row = row.child(
                    div()
                        .flex_shrink_0()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .bg(p.control_bg)
                        .border_1()
                        .border_color(p.control_border)
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(p.text_secondary)
                        .child(badge_str),
                );
            }

            row = row.child(
                VectorIcon::new(IconGlyph::ChevronDown)
                    .size(16.0)
                    .color(chevron_color)
                    .rotate(chevron_angle),
            );

            if let Some(handler) = on_toggle {
                row = row.on_click(handler);
            }
            row
        })
        .active(expanded)
        .active_spring(Some(spatial_fast_spring()));

        let border_color = if expanded {
            p.card_hover_border
        } else {
            p.card_border
        };

        let mut card = div()
            .id(base_id)
            .w_full()
            .flex()
            .flex_col()
            .rounded(px(10.0))
            .bg(p.card_bg)
            .border_1()
            .border_color(border_color)
            .overflow_hidden()
            .child(header);

        if expanded && let Some(body_el) = self.body {
            card = card.child(Divider::dialog().palette(p)).child(
                div().w_full().p(px(16.0)).child(body_el).with_animation(
                    reveal_id,
                    Animation::new(POPUP_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                    |el, t| el.opacity(t).mt(px(-4.0 * (1.0 - t))),
                ),
            );
        }

        card
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vetra_core::parse_stylesheet;

    #[test]
    fn computes_exact_menu_popup_pixel_height() {
        assert_eq!(menu_popup_height(2, 1), 81.0);
        assert_eq!(menu_popup_height(3, 1), 113.0);
        assert_eq!(menu_popup_height(1, 0), 42.0);
    }

    #[test]
    fn computes_select_popup_height_and_caps_at_max_visible_items() {
        assert_eq!(select_popup_height(2), 74.0);
        assert_eq!(select_popup_height(5), 170.0);
        assert_eq!(select_popup_height(SELECT_MAX_VISIBLE_ITEMS), 266.0);
        assert_eq!(select_popup_height(14), 266.0);
    }

    #[test]
    fn select_resolves_selected_option_label_or_placeholder() {
        let with_selection = Select::new("lang", false)
            .placeholder("Choose language")
            .option(SelectOption::new("en", "English", false))
            .option(SelectOption::new("ru", "Русский", true));
        assert_eq!(with_selection.selected_label().as_ref(), "Русский");

        let fallback = Select::new("lang", false)
            .placeholder("Choose language")
            .option(SelectOption::new("en", "English", false))
            .option(SelectOption::new("ru", "Русский", false));
        assert_eq!(fallback.selected_label().as_ref(), "Choose language");
    }

    #[test]
    fn select_state_toggles_switches_active_dropdown_and_dismisses() {
        let mut state = SelectState::new();
        assert!(!state.has_open());
        assert!(!state.is_open("setting-language-select"));
        assert!(!state.dismiss());

        assert!(state.toggle("setting-language-select"));
        assert!(state.has_open());
        assert!(state.is_open("setting-language-select"));

        assert!(state.toggle("setting-search-select"));
        assert!(!state.is_open("setting-language-select"));
        assert!(state.is_open("setting-search-select"));

        assert!(!state.toggle("setting-search-select"));
        assert!(!state.has_open());
        assert!(!state.is_open("setting-search-select"));

        assert!(state.toggle("setting-language-select"));
        assert!(state.dismiss());
        assert!(!state.has_open());
        assert!(!state.dismiss());
    }

    #[test]
    fn palette_inherits_solid_colors_from_stylesheet_and_keeps_accent_for_gradients() {
        let css = r#"
            #root {
                background: #101218;
                color: #eef2ff;
            }
            .nav-btn {
                background: #222836;
                border: 1px solid #333c52;
            }
            .nav-btn:hover {
                background: #2f384d;
            }
            .tab.active {
                background: linear-gradient(135deg, #334066 0%, #273252 100%);
            }
        "#;
        let sheet = parse_stylesheet(css).expect("valid stylesheet");
        let palette = UiPalette::from_stylesheet(&sheet);

        assert_eq!(palette.window_bg, Hsla::from(rgba(0x101218ff)));
        assert_eq!(palette.text_primary, Hsla::from(rgba(0xeef2ffff)));
        assert_eq!(palette.control_bg, Hsla::from(rgba(0x222836ff)));
        assert_eq!(palette.control_border, Hsla::from(rgba(0x333c52ff)));
        assert_eq!(palette.control_hover_bg, Hsla::from(rgba(0x2f384dff)));
        // Gradient active tab keeps crisp blue accent for checkboxes/primary buttons
        assert_eq!(palette.accent_bg, UiPalette::dark().accent_bg);
        assert_eq!(palette.link, UiPalette::dark().link);

        let light_sheet =
            parse_stylesheet("#root { background: #f8fafc; color: #0f172a; }").expect("light css");
        let light_palette = UiPalette::from_stylesheet(&light_sheet);
        assert_eq!(light_palette.link, Hsla::from(rgba(0x2563ebff)));
        assert_eq!(light_palette.link_hover, Hsla::from(rgba(0x1d4ed8ff)));
    }

    #[test]
    fn all_vector_icon_svgs_parse_and_rasterize_cleanly() {
        assert!(IconGlyph::ALL.contains(&IconGlyph::ChevronDown));
        assert!(IconGlyph::ALL.contains(&IconGlyph::ChevronUp));
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
        let mut seen_keys = std::collections::HashSet::new();

        for &glyph in IconGlyph::ALL {
            assert!(
                seen_keys.insert(glyph.cache_key()),
                "duplicate cache key for {glyph:?}"
            );
            let image = renderer
                .render_single_frame(glyph.svg_bytes(), 1.0)
                .unwrap_or_else(|err| panic!("failed to rasterize {glyph:?}: {err}"));
            let size = image.size(0);
            assert!(
                i32::from(size.width) > 0 && i32::from(size.height) > 0,
                "zero-sized rasterization for {glyph:?}: {size:?}"
            );
            let bytes = image
                .as_bytes(0)
                .unwrap_or_else(|| panic!("missing frame bytes for {glyph:?}"));
            assert!(
                bytes.as_chunks::<4>().0.iter().any(|bgra| bgra[3] > 0),
                "rasterized icon {glyph:?} had no visible alpha pixels"
            );
        }
    }

    #[test]
    fn optical_baseline_delta_centers_segoe_ui_labels_in_tabs_and_buttons() {
        // DirectWrite Segoe UI design metrics (unitsPerEm = 2048):
        // ascent = 2210, descent = 514, capHeight = 1434, xHeight = 1024.
        for (font_px, box_height_px) in [
            (16.0_f32, 26.0_f32),
            (14.0, 20.0),
            (13.0, 18.0),
            (12.0, 17.0),
        ] {
            let scale = font_px / 2048.0;
            let ascent = px(2210.0 * scale);
            let descent = px(514.0 * scale);
            let cap_height = px(1434.0 * scale);
            let x_height = px(1024.0 * scale);
            let line_height = px(box_height_px);

            let delta = optical_baseline_delta(ascent, descent, cap_height, x_height);
            assert!(
                delta < px(-1.0),
                "expected upward optical shift < -1px for Segoe UI at {font_px}px, got {delta:?}"
            );

            let bounds = gpui::bounds(
                point(px(12.0), px(41.0)),
                gpui::size(px(120.0), line_height),
            );
            let shifted = UiLabel::shift_bounds(bounds, delta);
            assert_eq!(shifted.origin.x, bounds.origin.x);
            assert_eq!(shifted.size, bounds.size);

            // GPUI's paint_line places baseline at `origin.y + (line_height - ascent - descent)/2 + ascent`.
            let painted_baseline =
                shifted.origin.y + (line_height - ascent - descent) * 0.5 + ascent;
            let box_center_y = bounds.origin.y + line_height * 0.5;
            let expected_optical_height = (cap_height * 2.0 + x_height) / 3.0;
            let optical_band_center_y = painted_baseline - expected_optical_height * 0.5;

            assert!(
                (f32::from(optical_band_center_y) - f32::from(box_center_y)).abs() < 0.01,
                "expected optical glyph center {optical_band_center_y:?} to match box center {box_center_y:?} at {font_px}px"
            );
        }

        // Fallbacks when x_height or cap_height are absent in custom/symbol fonts.
        let cap_only = optical_baseline_delta(px(17.0), px(4.0), px(11.0), px(0.0));
        assert!((f32::from(cap_only) - (-1.0)).abs() < 0.01);
        assert_eq!(
            optical_baseline_delta(px(17.0), px(4.0), px(0.0), px(0.0)),
            px(0.0)
        );
    }

    #[test]
    fn rotation_matrix_keeps_icon_center_stationary_and_rotates_quadrants() {
        assert!(IconGlyph::ALL.contains(&IconGlyph::LoaderCircle));

        let apply = |m: TransformationMatrix, x: f32, y: f32| -> (f32, f32) {
            (
                m.rotation_scale[0][0] * x + m.rotation_scale[0][1] * y + m.translation[0],
                m.rotation_scale[1][0] * x + m.rotation_scale[1][1] * y + m.translation[1],
            )
        };

        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let center = point(px(24.0), px(15.0));
            let m = icon_rotation_matrix(center, scale, std::f32::consts::FRAC_PI_2);

            let cx_phys = 24.0 * scale;
            let cy_phys = 15.0 * scale;
            let (rx, ry) = apply(m, cx_phys, cy_phys);
            assert!(
                (rx - cx_phys).abs() < 1e-3 && (ry - cy_phys).abs() < 1e-3,
                "expected center ({cx_phys}, {cy_phys}) to stay fixed at scale {scale}, got ({rx}, {ry})"
            );

            // 90 deg clockwise turns (cx + r, cy) -> (cx, cy + r).
            let r = 6.0 * scale;
            let (qx, qy) = apply(m, cx_phys + r, cy_phys);
            assert!(
                (qx - cx_phys).abs() < 1e-3 && (qy - (cy_phys + r)).abs() < 1e-3,
                "expected right edge to rotate clockwise to bottom edge at scale {scale}, got ({qx}, {qy})"
            );
        }
    }

    #[test]
    fn app_icon_rasterizes_full_color_frameless_gradient_at_exact_dpi_and_caches_frames() {
        let renderer = SvgRenderer::new(Arc::new(()));
        let icon = AppIcon::new(ABOUT_APP_ICON_SIZE_PX);
        assert_eq!(icon.size_px(), 64.0);

        for (scale, expected_phys) in [(1.0_f32, 64_i32), (1.25, 80), (1.5, 96), (2.0, 128)] {
            let rendered = icon
                .rasterize(scale, &renderer)
                .unwrap_or_else(|| panic!("expected AppIcon frame at scale {scale}"));
            let frame_size = rendered.size(0);
            assert_eq!(
                (i32::from(frame_size.width), i32::from(frame_size.height)),
                (expected_phys, expected_phys),
                "expected exact {expected_phys}x{expected_phys} physical pixels at scale {scale}"
            );

            let bytes = rendered
                .as_bytes(0)
                .expect("expected BGRA pixel buffer for AppIcon");
            // Top-left corner of the frameless icon must remain transparent.
            let corner = &bytes[0..4];
            assert_eq!(
                corner[3], 0,
                "expected transparent corner pixel on frameless AppIcon, got BGRA={corner:?}"
            );

            // Spiral ribbon pixels must carry full-color blue gradients (B > G > R, alpha > 0),
            // rather than a monochrome mask.
            let has_blue_gradient_pixel =
                bytes.as_chunks::<4>().0.iter().any(|bgra| {
                    bgra[3] > 200 && bgra[0] > bgra[1] && bgra[1] > bgra[2] && bgra[2] > 0
                });
            assert!(
                has_blue_gradient_pixel,
                "expected full-color blue gradient pixels (B > G > R > 0) at scale {scale}"
            );

            let cached = icon
                .rasterize(scale, &renderer)
                .expect("expected cached AppIcon frame");
            assert!(
                Arc::ptr_eq(&rendered, &cached),
                "expected repeated rasterize at scale {scale} to reuse cached RenderImage"
            );
        }

        let dpr1 = icon.rasterize(1.0, &renderer).unwrap();
        let dpr2 = icon.rasterize(2.0, &renderer).unwrap();
        assert!(
            !Arc::ptr_eq(&dpr1, &dpr2),
            "expected distinct cached RenderImages for 1x and 2x DPI scales"
        );
    }

    #[test]
    fn scrollbar_thumb_hides_when_content_fits_and_tracks_top_mid_bottom_offsets() {
        assert_eq!(compute_scrollbar_thumb(600.0, 0.0, 0.0, 4.0), None);
        assert_eq!(compute_scrollbar_thumb(600.0, 0.3, 0.0, 4.0), None);

        // Viewport 600px, max_scroll 600px -> total content 1200px, track = 592px -> thumb = 296px, travel = 296px.
        let top = compute_scrollbar_thumb(600.0, 600.0, 0.0, 4.0)
            .expect("expected thumb when content overflows");
        assert!((top.thumb_height_px - 296.0).abs() < 0.01);
        assert!((top.travel_px - 296.0).abs() < 0.01);
        assert!((top.thumb_top_offset_px - 4.0).abs() < 0.01);

        let mid = compute_scrollbar_thumb(600.0, 600.0, -300.0, 4.0).unwrap();
        assert!((mid.thumb_top_offset_px - 152.0).abs() < 0.01);

        let bot = compute_scrollbar_thumb(600.0, 600.0, -600.0, 4.0).unwrap();
        assert!((bot.thumb_top_offset_px - 300.0).abs() < 0.01);
    }
}
