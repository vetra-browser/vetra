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
    RenderOnce, ScrollDelta, ScrollEvent, ScrollHandle, ShapedLine, SharedString, Size,
    SpringState, Style, SvgRenderer, SvgSize, Task, TextAlign, TextLayout, TextRun,
    TransformationMatrix, Window, anchored, bounds, canvas, deferred, div, fill, img,
    linear_color_stop, linear_gradient, point, prelude::*, px, relative, rgba, size,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use vetra_core::StyleSheet;
use vetra_core::style::Background;

use crate::motion::{
    AutoHeightSpringState, CollapseMotionState, InteractiveMotion, MotionFrame,
    POPUP_ENTER_DURATION, SPRING_SETTLE_EPSILON, apply_press_tint, caret_blink_alpha,
    effects_fast_spring, effects_standard_spring, lerp_hsla, lerp_optional_hsla,
    m3_emphasized_decelerate, spatial_fast_spring, spring_for_duration_ms,
};
use crate::style_bridge::to_hsla;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SliderChangeEvent {
    pub value: u16,
    pub is_dragging: bool,
}

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type DismissHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type KeyDownHandler = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;
pub type SliderChangeHandler = Rc<dyn Fn(&SliderChangeEvent, &mut Window, &mut App)>;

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
    Search,
    Globe,
    Settings,
    Info,
    History,
    Trash2,
    LoaderCircle,
    Check,
    Minus,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    ScrollbarCaretUp,
    ScrollbarCaretDown,
    FileText,
    SlidersHorizontal,
    PanelTop,
    Keyboard,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,
    Spacer,
}

impl IconGlyph {
    pub const ALL: &[Self] = &[
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::RotateCw,
        Self::Plus,
        Self::Close,
        Self::Menu,
        Self::Search,
        Self::Globe,
        Self::Settings,
        Self::Info,
        Self::History,
        Self::Trash2,
        Self::LoaderCircle,
        Self::Check,
        Self::Minus,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::ChevronDown,
        Self::ChevronUp,
        Self::ScrollbarCaretUp,
        Self::ScrollbarCaretDown,
        Self::FileText,
        Self::SlidersHorizontal,
        Self::PanelTop,
        Self::Keyboard,
        Self::WindowMinimize,
        Self::WindowMaximize,
        Self::WindowRestore,
        Self::WindowClose,
        Self::Spacer,
    ];

    pub const fn cache_key(self) -> &'static str {
        match self {
            Self::ArrowLeft => "vetra://icons/arrow-left.svg",
            Self::ArrowRight => "vetra://icons/arrow-right.svg",
            Self::RotateCw => "vetra://icons/rotate-cw.svg",
            Self::Plus => "vetra://icons/plus.svg",
            Self::Close => "vetra://icons/close.svg",
            Self::Menu => "vetra://icons/menu.svg",
            Self::Search => "vetra://icons/search.svg",
            Self::Globe => "vetra://icons/globe.svg",
            Self::Settings => "vetra://icons/settings.svg",
            Self::Info => "vetra://icons/info.svg",
            Self::History => "vetra://icons/history.svg",
            Self::Trash2 => "vetra://icons/trash-2.svg",
            Self::LoaderCircle => "vetra://icons/loader-circle.svg",
            Self::Check => "vetra://icons/check.svg",
            Self::Minus => "vetra://icons/minus.svg",
            Self::ChevronLeft => "vetra://icons/chevron-left.svg",
            Self::ChevronRight => "vetra://icons/chevron-right.svg",
            Self::ChevronDown => "vetra://icons/chevron-down.svg",
            Self::ChevronUp => "vetra://icons/chevron-up.svg",
            Self::ScrollbarCaretUp => "vetra://icons/scrollbar-caret-up.svg",
            Self::ScrollbarCaretDown => "vetra://icons/scrollbar-caret-down.svg",
            Self::FileText => "vetra://icons/file-text.svg",
            Self::SlidersHorizontal => "vetra://icons/sliders-horizontal.svg",
            Self::PanelTop => "vetra://icons/panel-top.svg",
            Self::Keyboard => "vetra://icons/keyboard.svg",
            Self::WindowMinimize => "vetra://icons/window-minimize.svg",
            Self::WindowMaximize => "vetra://icons/window-maximize.svg",
            Self::WindowRestore => "vetra://icons/window-restore.svg",
            Self::WindowClose => "vetra://icons/window-close.svg",
            Self::Spacer => "vetra://icons/spacer.svg",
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
            Self::Search => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"##,
            Self::Globe => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M2 12h20"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>"##,
            Self::Settings => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"##,
            Self::Info => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"##,
            Self::History => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/></svg>"##,
            Self::Trash2 => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>"##,
            Self::LoaderCircle => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9" stroke-opacity="0.24"/><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>"##,
            Self::Check => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"##,
            Self::Minus => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/></svg>"##,
            Self::ChevronLeft => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>"##,
            Self::ChevronRight => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"##,
            Self::ChevronDown => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"##,
            Self::ChevronUp => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"##,
            Self::ScrollbarCaretUp => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#000000"><path d="M9.77 4.19A2.75 2.75 0 0 1 14.23 4.19L23.48 16.97A2.75 2.75 0 0 1 21.25 21.33L2.75 21.33A2.75 2.75 0 0 1 0.52 16.97Z"/></svg>"##,
            Self::ScrollbarCaretDown => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#000000"><path d="M14.23 19.81A2.75 2.75 0 0 1 9.77 19.81L0.52 7.03A2.75 2.75 0 0 1 2.75 2.67L21.25 2.67A2.75 2.75 0 0 1 23.48 7.03Z"/></svg>"##,
            Self::FileText => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>"##,
            Self::SlidersHorizontal => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/></svg>"##,
            Self::PanelTop => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/></svg>"##,
            Self::Keyboard => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="16" x="2" y="4" rx="2"/><path d="M6 8h.01"/><path d="M10 8h.01"/><path d="M14 8h.01"/><path d="M18 8h.01"/><path d="M8 12h.01"/><path d="M12 12h.01"/><path d="M16 12h.01"/><path d="M7 16h10"/></svg>"##,
            Self::WindowMinimize => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.25" stroke-linecap="square"><path d="M3.5 8.5h9"/></svg>"##,
            Self::WindowMaximize => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.2" stroke-linejoin="miter"><rect x="3.5" y="3.5" width="9" height="9"/></svg>"##,
            Self::WindowRestore => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.2" stroke-linejoin="miter"><rect x="3.5" y="5.5" width="7" height="7"/><path d="M5.5 5.5v-2h7v7h-2"/></svg>"##,
            Self::WindowClose => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.25" stroke-linecap="square"><path d="M3.75 3.75l8.5 8.5"/><path d="M12.25 3.75l-8.5 8.5"/></svg>"##,
            Self::Spacer => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M22 17v1c0 .5-.5 1-1 1H3c-.5 0-1-.5-1-1v-1"/><path d="M8 12h8" stroke-dasharray="2 3"/></svg>"##,
        }
    }
}

#[derive(IntoElement)]
pub struct VectorIcon {
    glyph: IconGlyph,
    size_px: f32,
    color: Option<Hsla>,
    rotation_rad: f32,
    scale: f32,
    opacity: f32,
}

impl VectorIcon {
    pub fn new(glyph: IconGlyph) -> Self {
        Self {
            glyph,
            size_px: 16.0,
            color: None,
            rotation_rad: 0.0,
            scale: 1.0,
            opacity: 1.0,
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

    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl RenderOnce for VectorIcon {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let glyph = self.glyph;
        let explicit_color = self.color;
        let rotation_rad = self.rotation_rad;
        let scale = self.scale;
        let opacity = self.opacity.clamp(0.0, 1.0);

        div()
            .w(px(self.size_px))
            .h(px(self.size_px))
            .flex_shrink_0()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        if opacity <= f32::EPSILON || scale <= f32::EPSILON {
                            return;
                        }
                        let mut color = explicit_color.unwrap_or_else(|| window.text_style().color);
                        color.a *= opacity;
                        let transformation = icon_transform_matrix(
                            bounds.center(),
                            window.scale_factor(),
                            rotation_rad,
                            scale,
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

/// Builds a physical-pixel 2D rotation + uniform scale matrix around `center` for `Window::paint_svg`.
pub fn icon_transform_matrix(
    center: Point<Pixels>,
    scale_factor: f32,
    angle_rad: f32,
    scale: f32,
) -> TransformationMatrix {
    if angle_rad.abs() <= f32::EPSILON && (scale - 1.0).abs() <= f32::EPSILON {
        return TransformationMatrix::unit();
    }
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let rs = scale * cos_a;
    let ss = scale * sin_a;
    let cx_phys = f32::from(center.x) * scale_factor;
    let cy_phys = f32::from(center.y) * scale_factor;
    TransformationMatrix {
        rotation_scale: [[rs, -ss], [ss, rs]],
        translation: [
            cx_phys * (1.0 - rs) + cy_phys * ss,
            cy_phys * (1.0 - rs) - cx_phys * ss,
        ],
    }
}

/// Builds a physical-pixel 2D rotation matrix around `center` for `Window::paint_svg`.
pub fn icon_rotation_matrix(
    center: Point<Pixels>,
    scale_factor: f32,
    angle_rad: f32,
) -> TransformationMatrix {
    icon_transform_matrix(center, scale_factor, angle_rad, 1.0)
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
    Lg,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonSizeMetrics {
    pub px_val: f32,
    pub py_val: f32,
    pub fixed_height_px: Option<f32>,
    pub text_px: f32,
    pub line_height_px: f32,
    pub icon_px: f32,
    pub gap_px: f32,
    pub radius_px: f32,
}

pub const fn button_size_metrics(size: ButtonSize) -> ButtonSizeMetrics {
    match size {
        ButtonSize::Sm => ButtonSizeMetrics {
            px_val: 10.0,
            py_val: 4.0,
            fixed_height_px: None,
            text_px: 12.0,
            line_height_px: 17.0,
            icon_px: 12.0,
            gap_px: 6.0,
            radius_px: 5.0,
        },
        ButtonSize::Md => ButtonSizeMetrics {
            px_val: 14.0,
            py_val: 6.0,
            fixed_height_px: None,
            text_px: 13.0,
            line_height_px: 18.0,
            icon_px: 13.0,
            gap_px: 6.0,
            radius_px: 6.0,
        },
        ButtonSize::Lg => ButtonSizeMetrics {
            px_val: 13.0,
            py_val: 0.0,
            fixed_height_px: Some(SELECT_TRIGGER_HEIGHT_PX),
            text_px: 14.0,
            line_height_px: 20.0,
            icon_px: 15.0,
            gap_px: 7.0,
            radius_px: 7.0,
        },
    }
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<IconGlyph>,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    focused: bool,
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
            focused: false,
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

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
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
        let m = button_size_metrics(self.size);
        let radius_px = m.radius_px;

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
        let focused = self.focused && !disabled;
        let focus_ring_color = lerp_hsla(p.accent_border, p.text_strong, 0.45);
        let on_click = self.on_click;

        let inner = InteractiveMotion::new(id.clone(), move |frame| {
            let cur_fg = lerp_hsla(fg, hover_fg, frame.hover);
            let cur_bg = lerp_optional_hsla(bg, Some(hover_bg), frame.hover)
                .map(|c| apply_press_tint(c, frame.press));
            let cur_border = lerp_optional_hsla(border, hover_border, frame.hover);

            let mut el = div()
                .id(id)
                .px(px(m.px_val))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(m.gap_px))
                .rounded(px(radius_px))
                .text_size(px(m.text_px))
                .line_height(px(m.line_height_px))
                .text_color(cur_fg);
            el = match m.fixed_height_px {
                Some(h_px) => el.h(px(h_px)),
                None => el.py(px(m.py_val)),
            };

            if let Some(bg_color) = cur_bg {
                el = el.bg(bg_color);
            }
            if let Some(border_color) = cur_border {
                el = el.border_1().border_color(border_color);
            }

            if let Some(glyph) = icon {
                el = el.child(VectorIcon::new(glyph).size(m.icon_px));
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
        .disabled(disabled);

        if focused {
            div()
                .relative()
                .flex_shrink_0()
                .child(
                    div()
                        .absolute()
                        .top(px(-3.0))
                        .left(px(-3.0))
                        .right(px(-3.0))
                        .bottom(px(-3.0))
                        .rounded(px(radius_px + 3.0))
                        .border_1()
                        .border_color(focus_ring_color),
                )
                .child(inner)
                .into_any_element()
        } else {
            inner.into_any_element()
        }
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
                .cursor_default()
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
    indeterminate: bool,
    disabled: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            indeterminate: false,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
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

impl RenderOnce for Checkbox {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let checked = self.checked;
        let indeterminate = self.indeterminate && !checked;
        let active = checked || indeterminate;
        let disabled = self.disabled;
        let on_click = self.on_click;
        let glyph = if indeterminate {
            IconGlyph::Minus
        } else {
            IconGlyph::Check
        };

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
                    VectorIcon::new(glyph)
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
        .active(active)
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
            let menu_scroll_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), SharedString::from("menu-scroll"));
            let menu_scrollbar_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                SharedString::from("menu-scrollbar"),
            );
            let menu_host_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                SharedString::from("menu-scroll-host"),
            );
            let menu_anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), SharedString::from("menu-enter"));
            let max_h = select_popup_height(SELECT_MAX_VISIBLE_ITEMS);
            let needs_scroll = self.options.len() > SELECT_MAX_VISIBLE_ITEMS;
            let overlay = system_prefers_overlay_scrollbars();

            let mut rows = Vec::with_capacity(self.options.len());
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

                rows.push(row.into_any_element());
            }

            let mut menu_panel = div()
                .id(menu_id)
                .occlude()
                .relative()
                .w(px(self.width_px))
                .max_h(px(max_h))
                .bg(p.popup_bg)
                .border_1()
                .border_color(p.popup_border)
                .rounded(px(8.0))
                .overflow_hidden();

            if let Some(on_dismiss) = self.on_dismiss {
                menu_panel = menu_panel.on_mouse_down_out(move |event, window, cx| {
                    cx.stop_propagation();
                    on_dismiss(event, window, cx);
                });
            }

            menu_panel = if needs_scroll {
                menu_panel.h(px(max_h)).child(SelectMenuScrollHost {
                    id: menu_host_id,
                    scroll_id: menu_scroll_id,
                    scrollbar_id: menu_scrollbar_id,
                    palette: p,
                    overlay,
                    rows: Some(rows),
                })
            } else {
                menu_panel
                    .p(px(MENU_POPUP_PADDING_PX))
                    .flex()
                    .flex_col()
                    .children(rows)
            };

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

const MENU_ITEM_LEADING_SLOT_PX: f32 = 14.0;

#[derive(Clone)]
pub enum MenuItemLeading {
    Icon(IconGlyph),
    Image(Arc<RenderImage>),
    Check(bool),
}

#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    hint: Option<SharedString>,
    leading: Option<MenuItemLeading>,
    reserve_leading_slot: bool,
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
            leading: None,
            reserve_leading_slot: false,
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
        self.leading = Some(MenuItemLeading::Icon(icon));
        self
    }

    pub fn image(mut self, image: Arc<RenderImage>) -> Self {
        self.leading = Some(MenuItemLeading::Image(image));
        self
    }

    /// Marks this item as a checkable toggle item so the containing `PopupShell`
    /// automatically aligns all items in the menu with a shared leading gutter.
    pub fn checked(mut self, checked: bool) -> Self {
        self.leading = Some(MenuItemLeading::Check(checked));
        self
    }

    pub fn has_leading_slot(&self) -> bool {
        self.leading.is_some()
    }

    pub fn reserve_leading_slot(mut self, reserve: bool) -> Self {
        self.reserve_leading_slot = reserve;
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
        let leading = self.leading;
        let reserve_leading_slot = self.reserve_leading_slot;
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

            if leading.is_some() || reserve_leading_slot {
                let mut slot = div()
                    .w(px(MENU_ITEM_LEADING_SLOT_PX))
                    .h(px(MENU_ITEM_LEADING_SLOT_PX))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center();
                match leading.clone() {
                    Some(MenuItemLeading::Icon(glyph)) => {
                        slot = slot.child(VectorIcon::new(glyph).size(13.0));
                    }
                    Some(MenuItemLeading::Image(image)) => {
                        slot = slot.child(
                            img(image)
                                .w(px(MENU_ITEM_LEADING_SLOT_PX))
                                .h(px(MENU_ITEM_LEADING_SLOT_PX))
                                .rounded(px(2.0)),
                        );
                    }
                    Some(MenuItemLeading::Check(true)) => {
                        slot = slot.child(VectorIcon::new(IconGlyph::Check).size(13.0));
                    }
                    Some(MenuItemLeading::Check(false)) | None => {}
                }
                row = row.child(slot);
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
enum PopupShellEntry {
    Item(MenuItem),
    Divider,
    Custom(AnyElement),
}

/// Returns true when any `MenuItem` in the slice has a leading slot (check, icon, or image),
/// so all sibling items can reserve the same gutter column for clean vertical label alignment.
pub fn menu_should_reserve_leading_slot(items: &[MenuItem]) -> bool {
    items.iter().any(MenuItem::has_leading_slot)
}

#[derive(IntoElement)]
pub struct PopupShell {
    focus_handle: FocusHandle,
    close_on_escape: bool,
    palette: UiPalette,
    on_key_down: Option<KeyDownHandler>,
    entries: Vec<PopupShellEntry>,
}

impl PopupShell {
    pub fn new(focus_handle: FocusHandle) -> Self {
        Self {
            focus_handle,
            close_on_escape: true,
            palette: UiPalette::default(),
            on_key_down: None,
            entries: Vec::new(),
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

    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(PopupShellEntry::Item(item));
        self
    }

    pub fn divider(mut self) -> Self {
        self.entries.push(PopupShellEntry::Divider);
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.entries
            .push(PopupShellEntry::Custom(child.into_any_element()));
        self
    }
}

impl RenderOnce for PopupShell {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let close_on_escape = self.close_on_escape;
        let extra_handler = self.on_key_down;
        let reserve_leading = self.entries.iter().any(|entry| match entry {
            PopupShellEntry::Item(item) => item.has_leading_slot(),
            PopupShellEntry::Divider | PopupShellEntry::Custom(_) => false,
        });
        let children: Vec<AnyElement> = self
            .entries
            .into_iter()
            .map(|entry| match entry {
                PopupShellEntry::Item(item) => item
                    .reserve_leading_slot(reserve_leading)
                    .into_any_element(),
                PopupShellEntry::Divider => Divider::menu().palette(p).into_any_element(),
                PopupShellEntry::Custom(el) => el,
            })
            .collect();

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .children(children)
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

/// Shared 1:1 `WindowKind::PopUp` container for modal dialogs, providing consistent rounded card
/// framing, typography, hover tracking, entrance/exit opacity driven by `ModalMotionState`, and
/// automatic keyboard lockout while the dialog is animating closed.
#[derive(IntoElement)]
pub struct DialogShell {
    id: ElementId,
    focus_handle: FocusHandle,
    title: SharedString,
    description: Option<SharedString>,
    title_size_px: f32,
    body_gap_px: f32,
    phase: f32,
    closing: bool,
    close_on_escape: bool,
    palette: UiPalette,
    on_key_down: Option<KeyDownHandler>,
    body: Vec<AnyElement>,
    footer: Vec<AnyElement>,
}

impl DialogShell {
    pub fn new(
        id: impl Into<ElementId>,
        focus_handle: FocusHandle,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            focus_handle,
            title: title.into(),
            description: None,
            title_size_px: 16.0,
            body_gap_px: 8.0,
            phase: 1.0,
            closing: false,
            close_on_escape: false,
            palette: UiPalette::default(),
            on_key_down: None,
            body: Vec::new(),
            footer: Vec::new(),
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn subtitle(self, subtitle: impl Into<SharedString>) -> Self {
        self.description(subtitle)
    }

    pub fn title_size(mut self, title_size_px: f32) -> Self {
        self.title_size_px = title_size_px;
        self
    }

    pub fn body_gap(mut self, body_gap_px: f32) -> Self {
        self.body_gap_px = body_gap_px;
        self
    }

    pub fn phase(mut self, phase: f32) -> Self {
        self.phase = phase.clamp(0.0, 1.0);
        self
    }

    pub fn closing(mut self, closing: bool) -> Self {
        self.closing = closing;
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
        let closing = self.closing;
        let close_on_escape = self.close_on_escape;
        let extra_handler = self.on_key_down;

        let mut content_col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(self.body_gap_px))
            .child(
                div()
                    .text_size(px(self.title_size_px))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text_strong)
                    .child(UiLabel::new(self.title)),
            );

        if let Some(description) = self.description {
            content_col = content_col.child(
                div()
                    .text_size(px(13.5))
                    .text_color(p.text_muted)
                    .child(UiLabel::new(description)),
            );
        }

        if !self.body.is_empty() {
            content_col = content_col.children(self.body);
        }

        let mut root = div()
            .id(self.id)
            .track_focus(&self.focus_handle)
            .size_full()
            .rounded(px(8.0))
            .border_1()
            .border_color(lerp_hsla(p.popup_border, p.text_strong, 0.28))
            .bg(lerp_hsla(p.popup_bg, p.text_strong, 0.04))
            .p(px(18.0))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(12.0))
            .text_color(p.text_primary)
            .opacity(self.phase)
            .on_key_down(move |event, window, cx| {
                if closing {
                    cx.stop_propagation();
                    return;
                }
                if close_on_escape && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.remove_window();
                    return;
                }
                if let Some(ref handler) = extra_handler {
                    handler(event, window, cx);
                }
            })
            .child(content_col);

        if !self.footer.is_empty() {
            root = root.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(10.0))
                    .children(self.footer),
            );
        }

        root
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarThumbMetrics {
    pub thumb_top_offset_px: f32,
    pub thumb_height_px: f32,
    pub travel_px: f32,
}

pub const FLUENT_SCROLLBAR_THICKNESS_PX: f32 = 15.0;
pub const FLUENT_SCROLLBAR_BUTTON_LENGTH_PX: f32 = 18.0;
pub const FLUENT_SCROLLBAR_OVERLAY_INSET_PX: f32 = 1.0;
pub const FLUENT_SCROLLBAR_THUMB_WIDTH_EXPANDED_PX: f32 = 9.0;
pub const FLUENT_SCROLLBAR_THUMB_WIDTH_PRESSED_PX: f32 = 10.0;
pub const FLUENT_SCROLLBAR_THUMB_WIDTH_MINIMAL_PX: f32 = 4.0;
pub const FLUENT_SCROLLBAR_MIN_THUMB_HEIGHT_PX: f32 = 18.0;
pub const FLUENT_SCROLLBAR_ARROW_SIZE_PX: f32 = 9.0;
pub const FLUENT_SCROLLBAR_ARROW_PRESSED_SIZE_PX: f32 = 8.0;
pub const FLUENT_SCROLLBAR_ARROW_STEP_PX: f32 = 40.0;
pub const FLUENT_SCROLLBAR_PAGE_STEP_RATIO: f32 = 0.875;
pub const WHEEL_PIXELS_PER_LINE_PX: f32 = 100.0 / 3.0;

const FLUENT_SCROLLBAR_FADE_DELAY: Duration = Duration::from_millis(750);
const FLUENT_SCROLLBAR_HOLD_INITIAL_DELAY: Duration = Duration::from_millis(300);
const FLUENT_SCROLLBAR_HOLD_REPEAT_INTERVAL: Duration = Duration::from_millis(55);
const SMOOTH_SCROLL_SETTLE_PX: f32 = 0.35;
const SMOOTH_SCROLL_SETTLE_VEL: f32 = 4.0;

pub type SmoothScrollHandle = Rc<RefCell<SmoothScrollState>>;

pub fn new_smooth_scroll_handle() -> SmoothScrollHandle {
    Rc::new(RefCell::new(SmoothScrollState::default()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollbarPart {
    UpButton,
    DownButton,
    Thumb,
    TrackAbove,
    TrackBelow,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluentScrollbarLayout {
    pub strip_width_px: f32,
    pub capsule_inset_px: f32,
    pub capsule_width_px: f32,
    pub button_height_px: f32,
    pub track_top_px: f32,
    pub track_height_px: f32,
    pub thumb_top_px: f32,
    pub thumb_height_px: f32,
    pub thumb_width_px: f32,
    pub thumb_right_offset_px: f32,
    pub travel_px: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluentScrollbarMotion {
    pub visibility: f32,
    pub expand: f32,
    pub thumb_hover: f32,
    pub thumb_press: f32,
    pub up_hover: f32,
    pub up_press: f32,
    pub down_hover: f32,
    pub down_press: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluentScrollbarVisuals {
    pub track_color: Hsla,
    pub track_has_border: bool,
    pub track_border_color: Hsla,
    pub thumb_color: Hsla,
    pub up_arrow_color: Hsla,
    pub down_arrow_color: Hsla,
    pub up_arrow_size_px: f32,
    pub down_arrow_size_px: f32,
}

pub fn resolve_fluent_scrollbar_visuals(
    palette: UiPalette,
    overlay: bool,
    motion: FluentScrollbarMotion,
) -> FluentScrollbarVisuals {
    let vis = if overlay {
        motion.visibility.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let expand = if overlay {
        motion.expand.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let cap_alpha = (vis * expand).clamp(0.0, 1.0);
    let track_base = lerp_hsla(palette.window_bg, palette.text_primary, 0.06);
    let track_color = if overlay {
        track_base.opacity(track_base.a * 0.94 * cap_alpha)
    } else {
        track_base
    };
    let track_border_color = palette.divider.opacity(0.45 * cap_alpha);

    // Match Chromium 158 `CompleteFluentScrollbarColorsDefinition` behavior while preserving
    // Vetra's themed `UiPalette`: arrows share the exact resting and active foreground colors
    // of the thumb, never dim at scroll top/bottom bounds, and have no button hover box.
    let resting_fg = lerp_hsla(
        palette.text_secondary.opacity(0.55),
        palette.text_secondary.opacity(0.78),
        expand,
    );
    let active_fg = palette.text_primary.opacity(0.88);

    let thumb_t = motion.thumb_hover.max(motion.thumb_press).clamp(0.0, 1.0);
    let thumb_base = lerp_hsla(resting_fg, active_fg, thumb_t);
    let thumb_color = thumb_base.opacity(thumb_base.a * vis);

    let up_press = motion.up_press.clamp(0.0, 1.0);
    let up_t = motion.up_hover.max(up_press).clamp(0.0, 1.0);
    let up_base = lerp_hsla(resting_fg, active_fg, up_t);
    let up_arrow_color = up_base.opacity(up_base.a * cap_alpha);

    let down_press = motion.down_press.clamp(0.0, 1.0);
    let down_t = motion.down_hover.max(down_press).clamp(0.0, 1.0);
    let down_base = lerp_hsla(resting_fg, active_fg, down_t);
    let down_arrow_color = down_base.opacity(down_base.a * cap_alpha);

    let arrow_delta = FLUENT_SCROLLBAR_ARROW_PRESSED_SIZE_PX - FLUENT_SCROLLBAR_ARROW_SIZE_PX;
    let up_arrow_size_px = FLUENT_SCROLLBAR_ARROW_SIZE_PX + arrow_delta * up_press;
    let down_arrow_size_px = FLUENT_SCROLLBAR_ARROW_SIZE_PX + arrow_delta * down_press;

    FluentScrollbarVisuals {
        track_color,
        track_has_border: overlay,
        track_border_color,
        thumb_color,
        up_arrow_color,
        down_arrow_color,
        up_arrow_size_px,
        down_arrow_size_px,
    }
}

pub fn parse_overlay_scrollbar_override(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

/// Returns whether scrollable GPUI views should use floating overlay scrollbars.
/// Defaults to `false` (permanent Vivaldi/Chromium-matched Fluent scrollbar) unless explicitly
/// overridden in tests via `VETRA_TEST_OVERLAY_SCROLLBARS=1`.
pub fn system_prefers_overlay_scrollbars() -> bool {
    std::env::var("VETRA_TEST_OVERLAY_SCROLLBARS")
        .ok()
        .and_then(|raw| parse_overlay_scrollbar_override(&raw))
        .unwrap_or(false)
}

pub fn compute_fluent_scrollbar_layout(
    viewport_height_px: f32,
    max_scroll_px: f32,
    current_scroll_offset_y_px: f32,
    overlay: bool,
    expand: f32,
    thumb_pressed: bool,
) -> Option<FluentScrollbarLayout> {
    compute_fluent_scrollbar_layout_with_press(
        viewport_height_px,
        max_scroll_px,
        current_scroll_offset_y_px,
        overlay,
        expand,
        if thumb_pressed { 1.0 } else { 0.0 },
    )
}

pub fn compute_fluent_scrollbar_layout_with_press(
    viewport_height_px: f32,
    max_scroll_px: f32,
    current_scroll_offset_y_px: f32,
    overlay: bool,
    expand: f32,
    thumb_press: f32,
) -> Option<FluentScrollbarLayout> {
    if max_scroll_px <= 0.5 || viewport_height_px <= 16.0 {
        return None;
    }
    let expand_t = if overlay { expand.clamp(0.0, 1.0) } else { 1.0 };
    let press_t = thumb_press.clamp(0.0, 1.0);
    let button_height_px = if viewport_height_px >= 72.0 {
        FLUENT_SCROLLBAR_BUTTON_LENGTH_PX
    } else {
        0.0
    };
    let track_top_px = if button_height_px > 0.0 {
        button_height_px
    } else {
        3.0
    };
    let track_height_px = (viewport_height_px - track_top_px * 2.0).max(1.0);
    let content_h = viewport_height_px + max_scroll_px;
    let min_thumb_h = FLUENT_SCROLLBAR_MIN_THUMB_HEIGHT_PX.min(track_height_px);
    let thumb_height_px =
        ((viewport_height_px / content_h) * track_height_px).clamp(min_thumb_h, track_height_px);
    let travel_px = (track_height_px - thumb_height_px).max(0.0);
    let progress = (-current_scroll_offset_y_px / max_scroll_px).clamp(0.0, 1.0);
    let thumb_top_px = track_top_px + travel_px * progress;

    let capsule_inset_px = if overlay {
        FLUENT_SCROLLBAR_OVERLAY_INSET_PX
    } else {
        0.0
    };
    let capsule_width_px = FLUENT_SCROLLBAR_THICKNESS_PX - 2.0 * capsule_inset_px;
    let expanded_thumb_w = FLUENT_SCROLLBAR_THUMB_WIDTH_EXPANDED_PX
        + (FLUENT_SCROLLBAR_THUMB_WIDTH_PRESSED_PX - FLUENT_SCROLLBAR_THUMB_WIDTH_EXPANDED_PX)
            * press_t;
    let expanded_right_off = (FLUENT_SCROLLBAR_THICKNESS_PX - expanded_thumb_w) * 0.5;
    let (thumb_width_px, thumb_right_offset_px) = if overlay {
        let minimal_w = FLUENT_SCROLLBAR_THUMB_WIDTH_MINIMAL_PX;
        let minimal_right_off = 2.0;
        (
            minimal_w + (expanded_thumb_w - minimal_w) * expand_t,
            minimal_right_off + (expanded_right_off - minimal_right_off) * expand_t,
        )
    } else {
        (expanded_thumb_w, expanded_right_off)
    };

    Some(FluentScrollbarLayout {
        strip_width_px: FLUENT_SCROLLBAR_THICKNESS_PX,
        capsule_inset_px,
        capsule_width_px,
        button_height_px,
        track_top_px,
        track_height_px,
        thumb_top_px,
        thumb_height_px,
        thumb_width_px,
        thumb_right_offset_px,
        travel_px,
    })
}

pub fn hit_test_fluent_scrollbar(local_y: f32, layout: &FluentScrollbarLayout) -> ScrollbarPart {
    if layout.button_height_px > 0.0 {
        if local_y < layout.button_height_px {
            return ScrollbarPart::UpButton;
        }
        let bottom_btn_top = layout.track_top_px + layout.track_height_px;
        if local_y >= bottom_btn_top {
            return ScrollbarPart::DownButton;
        }
    }
    if local_y < layout.thumb_top_px {
        ScrollbarPart::TrackAbove
    } else if local_y <= layout.thumb_top_px + layout.thumb_height_px {
        ScrollbarPart::Thumb
    } else {
        ScrollbarPart::TrackBelow
    }
}

pub fn step_scroll_for_scrollbar_part(
    part: ScrollbarPart,
    current_scroll_top_px: f32,
    max_scroll_px: f32,
    viewport_height_px: f32,
    click_local_y: Option<f32>,
    layout: &FluentScrollbarLayout,
    shift_jump: bool,
) -> Option<f32> {
    if max_scroll_px <= 0.5 {
        return None;
    }
    let cur = current_scroll_top_px.clamp(0.0, max_scroll_px);
    let page_step =
        (viewport_height_px * FLUENT_SCROLLBAR_PAGE_STEP_RATIO).max(FLUENT_SCROLLBAR_ARROW_STEP_PX);

    let next = match part {
        ScrollbarPart::Thumb => return None,
        ScrollbarPart::UpButton => (cur - FLUENT_SCROLLBAR_ARROW_STEP_PX).max(0.0),
        ScrollbarPart::DownButton => (cur + FLUENT_SCROLLBAR_ARROW_STEP_PX).min(max_scroll_px),
        ScrollbarPart::TrackAbove | ScrollbarPart::TrackBelow if shift_jump => {
            let click_y = click_local_y?;
            if layout.travel_px <= 0.0 {
                return None;
            }
            let target_thumb_top = click_y - layout.track_top_px - layout.thumb_height_px * 0.5;
            let ratio = (target_thumb_top / layout.travel_px).clamp(0.0, 1.0);
            ratio * max_scroll_px
        }
        ScrollbarPart::TrackAbove => {
            if let Some(click_y) = click_local_y
                && click_y >= layout.thumb_top_px
            {
                return None;
            }
            (cur - page_step).max(0.0)
        }
        ScrollbarPart::TrackBelow => {
            if let Some(click_y) = click_local_y
                && click_y <= layout.thumb_top_px + layout.thumb_height_px
            {
                return None;
            }
            (cur + page_step).min(max_scroll_px)
        }
    };

    ((next - cur).abs() > 0.1).then_some(next)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SmoothScrollState {
    pub current_top_px: f32,
    pub target_top_px: f32,
    pub velocity: f32,
    pub active: bool,
}

impl SmoothScrollState {
    pub fn sync_direct(&mut self, top_px: f32) {
        self.current_top_px = top_px;
        self.target_top_px = top_px;
        self.velocity = 0.0;
        self.active = false;
    }

    pub fn apply_wheel_lines(
        &mut self,
        lines_y: f32,
        actual_top_px: f32,
        max_scroll_px: f32,
        reduce_motion: bool,
    ) -> f32 {
        let max_s = max_scroll_px.max(0.0);
        let base = if self.active {
            self.target_top_px
        } else {
            self.current_top_px = actual_top_px.clamp(0.0, max_s);
            self.current_top_px
        };
        let delta_top = -lines_y * WHEEL_PIXELS_PER_LINE_PX;
        let next_target = (base + delta_top).clamp(0.0, max_s);
        self.animate_to_target(next_target, actual_top_px, max_s, reduce_motion)
    }

    pub fn apply_precise_pixels(
        &mut self,
        pixels_y: f32,
        actual_top_px: f32,
        max_scroll_px: f32,
    ) -> f32 {
        let max_s = max_scroll_px.max(0.0);
        let next = (actual_top_px - pixels_y).clamp(0.0, max_s);
        self.sync_direct(next);
        next
    }

    pub fn animate_to_target(
        &mut self,
        next_target_top_px: f32,
        actual_top_px: f32,
        max_scroll_px: f32,
        reduce_motion: bool,
    ) -> f32 {
        let max_s = max_scroll_px.max(0.0);
        let clamped_target = next_target_top_px.clamp(0.0, max_s);
        if !self.active {
            self.current_top_px = actual_top_px.clamp(0.0, max_s);
            self.velocity = 0.0;
        }
        self.target_top_px = clamped_target;
        if reduce_motion
            || (self.target_top_px - self.current_top_px).abs() <= SMOOTH_SCROLL_SETTLE_PX
        {
            self.sync_direct(clamped_target);
        } else {
            self.active = true;
        }
        self.target_top_px
    }

    pub fn step(&mut self, dt_secs: f32, max_scroll_px: f32, reduce_motion: bool) -> (f32, bool) {
        let max_s = max_scroll_px.max(0.0);
        self.target_top_px = self.target_top_px.clamp(0.0, max_s);
        self.current_top_px = self.current_top_px.clamp(0.0, max_s);

        if !self.active || reduce_motion {
            let final_top = self.target_top_px;
            self.sync_direct(final_top);
            return (final_top, false);
        }

        let dt = dt_secs.clamp(0.0, 0.1);
        if dt > 0.0 {
            let prev_diff = self.target_top_px - self.current_top_px;
            let stepped = effects_standard_spring().step(
                SpringState {
                    position: self.current_top_px,
                    velocity: self.velocity,
                },
                self.target_top_px,
                dt,
            );
            let next_pos = stepped.position.clamp(0.0, max_s);
            let next_diff = self.target_top_px - next_pos;
            if prev_diff * next_diff < 0.0 {
                self.sync_direct(self.target_top_px);
                return (self.target_top_px, false);
            }
            self.current_top_px = next_pos;
            self.velocity = if next_pos <= 0.0 || next_pos >= max_s {
                0.0
            } else {
                stepped.velocity
            };
        }

        if (self.target_top_px - self.current_top_px).abs() <= SMOOTH_SCROLL_SETTLE_PX
            && self.velocity.abs() <= SMOOTH_SCROLL_SETTLE_VEL
        {
            let settled_top = self.target_top_px;
            self.sync_direct(settled_top);
            (settled_top, false)
        } else {
            (self.current_top_px, true)
        }
    }
}

pub fn keyboard_scroll_target_top(
    key_canonical: &str,
    shift: bool,
    base_top_px: f32,
    viewport_height_px: f32,
    max_scroll_px: f32,
) -> Option<f32> {
    if max_scroll_px <= 0.5 {
        return None;
    }
    let max_s = max_scroll_px.max(0.0);
    let cur = base_top_px.clamp(0.0, max_s);
    let page_step =
        (viewport_height_px * FLUENT_SCROLLBAR_PAGE_STEP_RATIO).max(FLUENT_SCROLLBAR_ARROW_STEP_PX);

    let next = match (key_canonical, shift) {
        ("down", false) => (cur + FLUENT_SCROLLBAR_ARROW_STEP_PX).min(max_s),
        ("up", false) => (cur - FLUENT_SCROLLBAR_ARROW_STEP_PX).max(0.0),
        ("pagedown", false) | ("space", false) => (cur + page_step).min(max_s),
        ("pageup", false) | ("space", true) => (cur - page_step).max(0.0),
        ("home", false) => 0.0,
        ("end", false) => max_s,
        _ => return None,
    };
    Some(next)
}

struct SelectMenuScrollHost {
    id: ElementId,
    scroll_id: ElementId,
    scrollbar_id: ElementId,
    palette: UiPalette,
    overlay: bool,
    rows: Option<Vec<AnyElement>>,
}

impl Element for SelectMenuScrollHost {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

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
        let rows = self.rows.take().unwrap_or_default();
        let scroll_id = self.scroll_id.clone();
        let scrollbar_id = self.scrollbar_id.clone();
        let palette = self.palette;
        let overlay = self.overlay;
        window.with_element_state(
            global_id.expect("SelectMenuScrollHost has ElementId"),
            |state: Option<(ScrollHandle, SmoothScrollHandle)>, window| {
                let (scroll_handle, smooth_scroll) =
                    state.unwrap_or_else(|| (ScrollHandle::new(), new_smooth_scroll_handle()));
                let right_pad = if overlay {
                    MENU_POPUP_PADDING_PX
                } else {
                    MENU_POPUP_PADDING_PX + FLUENT_SCROLLBAR_THICKNESS_PX
                };
                let mut child = div()
                    .relative()
                    .size_full()
                    .child(
                        div()
                            .id(scroll_id)
                            .size_full()
                            .pt(px(MENU_POPUP_PADDING_PX))
                            .pb(px(MENU_POPUP_PADDING_PX))
                            .pl(px(MENU_POPUP_PADDING_PX))
                            .pr(px(right_pad))
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .track_scroll(&scroll_handle)
                            .children(rows),
                    )
                    .child(
                        VerticalScrollbar::new(scrollbar_id, scroll_handle.clone())
                            .smooth_scroll(smooth_scroll.clone())
                            .overlay(overlay)
                            .palette(palette),
                    )
                    .into_any_element();
                let layout_id = child.request_layout(window, cx);
                ((layout_id, child), (scroll_handle, smooth_scroll))
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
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

#[derive(Clone, Copy, Default)]
struct ScrollbarInteractionFlags {
    viewport_hovered: bool,
    strip_hovered: bool,
    hovered_part: Option<ScrollbarPart>,
    pressed_part: Option<ScrollbarPart>,
    drag_anchor: Option<(f32, f32)>,
    cursor_local_y: f32,
    reveal_requested: bool,
}

struct ScrollbarElementState {
    flags: Rc<Cell<ScrollbarInteractionFlags>>,
    smooth_scroll: SmoothScrollHandle,
    last_observed_top_px: Option<f32>,
    reveal_until: Option<Instant>,
    armed_fade_until: Rc<Cell<Option<Instant>>>,
    fade_timer_task: Rc<RefCell<Option<Task<()>>>>,
    repeat_timer_task: Rc<RefCell<Option<Task<()>>>>,
    visibility_spring: SpringState,
    expand_spring: SpringState,
    thumb_hover_spring: SpringState,
    thumb_press_spring: SpringState,
    up_hover_spring: SpringState,
    up_press_spring: SpringState,
    down_hover_spring: SpringState,
    down_press_spring: SpringState,
    was_animating: bool,
    updated_at: Instant,
}

struct VerticalScrollbarTrack {
    id: ElementId,
    scroll_handle: ScrollHandle,
    smooth_scroll: Option<SmoothScrollHandle>,
    palette: UiPalette,
    overlay: bool,
}

struct ScrollbarLayoutState {
    flags: Rc<Cell<ScrollbarInteractionFlags>>,
    smooth_scroll: SmoothScrollHandle,
    reveal_until: Option<Instant>,
    armed_fade_until: Rc<Cell<Option<Instant>>>,
    fade_timer_task: Rc<RefCell<Option<Task<()>>>>,
    repeat_timer_task: Rc<RefCell<Option<Task<()>>>>,
    visibility: f32,
    expand: f32,
    thumb_hover: f32,
    thumb_press: f32,
    up_hover: f32,
    up_press: f32,
    down_hover: f32,
    down_press: f32,
}

struct ScrollbarPrepaintState {
    viewport_hitbox: Option<Hitbox>,
    strip_hitbox: Option<Hitbox>,
    layout: Option<FluentScrollbarLayout>,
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
        let overlay = self.overlay;
        let external_smooth = self.smooth_scroll.clone();
        let scroll_handle = self.scroll_handle.clone();

        window.with_element_state(
            global_id.expect("VerticalScrollbarTrack has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state = state.unwrap_or_else(|| ScrollbarElementState {
                    flags: Rc::new(Cell::new(ScrollbarInteractionFlags::default())),
                    smooth_scroll: external_smooth
                        .clone()
                        .unwrap_or_else(new_smooth_scroll_handle),
                    last_observed_top_px: None,
                    reveal_until: None,
                    armed_fade_until: Rc::new(Cell::new(None)),
                    fade_timer_task: Rc::new(RefCell::new(None)),
                    repeat_timer_task: Rc::new(RefCell::new(None)),
                    visibility_spring: SpringState::default(),
                    expand_spring: SpringState::default(),
                    thumb_hover_spring: SpringState::default(),
                    thumb_press_spring: SpringState::default(),
                    up_hover_spring: SpringState::default(),
                    up_press_spring: SpringState::default(),
                    down_hover_spring: SpringState::default(),
                    down_press_spring: SpringState::default(),
                    was_animating: false,
                    updated_at: now,
                });
                if let Some(ext) = external_smooth {
                    state.smooth_scroll = ext;
                }

                // When waking from idle after a pause, use a single 120Hz frame step (~8.3ms)
                // rather than the clamped idle gap (100ms) so the very first frame of wheel,
                // keyboard, or hover motion starts smoothly without lurching ahead.
                let dt = if state.was_animating {
                    now.saturating_duration_since(state.updated_at)
                        .as_secs_f32()
                        .min(0.05)
                } else {
                    1.0 / 120.0
                };
                state.updated_at = now;

                let max_scroll_est = f32::from(scroll_handle.max_offset().y).max(0.0);
                let mut smooth_active = false;
                {
                    let mut smooth = state.smooth_scroll.borrow_mut();
                    if smooth.active {
                        let (next_top, still_active) =
                            smooth.step(dt, max_scroll_est, reduce_motion);
                        scroll_handle.set_offset(point(px(0.0), px(-next_top)));
                        smooth_active = still_active;
                    }
                }

                let cur_top = (-f32::from(scroll_handle.offset().y)).max(0.0);
                let mut flags = state.flags.get();
                match state.last_observed_top_px {
                    None => {
                        state.last_observed_top_px = Some(cur_top);
                    }
                    Some(prev) if (cur_top - prev).abs() > 0.25 => {
                        state.last_observed_top_px = Some(cur_top);
                        flags.reveal_requested = true;
                    }
                    _ => {}
                }

                if flags.reveal_requested {
                    flags.reveal_requested = false;
                    state.flags.set(flags);
                    if overlay {
                        state.reveal_until = Some(now + FLUENT_SCROLLBAR_FADE_DELAY);
                    }
                }

                let interacting = flags.strip_hovered
                    || flags.drag_anchor.is_some()
                    || flags.pressed_part.is_some();
                if overlay && interacting {
                    state.reveal_until = Some(now + FLUENT_SCROLLBAR_FADE_DELAY);
                }

                let (vis_target, expand_target) = if overlay {
                    let revealed = interacting
                        || smooth_active
                        || state.reveal_until.is_some_and(|until| now < until);
                    (
                        if revealed { 1.0 } else { 0.0 },
                        if interacting { 1.0 } else { 0.0 },
                    )
                } else {
                    state.reveal_until = None;
                    (1.0, 1.0)
                };

                let step_channel = |sp: &mut SpringState,
                                    target: f32,
                                    cfg: gpui::SpringConfig,
                                    snap: bool|
                 -> bool {
                    if snap {
                        *sp = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        return true;
                    }
                    if dt > 0.0 {
                        *sp = cfg.step(*sp, target, dt);
                    }
                    if cfg.is_settled(*sp, target, SPRING_SETTLE_EPSILON) {
                        *sp = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        true
                    } else {
                        false
                    }
                };

                let snap_overlay = reduce_motion || !overlay;
                let vis_settled = step_channel(
                    &mut state.visibility_spring,
                    vis_target,
                    effects_fast_spring(),
                    snap_overlay,
                );
                let expand_settled = step_channel(
                    &mut state.expand_spring,
                    expand_target,
                    spatial_fast_spring(),
                    snap_overlay,
                );

                let thumb_pressed =
                    flags.pressed_part == Some(ScrollbarPart::Thumb) || flags.drag_anchor.is_some();
                let thumb_hovered =
                    thumb_pressed || flags.hovered_part == Some(ScrollbarPart::Thumb);
                let up_pressed = flags.pressed_part == Some(ScrollbarPart::UpButton);
                let down_pressed = flags.pressed_part == Some(ScrollbarPart::DownButton);
                let up_hovered = up_pressed || flags.hovered_part == Some(ScrollbarPart::UpButton);
                let down_hovered =
                    down_pressed || flags.hovered_part == Some(ScrollbarPart::DownButton);

                let thumb_hover_settled = step_channel(
                    &mut state.thumb_hover_spring,
                    if thumb_hovered { 1.0 } else { 0.0 },
                    effects_fast_spring(),
                    reduce_motion,
                );
                let thumb_press_settled = step_channel(
                    &mut state.thumb_press_spring,
                    if thumb_pressed { 1.0 } else { 0.0 },
                    effects_fast_spring(),
                    reduce_motion,
                );
                let up_hover_settled = step_channel(
                    &mut state.up_hover_spring,
                    if up_hovered { 1.0 } else { 0.0 },
                    effects_fast_spring(),
                    reduce_motion,
                );
                let up_press_settled = step_channel(
                    &mut state.up_press_spring,
                    if up_pressed { 1.0 } else { 0.0 },
                    effects_fast_spring(),
                    reduce_motion,
                );
                let down_hover_settled = step_channel(
                    &mut state.down_hover_spring,
                    if down_hovered { 1.0 } else { 0.0 },
                    effects_fast_spring(),
                    reduce_motion,
                );
                let down_press_settled = step_channel(
                    &mut state.down_press_spring,
                    if down_pressed { 1.0 } else { 0.0 },
                    effects_fast_spring(),
                    reduce_motion,
                );

                let still_animating = !vis_settled
                    || !expand_settled
                    || !thumb_hover_settled
                    || !thumb_press_settled
                    || !up_hover_settled
                    || !up_press_settled
                    || !down_hover_settled
                    || !down_press_settled
                    || smooth_active;
                state.was_animating = still_animating;
                if still_animating {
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
                            smooth_scroll: state.smooth_scroll.clone(),
                            reveal_until: state.reveal_until,
                            armed_fade_until: state.armed_fade_until.clone(),
                            fade_timer_task: state.fade_timer_task.clone(),
                            repeat_timer_task: state.repeat_timer_task.clone(),
                            visibility: state.visibility_spring.position.clamp(0.0, 1.0),
                            expand: state.expand_spring.position.clamp(0.0, 1.0),
                            thumb_hover: state.thumb_hover_spring.position.clamp(0.0, 1.0),
                            thumb_press: state.thumb_press_spring.position.clamp(0.0, 1.0),
                            up_hover: state.up_hover_spring.position.clamp(0.0, 1.0),
                            up_press: state.up_press_spring.position.clamp(0.0, 1.0),
                            down_hover: state.down_hover_spring.position.clamp(0.0, 1.0),
                            down_press: state.down_press_spring.position.clamp(0.0, 1.0),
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
        layout_state: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let view_h = f32::from(bounds.size.height);
        let max_scroll_px = f32::from(self.scroll_handle.max_offset().y).max(0.0);
        let raw_offset_y = f32::from(self.scroll_handle.offset().y);
        let clamped_top = (-raw_offset_y).clamp(0.0, max_scroll_px);
        if (clamped_top + raw_offset_y).abs() > 0.25 {
            self.scroll_handle
                .set_offset(point(px(0.0), px(-clamped_top)));
        }

        let layout = compute_fluent_scrollbar_layout_with_press(
            view_h,
            max_scroll_px,
            -clamped_top,
            self.overlay,
            layout_state.expand,
            layout_state.thumb_press,
        );

        let (viewport_hitbox, strip_hitbox) = if let Some(ref l) = layout {
            let vp_hb = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            let strip_x =
                f32::from(bounds.origin.x) + f32::from(bounds.size.width) - l.strip_width_px;
            let strip_bounds = bounds_from_xywh(
                strip_x,
                f32::from(bounds.origin.y),
                l.strip_width_px,
                view_h,
            );
            let strip_behavior = if !self.overlay || layout_state.visibility > 0.05 {
                HitboxBehavior::BlockMouseExceptScroll
            } else {
                HitboxBehavior::Normal
            };
            let st_hb = window.insert_hitbox(strip_bounds, strip_behavior);
            (Some(vp_hb), Some(st_hb))
        } else {
            // Even when content currently fits, keep a harmless viewport hitbox unnecessary;
            // wheel events have nowhere to scroll (`max_scroll_px == 0`).
            (None, None)
        };

        ScrollbarPrepaintState {
            viewport_hitbox,
            strip_hitbox,
            layout,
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
        cx: &mut App,
    ) {
        let (Some(viewport_hitbox), Some(strip_hitbox), Some(layout)) = (
            prepaint.viewport_hitbox.clone(),
            prepaint.strip_hitbox.clone(),
            prepaint.layout,
        ) else {
            let mut cur = layout_state.flags.get();
            if cur.strip_hovered
                || cur.viewport_hovered
                || cur.drag_anchor.is_some()
                || cur.pressed_part.is_some()
            {
                cur = ScrollbarInteractionFlags::default();
                layout_state.flags.set(cur);
            }
            layout_state.armed_fade_until.set(None);
            *layout_state.fade_timer_task.borrow_mut() = None;
            *layout_state.repeat_timer_task.borrow_mut() = None;
            return;
        };

        let current_view = window.current_view();
        let now = Instant::now();
        let cur_flags = layout_state.flags.get();
        let interacting = cur_flags.strip_hovered
            || cur_flags.drag_anchor.is_some()
            || cur_flags.pressed_part.is_some();

        if self.overlay
            && !interacting
            && let Some(until) = layout_state.reveal_until
            && until > now
        {
            let needs_arm = layout_state
                .armed_fade_until
                .get()
                .is_none_or(|armed| until > armed + Duration::from_millis(20));
            if needs_arm {
                layout_state.armed_fade_until.set(Some(until));
                let armed_cell = layout_state.armed_fade_until.clone();
                let wait = until.saturating_duration_since(now) + Duration::from_millis(12);
                let timer = cx.background_executor().timer(wait);
                *layout_state.fade_timer_task.borrow_mut() = Some(cx.spawn(async move |cx| {
                    timer.await;
                    armed_cell.set(None);
                    cx.update(|app| app.notify(current_view));
                }));
            }
        } else if !self.overlay || interacting {
            layout_state.armed_fade_until.set(None);
            *layout_state.fade_timer_task.borrow_mut() = None;
        }

        let p = self.palette;
        let vis = if self.overlay {
            layout_state.visibility
        } else {
            1.0
        };
        let expand = if self.overlay {
            layout_state.expand
        } else {
            1.0
        };
        let origin_x = f32::from(bounds.origin.x);
        let origin_y = f32::from(bounds.origin.y);
        let view_w = f32::from(bounds.size.width);
        let view_h = f32::from(bounds.size.height);
        let right_x = origin_x + view_w;
        let max_scroll_px = prepaint.max_scroll_px;

        if vis > 0.004 {
            let visuals = resolve_fluent_scrollbar_visuals(
                p,
                self.overlay,
                FluentScrollbarMotion {
                    visibility: vis,
                    expand,
                    thumb_hover: layout_state.thumb_hover,
                    thumb_press: layout_state.thumb_press,
                    up_hover: layout_state.up_hover,
                    up_press: layout_state.up_press,
                    down_hover: layout_state.down_hover,
                    down_press: layout_state.down_press,
                },
            );
            let cap_alpha = vis * expand;
            if cap_alpha > 0.004 {
                let cap_x = right_x - layout.capsule_inset_px - layout.capsule_width_px;
                let cap_y = origin_y + layout.capsule_inset_px;
                let cap_h = (view_h - 2.0 * layout.capsule_inset_px).max(1.0);
                let cap_radius = if self.overlay {
                    layout.capsule_width_px * 0.5
                } else {
                    0.0
                };
                let cap_bounds = bounds_from_xywh(cap_x, cap_y, layout.capsule_width_px, cap_h);
                let mut track_quad = fill(cap_bounds, visuals.track_color)
                    .corner_radii(Corners::all(px(cap_radius)));
                if visuals.track_has_border {
                    track_quad = track_quad
                        .border_widths(gpui::Edges::all(px(1.0)))
                        .border_color(visuals.track_border_color);
                }
                window.paint_quad(track_quad);

                if layout.button_height_px > 0.0 {
                    let btn_h = (layout.button_height_px - layout.capsule_inset_px).max(1.0);
                    let paint_arrow_btn =
                        |window: &mut Window,
                         cx: &mut App,
                         btn_y: f32,
                         is_up: bool,
                         glyph: IconGlyph,
                         icon_side: f32,
                         fg_color: Hsla| {
                            let icon_x = cap_x + (layout.capsule_width_px - icon_side) * 0.5;
                            let nudge_y = (if is_up { -0.5 } else { 0.5 })
                                * (icon_side / FLUENT_SCROLLBAR_ARROW_SIZE_PX);
                            let icon_y = btn_y + (btn_h - icon_side) * 0.5 + nudge_y;
                            let _ = window.paint_svg(
                                bounds_from_xywh(icon_x, icon_y, icon_side, icon_side),
                                SharedString::from(glyph.cache_key()),
                                Some(glyph.svg_bytes()),
                                TransformationMatrix::unit(),
                                fg_color,
                                cx,
                            );
                        };

                    paint_arrow_btn(
                        window,
                        cx,
                        cap_y,
                        true,
                        IconGlyph::ScrollbarCaretUp,
                        visuals.up_arrow_size_px,
                        visuals.up_arrow_color,
                    );
                    paint_arrow_btn(
                        window,
                        cx,
                        origin_y + view_h - layout.button_height_px,
                        false,
                        IconGlyph::ScrollbarCaretDown,
                        visuals.down_arrow_size_px,
                        visuals.down_arrow_color,
                    );
                }
            }

            let thumb_x = right_x - layout.thumb_right_offset_px - layout.thumb_width_px;
            let thumb_y = origin_y + layout.thumb_top_px;
            let thumb_bounds = bounds_from_xywh(
                thumb_x,
                thumb_y,
                layout.thumb_width_px,
                layout.thumb_height_px,
            );
            window.paint_quad(
                fill(thumb_bounds, visuals.thumb_color)
                    .corner_radii(Corners::all(px(layout.thumb_width_px * 0.5))),
            );
        }

        let reduce_motion = cx.reduce_motion();

        // Smooth mouse-wheel & precision trackpad listener (registered after `scroll_div`, so in
        // Bubble phase it intercepts wheel notches before GPUI's instantaneous step handler).
        let vp_scroll = viewport_hitbox.clone();
        let flags_scroll = layout_state.flags.clone();
        let handle_scroll = self.scroll_handle.clone();
        let smooth_scroll = layout_state.smooth_scroll.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && vp_scroll.should_handle_scroll(window) {
                let actual_top = (-f32::from(handle_scroll.offset().y)).clamp(0.0, max_scroll_px);
                match event.delta {
                    ScrollDelta::Lines(lines) if lines.y.abs() > f32::EPSILON => {
                        cx.stop_propagation();
                        let target = smooth_scroll.borrow_mut().apply_wheel_lines(
                            lines.y,
                            actual_top,
                            max_scroll_px,
                            reduce_motion,
                        );
                        if reduce_motion {
                            handle_scroll.set_offset(point(px(0.0), px(-target)));
                        }
                        let mut cur = flags_scroll.get();
                        cur.reveal_requested = true;
                        flags_scroll.set(cur);
                        cx.notify(current_view);
                    }
                    ScrollDelta::Pixels(px_delta) if f32::from(px_delta.y).abs() > f32::EPSILON => {
                        cx.stop_propagation();
                        let next = smooth_scroll.borrow_mut().apply_precise_pixels(
                            f32::from(px_delta.y),
                            actual_top,
                            max_scroll_px,
                        );
                        handle_scroll.set_offset(point(px(0.0), px(-next)));
                        let mut cur = flags_scroll.get();
                        cur.reveal_requested = true;
                        flags_scroll.set(cur);
                        cx.notify(current_view);
                    }
                    _ => {}
                }
            }
        });

        let vp_move = viewport_hitbox;
        let strip_move = strip_hitbox.clone();
        let flags_move = layout_state.flags.clone();
        let handle_move = self.scroll_handle.clone();
        let smooth_move = layout_state.smooth_scroll.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                let vp_hovered = vp_move.is_hovered(window);
                let strip_hovered = strip_move.is_hovered(window);
                let local_y = (f32::from(event.position.y) - origin_y).clamp(0.0, view_h);
                let hovered_part =
                    strip_hovered.then(|| hit_test_fluent_scrollbar(local_y, &layout));

                let mut cur = flags_move.get();
                let mut changed = false;

                if cur.viewport_hovered != vp_hovered {
                    if vp_hovered && !cur.viewport_hovered {
                        cur.reveal_requested = true;
                    }
                    cur.viewport_hovered = vp_hovered;
                    changed = true;
                }
                if cur.strip_hovered != strip_hovered || cur.hovered_part != hovered_part {
                    cur.strip_hovered = strip_hovered;
                    cur.hovered_part = hovered_part;
                    changed = true;
                }
                cur.cursor_local_y = local_y;

                if let Some((grab_y, start_scroll)) = cur.drag_anchor
                    && layout.travel_px > 0.0
                {
                    let delta_y = f32::from(event.position.y) - grab_y;
                    let next_scroll = (start_scroll + (delta_y / layout.travel_px) * max_scroll_px)
                        .clamp(0.0, max_scroll_px);
                    smooth_move.borrow_mut().sync_direct(next_scroll);
                    handle_move.set_offset(point(px(0.0), px(-next_scroll)));
                    changed = true;
                }
                flags_move.set(cur);
                if changed {
                    cx.notify(current_view);
                }
            }
        });

        let strip_down = strip_hitbox.clone();
        let flags_down = layout_state.flags.clone();
        let handle_down = self.scroll_handle.clone();
        let smooth_down = layout_state.smooth_scroll.clone();
        let repeat_slot_down = layout_state.repeat_timer_task.clone();
        let overlay_mode = self.overlay;
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && strip_down.is_hovered(window)
            {
                cx.stop_propagation();
                let mouse_y = f32::from(event.position.y);
                let local_y = (mouse_y - origin_y).clamp(0.0, view_h);
                let part = hit_test_fluent_scrollbar(local_y, &layout);
                let actual_top = (-f32::from(handle_down.offset().y)).clamp(0.0, max_scroll_px);

                let mut cur = flags_down.get();
                cur.strip_hovered = true;
                cur.hovered_part = Some(part);
                cur.pressed_part = Some(part);
                cur.cursor_local_y = local_y;
                *repeat_slot_down.borrow_mut() = None;

                if part == ScrollbarPart::Thumb {
                    smooth_down.borrow_mut().sync_direct(actual_top);
                    cur.drag_anchor = Some((mouse_y, actual_top));
                    flags_down.set(cur);
                } else {
                    cur.drag_anchor = None;
                    flags_down.set(cur);
                    let base_top = {
                        let s = smooth_down.borrow();
                        if s.active {
                            s.target_top_px
                        } else {
                            actual_top
                        }
                    };
                    let shift_jump = event.modifiers.shift;
                    if let Some(target) = step_scroll_for_scrollbar_part(
                        part,
                        base_top,
                        max_scroll_px,
                        view_h,
                        Some(local_y),
                        &layout,
                        shift_jump,
                    ) {
                        let snap = reduce_motion || shift_jump;
                        let out = smooth_down.borrow_mut().animate_to_target(
                            target,
                            actual_top,
                            max_scroll_px,
                            snap,
                        );
                        if snap {
                            handle_down.set_offset(point(px(0.0), px(-out)));
                        }
                    }

                    if !shift_jump {
                        let flags_rep = flags_down.clone();
                        let handle_rep = handle_down.clone();
                        let smooth_rep = smooth_down.clone();
                        let exec = cx.background_executor().clone();
                        *repeat_slot_down.borrow_mut() = Some(cx.spawn(async move |cx| {
                            exec.timer(FLUENT_SCROLLBAR_HOLD_INITIAL_DELAY).await;
                            loop {
                                let should_continue = cx.update(|app| {
                                    let f = flags_rep.get();
                                    if f.pressed_part != Some(part) {
                                        return false;
                                    }
                                    let is_arrow = matches!(
                                        part,
                                        ScrollbarPart::UpButton | ScrollbarPart::DownButton
                                    );
                                    if is_arrow && f.hovered_part != Some(part) {
                                        return true;
                                    }
                                    let max_s = f32::from(handle_rep.max_offset().y).max(0.0);
                                    let cur_offset_y = f32::from(handle_rep.offset().y);
                                    let cur_actual = (-cur_offset_y).clamp(0.0, max_s);
                                    let base = {
                                        let s = smooth_rep.borrow();
                                        if s.active {
                                            s.target_top_px
                                        } else {
                                            cur_actual
                                        }
                                    };
                                    if let Some(live_layout) = compute_fluent_scrollbar_layout(
                                        view_h,
                                        max_s,
                                        -base,
                                        overlay_mode,
                                        1.0,
                                        false,
                                    ) && let Some(next_target) = step_scroll_for_scrollbar_part(
                                        part,
                                        base,
                                        max_s,
                                        view_h,
                                        Some(f.cursor_local_y),
                                        &live_layout,
                                        false,
                                    ) {
                                        let out = smooth_rep.borrow_mut().animate_to_target(
                                            next_target,
                                            cur_actual,
                                            max_s,
                                            reduce_motion,
                                        );
                                        if reduce_motion {
                                            handle_rep.set_offset(point(px(0.0), px(-out)));
                                        }
                                        app.notify(current_view);
                                    }
                                    true
                                });
                                if !should_continue {
                                    break;
                                }
                                exec.timer(FLUENT_SCROLLBAR_HOLD_REPEAT_INTERVAL).await;
                            }
                        }));
                    }
                }
                cx.notify(current_view);
            }
        });

        let strip_up = strip_hitbox;
        let flags_up = layout_state.flags.clone();
        let repeat_slot_up = layout_state.repeat_timer_task.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                *repeat_slot_up.borrow_mut() = None;
                let strip_hovered = strip_up.is_hovered(window);
                let local_y = (f32::from(event.position.y) - origin_y).clamp(0.0, view_h);
                let hovered_part =
                    strip_hovered.then(|| hit_test_fluent_scrollbar(local_y, &layout));
                let mut cur = flags_up.get();
                if cur.drag_anchor.is_some()
                    || cur.pressed_part.is_some()
                    || cur.strip_hovered != strip_hovered
                    || cur.hovered_part != hovered_part
                {
                    cur.drag_anchor = None;
                    cur.pressed_part = None;
                    cur.strip_hovered = strip_hovered;
                    cur.hovered_part = hovered_part;
                    flags_up.set(cur);
                    cx.notify(current_view);
                }
            }
        });
    }
}

const SLIDER_TRACK_BOX_WIDTH_PX: f32 = 176.0;
const SLIDER_TRACK_BOX_HEIGHT_PX: f32 = 24.0;
const SLIDER_RAIL_HEIGHT_PX: f32 = 6.0;
const SLIDER_HORIZONTAL_INSET_PX: f32 = 8.0;
const SLIDER_THUMB_REST_RADIUS_PX: f32 = 7.0;
const SLIDER_THUMB_ACTIVE_RADIUS_PX: f32 = 8.0;
const TAB_STRIP_EDGE_FADE_WIDTH_PX: f32 = 16.0;

pub fn slider_ratio_for_value(value: u16, min_value: u16, max_value: u16) -> f32 {
    if max_value <= min_value {
        return 0.0;
    }
    let clamped = value.clamp(min_value, max_value);
    (clamped - min_value) as f32 / (max_value - min_value) as f32
}

pub fn slider_value_for_local_x(
    local_x_px: f32,
    track_width_px: f32,
    min_value: u16,
    max_value: u16,
) -> u16 {
    if max_value <= min_value || track_width_px <= 1e-3 {
        return min_value;
    }
    let ratio = (local_x_px / track_width_px).clamp(0.0, 1.0);
    let raw = min_value as f32 + ratio * (max_value - min_value) as f32;
    (raw.round() as i32).clamp(min_value as i32, max_value as i32) as u16
}

#[derive(Clone, Copy, Default)]
struct SliderInteractionFlags {
    hovered: bool,
    pressed: bool,
    drag_moved: bool,
    down_x: f32,
}

struct SliderElementState {
    flags: Rc<Cell<SliderInteractionFlags>>,
    ratio_spring: SpringState,
    hover_spring: SpringState,
    press_spring: SpringState,
    initialized: bool,
    was_animating: bool,
    updated_at: Instant,
}

struct SliderLayoutState {
    flags: Rc<Cell<SliderInteractionFlags>>,
    ratio: f32,
    hover: f32,
    press: f32,
}

struct SliderTrackElement {
    id: ElementId,
    value: u16,
    min_value: u16,
    max_value: u16,
    disabled: bool,
    palette: UiPalette,
    on_change: Option<SliderChangeHandler>,
}

impl Element for SliderTrackElement {
    type RequestLayoutState = SliderLayoutState;
    type PrepaintState = Hitbox;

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
        let target_ratio = slider_ratio_for_value(self.value, self.min_value, self.max_value);
        let disabled = self.disabled;

        window.with_element_state(
            global_id.expect("SliderTrackElement has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state = state.unwrap_or_else(|| SliderElementState {
                    flags: Rc::new(Cell::new(SliderInteractionFlags::default())),
                    ratio_spring: SpringState {
                        position: target_ratio,
                        velocity: 0.0,
                    },
                    hover_spring: SpringState::default(),
                    press_spring: SpringState::default(),
                    initialized: true,
                    was_animating: false,
                    updated_at: now,
                });
                if !state.initialized {
                    state.ratio_spring.position = target_ratio;
                    state.initialized = true;
                }

                let dt = if state.was_animating {
                    now.saturating_duration_since(state.updated_at)
                        .as_secs_f32()
                        .min(0.05)
                } else {
                    1.0 / 120.0
                };
                state.updated_at = now;

                let flags = state.flags.get();
                let step_ch = |sp: &mut SpringState,
                               target: f32,
                               cfg: gpui::SpringConfig,
                               snap: bool|
                 -> bool {
                    if snap {
                        *sp = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        return true;
                    }
                    if dt > 0.0 {
                        *sp = cfg.step(*sp, target, dt);
                    }
                    if cfg.is_settled(*sp, target, SPRING_SETTLE_EPSILON) {
                        *sp = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        true
                    } else {
                        false
                    }
                };

                let snap_ratio = reduce_motion || flags.drag_moved;
                let ratio_settled = step_ch(
                    &mut state.ratio_spring,
                    target_ratio,
                    spatial_fast_spring(),
                    snap_ratio,
                );
                let hover_target = if !disabled && (flags.hovered || flags.pressed) {
                    1.0
                } else {
                    0.0
                };
                let press_target = if !disabled && flags.pressed { 1.0 } else { 0.0 };
                let hover_settled = step_ch(
                    &mut state.hover_spring,
                    hover_target,
                    effects_fast_spring(),
                    reduce_motion,
                );
                let press_settled = step_ch(
                    &mut state.press_spring,
                    press_target,
                    effects_fast_spring(),
                    reduce_motion,
                );

                let still_animating = !ratio_settled || !hover_settled || !press_settled;
                state.was_animating = still_animating;
                if still_animating {
                    window.request_animation_frame();
                }

                let style = Style {
                    size: Size {
                        width: px(SLIDER_TRACK_BOX_WIDTH_PX).into(),
                        height: px(SLIDER_TRACK_BOX_HEIGHT_PX).into(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                let layout_id = window.request_layout(style, [], cx);
                (
                    (
                        layout_id,
                        SliderLayoutState {
                            flags: state.flags.clone(),
                            ratio: state.ratio_spring.position.clamp(0.0, 1.0),
                            hover: state.hover_spring.position.clamp(0.0, 1.0),
                            press: state.press_spring.position.clamp(0.0, 1.0),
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
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let p = self.palette;
        let origin_x = f32::from(bounds.origin.x);
        let origin_y = f32::from(bounds.origin.y);
        let box_w = f32::from(bounds.size.width);
        let box_h = f32::from(bounds.size.height);
        let rail_x = origin_x + SLIDER_HORIZONTAL_INSET_PX;
        let usable_w = (box_w - 2.0 * SLIDER_HORIZONTAL_INSET_PX).max(1.0);
        let rail_y = origin_y + (box_h - SLIDER_RAIL_HEIGHT_PX) * 0.5;
        let center_y = origin_y + box_h * 0.5;
        let thumb_cx = rail_x + usable_w * layout_state.ratio;

        let hover_t = layout_state.hover;
        let press_t = layout_state.press;
        let alpha_mul = if self.disabled { 0.45 } else { 1.0 };

        let rail_bg = lerp_hsla(p.control_bg, p.control_hover_bg, hover_t);
        let rail_border = lerp_hsla(p.control_border, p.card_hover_border, hover_t);
        let fill_bg = apply_press_tint(lerp_hsla(p.accent_bg, p.accent_hover_bg, hover_t), press_t);

        let rail_bounds = bounds_from_xywh(rail_x, rail_y, usable_w, SLIDER_RAIL_HEIGHT_PX);
        window.paint_quad(
            fill(rail_bounds, rail_bg.opacity(rail_bg.a * alpha_mul))
                .corner_radii(Corners::all(px(SLIDER_RAIL_HEIGHT_PX * 0.5)))
                .border_widths(gpui::Edges::all(px(1.0)))
                .border_color(rail_border.opacity(rail_border.a * alpha_mul)),
        );

        let active_w = (thumb_cx - rail_x).clamp(0.0, usable_w);
        if active_w > 0.5 {
            let active_bounds = bounds_from_xywh(rail_x, rail_y, active_w, SLIDER_RAIL_HEIGHT_PX);
            window.paint_quad(
                fill(active_bounds, fill_bg.opacity(fill_bg.a * alpha_mul))
                    .corner_radii(Corners::all(px(SLIDER_RAIL_HEIGHT_PX * 0.5))),
            );
        }

        let halo_t = hover_t.max(press_t);
        if halo_t > 0.01 && !self.disabled {
            let halo_r = SLIDER_THUMB_ACTIVE_RADIUS_PX + 3.5 * halo_t;
            let halo_bounds = bounds_from_xywh(
                thumb_cx - halo_r,
                center_y - halo_r,
                halo_r * 2.0,
                halo_r * 2.0,
            );
            window.paint_quad(
                fill(halo_bounds, p.accent_bg.opacity(0.22 * halo_t))
                    .corner_radii(Corners::all(px(halo_r))),
            );
        }

        let thumb_r = SLIDER_THUMB_REST_RADIUS_PX
            + (SLIDER_THUMB_ACTIVE_RADIUS_PX - SLIDER_THUMB_REST_RADIUS_PX)
                * press_t.max(hover_t * 0.45);
        let thumb_border = lerp_hsla(p.accent_border, p.accent_hover_bg, press_t.max(hover_t));
        let thumb_bounds = bounds_from_xywh(
            thumb_cx - thumb_r,
            center_y - thumb_r,
            thumb_r * 2.0,
            thumb_r * 2.0,
        );
        window.paint_quad(
            fill(
                thumb_bounds,
                p.text_strong.opacity(p.text_strong.a * alpha_mul),
            )
            .corner_radii(Corners::all(px(thumb_r)))
            .border_widths(gpui::Edges::all(px(1.5)))
            .border_color(thumb_border.opacity(thumb_border.a * alpha_mul)),
        );

        if self.disabled {
            return;
        }

        let current_view = window.current_view();
        let min_val = self.min_value;
        let max_val = self.max_value;
        let cur_val = self.value;

        let hb_down = hitbox.clone();
        let flags_down = layout_state.flags.clone();
        let cb_down = self.on_change.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && hb_down.is_hovered(window)
            {
                cx.stop_propagation();
                let mx = f32::from(event.position.x);
                let val = slider_value_for_local_x(mx - rail_x, usable_w, min_val, max_val);
                let mut cur = flags_down.get();
                cur.hovered = true;
                cur.pressed = true;
                cur.drag_moved = false;
                cur.down_x = mx;
                flags_down.set(cur);
                if let Some(ref cb) = cb_down {
                    cb(
                        &SliderChangeEvent {
                            value: val,
                            is_dragging: true,
                        },
                        window,
                        cx,
                    );
                }
                cx.notify(current_view);
            }
        });

        let hb_move = hitbox.clone();
        let flags_move = layout_state.flags.clone();
        let cb_move = self.on_change.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                let hovered = hb_move.is_hovered(window);
                let mut cur = flags_move.get();
                let mut changed = false;
                if cur.hovered != hovered {
                    cur.hovered = hovered;
                    changed = true;
                }
                if cur.pressed {
                    let mx = f32::from(event.position.x);
                    if (mx - cur.down_x).abs() >= 1.5 {
                        cur.drag_moved = true;
                    }
                    flags_move.set(cur);
                    let val = slider_value_for_local_x(mx - rail_x, usable_w, min_val, max_val);
                    if val != cur_val
                        && let Some(ref cb) = cb_move
                    {
                        cb(
                            &SliderChangeEvent {
                                value: val,
                                is_dragging: true,
                            },
                            window,
                            cx,
                        );
                    }
                    cx.notify(current_view);
                } else {
                    flags_move.set(cur);
                    if changed {
                        cx.notify(current_view);
                    }
                }
            }
        });

        let hb_up = hitbox.clone();
        let flags_up = layout_state.flags.clone();
        let cb_up = self.on_change.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                let mut cur = flags_up.get();
                if cur.pressed {
                    cur.pressed = false;
                    cur.drag_moved = false;
                    cur.hovered = hb_up.is_hovered(window);
                    flags_up.set(cur);
                    let mx = f32::from(event.position.x);
                    let val = slider_value_for_local_x(mx - rail_x, usable_w, min_val, max_val);
                    if let Some(ref cb) = cb_up {
                        cb(
                            &SliderChangeEvent {
                                value: val,
                                is_dragging: false,
                            },
                            window,
                            cx,
                        );
                    }
                    cx.notify(current_view);
                }
            }
        });
    }
}

pub fn format_slider_readout(
    value: u16,
    min_value: u16,
    unit: Option<&str>,
    min_label: Option<&str>,
) -> String {
    if let Some(label) = min_label
        && !label.is_empty()
        && value <= min_value
    {
        return label.to_string();
    }
    match unit {
        Some(u) if !u.is_empty() => format!("{value} {u}"),
        _ => value.to_string(),
    }
}

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: u16,
    min_value: u16,
    max_value: u16,
    unit: Option<SharedString>,
    min_label: Option<SharedString>,
    disabled: bool,
    palette: UiPalette,
    on_change: Option<SliderChangeHandler>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: u16, min_value: u16, max_value: u16) -> Self {
        Self {
            id: id.into(),
            value,
            min_value,
            max_value,
            unit: None,
            min_label: None,
            disabled: false,
            palette: UiPalette::default(),
            on_change: None,
        }
    }

    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn min_label(mut self, label: impl Into<SharedString>) -> Self {
        self.min_label = Some(label.into());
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

    pub fn on_change(mut self, handler: SliderChangeHandler) -> Self {
        self.on_change = Some(handler);
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let readout = format_slider_readout(
            self.value,
            self.min_value,
            self.unit.as_deref(),
            self.min_label.as_deref(),
        );

        div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(SliderTrackElement {
                id: self.id,
                value: self.value,
                min_value: self.min_value,
                max_value: self.max_value,
                disabled: self.disabled,
                palette: p,
                on_change: self.on_change,
            })
            .child(
                div()
                    .min_w(px(72.0))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(p.text_strong)
                    .child(UiLabel::new(readout)),
            )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HorizontalWheelGesture {
    Lines(f32),
    Pixels(f32),
}

pub fn resolve_horizontal_wheel_gesture(delta: ScrollDelta) -> Option<HorizontalWheelGesture> {
    match delta {
        ScrollDelta::Lines(lines) => {
            let dominant = if lines.x.abs() >= lines.y.abs() {
                lines.x
            } else {
                lines.y
            };
            (dominant.abs() > f32::EPSILON).then_some(HorizontalWheelGesture::Lines(dominant))
        }
        ScrollDelta::Pixels(px_delta) => {
            let dx = f32::from(px_delta.x);
            let dy = f32::from(px_delta.y);
            let dominant = if dx.abs() >= dy.abs() { dx } else { dy };
            (dominant.abs() > f32::EPSILON).then_some(HorizontalWheelGesture::Pixels(dominant))
        }
    }
}

fn resolve_tab_strip_overlay_scroll_bounds(
    scrollable: bool,
    live_max_px: f32,
    target_max_px: f32,
    handle_max_px: f32,
) -> Option<(f32, f32)> {
    if !scrollable {
        return None;
    }
    let apply_max = live_max_px.max(handle_max_px.max(0.0)).max(0.0);
    let target_max = target_max_px.max(apply_max);
    (target_max > 0.5).then_some((apply_max, target_max))
}

struct TabStripOverlayElementState {
    was_animating: bool,
    updated_at: Instant,
}

pub struct TabStripScrollOverlay {
    id: ElementId,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    scrollable: bool,
    target_max_scroll_px: f32,
    live_max_scroll_px: f32,
    fade_color: Hsla,
}

impl TabStripScrollOverlay {
    pub fn new(
        id: impl Into<ElementId>,
        scroll_handle: ScrollHandle,
        smooth_scroll: SmoothScrollHandle,
    ) -> Self {
        Self {
            id: id.into(),
            scroll_handle,
            smooth_scroll,
            scrollable: true,
            target_max_scroll_px: 0.0,
            live_max_scroll_px: 0.0,
            fade_color: Hsla::transparent_black(),
        }
    }

    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }

    pub fn max_scroll(mut self, live_max_px: f32, settled_max_px: f32) -> Self {
        self.live_max_scroll_px = live_max_px.max(0.0);
        self.target_max_scroll_px = settled_max_px.max(self.live_max_scroll_px);
        self
    }

    pub fn fade_color(mut self, color: Hsla) -> Self {
        self.fade_color = color;
        self
    }
}

impl Element for TabStripScrollOverlay {
    type RequestLayoutState = ();
    type PrepaintState = (Option<Hitbox>, f32, f32);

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
        let scroll_handle = self.scroll_handle.clone();
        let smooth_scroll = self.smooth_scroll.clone();
        let scroll_bounds = resolve_tab_strip_overlay_scroll_bounds(
            self.scrollable,
            self.live_max_scroll_px,
            self.target_max_scroll_px,
            f32::from(scroll_handle.max_offset().x),
        );

        window.with_element_state(
            global_id.expect("TabStripScrollOverlay has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state = state.unwrap_or(TabStripOverlayElementState {
                    was_animating: false,
                    updated_at: now,
                });
                let dt = if state.was_animating {
                    now.saturating_duration_since(state.updated_at)
                        .as_secs_f32()
                        .min(0.05)
                } else {
                    1.0 / 120.0
                };
                state.updated_at = now;

                let mut smooth_active = false;
                if let Some((apply_max, target_max)) = scroll_bounds {
                    let mut smooth = smooth_scroll.borrow_mut();
                    if smooth.active {
                        let (next_left, still_active) = smooth.step(dt, target_max, reduce_motion);
                        scroll_handle
                            .set_offset(point(px(-next_left.clamp(0.0, apply_max)), px(0.0)));
                        smooth_active = still_active;
                    }
                } else {
                    let mut smooth = smooth_scroll.borrow_mut();
                    if smooth.active {
                        smooth.sync_direct(0.0);
                    }
                }
                state.was_animating = smooth_active;
                if smooth_active {
                    window.request_animation_frame();
                }

                let style = Style {
                    position: gpui::Position::Absolute,
                    inset: gpui::Edges::all(px(0.0).into()),
                    ..Default::default()
                };
                let layout_id = window.request_layout(style, [], cx);
                ((layout_id, ()), state)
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
        let Some((apply_max, target_max)) = resolve_tab_strip_overlay_scroll_bounds(
            self.scrollable,
            self.live_max_scroll_px,
            self.target_max_scroll_px,
            f32::from(self.scroll_handle.max_offset().x),
        ) else {
            if f32::from(self.scroll_handle.offset().x).abs() > 0.05 {
                self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
            }
            return (None, 0.0, 0.0);
        };
        let raw_offset_x = f32::from(self.scroll_handle.offset().x);
        let clamped_left = (-raw_offset_x).clamp(0.0, apply_max);
        if (clamped_left + raw_offset_x).abs() > 0.25 {
            self.scroll_handle
                .set_offset(point(px(-clamped_left), px(0.0)));
            if !self.smooth_scroll.borrow().active {
                self.smooth_scroll.borrow_mut().sync_direct(clamped_left);
            }
        }
        let hitbox = Some(window.insert_hitbox(bounds, HitboxBehavior::Normal));
        (hitbox, clamped_left, target_max)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout_state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Some(hitbox), cur_left, max_scroll_px) = prepaint.clone() else {
            return;
        };

        let origin_x = f32::from(bounds.origin.x);
        let origin_y = f32::from(bounds.origin.y);
        let view_w = f32::from(bounds.size.width);
        let view_h = f32::from(bounds.size.height);
        let fade_w = TAB_STRIP_EDGE_FADE_WIDTH_PX.min(view_w * 0.25);

        if self.fade_color.a > 0.01 && fade_w >= 2.0 {
            let left_alpha = (cur_left / 18.0).clamp(0.0, 1.0);
            if left_alpha > 0.01 {
                let solid = self.fade_color.opacity(self.fade_color.a * left_alpha);
                let clear = self.fade_color.opacity(0.0);
                window.paint_quad(fill(
                    bounds_from_xywh(origin_x, origin_y, fade_w, view_h),
                    linear_gradient(
                        90.0,
                        linear_color_stop(solid, 0.0),
                        linear_color_stop(clear, 1.0),
                    ),
                ));
            }

            let right_rem = (max_scroll_px - cur_left).max(0.0);
            let right_alpha = (right_rem / 18.0).clamp(0.0, 1.0);
            if right_alpha > 0.01 {
                let solid = self.fade_color.opacity(self.fade_color.a * right_alpha);
                let clear = self.fade_color.opacity(0.0);
                window.paint_quad(fill(
                    bounds_from_xywh(origin_x + view_w - fade_w, origin_y, fade_w, view_h),
                    linear_gradient(
                        270.0,
                        linear_color_stop(solid, 0.0),
                        linear_color_stop(clear, 1.0),
                    ),
                ));
            }
        }

        let current_view = window.current_view();
        let reduce_motion = cx.reduce_motion();
        let handle_scroll = self.scroll_handle.clone();
        let smooth_scroll = self.smooth_scroll.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                let Some(gesture) = resolve_horizontal_wheel_gesture(event.delta) else {
                    return;
                };
                cx.stop_propagation();
                let actual_left = (-f32::from(handle_scroll.offset().x)).clamp(0.0, max_scroll_px);
                match gesture {
                    HorizontalWheelGesture::Lines(lines) => {
                        let target = smooth_scroll.borrow_mut().apply_wheel_lines(
                            lines,
                            actual_left,
                            max_scroll_px,
                            reduce_motion,
                        );
                        if reduce_motion {
                            handle_scroll.set_offset(point(px(-target), px(0.0)));
                        }
                    }
                    HorizontalWheelGesture::Pixels(pixels) => {
                        let next = smooth_scroll.borrow_mut().apply_precise_pixels(
                            pixels,
                            actual_left,
                            max_scroll_px,
                        );
                        handle_scroll.set_offset(point(px(-next), px(0.0)));
                    }
                }
                cx.notify(current_view);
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
    smooth_scroll: Option<SmoothScrollHandle>,
    palette: UiPalette,
    overlay: bool,
}

impl VerticalScrollbar {
    pub fn new(id: impl Into<ElementId>, scroll_handle: ScrollHandle) -> Self {
        Self {
            id: id.into(),
            scroll_handle,
            smooth_scroll: None,
            palette: UiPalette::default(),
            overlay: system_prefers_overlay_scrollbars(),
        }
    }

    pub fn smooth_scroll(mut self, smooth_scroll: SmoothScrollHandle) -> Self {
        self.smooth_scroll = Some(smooth_scroll);
        self
    }

    pub fn overlay(mut self, overlay: bool) -> Self {
        self.overlay = overlay;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for VerticalScrollbar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div().absolute().inset_0().child(VerticalScrollbarTrack {
            id: self.id,
            scroll_handle: self.scroll_handle,
            smooth_scroll: self.smooth_scroll,
            palette: self.palette,
            overlay: self.overlay,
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

pub const DISCLOSURE_CARD_OUTER_RADIUS_PX: f32 = 10.0;
pub const DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX: f32 = 9.0;

pub fn disclosure_header_corner_radii_for_body_height(body_height_px: f32) -> (f32, f32, f32, f32) {
    let r = DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX;
    let bottom = (r - body_height_px.max(0.0)).clamp(0.0, r);
    (r, r, bottom, bottom)
}

pub fn disclosure_divider_docking_metrics(body_height_px: f32) -> (f32, f32) {
    let r = DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX;
    let h = body_height_px.max(0.0);
    let inset_px = if h >= r {
        0.0
    } else {
        let dy = r - h;
        (r - (r * r - dy * dy).max(0.0).sqrt()).ceil()
    };
    let opacity = (h / (r + 3.0)).clamp(0.0, 1.0);
    (inset_px, opacity)
}

pub fn disclosure_header_corner_radii_px(expanded: bool) -> (f32, f32, f32, f32) {
    disclosure_header_corner_radii_for_body_height(if expanded {
        DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX
    } else {
        0.0
    })
}

pub fn disclosure_header_fill(
    palette: UiPalette,
    hover: f32,
    active: f32,
    press: f32,
) -> Option<Hsla> {
    let emph = hover.clamp(0.0, 1.0).max(active.clamp(0.0, 1.0) * 0.35);
    let press_clamped = press.clamp(0.0, 1.0);
    if emph <= 1e-3 && press_clamped <= 1e-3 {
        None
    } else {
        Some(apply_press_tint(
            lerp_hsla(palette.card_bg, palette.card_hover_bg, emph),
            press_clamped * 0.65,
        ))
    }
}

#[derive(IntoElement)]
pub struct SidebarNavItem {
    id: ElementId,
    label: SharedString,
    icon: Option<IconGlyph>,
    selected: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
}

impl SidebarNavItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            selected,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn icon(mut self, icon: IconGlyph) -> Self {
        self.icon = Some(icon);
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct SidebarNavItemVisuals {
    bg: Option<Hsla>,
    border: Option<Hsla>,
    text_color: Hsla,
    icon_color: Hsla,
    indicator_height_px: f32,
    indicator_alpha: f32,
}

fn resolve_sidebar_nav_item_visuals(p: UiPalette, frame: MotionFrame) -> SidebarNavItemVisuals {
    let active_t = frame.active.clamp(0.0, 1.0);
    let hover_t = frame.hover.clamp(0.0, 1.0);
    let active_rest_bg = lerp_hsla(p.card_hover_bg, p.accent_bg, 0.22);
    let active_border = lerp_hsla(p.card_hover_border, p.accent_border, 0.38);

    let idle_bg = lerp_optional_hsla(None, Some(p.card_hover_bg), hover_t);
    let bg = lerp_optional_hsla(idle_bg, Some(active_rest_bg), active_t);
    let border = lerp_optional_hsla(None, Some(active_border), active_t);
    let idle_fg = lerp_hsla(p.text_secondary, p.text_strong, hover_t);
    let text_color = lerp_hsla(idle_fg, p.text_strong, active_t);
    let icon_active_fg = lerp_hsla(p.link, p.text_strong, 0.45);
    let icon_color = lerp_hsla(idle_fg, icon_active_fg, active_t);

    SidebarNavItemVisuals {
        bg,
        border,
        text_color,
        icon_color,
        indicator_height_px: 16.0 * active_t,
        indicator_alpha: active_t,
    }
}

fn configure_sidebar_nav_motion(motion: InteractiveMotion, selected: bool) -> InteractiveMotion {
    motion.active(selected).pressable(false)
}

impl RenderOnce for SidebarNavItem {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let label = self.label;
        let icon = self.icon;
        let selected = self.selected;
        let on_click = self.on_click;

        configure_sidebar_nav_motion(
            InteractiveMotion::new(id.clone(), move |frame| {
                let vis = resolve_sidebar_nav_item_visuals(p, frame);

                let mut row = div()
                    .id(id)
                    .w_full()
                    .h(px(38.0))
                    .pl(px(8.0))
                    .pr(px(12.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(9.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(vis.border.unwrap_or(Hsla::transparent_black()))
                    .text_size(px(15.0))
                    .line_height(px(20.0))
                    .text_color(vis.text_color);

                if let Some(bg_c) = vis.bg {
                    row = row.bg(bg_c);
                }

                row = row.child(
                    div()
                        .w(px(3.0))
                        .h(px(vis.indicator_height_px))
                        .flex_shrink_0()
                        .rounded(px(99.0))
                        .bg(p.accent_border.opacity(vis.indicator_alpha)),
                );

                if let Some(glyph) = icon {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(VectorIcon::new(glyph).size(16.0).color(vis.icon_color)),
                    );
                }

                row = row.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(UiLabel::new(label)),
                );

                if let Some(handler) = on_click {
                    row.on_click(handler)
                } else {
                    row
                }
            }),
            selected,
        )
    }
}

struct BoundsProbe {
    inner: Option<AnyElement>,
    on_bounds: Box<dyn Fn(Bounds<Pixels>)>,
}

impl BoundsProbe {
    fn new(inner: impl IntoElement, on_bounds: impl Fn(Bounds<Pixels>) + 'static) -> Self {
        Self {
            inner: Some(inner.into_any_element()),
            on_bounds: Box::new(on_bounds),
        }
    }
}

impl Element for BoundsProbe {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut inner = self
            .inner
            .take()
            .expect("BoundsProbe::request_layout called once");
        let layout_id = inner.request_layout(window, cx);
        (layout_id, inner)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        inner: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        (self.on_bounds)(bounds);
        inner.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        inner: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        inner.paint(window, cx);
    }
}

/// Critically damped vertical height + opacity spring container that smoothly expands (`0 -> H`)
/// and collapses (`H -> 0`) arbitrary content without mounting children when settled closed.
pub struct AnimatedCollapse {
    id: ElementId,
    open: bool,
    top_gap_px: f32,
    fast: bool,
    builder: Option<Box<dyn FnOnce() -> AnyElement>>,
}

impl AnimatedCollapse {
    pub fn new<E: IntoElement + 'static>(
        id: impl Into<ElementId>,
        open: bool,
        builder: impl FnOnce() -> E + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            open,
            top_gap_px: 0.0,
            fast: false,
            builder: Some(Box::new(move || builder().into_any_element())),
        }
    }

    pub fn top_gap_px(mut self, top_gap_px: f32) -> Self {
        self.top_gap_px = top_gap_px.max(0.0);
        self
    }

    /// Uses a crisp ~135ms critically damped spring with no slow ramp lag (ideal for live search filtering).
    pub fn fast(mut self, fast: bool) -> Self {
        self.fast = fast;
        self
    }
}

impl Element for AnimatedCollapse {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = ();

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
        let open = self.open;
        let top_gap_px = self.top_gap_px;
        let fast = self.fast;

        window.with_element_state(
            global_id.expect("AnimatedCollapse has ElementId"),
            |state: Option<(CollapseMotionState, Rc<Cell<Option<f32>>>)>, window| {
                let now = Instant::now();
                let (mut motion, cell) = state.unwrap_or_else(|| {
                    let m = if fast {
                        CollapseMotionState::new_fast(open, now)
                    } else {
                        CollapseMotionState::new(open, now)
                    };
                    (m, Rc::new(Cell::new(None)))
                });
                let frame = motion.step(open, cell.get(), now, reduce_motion);
                if !frame.settled {
                    window.request_animation_frame();
                }

                if !frame.should_render {
                    let style = Style {
                        size: Size {
                            width: relative(1.0).into(),
                            height: px(0.0).into(),
                        },
                        ..Default::default()
                    };
                    let layout_id = window.request_layout(style, [], cx);
                    return ((layout_id, None), (motion, cell));
                }

                let content = (self
                    .builder
                    .take()
                    .expect("AnimatedCollapse::request_layout called once"))(
                );
                let mut inner_div = div().w_full().flex_shrink_0();
                if top_gap_px > 0.0 {
                    inner_div = inner_div.pt(px(top_gap_px));
                }
                if !frame.settled {
                    inner_div = inner_div.opacity(frame.content_opacity);
                }
                let cell_probe = cell.clone();
                let probed = BoundsProbe::new(inner_div.child(content), move |b| {
                    let h = f32::from(b.size.height);
                    if h > 0.5 {
                        cell_probe.set(Some(h));
                    }
                });

                let mut outer = if let Some(h_px) = frame.explicit_extent_px {
                    let child_el = if frame.slide_offset_px > 0.01 {
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .mt(px(-frame.slide_offset_px))
                            .child(probed)
                            .into_any_element()
                    } else {
                        probed.into_any_element()
                    };
                    div()
                        .w_full()
                        .h(px(h_px))
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(child_el)
                        .into_any_element()
                } else {
                    probed.into_any_element()
                };
                let layout_id = outer.request_layout(window, cx);
                ((layout_id, Some(outer)), (motion, cell))
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(el) = child {
            el.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(el) = child {
            el.paint(window, cx);
        }
    }
}

/// Critically damped horizontal width + opacity spring container for inline action controls
/// (such as per-row shortcut `↻` reset buttons and `"Press keys..."` append chips).
pub struct AnimatedHorizontalReveal {
    id: ElementId,
    open: bool,
    leading_gap_px: f32,
    animate_on_mount: bool,
    on_settled_closed: Option<Box<dyn FnOnce()>>,
    builder: Option<Box<dyn FnOnce() -> AnyElement>>,
}

impl AnimatedHorizontalReveal {
    pub fn new<E: IntoElement + 'static>(
        id: impl Into<ElementId>,
        open: bool,
        builder: impl FnOnce() -> E + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            open,
            leading_gap_px: 0.0,
            animate_on_mount: false,
            on_settled_closed: None,
            builder: Some(Box::new(move || builder().into_any_element())),
        }
    }

    pub fn leading_gap_px(mut self, gap_px: f32) -> Self {
        self.leading_gap_px = gap_px.max(0.0);
        self
    }

    pub fn animate_on_mount(mut self, animate: bool) -> Self {
        self.animate_on_mount = animate;
        self
    }

    pub fn on_settled_closed(mut self, callback: impl FnOnce() + 'static) -> Self {
        self.on_settled_closed = Some(Box::new(callback));
        self
    }
}

impl Element for AnimatedHorizontalReveal {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = ();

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
        let open = self.open;
        let leading_gap_px = self.leading_gap_px;
        let animate_on_mount = self.animate_on_mount;

        window.with_element_state(
            global_id.expect("AnimatedHorizontalReveal has ElementId"),
            |state: Option<(CollapseMotionState, Rc<Cell<Option<f32>>>)>, window| {
                let now = Instant::now();
                let (mut motion, cell) = state.unwrap_or_else(|| {
                    let initial_open = if animate_on_mount { false } else { open };
                    (
                        CollapseMotionState::new_inline(initial_open, now),
                        Rc::new(Cell::new(None)),
                    )
                });
                let frame = motion.step(open, cell.get(), now, reduce_motion);
                if !frame.settled {
                    window.request_animation_frame();
                }

                if !frame.should_render {
                    if let Some(cb) = self.on_settled_closed.take() {
                        cb();
                    }
                    let style = Style {
                        size: Size {
                            width: px(0.0).into(),
                            height: px(0.0).into(),
                        },
                        ..Default::default()
                    };
                    let layout_id = window.request_layout(style, [], cx);
                    return ((layout_id, None), (motion, cell));
                }

                let content = (self
                    .builder
                    .take()
                    .expect("AnimatedHorizontalReveal::request_layout called once"))(
                );
                let mut inner_div = div().flex_shrink_0().flex().flex_row().items_center();
                if leading_gap_px > 0.0 {
                    inner_div = inner_div.pl(px(leading_gap_px));
                }
                if !frame.settled {
                    inner_div = inner_div.opacity(frame.phase.clamp(0.0, 1.0));
                }
                let cell_probe = cell.clone();
                let probed = BoundsProbe::new(inner_div.child(content), move |b| {
                    let w = f32::from(b.size.width);
                    if w > 0.5 {
                        cell_probe.set(Some(w));
                    }
                });

                let mut outer = if let Some(w_px) = frame.explicit_extent_px {
                    div()
                        .w(px(w_px))
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .overflow_hidden()
                        .child(probed)
                        .into_any_element()
                } else {
                    probed.into_any_element()
                };
                let layout_id = outer.request_layout(window, cx);
                ((layout_id, Some(outer)), (motion, cell))
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(el) = child {
            el.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(el) = child {
            el.paint(window, cx);
        }
    }
}

pub struct DisclosureCard {
    id: ElementId,
    title: SharedString,
    badge: Option<SharedString>,
    expanded: bool,
    palette: UiPalette,
    on_toggle: Option<ClickHandler>,
    body: Option<Box<dyn FnOnce() -> AnyElement>>,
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

    pub fn body(self, body: impl IntoElement + 'static) -> Self {
        self.body_fn(move || body)
    }

    pub fn body_fn<E: IntoElement + 'static>(
        mut self,
        builder: impl FnOnce() -> E + 'static,
    ) -> Self {
        self.body = Some(Box::new(move || builder().into_any_element()));
        self
    }
}

struct DisclosureCardElementState {
    collapse: CollapseMotionState,
    divider_height_cell: Rc<Cell<f32>>,
    body_height_cell: Rc<Cell<Option<f32>>>,
}

impl Element for DisclosureCard {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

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
        let p = self.palette;
        let base_id = self.id.clone();
        let header_id =
            ElementId::NamedChild(Arc::new(base_id.clone()), SharedString::from("header"));
        let expanded = self.expanded;
        let title = self.title.clone();
        let badge = self.badge.clone();
        let on_toggle = self.on_toggle.take();
        let body_builder = self.body.take();
        let has_body = body_builder.is_some();
        let reduce_motion = cx.reduce_motion();

        window.with_element_state(
            global_id.expect("DisclosureCard has ElementId"),
            |state: Option<DisclosureCardElementState>, window| {
                let now = Instant::now();
                let mut st = state.unwrap_or_else(|| DisclosureCardElementState {
                    collapse: CollapseMotionState::new(expanded && has_body, now),
                    divider_height_cell: Rc::new(Cell::new(1.0)),
                    body_height_cell: Rc::new(Cell::new(None)),
                });

                let collapse_frame = st.collapse.step(
                    expanded && has_body,
                    st.body_height_cell.get(),
                    now,
                    reduce_motion,
                );
                if !collapse_frame.settled {
                    window.request_animation_frame();
                }

                let phase = collapse_frame.phase;
                let current_body_height_px = if !has_body || !collapse_frame.should_render {
                    0.0
                } else if let Some(h_px) = collapse_frame.explicit_extent_px {
                    h_px
                } else {
                    st.collapse
                        .measured_extent_px()
                        .unwrap_or(DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX)
                };

                let border_color = lerp_hsla(p.card_border, p.card_hover_border, phase);
                let (tl, tr, br, bl) =
                    disclosure_header_corner_radii_for_body_height(current_body_height_px);
                let (div_inset_px, div_opacity) =
                    disclosure_divider_docking_metrics(current_body_height_px);

                let header = InteractiveMotion::new(header_id.clone(), move |frame| {
                    let header_bg = disclosure_header_fill(p, frame.hover, phase, frame.press);
                    let chevron_color = lerp_hsla(p.text_secondary, p.text_strong, frame.hover);
                    let chevron_angle = phase * std::f32::consts::PI;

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
                        .rounded_tl(px(tl))
                        .rounded_tr(px(tr))
                        .rounded_br(px(br))
                        .rounded_bl(px(bl))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(15.0))
                                .line_height(px(22.0))
                                .text_color(p.text_strong)
                                .child(title),
                        );

                    if let Some(bg_color) = header_bg {
                        row = row.bg(bg_color);
                    }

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
                });

                let mut card = div()
                    .id(base_id)
                    .w_full()
                    .flex()
                    .flex_col()
                    .rounded(px(DISCLOSURE_CARD_OUTER_RADIUS_PX))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(border_color)
                    .overflow_hidden()
                    .child(header);

                if collapse_frame.should_render
                    && let Some(body_fn) = body_builder
                {
                    let divider_wrap = div()
                        .w_full()
                        .flex_shrink_0()
                        .px(px(div_inset_px))
                        .opacity(div_opacity)
                        .child(Divider::dialog().palette(p));
                    let div_h_probe = st.divider_height_cell.clone();
                    let probed_divider = BoundsProbe::new(divider_wrap, move |b| {
                        let dh = f32::from(b.size.height);
                        if dh > 0.1 {
                            div_h_probe.set(dh);
                        }
                    });

                    let mut content_div =
                        div().w_full().flex_shrink_0().p(px(16.0)).child(body_fn());
                    if !collapse_frame.settled {
                        content_div = content_div.opacity(collapse_frame.content_opacity);
                    }

                    let cell_probe = st.body_height_cell.clone();
                    let div_h_for_total = st.divider_height_cell.clone();
                    let probed_content = BoundsProbe::new(content_div, move |b| {
                        let ch = f32::from(b.size.height);
                        if ch > 0.5 {
                            cell_probe.set(Some(div_h_for_total.get() + ch));
                        }
                    });

                    let body_el = if let Some(h_px) = collapse_frame.explicit_extent_px {
                        let shifted_content = if collapse_frame.slide_offset_px > 0.01 {
                            div()
                                .w_full()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .w_full()
                                        .flex_shrink_0()
                                        .mt(px(-collapse_frame.slide_offset_px))
                                        .child(probed_content),
                                )
                                .into_any_element()
                        } else {
                            probed_content.into_any_element()
                        };
                        div()
                            .w_full()
                            .h(px(h_px))
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(probed_divider)
                            .child(shifted_content)
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .child(probed_divider)
                            .child(probed_content)
                            .into_any_element()
                    };
                    card = card.child(body_el);
                }

                let mut any = card.into_any_element();
                let layout_id = any.request_layout(window, cx);
                ((layout_id, any), st)
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

pub const SHORTCUT_CHIP_REMOVE_WIDTH_PX: f32 = 24.0;
pub const SHORTCUT_CHIP_OUTER_OVERHEAD_NO_REMOVE_PX: f32 = 22.0;
pub const SHORTCUT_CHIP_OUTER_OVERHEAD_WITH_REMOVE_PX: f32 = 43.0;

pub(crate) fn shortcut_chip_target_outer_width(
    label_width_px: f32,
    recording: bool,
    has_remove_action: bool,
) -> f32 {
    let overhead = if !recording && has_remove_action {
        SHORTCUT_CHIP_OUTER_OVERHEAD_WITH_REMOVE_PX
    } else {
        SHORTCUT_CHIP_OUTER_OVERHEAD_NO_REMOVE_PX
    };
    (label_width_px + overhead).max(overhead)
}

const CHIP_WIDTH_SETTLE_POS_EPSILON_PX: f32 = 0.35;
const CHIP_WIDTH_SETTLE_VEL_EPSILON_PX: f32 = 4.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChipWidthSignature {
    label: SharedString,
    recording: bool,
    has_remove_action: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ChipWidthSpringState {
    last_sig: Option<ChipWidthSignature>,
    target_outer_w: Option<f32>,
    waiting_for_measure: bool,
    spring: SpringState,
    initialized_spring: bool,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl ChipWidthSpringState {
    pub fn new() -> Self {
        Self {
            last_sig: None,
            target_outer_w: None,
            waiting_for_measure: false,
            spring: SpringState::default(),
            initialized_spring: false,
            settled: true,
            was_animating: false,
            updated_at: Instant::now(),
        }
    }

    pub fn step(
        &mut self,
        label: &SharedString,
        recording: bool,
        has_remove_action: bool,
        measured_label_w: Option<f32>,
        now: Instant,
        reduce_motion: bool,
    ) -> (Option<f32>, bool) {
        let sig = ChipWidthSignature {
            label: label.clone(),
            recording,
            has_remove_action,
        };

        if reduce_motion {
            self.last_sig = Some(sig);
            self.waiting_for_measure = false;
            if let Some(lw) = measured_label_w
                && lw > 0.5
            {
                let tw = shortcut_chip_target_outer_width(lw, recording, has_remove_action);
                self.target_outer_w = Some(tw);
                self.spring = SpringState {
                    position: tw,
                    velocity: 0.0,
                };
                self.initialized_spring = true;
            }
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (None, true);
        }

        if self.last_sig.is_none() {
            self.last_sig = Some(sig);
            self.waiting_for_measure = false;
            if let Some(lw) = measured_label_w
                && lw > 0.5
            {
                let tw = shortcut_chip_target_outer_width(lw, recording, has_remove_action);
                self.target_outer_w = Some(tw);
                self.spring = SpringState {
                    position: tw,
                    velocity: 0.0,
                };
                self.initialized_spring = true;
            }
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (None, true);
        }

        if self.last_sig.as_ref() != Some(&sig) {
            if !self.initialized_spring
                && let (Some(prev_sig), Some(prev_lw)) = (&self.last_sig, measured_label_w)
                && prev_lw > 0.5
            {
                let prev_w = shortcut_chip_target_outer_width(
                    prev_lw,
                    prev_sig.recording,
                    prev_sig.has_remove_action,
                );
                self.spring = SpringState {
                    position: prev_w,
                    velocity: 0.0,
                };
                self.initialized_spring = true;
            }
            self.last_sig = Some(sig);
            if self.initialized_spring {
                self.waiting_for_measure = true;
                self.settled = false;
                self.was_animating = true;
                self.updated_at = now;
                return (Some(self.spring.position.max(1.0)), false);
            }
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (None, true);
        }

        if let Some(lw) = measured_label_w
            && lw > 0.5
        {
            let tw = shortcut_chip_target_outer_width(lw, recording, has_remove_action);
            self.target_outer_w = Some(tw);
            if !self.initialized_spring {
                self.spring = SpringState {
                    position: tw,
                    velocity: 0.0,
                };
                self.initialized_spring = true;
            } else if self.settled {
                self.spring.position = tw;
            }
        }
        self.waiting_for_measure = false;

        if !self.settled {
            let Some(target_w) = self.target_outer_w else {
                self.settled = true;
                self.was_animating = false;
                self.updated_at = now;
                return (None, true);
            };
            let raw_dt = now
                .saturating_duration_since(self.updated_at)
                .as_secs_f32()
                .min(0.05);
            let dt = if self.was_animating {
                raw_dt
            } else {
                raw_dt.min(1.0 / 60.0)
            };
            self.updated_at = now;
            let cfg = spring_for_duration_ms(190, 1.0).unwrap_or_else(effects_standard_spring);
            if dt > 0.0 {
                self.spring = cfg.step(self.spring, target_w, dt);
            }
            if (self.spring.position - target_w).abs() <= CHIP_WIDTH_SETTLE_POS_EPSILON_PX
                && self.spring.velocity.abs() <= CHIP_WIDTH_SETTLE_VEL_EPSILON_PX
            {
                self.spring = SpringState {
                    position: target_w,
                    velocity: 0.0,
                };
                self.settled = true;
                self.was_animating = false;
                return (None, true);
            }
            self.was_animating = true;
            return (Some(self.spring.position.max(1.0)), false);
        }

        self.updated_at = now;
        self.was_animating = false;
        (None, true)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ChipSlotKind {
    Empty,
    Binding(String),
    AppendRecording,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChipSlotRecord {
    pub uid: u64,
    pub kind: ChipSlotKind,
    pub frozen_label: SharedString,
    pub frozen_has_remove: bool,
    pub frozen_muted: bool,
    pub frozen_recording: bool,
    pub animate_on_mount: bool,
    pub closing: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ShortcutChipSlotReconciler {
    initialized: bool,
    next_uid: u64,
    slots: Vec<ChipSlotRecord>,
}

impl ShortcutChipSlotReconciler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn slots(&self) -> &[ChipSlotRecord] {
        &self.slots
    }

    fn new_slot(&mut self, kind: ChipSlotKind, animate_on_mount: bool) -> ChipSlotRecord {
        self.next_uid += 1;
        ChipSlotRecord {
            uid: self.next_uid,
            kind,
            frozen_label: SharedString::default(),
            frozen_has_remove: false,
            frozen_muted: false,
            frozen_recording: false,
            animate_on_mount,
            closing: false,
        }
    }

    pub fn prune_settled_closed(&mut self, closed_uids: &[u64]) {
        if !closed_uids.is_empty() {
            self.slots
                .retain(|s| !(s.closing && closed_uids.contains(&s.uid)));
        }
    }

    pub fn update_frozen_visuals(
        &mut self,
        uid: u64,
        label: SharedString,
        has_remove: bool,
        muted: bool,
        recording: bool,
    ) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.uid == uid) {
            slot.frozen_label = label;
            slot.frozen_has_remove = has_remove;
            slot.frozen_muted = muted;
            slot.frozen_recording = recording;
        }
    }

    pub fn reconcile(&mut self, bindings: &[String], has_append_recording: bool) {
        if !self.initialized {
            self.initialized = true;
            if bindings.is_empty() {
                let s = self.new_slot(ChipSlotKind::Empty, false);
                self.slots.push(s);
            } else {
                for b in bindings {
                    let s = self.new_slot(ChipSlotKind::Binding(b.clone()), false);
                    self.slots.push(s);
                }
                if has_append_recording {
                    let s = self.new_slot(ChipSlotKind::AppendRecording, false);
                    self.slots.push(s);
                }
            }
            return;
        }

        let live_indices: Vec<usize> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| (!s.closing).then_some(i))
            .collect();

        if bindings.is_empty() {
            if let Some(&empty_idx) = live_indices
                .iter()
                .find(|&&i| self.slots[i].kind == ChipSlotKind::Empty)
            {
                for &i in &live_indices {
                    if i != empty_idx {
                        self.slots[i].closing = true;
                    }
                }
            } else if let Some(&first_binding_idx) = live_indices
                .iter()
                .find(|&&i| matches!(self.slots[i].kind, ChipSlotKind::Binding(_)))
            {
                self.slots[first_binding_idx].kind = ChipSlotKind::Empty;
                for &i in &live_indices {
                    if i != first_binding_idx {
                        self.slots[i].closing = true;
                    }
                }
            } else {
                for &i in &live_indices {
                    self.slots[i].closing = true;
                }
                let s = self.new_slot(ChipSlotKind::Empty, true);
                self.slots.push(s);
            }
            return;
        }

        if live_indices.len() == 1 && self.slots[live_indices[0]].kind == ChipSlotKind::Empty {
            let idx0 = live_indices[0];
            self.slots[idx0].kind = ChipSlotKind::Binding(bindings[0].clone());
            for (insert_at, b) in (idx0 + 1..).zip(bindings.iter().skip(1)) {
                let s = self.new_slot(ChipSlotKind::Binding(b.clone()), true);
                self.slots.insert(insert_at, s);
            }
            if has_append_recording {
                let s = self.new_slot(ChipSlotKind::AppendRecording, true);
                self.slots.push(s);
            }
            return;
        }

        for &i in &live_indices {
            if self.slots[i].kind == ChipSlotKind::Empty {
                self.slots[i].closing = true;
            }
        }

        let live_binding_slots: Vec<usize> = live_indices
            .iter()
            .copied()
            .filter(|&i| matches!(self.slots[i].kind, ChipSlotKind::Binding(_)))
            .collect();
        let live_append_slot: Option<usize> = live_indices
            .iter()
            .copied()
            .find(|&i| self.slots[i].kind == ChipSlotKind::AppendRecording);

        let m = bindings.len();
        let mut target_to_slot: Vec<Option<usize>> = vec![None; m];
        let mut matched_slots: Vec<usize> = Vec::new();

        for (t_idx, b) in bindings.iter().enumerate() {
            if let Some(&s_idx) = live_binding_slots.iter().find(|&&s_idx| {
                !matched_slots.contains(&s_idx)
                    && matches!(&self.slots[s_idx].kind, ChipSlotKind::Binding(c) if c == b)
            }) {
                target_to_slot[t_idx] = Some(s_idx);
                matched_slots.push(s_idx);
            }
        }

        for (t_idx, b) in bindings.iter().enumerate() {
            if target_to_slot[t_idx].is_none()
                && let Some(&s_idx) = live_binding_slots.get(t_idx)
                && !matched_slots.contains(&s_idx)
            {
                self.slots[s_idx].kind = ChipSlotKind::Binding(b.clone());
                target_to_slot[t_idx] = Some(s_idx);
                matched_slots.push(s_idx);
            }
        }

        let mut append_promoted = false;
        if !has_append_recording
            && let Some(append_idx) = live_append_slot
            && let Some(t_idx) = (0..m).rev().find(|&ti| target_to_slot[ti].is_none())
        {
            self.slots[append_idx].kind = ChipSlotKind::Binding(bindings[t_idx].clone());
            target_to_slot[t_idx] = Some(append_idx);
            matched_slots.push(append_idx);
            append_promoted = true;
        }

        for &s_idx in &live_binding_slots {
            if !matched_slots.contains(&s_idx) {
                self.slots[s_idx].closing = true;
            }
        }

        for (t_idx, b) in bindings.iter().enumerate() {
            if target_to_slot[t_idx].is_none() {
                let insert_pos = if t_idx == 0 {
                    0
                } else if let Some(prev_slot_idx) = target_to_slot[t_idx - 1] {
                    prev_slot_idx + 1
                } else {
                    self.slots.len()
                };
                let new_rec = self.new_slot(ChipSlotKind::Binding(b.clone()), true);
                self.slots.insert(insert_pos, new_rec);
                for mapped in target_to_slot.iter_mut().flatten() {
                    if *mapped >= insert_pos {
                        *mapped += 1;
                    }
                }
                target_to_slot[t_idx] = Some(insert_pos);
            }
        }

        let current_live_append = if append_promoted {
            None
        } else {
            self.slots
                .iter()
                .position(|s| !s.closing && s.kind == ChipSlotKind::AppendRecording)
        };

        if has_append_recording {
            if current_live_append.is_none() {
                if let Some(last) = self.slots.last_mut()
                    && last.closing
                    && last.kind == ChipSlotKind::AppendRecording
                {
                    last.closing = false;
                } else {
                    let s = self.new_slot(ChipSlotKind::AppendRecording, true);
                    self.slots.push(s);
                }
            }
        } else if let Some(app_idx) = current_live_append {
            self.slots[app_idx].closing = true;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShortcutChipVisuals {
    pub bg: Hsla,
    pub fg: Hsla,
    pub outer_border: Hsla,
    pub remove_width_px: f32,
    pub remove_opacity: f32,
}

pub(crate) fn resolve_shortcut_chip_visuals(
    p: UiPalette,
    muted: bool,
    has_remove_action: bool,
    frame: MotionFrame,
    change_pulse: f32,
) -> ShortcutChipVisuals {
    let active_t = frame.active.clamp(0.0, 1.0);
    let hover_t = frame.hover.clamp(0.0, 1.0);
    let pulse_t = change_pulse.clamp(0.0, 1.0);
    let emph = active_t.max(pulse_t * 0.85);
    let border_emph = active_t.max(pulse_t);

    let rec_bg = lerp_hsla(p.control_bg, p.accent_bg, 0.26);
    let rec_hover_bg = lerp_hsla(p.control_hover_bg, p.accent_bg, 0.34);
    let base_fg = if muted {
        lerp_hsla(p.text_muted, p.text_primary, active_t)
    } else {
        p.text_primary
    };

    let idle_bg = lerp_hsla(p.control_bg, p.control_hover_bg, hover_t);
    let active_bg = lerp_hsla(rec_bg, rec_hover_bg, hover_t);
    let bg = apply_press_tint(lerp_hsla(idle_bg, active_bg, emph), frame.press);
    let fg = lerp_hsla(
        lerp_hsla(base_fg, p.text_strong, hover_t),
        p.text_strong,
        emph,
    );
    let outer_border = lerp_hsla(p.control_border, p.accent_border, border_emph);

    let rem_vis = if has_remove_action {
        (1.0 - active_t).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ShortcutChipVisuals {
        bg,
        fg,
        outer_border,
        remove_width_px: SHORTCUT_CHIP_REMOVE_WIDTH_PX * rem_vis,
        remove_opacity: rem_vis,
    }
}

pub(crate) struct ChipValuePulseState {
    last_steady_label: Option<SharedString>,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl ChipValuePulseState {
    pub fn new() -> Self {
        Self {
            last_steady_label: None,
            spring: SpringState::default(),
            settled: true,
            was_animating: false,
            updated_at: Instant::now(),
        }
    }

    pub fn step(
        &mut self,
        label: &SharedString,
        recording: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, bool) {
        if reduce_motion {
            if recording {
                if self.last_steady_label.is_none() {
                    self.last_steady_label = Some(SharedString::from("__new_append__"));
                }
            } else {
                self.last_steady_label = Some(label.clone());
            }
            self.spring = SpringState::default();
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (0.0, true);
        }

        if recording {
            if self.last_steady_label.is_none() {
                self.last_steady_label = Some(SharedString::from("__new_append__"));
            }
        } else {
            match &self.last_steady_label {
                None => {
                    self.last_steady_label = Some(label.clone());
                }
                Some(prev) if prev != label => {
                    self.last_steady_label = Some(label.clone());
                    self.spring = SpringState {
                        position: 1.0,
                        velocity: 0.0,
                    };
                    self.settled = false;
                    self.was_animating = false;
                    self.updated_at = now;
                    return (1.0, false);
                }
                Some(_) => {}
            }
        }

        if !self.settled {
            let raw_dt = now
                .saturating_duration_since(self.updated_at)
                .as_secs_f32()
                .min(0.05);
            let dt = if self.was_animating {
                raw_dt
            } else {
                raw_dt.min(1.0 / 60.0)
            };
            let cfg = effects_standard_spring();
            if dt > 0.0 {
                self.spring = cfg.step(self.spring, 0.0, dt);
            }
            if cfg.is_settled(self.spring, 0.0, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState::default();
                self.settled = true;
            }
        }
        self.updated_at = now;
        self.was_animating = !self.settled;
        (self.spring.position.clamp(0.0, 1.0), self.settled)
    }
}

pub(crate) struct ShortcutRowBorderMotionState {
    recording_spring: SpringState,
    conflict_spring: SpringState,
    was_animating: bool,
    updated_at: Instant,
}

impl ShortcutRowBorderMotionState {
    pub fn new(recording: bool, conflict: bool, now: Instant) -> Self {
        Self {
            recording_spring: SpringState {
                position: if recording { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            conflict_spring: SpringState {
                position: if conflict { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            was_animating: false,
            updated_at: now,
        }
    }

    pub fn step(
        &mut self,
        p: UiPalette,
        recording: bool,
        conflict: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> (Hsla, bool) {
        let rec_target = if recording { 1.0 } else { 0.0 };
        let conf_target = if conflict { 1.0 } else { 0.0 };

        let settled = if reduce_motion {
            self.recording_spring = SpringState {
                position: rec_target,
                velocity: 0.0,
            };
            self.conflict_spring = SpringState {
                position: conf_target,
                velocity: 0.0,
            };
            true
        } else {
            let raw_dt = now
                .saturating_duration_since(self.updated_at)
                .as_secs_f32()
                .min(0.05);
            let dt = if self.was_animating {
                raw_dt
            } else {
                raw_dt.min(1.0 / 60.0)
            };
            let cfg = effects_standard_spring();
            if dt > 0.0 {
                self.recording_spring = cfg.step(self.recording_spring, rec_target, dt);
                self.conflict_spring = cfg.step(self.conflict_spring, conf_target, dt);
            }
            let rec_done = cfg.is_settled(self.recording_spring, rec_target, SPRING_SETTLE_EPSILON);
            if rec_done {
                self.recording_spring = SpringState {
                    position: rec_target,
                    velocity: 0.0,
                };
            }
            let conf_done =
                cfg.is_settled(self.conflict_spring, conf_target, SPRING_SETTLE_EPSILON);
            if conf_done {
                self.conflict_spring = SpringState {
                    position: conf_target,
                    velocity: 0.0,
                };
            }
            rec_done && conf_done
        };
        self.updated_at = now;
        self.was_animating = !settled;

        let conflict_border = lerp_hsla(p.card_border, p.danger_border, 0.65);
        let rec_c = lerp_hsla(
            p.card_border,
            p.accent_border,
            self.recording_spring.position.clamp(0.0, 1.0),
        );
        let c = lerp_hsla(
            rec_c,
            conflict_border,
            self.conflict_spring.position.clamp(0.0, 1.0),
        );
        (c, settled)
    }
}

struct ShortcutChipElementState {
    pulse: ChipValuePulseState,
    width: ChipWidthSpringState,
    label_w_cell: Rc<Cell<Option<f32>>>,
}

pub struct ShortcutChip {
    id: ElementId,
    label: SharedString,
    recording: bool,
    muted: bool,
    palette: UiPalette,
    on_click: Option<ClickHandler>,
    on_remove: Option<(ElementId, ClickHandler)>,
}

impl ShortcutChip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            recording: false,
            muted: false,
            palette: UiPalette::default(),
            on_click: None,
            on_remove: None,
        }
    }

    pub fn recording(mut self, recording: bool) -> Self {
        self.recording = recording;
        self
    }

    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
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

    pub fn on_remove(
        mut self,
        remove_id: impl Into<ElementId>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_remove = Some((remove_id.into(), Box::new(handler)));
        self
    }
}

impl Element for ShortcutChip {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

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
        let p = self.palette;
        let id = self.id.clone();
        let main_id = ElementId::NamedChild(Arc::new(id.clone()), SharedString::from("main"));
        let label = self.label.clone();
        let recording = self.recording;
        let muted = self.muted;
        let on_click = self.on_click.take();
        let on_remove = self.on_remove.take();
        let has_remove_action = on_remove.is_some();
        let reduce_motion = cx.reduce_motion();

        window.with_element_state(
            global_id.expect("ShortcutChip has ElementId"),
            |state: Option<ShortcutChipElementState>, window| {
                let now = Instant::now();
                let mut st = state.unwrap_or_else(|| ShortcutChipElementState {
                    pulse: ChipValuePulseState::new(),
                    width: ChipWidthSpringState::new(),
                    label_w_cell: Rc::new(Cell::new(None)),
                });
                let (pulse, pulse_settled) = st.pulse.step(&label, recording, now, reduce_motion);
                let (explicit_outer_w, width_settled) = st.width.step(
                    &label,
                    recording,
                    has_remove_action,
                    st.label_w_cell.get(),
                    now,
                    reduce_motion,
                );
                if !pulse_settled || !width_settled {
                    window.request_animation_frame();
                }

                let cell_probe = st.label_w_cell.clone();
                let motion = InteractiveMotion::new(main_id.clone(), move |frame| {
                    let vis =
                        resolve_shortcut_chip_visuals(p, muted, has_remove_action, frame, pulse);
                    let show_rem_slot = vis.remove_width_px > 0.25 && on_remove.is_some();
                    let right_pad = if has_remove_action {
                        7.0 + 3.0 * frame.active.clamp(0.0, 1.0)
                    } else {
                        10.0
                    };

                    let probed_label = BoundsProbe::new(
                        div().flex_shrink_0().child(UiLabel::new(label)),
                        move |b| {
                            let w = f32::from(b.size.width);
                            if w > 0.5 {
                                cell_probe.set(Some(w));
                            }
                        },
                    );

                    let mut btn = div()
                        .id(main_id)
                        .h(px(28.0))
                        .pl(px(10.0))
                        .pr(px(right_pad))
                        .flex()
                        .flex_row()
                        .items_center()
                        .bg(vis.bg)
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(vis.fg);

                    if explicit_outer_w.is_some() {
                        btn = btn.flex_1().min_w(px(0.0)).child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .overflow_hidden()
                                .child(probed_label),
                        );
                    } else {
                        btn = btn
                            .flex_shrink_0()
                            .child(div().flex().flex_row().items_center().child(probed_label));
                    }

                    if show_rem_slot {
                        btn = btn.rounded_l(px(5.0));
                    } else {
                        btn = btn.rounded(px(5.0));
                    }

                    if let Some(handler) = on_click {
                        btn = btn.on_click(handler);
                    }

                    let mut shell = div()
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(vis.outer_border)
                        .bg(vis.bg)
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(btn);

                    if let Some(w_px) = explicit_outer_w {
                        shell = shell.w(px(w_px));
                    }

                    if show_rem_slot && let Some((rem_id, rem_handler)) = on_remove {
                        let rem_btn = InteractiveMotion::new(rem_id.clone(), move |rframe| {
                            let bg = apply_press_tint(
                                lerp_hsla(p.control_bg, p.control_hover_bg, rframe.hover),
                                rframe.press,
                            );
                            let fg = lerp_hsla(p.text_muted, p.text_strong, rframe.hover);
                            div()
                                .id(rem_id)
                                .w(px(SHORTCUT_CHIP_REMOVE_WIDTH_PX))
                                .h(px(28.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_r(px(5.0))
                                .border_l_1()
                                .border_color(p.control_border.opacity(vis.remove_opacity))
                                .bg(bg)
                                .text_color(fg.opacity(vis.remove_opacity))
                                .child(VectorIcon::new(IconGlyph::Close).size(11.0))
                                .on_click(rem_handler)
                        });
                        shell = shell.child(
                            div()
                                .w(px(vis.remove_width_px))
                                .h(px(28.0))
                                .flex_shrink_0()
                                .overflow_hidden()
                                .opacity(vis.remove_opacity)
                                .child(rem_btn),
                        );
                    }

                    shell
                })
                .active(recording);

                let mut any = motion.into_any_element();
                let layout_id = any.request_layout(window, cx);
                ((layout_id, any), st)
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

pub struct ShortcutConflictBanner {
    pub message: SharedString,
    pub replace_id: ElementId,
    pub replace_label: SharedString,
    pub on_replace: ClickHandler,
    pub cancel_id: ElementId,
    pub cancel_label: SharedString,
    pub on_cancel: ClickHandler,
}

#[derive(Clone)]
struct CachedConflictVisuals {
    message: SharedString,
    replace_id: ElementId,
    replace_label: SharedString,
    cancel_id: ElementId,
    cancel_label: SharedString,
}

pub struct ShortcutBindingChipSpec {
    pub canonical: String,
    pub label: SharedString,
    pub recording: bool,
    pub on_click: ClickHandler,
    pub on_remove: ClickHandler,
}

pub struct ShortcutEmptyChipSpec {
    pub label: SharedString,
    pub muted: bool,
    pub recording: bool,
    pub on_click: ClickHandler,
}

pub struct ShortcutAppendChipSpec {
    pub label: SharedString,
    pub on_click: ClickHandler,
}

struct ShortcutRowElementState {
    border: ShortcutRowBorderMotionState,
    controls_height: AutoHeightSpringState,
    controls_height_cell: Rc<Cell<Option<f32>>>,
    last_conflict: Option<CachedConflictVisuals>,
    reconciler: ShortcutChipSlotReconciler,
    settled_closed_uids: Rc<RefCell<Vec<u64>>>,
}

#[doc(hidden)]
pub struct ShortcutRowLayoutState {
    child: AnyElement,
    controls_height_cell: Rc<Cell<Option<f32>>>,
    active_target_h: Option<f32>,
    reduce_motion: bool,
}

pub struct ShortcutActionRow {
    id: ElementId,
    title: SharedString,
    recording_active: bool,
    empty_chip: Option<ShortcutEmptyChipSpec>,
    binding_chips: Vec<ShortcutBindingChipSpec>,
    append_chip: Option<ShortcutAppendChipSpec>,
    trailing_controls: Vec<AnyElement>,
    end_controls: Vec<AnyElement>,
    conflict: Option<ShortcutConflictBanner>,
    palette: UiPalette,
}

impl ShortcutActionRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            recording_active: false,
            empty_chip: None,
            binding_chips: Vec::new(),
            append_chip: None,
            trailing_controls: Vec::new(),
            end_controls: Vec::new(),
            conflict: None,
            palette: UiPalette::default(),
        }
    }

    pub fn recording_active(mut self, active: bool) -> Self {
        self.recording_active = active;
        self
    }

    pub fn empty_chip(mut self, spec: ShortcutEmptyChipSpec) -> Self {
        self.empty_chip = Some(spec);
        self
    }

    pub fn binding_chip(mut self, spec: ShortcutBindingChipSpec) -> Self {
        self.binding_chips.push(spec);
        self
    }

    pub fn append_chip(mut self, spec: ShortcutAppendChipSpec) -> Self {
        self.append_chip = Some(spec);
        self
    }

    pub fn control(mut self, element: impl IntoElement) -> Self {
        self.trailing_controls.push(element.into_any_element());
        self
    }

    /// Places a control in a pinned slot at the far right edge of the row, vertically centered
    /// across all wrapped chip lines (used for the per-row Reset button).
    pub fn end_control(mut self, element: impl IntoElement) -> Self {
        self.end_controls.push(element.into_any_element());
        self
    }

    pub fn conflict(mut self, banner: ShortcutConflictBanner) -> Self {
        self.conflict = Some(banner);
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

fn render_conflict_banner_box(
    p: UiPalette,
    cached: CachedConflictVisuals,
    on_replace: Option<ClickHandler>,
    on_cancel: Option<ClickHandler>,
) -> gpui::Div {
    let CachedConflictVisuals {
        message,
        replace_id,
        replace_label,
        cancel_id,
        cancel_label,
    } = cached;
    let banner_bg = lerp_hsla(p.card_bg, p.danger_bg, 0.28);
    let banner_border = lerp_hsla(p.card_border, p.danger_border, 0.55);

    let mut replace_btn = Button::new(replace_id, replace_label)
        .primary()
        .size(ButtonSize::Sm)
        .palette(p);
    if let Some(cb) = on_replace {
        replace_btn = replace_btn.on_click(cb);
    }

    let mut cancel_btn = Button::new(cancel_id, cancel_label)
        .size(ButtonSize::Sm)
        .palette(p);
    if let Some(cb) = on_cancel {
        cancel_btn = cancel_btn.on_click(cb);
    }

    div()
        .w_full()
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(7.0))
        .bg(banner_bg)
        .border_1()
        .border_color(banner_border)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(p.danger_text)
                .child(message),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(replace_btn)
                .child(cancel_btn),
        )
}

impl Element for ShortcutActionRow {
    type RequestLayoutState = ShortcutRowLayoutState;
    type PrepaintState = ();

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
        let p = self.palette;
        let base_id = self.id.clone();
        let title = self.title.clone();
        let recording_active = self.recording_active;
        let mut empty_chip = self.empty_chip.take();
        let mut binding_specs: Vec<Option<ShortcutBindingChipSpec>> =
            self.binding_chips.drain(..).map(Some).collect();
        let mut append_chip = self.append_chip.take();
        let trailing_controls: Vec<AnyElement> = std::mem::take(&mut self.trailing_controls);
        let end_controls: Vec<AnyElement> = std::mem::take(&mut self.end_controls);
        let conflict = self.conflict.take();
        let has_conflict = conflict.is_some();
        let reduce_motion = cx.reduce_motion();

        let canonical_list: Vec<String> = binding_specs
            .iter()
            .filter_map(|s| s.as_ref().map(|b| b.canonical.clone()))
            .collect();
        let has_append_recording = append_chip.is_some();

        window.with_element_state(
            global_id.expect("ShortcutActionRow has ElementId"),
            |state: Option<ShortcutRowElementState>, window| {
                let now = Instant::now();
                let mut st = state.unwrap_or_else(|| ShortcutRowElementState {
                    border: ShortcutRowBorderMotionState::new(recording_active, has_conflict, now),
                    controls_height: AutoHeightSpringState::new(now),
                    controls_height_cell: Rc::new(Cell::new(None)),
                    last_conflict: None,
                    reconciler: ShortcutChipSlotReconciler::new(),
                    settled_closed_uids: Rc::new(RefCell::new(Vec::new())),
                });

                let (border_color, border_settled) =
                    st.border
                        .step(p, recording_active, has_conflict, now, reduce_motion);
                let (explicit_controls_h, height_settled) =
                    st.controls_height
                        .step(st.controls_height_cell.get(), now, reduce_motion);
                let active_target_h = st.controls_height.target_height_px();
                if !border_settled || !height_settled {
                    window.request_animation_frame();
                }

                {
                    let mut closed = st.settled_closed_uids.borrow_mut();
                    if !closed.is_empty() {
                        st.reconciler.prune_settled_closed(&closed);
                        closed.clear();
                    }
                }
                st.reconciler
                    .reconcile(&canonical_list, has_append_recording);

                let mut controls_row = div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap_y(px(6.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

                let slot_snapshots: Vec<ChipSlotRecord> = st.reconciler.slots().to_vec();
                for slot in slot_snapshots {
                    let uid = slot.uid;
                    let reveal_id = ElementId::NamedChild(
                        Arc::new(base_id.clone()),
                        SharedString::from(format!("slot-rev-{uid}")),
                    );
                    let chip_id = ElementId::NamedChild(
                        Arc::new(base_id.clone()),
                        SharedString::from(format!("slot-chip-{uid}")),
                    );
                    let rem_id = ElementId::NamedChild(
                        Arc::new(base_id.clone()),
                        SharedString::from(format!("slot-rem-{uid}")),
                    );

                    if !slot.closing {
                        let live_chip: Option<ShortcutChip> = match &slot.kind {
                            ChipSlotKind::Binding(target_canonical) => {
                                let found = binding_specs.iter_mut().find_map(|opt| {
                                    if opt
                                        .as_ref()
                                        .is_some_and(|s| s.canonical == *target_canonical)
                                    {
                                        opt.take()
                                    } else {
                                        None
                                    }
                                });
                                found.map(|spec| {
                                    st.reconciler.update_frozen_visuals(
                                        uid,
                                        spec.label.clone(),
                                        true,
                                        false,
                                        spec.recording,
                                    );
                                    ShortcutChip::new(chip_id, spec.label)
                                        .recording(spec.recording)
                                        .palette(p)
                                        .on_click(spec.on_click)
                                        .on_remove(rem_id, spec.on_remove)
                                })
                            }
                            ChipSlotKind::Empty => empty_chip.take().map(|spec| {
                                st.reconciler.update_frozen_visuals(
                                    uid,
                                    spec.label.clone(),
                                    false,
                                    spec.muted,
                                    spec.recording,
                                );
                                ShortcutChip::new(chip_id, spec.label)
                                    .muted(spec.muted)
                                    .recording(spec.recording)
                                    .palette(p)
                                    .on_click(spec.on_click)
                            }),
                            ChipSlotKind::AppendRecording => append_chip.take().map(|spec| {
                                st.reconciler.update_frozen_visuals(
                                    uid,
                                    spec.label.clone(),
                                    false,
                                    false,
                                    true,
                                );
                                ShortcutChip::new(chip_id, spec.label)
                                    .recording(true)
                                    .palette(p)
                                    .on_click(spec.on_click)
                            }),
                        };

                        if let Some(chip) = live_chip {
                            controls_row = controls_row.child(
                                AnimatedHorizontalReveal::new(reveal_id, true, move || chip)
                                    .leading_gap_px(6.0)
                                    .animate_on_mount(slot.animate_on_mount),
                            );
                        }
                    } else {
                        let closed_sink = st.settled_closed_uids.clone();
                        let frozen_label = slot.frozen_label;
                        let frozen_muted = slot.frozen_muted;
                        let frozen_rec = slot.frozen_recording;
                        let frozen_rem = slot.frozen_has_remove;
                        controls_row = controls_row.child(
                            AnimatedHorizontalReveal::new(reveal_id, false, move || {
                                let mut chip = ShortcutChip::new(chip_id, frozen_label)
                                    .muted(frozen_muted)
                                    .recording(frozen_rec)
                                    .palette(p);
                                if frozen_rem {
                                    chip = chip.on_remove(rem_id, |_, _, _| {});
                                }
                                chip
                            })
                            .leading_gap_px(6.0)
                            .on_settled_closed(move || {
                                closed_sink.borrow_mut().push(uid);
                            }),
                        );
                    }
                }

                for ctrl in trailing_controls {
                    controls_row = controls_row.child(ctrl);
                }

                let height_probe_cell = st.controls_height_cell.clone();
                let probed_controls = BoundsProbe::new(controls_row, move |b| {
                    let h = f32::from(b.size.height);
                    if h > 0.5 {
                        height_probe_cell.set(Some(h));
                    }
                });
                let mut controls_viewport = div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(probed_controls);
                if let Some(h_px) = explicit_controls_h {
                    controls_viewport = controls_viewport.h(px(h_px)).overflow_hidden();
                }

                let mut right_side = div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(controls_viewport);
                for ctrl in end_controls {
                    right_side = right_side.child(ctrl);
                }

                let top_row = div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(260.0))
                            .text_size(px(16.0))
                            .line_height(px(22.0))
                            .text_color(p.text_strong)
                            .child(title),
                    )
                    .child(right_side);

                let mut active_handlers: Option<(ClickHandler, ClickHandler)> = None;
                if let Some(banner) = conflict {
                    st.last_conflict = Some(CachedConflictVisuals {
                        message: banner.message,
                        replace_id: banner.replace_id,
                        replace_label: banner.replace_label,
                        cancel_id: banner.cancel_id,
                        cancel_label: banner.cancel_label,
                    });
                    active_handlers = Some((banner.on_replace, banner.on_cancel));
                }

                let conflict_collapse_id = ElementId::NamedChild(
                    Arc::new(base_id.clone()),
                    SharedString::from("conflict-collapse"),
                );
                let mut card = div()
                    .id(base_id)
                    .w_full()
                    .px(px(16.0))
                    .py(px(12.0))
                    .flex()
                    .flex_col()
                    .rounded(px(10.0))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(border_color)
                    .child(top_row);

                if let Some(cached) = st.last_conflict.clone() {
                    card = card.child(
                        AnimatedCollapse::new(conflict_collapse_id, has_conflict, move || {
                            let (on_rep, on_can) = match active_handlers {
                                Some((r, c)) => (Some(r), Some(c)),
                                None => (None, None),
                            };
                            render_conflict_banner_box(p, cached, on_rep, on_can)
                        })
                        .top_gap_px(10.0),
                    );
                }

                let mut any = card.into_any_element();
                let layout_id = any.request_layout(window, cx);
                let layout_state = ShortcutRowLayoutState {
                    child: any,
                    controls_height_cell: st.controls_height_cell.clone(),
                    active_target_h,
                    reduce_motion,
                };
                ((layout_id, layout_state), st)
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        state.child.prepaint(window, cx);
        if AutoHeightSpringState::needs_reframe(
            state.active_target_h,
            state.controls_height_cell.get(),
            state.reduce_motion,
        ) {
            window.request_animation_frame();
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        state.child.paint(window, cx);
    }
}

pub type TextInputMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// Single-line native search input with leading search icon, animated focus border,
/// blinking caret, selection highlight, and animated clear button.
#[derive(IntoElement)]
pub struct SearchInput {
    id: ElementId,
    value: SharedString,
    placeholder: SharedString,
    focused: bool,
    cursor: usize,
    selection: std::ops::Range<usize>,
    caret_active_at: Instant,
    text_line: Option<Rc<RefCell<Option<ShapedLine>>>>,
    text_origin_x: Option<Rc<RefCell<f32>>>,
    palette: UiPalette,
    on_mouse_down: Option<TextInputMouseDownHandler>,
    on_clear: Option<ClickHandler>,
}

impl SearchInput {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        let value = value.into();
        let len = value.len();
        Self {
            id: id.into(),
            value,
            placeholder: SharedString::default(),
            focused: false,
            cursor: len,
            selection: len..len,
            caret_active_at: Instant::now(),
            text_line: None,
            text_origin_x: None,
            palette: UiPalette::dark(),
            on_mouse_down: None,
            on_clear: None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn cursor(mut self, cursor: usize) -> Self {
        self.cursor = cursor;
        self
    }

    pub fn selection(mut self, selection: std::ops::Range<usize>) -> Self {
        self.selection = selection;
        self
    }

    pub fn caret_active_at(mut self, at: Instant) -> Self {
        self.caret_active_at = at;
        self
    }

    pub fn text_metrics(
        mut self,
        line: Rc<RefCell<Option<ShapedLine>>>,
        origin_x: Rc<RefCell<f32>>,
    ) -> Self {
        self.text_line = Some(line);
        self.text_origin_x = Some(origin_x);
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_mouse_down(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_down = Some(Box::new(handler));
        self
    }

    pub fn on_clear(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_clear = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for SearchInput {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let SearchInput {
            id,
            value,
            placeholder,
            focused,
            cursor,
            selection,
            caret_active_at,
            text_line,
            text_origin_x,
            palette,
            on_mouse_down,
            on_clear,
        } = self;

        let is_empty = value.is_empty();
        let display_text: SharedString = if is_empty { placeholder } else { value };
        let show_clear = !is_empty && on_clear.is_some();
        let clear_id = ElementId::Name(SharedString::from(format!("{id:?}-clear")));
        let clear_reveal_id = ElementId::Name(SharedString::from(format!("{id:?}-clear-reveal")));

        let cursor_clamped = cursor.min(display_text.len());
        let sel_start = selection.start.min(display_text.len());
        let sel_end = selection.end.min(display_text.len());

        let text_canvas = canvas(
            |_bounds, _window, _cx| {},
            move |bounds, (), window, cx| {
                let font_size = px(14.0);
                let line_height = px(20.0);
                let text_color = if is_empty {
                    palette.text_muted
                } else {
                    palette.text_primary
                };
                let text_style = window.text_style();
                let run = TextRun {
                    len: display_text.len(),
                    font: text_style.font(),
                    color: text_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line =
                    window
                        .text_system()
                        .shape_line(display_text.clone(), font_size, &[run], None);
                let delta_y = resolve_optical_baseline_delta(
                    line.ascent,
                    line.descent,
                    font_size,
                    line.runs.first().map(|r| r.font_id),
                    window,
                );
                let box_y =
                    bounds.origin.y + ((bounds.size.height - line_height) * 0.5).max(px(0.0));
                let text_origin = point(bounds.origin.x, box_y + delta_y);

                if let Some(ref origin_cell) = text_origin_x {
                    *origin_cell.borrow_mut() = f32::from(bounds.origin.x);
                }

                if focused && !is_empty && sel_start != sel_end {
                    let start_x = line.x_for_index(sel_start);
                    let end_x = line.x_for_index(sel_end);
                    let sel_bounds = Bounds::new(
                        point(bounds.origin.x + start_x, box_y),
                        size((end_x - start_x).max(px(2.0)), line_height),
                    );
                    window.paint_quad(fill(sel_bounds, palette.accent_bg.opacity(0.35)));
                }

                let _ = line.paint(text_origin, line_height, TextAlign::Left, None, window, cx);

                if focused {
                    let reduce_motion = cx.reduce_motion();
                    let alpha = caret_blink_alpha(
                        Instant::now().saturating_duration_since(caret_active_at),
                        reduce_motion,
                    );
                    let caret_x = if is_empty {
                        px(0.0)
                    } else {
                        line.x_for_index(cursor_clamped)
                    };
                    let caret_bounds = Bounds::new(
                        point(bounds.origin.x + caret_x, box_y + px(1.0)),
                        size(px(1.5), (line_height - px(2.0)).max(px(12.0))),
                    );
                    window.paint_quad(fill(caret_bounds, palette.link_hover.opacity(alpha)));
                    if !reduce_motion {
                        window.request_animation_frame();
                    }
                }

                if let Some(ref line_cell) = text_line {
                    if is_empty {
                        *line_cell.borrow_mut() = None;
                    } else {
                        *line_cell.borrow_mut() = Some(line);
                    }
                }
            },
        )
        .w_full()
        .h(px(22.0));

        let clear_wrap = AnimatedHorizontalReveal::new(clear_reveal_id, show_clear, move || {
            let mut btn = IconButton::new(clear_id, IconGlyph::Close)
                .box_size(20.0)
                .icon_size(12.0)
                .ghost()
                .palette(palette);
            if let Some(cb) = on_clear {
                btn = btn.on_click(cb);
            }
            div()
                .flex_shrink_0()
                .cursor_default()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(btn)
        })
        .leading_gap_px(4.0);

        let bg_rest = palette.card_bg;
        let bg_hover = lerp_hsla(palette.card_bg, palette.card_hover_bg, 0.55);
        let border_rest = palette.card_border;
        let border_focus = palette.accent_border;

        InteractiveMotion::new(id.clone(), move |frame: MotionFrame| {
            let bg = lerp_hsla(bg_rest, bg_hover, frame.hover.max(frame.active * 0.4));
            let border = lerp_hsla(border_rest, border_focus, frame.active);
            let icon_color = lerp_hsla(palette.text_muted, palette.text_primary, frame.active);

            let mut row = div()
                .id(id)
                .w_full()
                .h(px(34.0))
                .px(px(10.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .rounded(px(8.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .overflow_hidden()
                .cursor_text()
                .child(
                    div().flex_shrink_0().child(
                        VectorIcon::new(IconGlyph::Search)
                            .size(14.0)
                            .color(icon_color),
                    ),
                )
                .child(div().flex_1().min_w(px(0.0)).child(text_canvas))
                .child(clear_wrap);

            if let Some(handler) = on_mouse_down {
                row = row.on_mouse_down(MouseButton::Left, handler);
            }

            row
        })
        .active(focused)
        .pressable(false)
        .hover_spring(Some(effects_fast_spring()))
        .active_spring(Some(effects_fast_spring()))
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
    fn popup_menu_reserves_leading_gutter_only_when_any_item_has_check_or_icon() {
        let plain = vec![MenuItem::new("a", "Open"), MenuItem::new("b", "Close")];
        assert!(!menu_should_reserve_leading_slot(&plain));

        let with_unchecked = vec![
            MenuItem::new("a", "Open"),
            MenuItem::new("b", "Hide when empty").checked(false),
        ];
        assert!(menu_should_reserve_leading_slot(&with_unchecked));

        let with_checked = vec![
            MenuItem::new("a", "Open"),
            MenuItem::new("b", "Pin").checked(true),
        ];
        assert!(menu_should_reserve_leading_slot(&with_checked));

        let with_icon = vec![
            MenuItem::new("a", "Open").icon(IconGlyph::Globe),
            MenuItem::new("b", "Customize"),
        ];
        assert!(menu_should_reserve_leading_slot(&with_icon));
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

    #[test]
    fn scrollbar_mode_defaults_to_permanent_fluent_unless_explicitly_overridden() {
        assert_eq!(parse_overlay_scrollbar_override("1"), Some(true));
        assert_eq!(parse_overlay_scrollbar_override(" true "), Some(true));
        assert_eq!(parse_overlay_scrollbar_override("0"), Some(false));
        assert_eq!(parse_overlay_scrollbar_override("FALSE"), Some(false));
        assert_eq!(parse_overlay_scrollbar_override("auto"), None);

        // Permanent Vivaldi-style Fluent scrollbar (`overlay == false`) is the default everywhere
        // when no explicit test override is set.
        if std::env::var_os("VETRA_TEST_OVERLAY_SCROLLBARS").is_none() {
            assert!(!system_prefers_overlay_scrollbars());
        }
    }

    #[test]
    fn fluent_scrollbar_layout_matches_chromium_overlay_and_classic_dimensions_without_vertical_jump()
     {
        assert_eq!(
            compute_fluent_scrollbar_layout(600.0, 0.0, 0.0, true, 0.0, false),
            None
        );

        let minimal = compute_fluent_scrollbar_layout(600.0, 600.0, -300.0, true, 0.0, false)
            .expect("expected overlay minimal layout");
        let expanded = compute_fluent_scrollbar_layout(600.0, 600.0, -300.0, true, 1.0, false)
            .expect("expected overlay expanded layout");
        let pressed = compute_fluent_scrollbar_layout(600.0, 600.0, -300.0, true, 1.0, true)
            .expect("expected overlay pressed layout");
        let classic = compute_fluent_scrollbar_layout(600.0, 600.0, -300.0, false, 0.0, false)
            .expect("expected classic layout");

        assert_eq!(minimal.strip_width_px, 15.0);
        assert_eq!(minimal.capsule_inset_px, 1.0);
        assert_eq!(minimal.capsule_width_px, 13.0);
        assert_eq!(minimal.button_height_px, 18.0);
        assert!((minimal.thumb_width_px - 4.0).abs() < 0.01);
        assert!((expanded.thumb_width_px - 9.0).abs() < 0.01);
        assert!((expanded.thumb_right_offset_px - 3.0).abs() < 0.01);
        assert!((pressed.thumb_width_px - 10.0).abs() < 0.01);
        assert!((pressed.thumb_right_offset_px - 2.5).abs() < 0.01);

        // Hovering to expand the capsule and reveal arrows must not jump the thumb vertically.
        assert!((minimal.thumb_top_px - expanded.thumb_top_px).abs() < 0.001);
        assert!((minimal.thumb_height_px - expanded.thumb_height_px).abs() < 0.001);

        // Classic non-overlay scrollbar paints a full 15px capsule with 0px inset and 9px centered thumb.
        assert_eq!(classic.capsule_inset_px, 0.0);
        assert_eq!(classic.capsule_width_px, 15.0);
        assert_eq!(classic.button_height_px, 18.0);
        assert!((classic.thumb_width_px - 9.0).abs() < 0.01);

        // Compact viewports (< 72px) omit arrow buttons so the thumb still has travel room.
        let compact = compute_fluent_scrollbar_layout(56.0, 200.0, 0.0, true, 1.0, false)
            .expect("expected compact layout");
        assert_eq!(compact.button_height_px, 0.0);
    }

    #[test]
    fn fluent_scrollbar_hit_testing_and_arrow_or_page_steps_follow_desktop_behavior() {
        let layout = compute_fluent_scrollbar_layout(400.0, 1200.0, -400.0, true, 1.0, false)
            .expect("expected layout");
        assert_eq!(
            hit_test_fluent_scrollbar(8.0, &layout),
            ScrollbarPart::UpButton
        );
        assert_eq!(
            hit_test_fluent_scrollbar(392.0, &layout),
            ScrollbarPart::DownButton
        );
        assert_eq!(
            hit_test_fluent_scrollbar(layout.thumb_top_px + 4.0, &layout),
            ScrollbarPart::Thumb
        );
        assert_eq!(
            hit_test_fluent_scrollbar(layout.track_top_px + 2.0, &layout),
            ScrollbarPart::TrackAbove
        );
        assert_eq!(
            hit_test_fluent_scrollbar(layout.thumb_top_px + layout.thumb_height_px + 10.0, &layout),
            ScrollbarPart::TrackBelow
        );

        // Arrow buttons step by 40px and clamp at bounds.
        assert_eq!(
            step_scroll_for_scrollbar_part(
                ScrollbarPart::UpButton,
                400.0,
                1200.0,
                400.0,
                None,
                &layout,
                false
            ),
            Some(360.0)
        );
        assert_eq!(
            step_scroll_for_scrollbar_part(
                ScrollbarPart::DownButton,
                400.0,
                1200.0,
                400.0,
                None,
                &layout,
                false
            ),
            Some(440.0)
        );

        // Track click steps by 87.5% of viewport (350px) and stops auto-repeating once thumb reaches cursor.
        let below_y = layout.thumb_top_px + layout.thumb_height_px + 20.0;
        assert_eq!(
            step_scroll_for_scrollbar_part(
                ScrollbarPart::TrackBelow,
                400.0,
                1200.0,
                400.0,
                Some(below_y),
                &layout,
                false
            ),
            Some(750.0)
        );
        assert_eq!(
            step_scroll_for_scrollbar_part(
                ScrollbarPart::TrackBelow,
                400.0,
                1200.0,
                400.0,
                Some(layout.thumb_top_px + 2.0),
                &layout,
                false
            ),
            None
        );

        // Shift+Click jumps thumb center directly to click coordinate.
        let mid_track_y = layout.track_top_px + layout.track_height_px * 0.5;
        let jumped = step_scroll_for_scrollbar_part(
            ScrollbarPart::TrackBelow,
            0.0,
            1200.0,
            400.0,
            Some(mid_track_y),
            &layout,
            true,
        )
        .expect("expected Shift+Click jump");
        assert!(
            (jumped - 600.0).abs() < 1.0,
            "expected midpoint jump ~600px, got {jumped}"
        );
    }

    #[test]
    fn smooth_scroll_accumulates_100px_wheel_notches_without_overshoot_and_respects_reduce_motion_and_trackpad()
     {
        let mut smooth = SmoothScrollState::default();
        // One standard Windows wheel notch down (`lines_y = -3.0`) targets +100px smoothly.
        let target1 = smooth.apply_wheel_lines(-3.0, 0.0, 1000.0, false);
        assert!((target1 - 100.0).abs() < 0.05);
        assert!(smooth.active);

        // Rapid second notch mid-flight accumulates to +200px without losing the first notch.
        let (mid_pos, still_active) = smooth.step(1.0 / 120.0, 1000.0, false);
        assert!(still_active && mid_pos > 0.0 && mid_pos < 100.0);
        let target2 = smooth.apply_wheel_lines(-3.0, mid_pos, 1000.0, false);
        assert!((target2 - 200.0).abs() < 0.05);

        // Converges smoothly to 200px with zero overshoot (> 200.01).
        let mut cur = mid_pos;
        let mut settled = false;
        for _ in 0..60 {
            let (pos, active) = smooth.step(1.0 / 120.0, 1000.0, false);
            assert!(
                pos <= 200.05,
                "wheel smooth scroll must not overshoot: {pos}"
            );
            cur = pos;
            if !active {
                settled = true;
                break;
            }
        }
        assert!(settled && (cur - 200.0).abs() < 0.5);

        // Precision trackpad pixels apply directly and cancel any in-flight wheel spring.
        smooth.apply_wheel_lines(-3.0, cur, 1000.0, false);
        let direct = smooth.apply_precise_pixels(-24.5, cur, 1000.0);
        assert!((direct - 224.5).abs() < 0.05);
        assert!(!smooth.active);

        // With `reduce_motion = true`, wheel notch snaps immediately with `active == false`.
        let mut reduced = SmoothScrollState::default();
        let snapped = reduced.apply_wheel_lines(-3.0, 0.0, 1000.0, true);
        assert!((snapped - 100.0).abs() < 0.05);
        assert!(!reduced.active);
    }

    #[test]
    fn internal_page_keyboard_scroll_maps_arrows_pages_space_home_and_end() {
        assert_eq!(
            keyboard_scroll_target_top("down", false, 100.0, 400.0, 1200.0),
            Some(140.0)
        );
        assert_eq!(
            keyboard_scroll_target_top("up", false, 100.0, 400.0, 1200.0),
            Some(60.0)
        );
        assert_eq!(
            keyboard_scroll_target_top("pagedown", false, 100.0, 400.0, 1200.0),
            Some(450.0)
        );
        assert_eq!(
            keyboard_scroll_target_top("space", false, 100.0, 400.0, 1200.0),
            Some(450.0)
        );
        assert_eq!(
            keyboard_scroll_target_top("pageup", false, 500.0, 400.0, 1200.0),
            Some(150.0)
        );
        assert_eq!(
            keyboard_scroll_target_top("space", true, 500.0, 400.0, 1200.0),
            Some(150.0)
        );
        assert_eq!(
            keyboard_scroll_target_top("home", false, 500.0, 400.0, 1200.0),
            Some(0.0)
        );
        assert_eq!(
            keyboard_scroll_target_top("end", false, 500.0, 400.0, 1200.0),
            Some(1200.0)
        );
        assert_eq!(
            keyboard_scroll_target_top("a", false, 500.0, 400.0, 1200.0),
            None
        );
    }

    #[test]
    fn fluent_scrollbar_carets_span_full_9px_thumb_width_with_crisp_base() {
        let renderer = SvgRenderer::new(Arc::new(()));
        let target = SvgSize::ExactSize(size(DevicePixels(9), DevicePixels(9)));

        for (glyph, base_row) in [
            (IconGlyph::ScrollbarCaretUp, 7_usize),
            (IconGlyph::ScrollbarCaretDown, 1_usize),
        ] {
            let parsed = renderer
                .parse_svg(glyph.svg_bytes())
                .unwrap_or_else(|err| panic!("failed to parse {glyph:?}: {err}"));
            let rendered = renderer
                .render_parsed(&parsed, target)
                .unwrap_or_else(|err| panic!("failed to render 9x9 {glyph:?}: {err}"));
            let bytes = rendered
                .as_bytes(0)
                .unwrap_or_else(|| panic!("missing BGRA bytes for {glyph:?}"));
            let alpha_at = |x: usize, y: usize| -> u8 { bytes[(y * 9 + x) * 4 + 3] };

            // Top and bottom border rows (y = 0 and y = 8) stay completely clear so the flat
            // base lands cleanly on an integer pixel row without bleeding toward the thumb.
            for x in 0..9 {
                assert_eq!(
                    alpha_at(x, 0),
                    0,
                    "expected row 0 col {x} of {glyph:?} to stay transparent"
                );
                assert_eq!(
                    alpha_at(x, 8),
                    0,
                    "expected row 8 col {x} of {glyph:?} to stay transparent"
                );
            }

            // Base row spans all 9 columns (matching the 9px thumb width beneath/above it).
            for x in 0..9 {
                let a = alpha_at(x, base_row);
                assert!(
                    a >= 64,
                    "expected base row {base_row} col {x} of {glyph:?} to be visibly filled (>=64), got {a}"
                );
            }

            // Caret body spans 7 vertical rows (y = 1..=7) inside the 9x9 box, matching Chromium.
            let active_rows: Vec<usize> = (0..9)
                .filter(|&y| (0..9).any(|x| alpha_at(x, y) >= 32))
                .collect();
            assert_eq!(
                active_rows,
                vec![1, 2, 3, 4, 5, 6, 7],
                "expected 7 active rows 1..=7 for {glyph:?}, got {active_rows:?}"
            );
        }

        let palette = UiPalette::dark();
        let rest = resolve_fluent_scrollbar_visuals(
            palette,
            false,
            FluentScrollbarMotion {
                visibility: 1.0,
                expand: 1.0,
                thumb_hover: 0.0,
                thumb_press: 0.0,
                up_hover: 0.0,
                up_press: 0.0,
                down_hover: 0.0,
                down_press: 0.0,
            },
        );
        // Permanent mode has no left divider border, keeps browser-theme track tint, and matches
        // resting arrow colors 1:1 with resting thumb color without boundary dimming.
        assert!(!rest.track_has_border);
        assert_eq!(rest.up_arrow_color, rest.thumb_color);
        assert_eq!(rest.down_arrow_color, rest.thumb_color);
        assert_eq!(rest.up_arrow_size_px, 9.0);
        assert_eq!(rest.down_arrow_size_px, 9.0);

        let active = resolve_fluent_scrollbar_visuals(
            palette,
            true,
            FluentScrollbarMotion {
                visibility: 1.0,
                expand: 1.0,
                thumb_hover: 1.0,
                thumb_press: 0.0,
                up_hover: 1.0,
                up_press: 1.0,
                down_hover: 0.0,
                down_press: 0.5,
            },
        );
        assert!(active.track_has_border);
        assert_eq!(active.up_arrow_color, active.thumb_color);
        assert!((active.up_arrow_size_px - 8.0).abs() < 1e-4);
        assert!((active.down_arrow_size_px - 8.5).abs() < 1e-4);
    }

    #[test]
    fn slider_math_maps_clamps_and_rounds_cleanly() {
        assert!((slider_ratio_for_value(40, 40, 240) - 0.0).abs() < 1e-5);
        assert!((slider_ratio_for_value(80, 40, 240) - 0.2).abs() < 1e-5);
        assert!((slider_ratio_for_value(140, 40, 240) - 0.5).abs() < 1e-5);
        assert!((slider_ratio_for_value(240, 40, 240) - 1.0).abs() < 1e-5);
        assert!((slider_ratio_for_value(100, 100, 100) - 0.0).abs() < 1e-5);

        assert_eq!(slider_value_for_local_x(-25.0, 200.0, 40, 240), 40);
        assert_eq!(slider_value_for_local_x(0.0, 200.0, 40, 240), 40);
        assert_eq!(slider_value_for_local_x(40.0, 200.0, 40, 240), 80);
        assert_eq!(slider_value_for_local_x(100.0, 200.0, 40, 240), 140);
        assert_eq!(slider_value_for_local_x(200.0, 200.0, 40, 240), 240);
        assert_eq!(slider_value_for_local_x(260.0, 200.0, 40, 240), 240);

        assert_eq!(
            format_slider_readout(66, 66, Some("пикс."), Some("Авто")),
            "Авто"
        );
        assert_eq!(
            format_slider_readout(67, 66, Some("пикс."), Some("Авто")),
            "67 пикс."
        );
        assert_eq!(format_slider_readout(240, 66, Some("px"), None), "240 px");
    }

    #[test]
    fn horizontal_wheel_gesture_maps_both_vertical_wheel_and_trackpad_horizontal_swipe() {
        // Standard vertical mouse wheel down (`lines.y = -3.0`) scrolls tab strip right (`-3.0`).
        assert_eq!(
            resolve_horizontal_wheel_gesture(ScrollDelta::Lines(point(0.0, -3.0))),
            Some(HorizontalWheelGesture::Lines(-3.0))
        );
        // Horizontal tilt wheel (`lines.x = -2.0`) scrolls right (`-2.0`).
        assert_eq!(
            resolve_horizontal_wheel_gesture(ScrollDelta::Lines(point(-2.0, 0.0))),
            Some(HorizontalWheelGesture::Lines(-2.0))
        );
        // Precision trackpad horizontal swipe (`px.x = -24.0`, slight vertical drift `px.y = -3.0`)
        // prefers the dominant axis (`-24.0`).
        assert_eq!(
            resolve_horizontal_wheel_gesture(ScrollDelta::Pixels(point(px(-24.0), px(-3.0)))),
            Some(HorizontalWheelGesture::Pixels(-24.0))
        );
        assert_eq!(
            resolve_horizontal_wheel_gesture(ScrollDelta::Lines(point(0.0, 0.0))),
            None
        );
    }

    #[test]
    fn tab_strip_overlay_ignores_subpixel_scroll_handle_noise_when_not_scrollable() {
        // Non-overflowing strip (`scrollable = false`) must never activate hitbox or paint a dark
        // right-edge fade gradient even if GPUI's scroll handle reports transient overflow.
        assert_eq!(
            resolve_tab_strip_overlay_scroll_bounds(false, 0.0, 0.0, 9.6),
            None
        );
        // Overflowing strip activates cleanly and respects live/target bounds.
        assert_eq!(
            resolve_tab_strip_overlay_scroll_bounds(true, 180.0, 240.0, 176.0),
            Some((180.0, 240.0))
        );
    }

    #[test]
    fn disclosure_card_header_uses_concentric_inner_radii_and_transparent_resting_fill() {
        let palette = UiPalette::dark();
        assert_eq!(
            disclosure_header_corner_radii_px(false),
            (
                DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
                DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
                DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
                DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
            )
        );
        assert_eq!(
            disclosure_header_corner_radii_px(true),
            (
                DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
                DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX,
                0.0,
                0.0,
            )
        );
        assert_eq!(
            DISCLOSURE_CARD_OUTER_RADIUS_PX - 1.0,
            DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX
        );

        // Resting collapsed card paints no opaque child fill over the 1px curved border.
        assert_eq!(disclosure_header_fill(palette, 0.0, 0.0, 0.0), None);
        // Hover, active (expanded), or press smoothly reveals the header tint.
        assert!(disclosure_header_fill(palette, 1.0, 0.0, 0.0).is_some());
        assert!(disclosure_header_fill(palette, 0.0, 1.0, 0.0).is_some());
        assert!(disclosure_header_fill(palette, 0.0, 0.0, 1.0).is_some());

        // Header bottom corners must stay flush (`0.0px`) whenever the visible body below is
        // `>= 9.0px` tall (no premature rounded pill inside an open card), and across the final
        // `9.0px -> 0.0px` must track `(9.0 - h)` so they never bleed outside the `1px` arc.
        assert_eq!(
            disclosure_header_corner_radii_for_body_height(0.0),
            (9.0, 9.0, 9.0, 9.0)
        );
        assert_eq!(
            disclosure_header_corner_radii_for_body_height(4.0),
            (9.0, 9.0, 5.0, 5.0)
        );
        assert_eq!(
            disclosure_header_corner_radii_for_body_height(9.0),
            (9.0, 9.0, 0.0, 0.0)
        );
        assert_eq!(
            disclosure_header_corner_radii_for_body_height(84.0),
            (9.0, 9.0, 0.0, 0.0)
        );

        let r = DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX;
        for h in [0.0_f32, 1.0, 2.5, 4.5, 7.0, 8.5] {
            let dy = r - h;
            let wall_inset = r - (r * r - dy * dy).max(0.0).sqrt();
            let (_, _, br, bl) = disclosure_header_corner_radii_for_body_height(h);
            assert!(
                br >= wall_inset - 1e-4 && bl >= wall_inset - 1e-4,
                "header bottom radius {br} at h={h} must not poke outside outer arc inset {wall_inset}"
            );
            let (div_inset, div_opacity) = disclosure_divider_docking_metrics(h);
            assert!(
                div_inset >= wall_inset - 1e-4,
                "divider inset {div_inset} at h={h} must stay inside outer arc inset {wall_inset}"
            );
            if h == 0.0 {
                assert_eq!(div_opacity, 0.0);
            }
        }
        assert_eq!(disclosure_divider_docking_metrics(24.0), (0.0, 1.0));
    }

    #[test]
    fn active_sidebar_nav_item_suppresses_click_press_and_hover_brightening() {
        use crate::motion::InteractiveMotionState;

        let palette = UiPalette::dark();
        let t0 = Instant::now();
        let nav_motion = configure_sidebar_nav_motion(
            InteractiveMotion::new("settings-nav-shortcuts", |_| div()),
            true,
        );
        assert!(
            !nav_motion.is_pressable(),
            "sidebar section items are selection switches and must not flash press feedback"
        );

        let mut state = InteractiveMotionState::new(true, t0);
        // Pointer enters the already-selected sidebar item and settles hover=1.0.
        assert!(InteractiveMotion::handle_pointer_down(
            false,
            state.flags(),
            true,
        ));
        let mut now = t0;
        for _ in 0..16 {
            now += Duration::from_millis(16);
            let (f, _) = nav_motion.step_state(&mut state, now, false);
            assert_eq!(f.press, 0.0);
        }
        // Clicking the already-hovered selected sidebar item must not trigger press state or frames.
        assert!(!InteractiveMotion::handle_pointer_down(
            nav_motion.is_pressable(),
            state.flags(),
            true,
        ));
        let (clicked_frame, settled) =
            nav_motion.step_state(&mut state, now + Duration::from_millis(32), false);
        assert_eq!(clicked_frame.press, 0.0);
        assert!(
            settled,
            "clicking an already-selected sidebar item must stay settled"
        );

        let active_rest = resolve_sidebar_nav_item_visuals(
            palette,
            MotionFrame {
                hover: 0.0,
                press: 0.0,
                active: 1.0,
            },
        );
        for hover_t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
            for press_t in [0.0_f32, 0.5, 1.0] {
                let sample = resolve_sidebar_nav_item_visuals(
                    palette,
                    MotionFrame {
                        hover: hover_t,
                        press: press_t,
                        active: 1.0,
                    },
                );
                assert_eq!(
                    sample, active_rest,
                    "active sidebar item must stay invariant across hover={hover_t} press={press_t}"
                );
            }
        }

        // Inactive items still show subtle hover feedback when hovered.
        let idle_rest = resolve_sidebar_nav_item_visuals(
            palette,
            MotionFrame {
                hover: 0.0,
                press: 0.0,
                active: 0.0,
            },
        );
        let idle_hovered = resolve_sidebar_nav_item_visuals(
            palette,
            MotionFrame {
                hover: 1.0,
                press: 0.0,
                active: 0.0,
            },
        );
        assert_eq!(idle_rest.bg, None);
        assert_eq!(idle_hovered.bg, Some(palette.card_hover_bg));
    }

    #[test]
    fn shortcut_chip_and_row_animate_recording_remove_slot_value_change_pulse_and_border() {
        let p = UiPalette::dark();
        let t0 = Instant::now();

        // 1. Mid-flight recording (`active = 0.5`) smoothly interpolates border and `×` width (`12px`).
        let mid = resolve_shortcut_chip_visuals(
            p,
            false,
            true,
            MotionFrame {
                hover: 0.0,
                press: 0.0,
                active: 0.5,
            },
            0.0,
        );
        assert!(
            (mid.remove_width_px - 12.0).abs() < 0.5,
            "remove button width must interpolate smoothly at active=0.5, got {}",
            mid.remove_width_px
        );
        assert_ne!(mid.outer_border, p.control_border);
        assert_ne!(mid.outer_border, p.accent_border);

        // 2. Initial mount of a chip produces zero pulse, whereas changing its shortcut (e.g. Reset
        //    `"Alt+T"` -> `"Ctrl+T"`) triggers a smooth accent confirmation pulse that settles to 0.
        let mut pulse_state = ChipValuePulseState::new();
        let l_custom = SharedString::from("Alt+T");
        let l_rec = SharedString::from("Press keys...");
        let l_default = SharedString::from("Ctrl+T");

        let (p0, s0) = pulse_state.step(&l_custom, false, t0, false);
        assert_eq!((p0, s0), (0.0, true));

        // Resetting or replacing directly (`"Alt+T"` -> `"Ctrl+T"`) pulses smoothly!
        let (p_change, s_change) =
            pulse_state.step(&l_default, false, t0 + Duration::from_secs(2), false);
        assert!(
            p_change > 0.5 && !s_change,
            "changing a shortcut value must trigger an animated confirmation pulse, got ({p_change}, {s_change})"
        );
        let pulsed_vis =
            resolve_shortcut_chip_visuals(p, false, true, MotionFrame::default(), p_change);
        assert_ne!(pulsed_vis.outer_border, p.control_border);

        // Recording -> canceling with unchanged `"Ctrl+T"` must NOT false-pulse, whereas recording ->
        // capturing `"Alt+T"` settles cleanly.
        let mut now = t0 + Duration::from_secs(2);
        for _ in 0..24 {
            now += Duration::from_millis(16);
            let _ = pulse_state.step(&l_default, false, now, false);
        }
        let _ = pulse_state.step(&l_rec, true, now + Duration::from_secs(1), false);
        let (p_cancel, s_cancel) =
            pulse_state.step(&l_default, false, now + Duration::from_secs(2), false);
        assert_eq!(
            (p_cancel, s_cancel),
            (0.0, true),
            "canceling recording without changing the binding must not trigger a change pulse"
        );

        // 3. Row border springs smoothly between resting, recording, and conflict colors.
        let mut row_border = ShortcutRowBorderMotionState::new(false, false, t0);
        let (b_mid, b_settled) =
            row_border.step(p, true, false, t0 + Duration::from_secs(1), false);
        assert!(
            !b_settled && b_mid != p.card_border && b_mid != p.accent_border,
            "row border must animate smoothly into recording state instead of snapping"
        );

        // 4. Newly appended chip mounted directly in recording mode (`"+" -> "Press keys..."`)
        //    must still trigger a confirmation pulse when it captures `"Ctrl+Shift+N"`.
        let mut append_pulse = ChipValuePulseState::new();
        let (ap0, as0) = append_pulse.step(&l_rec, true, t0, false);
        assert_eq!((ap0, as0), (0.0, true));
        let l_captured = SharedString::from("Ctrl+Shift+N");
        let (ap1, as1) =
            append_pulse.step(&l_captured, false, t0 + Duration::from_millis(600), false);
        assert!(
            ap1 > 0.5 && !as1,
            "capturing a shortcut into an append-recording chip must fire confirmation pulse, got ({ap1}, {as1})"
        );
    }

    #[test]
    fn shortcut_row_reconciler_promotes_append_slot_in_place_and_closes_removed_slots_in_position()
    {
        let mut rec = ShortcutChipSlotReconciler::new();
        let b2 = vec!["ctrl+t".to_string(), "ctrl+n".to_string()];

        // Initial mount creates two settled slots without mount animation.
        rec.reconcile(&b2, false);
        assert_eq!(rec.slots().len(), 2);
        let u1 = rec.slots()[0].uid;
        let u2 = rec.slots()[1].uid;
        assert!(!rec.slots()[0].animate_on_mount && !rec.slots()[1].animate_on_mount);

        // Clicking `+` appends a single live AppendRecording slot (`animate_on_mount = true`).
        rec.reconcile(&b2, true);
        assert_eq!(rec.slots().len(), 3);
        let u_append = rec.slots()[2].uid;
        assert_eq!(rec.slots()[2].kind, ChipSlotKind::AppendRecording);
        assert!(rec.slots()[2].animate_on_mount && !rec.slots()[2].closing);

        // Capturing `Ctrl+Shift+N` MUST promote `u_append` IN PLACE (zero simultaneous closing
        // `"Press keys..."` chip next to `"Ctrl+Shift+N"`, which caused the row to jump!).
        let b3 = vec![
            "ctrl+t".to_string(),
            "ctrl+n".to_string(),
            "ctrl+shift+n".to_string(),
        ];
        rec.reconcile(&b3, false);
        assert_eq!(
            rec.slots().len(),
            3,
            "append capture must promote the append slot in place without leaving a 4th shrinking chip"
        );
        assert_eq!(rec.slots()[0].uid, u1);
        assert_eq!(rec.slots()[1].uid, u2);
        assert_eq!(rec.slots()[2].uid, u_append);
        assert_eq!(
            rec.slots()[2].kind,
            ChipSlotKind::Binding("ctrl+shift+n".to_string())
        );
        assert!(!rec.slots()[2].closing);

        // Removing the FIRST binding (`Ctrl+T`) marks `u1` closing AT INDEX 0 while `u2` and
        // `u_append` keep their exact UIDs without teleporting or morphing labels.
        let after_rem_first = vec!["ctrl+n".to_string(), "ctrl+shift+n".to_string()];
        rec.reconcile(&after_rem_first, false);
        assert_eq!(rec.slots().len(), 3);
        assert_eq!(rec.slots()[0].uid, u1);
        assert!(rec.slots()[0].closing);
        assert_eq!(rec.slots()[1].uid, u2);
        assert!(!rec.slots()[1].closing);
        assert_eq!(rec.slots()[2].uid, u_append);
        assert!(!rec.slots()[2].closing);

        // Once `u1`'s collapse finishes, pruning drops `u1` cleanly.
        rec.prune_settled_closed(&[u1]);
        rec.reconcile(&after_rem_first, false);
        assert_eq!(rec.slots().len(), 2);
        assert_eq!(rec.slots()[0].uid, u2);
        assert_eq!(rec.slots()[1].uid, u_append);

        // Replacing `ctrl+n` in place with `alt+n` preserves `u2` without spawning a ghost.
        let replaced = vec!["alt+n".to_string(), "ctrl+shift+n".to_string()];
        rec.reconcile(&replaced, false);
        assert_eq!(rec.slots().len(), 2);
        assert_eq!(rec.slots()[0].uid, u2);
        assert_eq!(
            rec.slots()[0].kind,
            ChipSlotKind::Binding("alt+n".to_string())
        );
        assert!(!rec.slots()[0].closing);

        // Removing down to empty (`[]`) morphs the surviving first slot in place to `Empty` while
        // closing the extra slot.
        rec.reconcile(&[], false);
        assert_eq!(rec.slots()[0].uid, u2);
        assert_eq!(rec.slots()[0].kind, ChipSlotKind::Empty);
        assert!(!rec.slots()[0].closing);
        assert_eq!(rec.slots()[1].uid, u_append);
        assert!(rec.slots()[1].closing);
    }

    #[test]
    fn chip_width_spring_holds_previous_width_on_change_frame_and_springs_smoothly_to_new_target() {
        let t0 = Instant::now();
        let mut ws = ChipWidthSpringState::new();
        let l_rec = SharedString::from("Press keys...");
        let l_combo = SharedString::from("Ctrl+Shift+N");

        // Initial mount renders at natural auto width (`None`, settled) while `prepaint` measures 70px.
        assert_eq!(ws.step(&l_rec, true, false, None, t0, false), (None, true));
        let prev_outer = shortcut_chip_target_outer_width(70.0, true, false); // 92.0px
        let target_outer = shortcut_chip_target_outer_width(73.0, false, true); // 116.0px
        assert_eq!(prev_outer, 92.0);
        assert_eq!(target_outer, 116.0);

        // On Frame 0 of capturing `"Ctrl+Shift+N"`, `measured_label_w` in the cell is still 70.0px
        // from `"Press keys..."` until `prepaint` runs; the chip MUST hold 92.0px (`!settled`) so
        // it never flashes 116.0px prematurely.
        let t_capture = t0 + Duration::from_millis(500);
        let (w_f0, s_f0) = ws.step(&l_combo, false, true, Some(70.0), t_capture, false);
        assert_eq!(w_f0, Some(prev_outer));
        assert!(!s_f0);

        // Frame 1 (`+16ms`) receives `prepaint`'s new 73.0px measurement and steps smoothly
        // between 92.0px and 116.0px!
        let (w_f1, s_f1) = ws.step(
            &l_combo,
            false,
            true,
            Some(73.0),
            t_capture + Duration::from_millis(16),
            false,
        );
        let w1 = w_f1.expect("chip width must stay spring-controlled while mid-flight");
        assert!(
            w1 > prev_outer + 0.5 && w1 < target_outer - 1.0 && !s_f1,
            "Frame 1 must interpolate smoothly between {prev_outer} and {target_outer}, got {w1}"
        );

        // Stepping forward ~260ms settles cleanly back to auto-width (`None`, `true`).
        let mut now = t_capture + Duration::from_millis(16);
        let mut last = (w_f1, s_f1);
        for _ in 0..20 {
            now += Duration::from_millis(16);
            last = ws.step(&l_combo, false, true, Some(73.0), now, false);
        }
        assert_eq!(last, (None, true));
    }

    #[test]
    fn large_button_size_matches_select_trigger_height_radius_and_typography() {
        let lg = button_size_metrics(ButtonSize::Lg);
        assert_eq!(lg.fixed_height_px, Some(SELECT_TRIGGER_HEIGHT_PX));
        assert_eq!(lg.radius_px, 7.0);
        assert_eq!(lg.text_px, 14.0);
        assert_eq!(lg.line_height_px, 20.0);
        assert_eq!(lg.icon_px, 15.0);
    }
}
