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
    #[must_use]
    pub fn dark() -> Self {
        Self {
            window_bg: rgba(0x14_17_1f_ff).into(),
            popup_bg: rgba(0x1b_1f_2a_ff).into(),
            popup_border: rgba(0x32_39_4d_ff).into(),
            popup_item_hover_bg: rgba(0x2a_31_42_ff).into(),
            card_bg: rgba(0x1f_24_31_ff).into(),
            card_hover_bg: rgba(0x26_2c_3c_ff).into(),
            card_border: rgba(0x2d_34_47_ff).into(),
            card_hover_border: rgba(0x3d_46_5e_ff).into(),
            control_bg: rgba(0x25_2b_3a_ff).into(),
            control_hover_bg: rgba(0x31_39_4e_ff).into(),
            control_border: rgba(0x38_41_58_ff).into(),
            accent_bg: rgba(0x3b_82_f6_ff).into(),
            accent_hover_bg: rgba(0x25_63_eb_ff).into(),
            accent_border: rgba(0x60_a5_fa_ff).into(),
            danger_bg: rgba(0x7f_1d_1d_ff).into(),
            danger_hover_bg: rgba(0x99_1b_1b_ff).into(),
            danger_border: rgba(0xdc_26_26_ff).into(),
            danger_text: rgba(0xfc_a5_a5_ff).into(),
            divider: rgba(0x2b_32_45_ff).into(),
            text_strong: rgba(0xff_ff_ff_ff).into(),
            text_primary: rgba(0xe6_e9_f2_ff).into(),
            text_secondary: rgba(0x9c_a6_ba_ff).into(),
            text_muted: rgba(0x88_92_a8_ff).into(),
            text_subtle: rgba(0x73_7d_92_ff).into(),
            link: rgba(0x60_a5_fa_ff).into(),
            link_hover: rgba(0x93_c5_fd_ff).into(),
        }
    }

    #[must_use]
    pub fn anonymous_dark() -> Self {
        Self {
            window_bg: rgba(0x17_13_20_ff).into(),
            popup_bg: rgba(0x21_19_32_ff).into(),
            popup_border: rgba(0x41_30_60_ff).into(),
            popup_item_hover_bg: rgba(0x34_26_4d_ff).into(),
            card_bg: rgba(0x25_1c_37_ff).into(),
            card_hover_bg: rgba(0x31_24_48_ff).into(),
            card_border: rgba(0x3c_2c_58_ff).into(),
            card_hover_border: rgba(0x52_3c_77_ff).into(),
            control_bg: rgba(0x2b_20_40_ff).into(),
            control_hover_bg: rgba(0x3b_2c_57_ff).into(),
            control_border: rgba(0x46_35_66_ff).into(),
            accent_bg: rgba(0x7c_4d_ff_ff).into(),
            accent_hover_bg: rgba(0x69_38_e8_ff).into(),
            accent_border: rgba(0xa7_8b_fa_ff).into(),
            danger_bg: rgba(0x7f_1d_1d_ff).into(),
            danger_hover_bg: rgba(0x99_1b_1b_ff).into(),
            danger_border: rgba(0xdc_26_26_ff).into(),
            danger_text: rgba(0xfc_a5_a5_ff).into(),
            divider: rgba(0x3a_2b_54_ff).into(),
            text_strong: rgba(0xff_ff_ff_ff).into(),
            text_primary: rgba(0xed_e8_f7_ff).into(),
            text_secondary: rgba(0xb4_a7_cc_ff).into(),
            text_muted: rgba(0x9c_8e_b7_ff).into(),
            text_subtle: rgba(0x82_73_9e_ff).into(),
            link: rgba(0xc0_84_fc_ff).into(),
            link_hover: rgba(0xd8_b4_fe_ff).into(),
        }
    }

    /// Adapts widget tokens to solid colors defined in the user's `theme.css`,
    /// falling back to `UiPalette::dark()` defaults for unspecified or gradient tokens.
    #[must_use]
    pub fn from_stylesheet(sheet: &StyleSheet) -> Self {
        Self::from_stylesheet_for_mode(sheet, false)
    }

    /// Same as `from_stylesheet`, resolving `.anonymous` overrides when `is_anonymous` is true.
    #[must_use]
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
            p.link = rgba(0x25_63_eb_ff).into();
            p.link_hover = rgba(0x1d_4e_d8_ff).into();
            p.danger_text = rgba(0xb9_1c_1c_ff).into();
        }

        p
    }
}
