use gpui::{Hsla, rgba};
use vetra_core::StyleSheet;
use vetra_core::style::Background;

use crate::style_bridge::to_hsla;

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

    pub fn anonymous_dark() -> Self {
        Self {
            window_bg: rgba(0x171320ff).into(),
            popup_bg: rgba(0x211932ff).into(),
            popup_border: rgba(0x413060ff).into(),
            popup_item_hover_bg: rgba(0x34264dff).into(),
            card_bg: rgba(0x251c37ff).into(),
            card_hover_bg: rgba(0x312448ff).into(),
            card_border: rgba(0x3c2c58ff).into(),
            card_hover_border: rgba(0x523c77ff).into(),
            control_bg: rgba(0x2b2040ff).into(),
            control_hover_bg: rgba(0x3b2c57ff).into(),
            control_border: rgba(0x463566ff).into(),
            accent_bg: rgba(0x7c4dffff).into(),
            accent_hover_bg: rgba(0x6938e8ff).into(),
            accent_border: rgba(0xa78bfaff).into(),
            danger_bg: rgba(0x7f1d1dff).into(),
            danger_hover_bg: rgba(0x991b1bff).into(),
            danger_border: rgba(0xdc2626ff).into(),
            danger_text: rgba(0xfca5a5ff).into(),
            divider: rgba(0x3a2b54ff).into(),
            text_strong: rgba(0xffffffff).into(),
            text_primary: rgba(0xede8f7ff).into(),
            text_secondary: rgba(0xb4a7ccff).into(),
            text_muted: rgba(0x9c8eb7ff).into(),
            text_subtle: rgba(0x82739eff).into(),
            link: rgba(0xc084fcff).into(),
            link_hover: rgba(0xd8b4feff).into(),
        }
    }

    /// Adapts widget tokens to solid colors defined in the user's `theme.css`,
    /// falling back to `UiPalette::dark()` defaults for unspecified or gradient tokens.
    pub fn from_stylesheet(sheet: &StyleSheet) -> Self {
        Self::from_stylesheet_for_mode(sheet, false)
    }

    /// Same as `from_stylesheet`, resolving `.anonymous` overrides when `is_anonymous` is true.
    pub fn from_stylesheet_for_mode(sheet: &StyleSheet, is_anonymous: bool) -> Self {
        let mut p = if is_anonymous {
            Self::anonymous_dark()
        } else {
            Self::dark()
        };
        let base_cls: &[&str] = if is_anonymous { &["anonymous"] } else { &[] };
        let tab_cls: &[&str] = if is_anonymous {
            &["tab", "anonymous"]
        } else {
            &["tab"]
        };
        let nav_cls: &[&str] = if is_anonymous {
            &["nav-btn", "anonymous"]
        } else {
            &["nav-btn"]
        };
        let active_tab_cls: &[&str] = if is_anonymous {
            &["tab", "active", "anonymous"]
        } else {
            &["tab", "active"]
        };

        let root = sheet.resolve(Some("root"), base_cls);
        if let Some(Background::Solid(bg)) = root.background {
            p.window_bg = to_hsla(bg);
        }
        if let Some(fg) = root.color {
            p.text_primary = to_hsla(fg);
        }

        let chrome = sheet.resolve(Some("chrome"), base_cls);
        if let Some(Background::Solid(bg)) = chrome.background {
            p.popup_bg = to_hsla(bg);
        }
        if let Some(border) = chrome.border_bottom.or(chrome.border) {
            p.popup_border = to_hsla(border.color);
            p.divider = to_hsla(border.color);
        }

        let tab = sheet.resolve(None, tab_cls);
        if let Some(Background::Solid(bg)) = tab.background {
            p.card_bg = to_hsla(bg);
        }
        if let Some(border) = tab.border {
            p.card_border = to_hsla(border.color);
        }

        let tab_hover = sheet.resolve_hover(None, tab_cls);
        if let Some(Background::Solid(bg)) = tab_hover.background {
            p.card_hover_bg = to_hsla(bg);
            p.popup_item_hover_bg = to_hsla(bg);
        }
        if let Some(border_color) = tab_hover.border_color.or(tab_hover.border.map(|b| b.color)) {
            p.card_hover_border = to_hsla(border_color);
        }

        let nav_btn = sheet.resolve(None, nav_cls);
        if let Some(Background::Solid(bg)) = nav_btn.background {
            p.control_bg = to_hsla(bg);
        }
        if let Some(border) = nav_btn.border {
            p.control_border = to_hsla(border.color);
        }

        let nav_hover = sheet.resolve_hover(None, nav_cls);
        if let Some(Background::Solid(bg)) = nav_hover.background {
            p.control_hover_bg = to_hsla(bg);
        }

        let active_tab = sheet.resolve(None, active_tab_cls);
        if let Some(Background::Solid(bg)) = active_tab.background {
            p.accent_bg = to_hsla(bg);
            p.accent_hover_bg = to_hsla(bg);
        }

        if p.window_bg.l > 0.55 {
            p.link = rgba(0x2563ebff).into();
            p.link_hover = rgba(0x1d4ed8ff).into();
            p.danger_text = rgba(0xb91c1cff).into();
        }

        p
    }
}
