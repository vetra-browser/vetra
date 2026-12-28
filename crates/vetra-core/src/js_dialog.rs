use crate::i18n::Language;
use crate::permissions::normalize_permission_origin;
use crate::shortcuts::{format_shortcut, map_key_to_us_qwerty};
use crate::url::format_url_for_display;

pub const JS_DIALOG_MAX_WIDTH_PX: f32 = 440.0;
pub const JS_DIALOG_MIN_WIDTH_PX: f32 = 280.0;
pub const JS_DIALOG_MAX_MESSAGE_VIEWPORT_HEIGHT_PX: f32 = 220.0;
pub const JS_DIALOG_TOP_MARGIN_PX: f32 = 12.0;
pub const JS_DIALOG_FULLSCREEN_TOP_MARGIN_PX: f32 = 16.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsDialogKind {
    Alert,
    Confirm,
    Prompt { default_text: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsDialogRequest {
    pub request_id: u64,
    pub origin_url: String,
    pub kind: JsDialogKind,
    pub message: String,
    pub can_suppress: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsDialogResponse {
    pub confirmed: bool,
    pub user_input: Option<String>,
    pub suppress_additional: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsDialogFocusTarget {
    PromptInput,
    SuppressCheckbox,
    CancelButton,
    OkButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsDialogKeyOutcome {
    PassToTextInput,
    Focus(JsDialogFocusTarget),
    ToggleSuppress,
    Confirm,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JsDialogLayoutMetrics {
    pub width_px: f32,
    pub height_px: f32,
    pub message_viewport_height_px: f32,
    pub message_needs_scroll: bool,
}

#[must_use]
pub fn format_js_dialog_title(origin_url: &str, language: Language) -> String {
    if let Some(normalized) = normalize_permission_origin(origin_url) {
        let guarded = format_url_for_display(&normalized);
        let host_port = guarded
            .strip_prefix("https://")
            .or_else(|| guarded.strip_prefix("http://"))
            .unwrap_or(&guarded)
            .trim_end_matches('/');
        if !host_port.is_empty() {
            return language.format_js_dialog_host_title(host_port);
        }
    }
    language.strings().js_dialog_page_says.to_string()
}

#[must_use]
pub fn js_dialog_focus_order(kind: &JsDialogKind, can_suppress: bool) -> Vec<JsDialogFocusTarget> {
    let mut order = Vec::with_capacity(4);
    if matches!(kind, JsDialogKind::Prompt { .. }) {
        order.push(JsDialogFocusTarget::PromptInput);
    }
    if can_suppress {
        order.push(JsDialogFocusTarget::SuppressCheckbox);
    }
    if !matches!(kind, JsDialogKind::Alert) {
        order.push(JsDialogFocusTarget::CancelButton);
    }
    order.push(JsDialogFocusTarget::OkButton);
    order
}

#[must_use]
pub fn initial_js_dialog_focus(kind: &JsDialogKind) -> JsDialogFocusTarget {
    match kind {
        JsDialogKind::Prompt { .. } => JsDialogFocusTarget::PromptInput,
        JsDialogKind::Alert | JsDialogKind::Confirm => JsDialogFocusTarget::OkButton,
    }
}

#[must_use]
pub fn resolve_js_dialog_key(
    current: JsDialogFocusTarget,
    kind: &JsDialogKind,
    can_suppress: bool,
    key: &str,
    shift: bool,
    ctrl_or_alt_or_platform: bool,
) -> Option<JsDialogKeyOutcome> {
    let canonical = map_key_to_us_qwerty(key).unwrap_or_else(|| key.to_ascii_lowercase());
    let order = js_dialog_focus_order(kind, can_suppress);
    if order.is_empty() {
        return None;
    }

    if current == JsDialogFocusTarget::PromptInput {
        if !ctrl_or_alt_or_platform && canonical == "tab" {
            let idx = order.iter().position(|&t| t == current).unwrap_or(0);
            let next_idx = if shift {
                (idx + order.len() - 1) % order.len()
            } else {
                (idx + 1) % order.len()
            };
            return Some(JsDialogKeyOutcome::Focus(order[next_idx]));
        }
        return Some(JsDialogKeyOutcome::PassToTextInput);
    }

    if ctrl_or_alt_or_platform {
        return None;
    }

    let cur_idx = order
        .iter()
        .position(|&t| t == current)
        .unwrap_or(order.len() - 1);
    let effective = order[cur_idx];

    match canonical.as_str() {
        "escape" => Some(JsDialogKeyOutcome::Cancel),
        "tab" => {
            let next_idx = if shift {
                (cur_idx + order.len() - 1) % order.len()
            } else {
                (cur_idx + 1) % order.len()
            };
            Some(JsDialogKeyOutcome::Focus(order[next_idx]))
        }
        "left" | "right"
            if !shift
                && !matches!(kind, JsDialogKind::Alert)
                && matches!(
                    effective,
                    JsDialogFocusTarget::CancelButton | JsDialogFocusTarget::OkButton
                ) =>
        {
            let swapped = if effective == JsDialogFocusTarget::CancelButton {
                JsDialogFocusTarget::OkButton
            } else {
                JsDialogFocusTarget::CancelButton
            };
            Some(JsDialogKeyOutcome::Focus(swapped))
        }
        "space" | " " if !shift => match effective {
            JsDialogFocusTarget::SuppressCheckbox => Some(JsDialogKeyOutcome::ToggleSuppress),
            JsDialogFocusTarget::CancelButton => Some(JsDialogKeyOutcome::Cancel),
            JsDialogFocusTarget::OkButton => Some(JsDialogKeyOutcome::Confirm),
            JsDialogFocusTarget::PromptInput => Some(JsDialogKeyOutcome::PassToTextInput),
        },
        "enter" if !shift => match effective {
            JsDialogFocusTarget::CancelButton => Some(JsDialogKeyOutcome::Cancel),
            JsDialogFocusTarget::OkButton | JsDialogFocusTarget::SuppressCheckbox => {
                Some(JsDialogKeyOutcome::Confirm)
            }
            JsDialogFocusTarget::PromptInput => Some(JsDialogKeyOutcome::PassToTextInput),
        },
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JsDialogKeyModifiers {
    pub ctrl_or_platform: bool,
    pub shift: bool,
    pub alt: bool,
}

#[must_use]
pub fn resolve_js_dialog_fallback_shortcut(
    modifiers: JsDialogKeyModifiers,
    key: &str,
    is_held: bool,
) -> Option<String> {
    if is_held {
        return None;
    }
    format_shortcut(
        modifiers.ctrl_or_platform,
        modifiers.shift,
        modifiers.alt,
        key,
    )
}

#[must_use]
pub fn is_system_close_window_shortcut(shortcut: &str) -> bool {
    !cfg!(target_os = "macos") && shortcut.eq_ignore_ascii_case("alt+f4")
}

#[must_use]
pub fn compute_js_dialog_layout(
    kind: &JsDialogKind,
    can_suppress: bool,
    measured_message_height_px: f32,
    avail_viewport_width_px: f32,
    avail_viewport_height_px: f32,
) -> JsDialogLayoutMetrics {
    // DialogShell framing: 18px top/bottom padding (36px) + 22px title + 12px footer gap + 32px footer = 102px.
    const BASE_CHROME_HEIGHT_PX: f32 = 102.0;
    const BODY_ITEM_GAP_PX: f32 = 10.0;
    const PROMPT_FIELD_HEIGHT_PX: f32 = 34.0;
    const SUPPRESS_ROW_HEIGHT_PX: f32 = 22.0;

    let avail_w = if avail_viewport_width_px.is_finite() && avail_viewport_width_px > 0.0 {
        avail_viewport_width_px
    } else {
        JS_DIALOG_MAX_WIDTH_PX + 24.0
    };
    let width_px = (avail_w - 24.0).clamp(JS_DIALOG_MIN_WIDTH_PX, JS_DIALOG_MAX_WIDTH_PX);

    let prompt_extra = if matches!(kind, JsDialogKind::Prompt { .. }) {
        BODY_ITEM_GAP_PX + PROMPT_FIELD_HEIGHT_PX
    } else {
        0.0
    };
    let suppress_extra = if can_suppress {
        BODY_ITEM_GAP_PX + SUPPRESS_ROW_HEIGHT_PX
    } else {
        0.0
    };
    let non_msg_h = BASE_CHROME_HEIGHT_PX + prompt_extra + suppress_extra;

    let raw_msg = if measured_message_height_px.is_finite() {
        measured_message_height_px.max(0.0)
    } else {
        0.0
    };
    let (message_viewport_height_px, msg_extra, message_needs_scroll) = if raw_msg <= 0.5 {
        (0.0, 0.0, false)
    } else {
        let avail_h = if avail_viewport_height_px.is_finite() && avail_viewport_height_px > 0.0 {
            avail_viewport_height_px
        } else {
            720.0
        };
        let max_msg_h =
            JS_DIALOG_MAX_MESSAGE_VIEWPORT_HEIGHT_PX.min((avail_h - non_msg_h - 24.0).max(44.0));
        let vp_h = raw_msg.ceil().clamp(20.0, max_msg_h);
        let needs_scroll = raw_msg > vp_h + 0.5;
        (vp_h, BODY_ITEM_GAP_PX + vp_h, needs_scroll)
    };

    let height_px = (non_msg_h + msg_extra).ceil().max(132.0);
    JsDialogLayoutMetrics {
        width_px,
        height_px,
        message_viewport_height_px,
        message_needs_scroll,
    }
}

#[must_use]
pub fn compute_js_dialog_local_y(
    chrome_bottom_px: f32,
    avail_height_px: f32,
    dialog_height_px: f32,
) -> f32 {
    let chrome_bottom = if chrome_bottom_px.is_finite() {
        chrome_bottom_px.max(0.0)
    } else {
        0.0
    };
    let avail_h = if avail_height_px.is_finite() {
        avail_height_px.max(0.0)
    } else {
        0.0
    };
    let dlg_h = if dialog_height_px.is_finite() {
        dialog_height_px.max(0.0)
    } else {
        0.0
    };
    let floor_y = chrome_bottom + 8.0;
    let top_inset = if chrome_bottom > 0.5 {
        JS_DIALOG_TOP_MARGIN_PX
    } else {
        JS_DIALOG_FULLSCREEN_TOP_MARGIN_PX
    };
    let max_fit_y = (chrome_bottom + avail_h - dlg_h - 8.0).max(floor_y);
    (chrome_bottom + top_inset).min(max_fit_y).max(floor_y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_formats_host_in_selected_language_and_guards_idn_homographs() {
        assert_eq!(
            format_js_dialog_title(
                "https://www.w3schools.com/js/tryit.asp?filename=tryjs_alert",
                Language::English
            ),
            "www.w3schools.com says"
        );
        assert_eq!(
            format_js_dialog_title("https://www.w3schools.com/js/tryit.asp", Language::Russian),
            "www.w3schools.com сообщает"
        );
        assert_eq!(
            format_js_dialog_title("http://127.0.0.1:8080/page", Language::Russian),
            "127.0.0.1:8080 сообщает"
        );
        // Cyrillic 'а' homograph under .com must stay Punycode, never spoof apple.com.
        assert_eq!(
            format_js_dialog_title("https://\u{0430}pple.com/", Language::English),
            "xn--pple-43d.com says"
        );
        assert_eq!(
            format_js_dialog_title("about:blank", Language::English),
            "This page says"
        );
        assert_eq!(
            format_js_dialog_title(
                "data:text/html,<script>alert(1)</script>",
                Language::Russian
            ),
            "Эта страница сообщает"
        );
        assert_eq!(
            format_js_dialog_title("", Language::Russian),
            "Эта страница сообщает"
        );
    }

    #[test]
    fn focus_order_covers_alert_confirm_and_prompt() {
        let alert = JsDialogKind::Alert;
        let confirm = JsDialogKind::Confirm;
        let prompt = JsDialogKind::Prompt {
            default_text: "hello".to_string(),
        };

        assert_eq!(
            initial_js_dialog_focus(&alert),
            JsDialogFocusTarget::OkButton
        );
        assert_eq!(
            initial_js_dialog_focus(&confirm),
            JsDialogFocusTarget::OkButton
        );
        assert_eq!(
            initial_js_dialog_focus(&prompt),
            JsDialogFocusTarget::PromptInput
        );

        assert_eq!(
            js_dialog_focus_order(&alert, false),
            vec![JsDialogFocusTarget::OkButton]
        );
        assert_eq!(
            js_dialog_focus_order(&confirm, true),
            vec![
                JsDialogFocusTarget::SuppressCheckbox,
                JsDialogFocusTarget::CancelButton,
                JsDialogFocusTarget::OkButton,
            ]
        );
        assert_eq!(
            js_dialog_focus_order(&prompt, true),
            vec![
                JsDialogFocusTarget::PromptInput,
                JsDialogFocusTarget::SuppressCheckbox,
                JsDialogFocusTarget::CancelButton,
                JsDialogFocusTarget::OkButton,
            ]
        );
    }

    #[test]
    fn keyboard_navigation_covers_prompt_checkbox_and_footer_buttons() {
        let confirm = JsDialogKind::Confirm;
        let prompt = JsDialogKind::Prompt {
            default_text: "hello".to_string(),
        };

        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::PromptInput,
                &prompt,
                true,
                "tab",
                false,
                false
            ),
            Some(JsDialogKeyOutcome::Focus(
                JsDialogFocusTarget::SuppressCheckbox
            ))
        );
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::PromptInput,
                &prompt,
                true,
                "left",
                false,
                false
            ),
            Some(JsDialogKeyOutcome::PassToTextInput)
        );
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::PromptInput,
                &prompt,
                true,
                " ",
                false,
                false
            ),
            Some(JsDialogKeyOutcome::PassToTextInput)
        );
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::SuppressCheckbox,
                &confirm,
                true,
                " ",
                false,
                false
            ),
            Some(JsDialogKeyOutcome::ToggleSuppress)
        );
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::SuppressCheckbox,
                &confirm,
                true,
                "enter",
                false,
                false
            ),
            Some(JsDialogKeyOutcome::Confirm)
        );
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::OkButton,
                &confirm,
                false,
                "left",
                false,
                false
            ),
            Some(JsDialogKeyOutcome::Focus(JsDialogFocusTarget::CancelButton))
        );
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::CancelButton,
                &confirm,
                false,
                "enter",
                false,
                false
            ),
            Some(JsDialogKeyOutcome::Cancel)
        );
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::OkButton,
                &confirm,
                false,
                "escape",
                false,
                false
            ),
            Some(JsDialogKeyOutcome::Cancel)
        );
    }

    #[test]
    fn layout_metrics_stay_compact_for_short_messages_and_cap_long_messages_with_scroll() {
        let short_alert =
            compute_js_dialog_layout(&JsDialogKind::Alert, false, 20.0, 1024.0, 720.0);
        assert_eq!(short_alert.width_px, JS_DIALOG_MAX_WIDTH_PX);
        assert!(!short_alert.message_needs_scroll);
        assert!(short_alert.height_px >= 130.0 && short_alert.height_px <= 170.0);

        let tall_alert =
            compute_js_dialog_layout(&JsDialogKind::Alert, false, 1800.0, 1024.0, 720.0);
        assert!(tall_alert.message_needs_scroll);
        assert_eq!(
            tall_alert.message_viewport_height_px,
            JS_DIALOG_MAX_MESSAGE_VIEWPORT_HEIGHT_PX
        );
        assert!(tall_alert.height_px <= 360.0);

        let prompt_with_suppress = compute_js_dialog_layout(
            &JsDialogKind::Prompt {
                default_text: String::new(),
            },
            true,
            40.0,
            340.0,
            720.0,
        );
        assert_eq!(prompt_with_suppress.width_px, 316.0);
        assert!(prompt_with_suppress.height_px > short_alert.height_px + 60.0);
    }

    #[test]
    fn page_dialog_vertical_position_places_top_below_toolbar_and_respects_floor() {
        let top_y = compute_js_dialog_local_y(80.0, 640.0, 152.0);
        assert_eq!(top_y, 80.0 + JS_DIALOG_TOP_MARGIN_PX);

        let fs_top_y = compute_js_dialog_local_y(0.0, 900.0, 152.0);
        assert_eq!(fs_top_y, JS_DIALOG_FULLSCREEN_TOP_MARGIN_PX);

        // When the window is very short vertically, top position nudges up to the 8px safety floor.
        let tight_top_y = compute_js_dialog_local_y(80.0, 160.0, 152.0);
        assert_eq!(tight_top_y, 88.0);
    }

    #[test]
    fn ctrl_tab_in_js_dialog_bypasses_intra_dialog_focus_cycle() {
        let alert = JsDialogKind::Alert;
        let confirm = JsDialogKind::Confirm;
        let prompt = JsDialogKind::Prompt {
            default_text: "Alex".to_string(),
        };

        // Ctrl+Tab and Ctrl+Shift+Tab must NOT cycle intra-dialog focus on buttons/checkboxes.
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::OkButton,
                &alert,
                false,
                "tab",
                false,
                true,
            ),
            None
        );
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::OkButton,
                &confirm,
                true,
                "tab",
                true,
                true,
            ),
            None
        );
        // Inside PromptInput, Ctrl+Tab must NOT cycle intra-dialog focus (passes to text input,
        // which ignores Ctrl+Tab so the dialog falls back to browser shortcuts).
        assert_eq!(
            resolve_js_dialog_key(
                JsDialogFocusTarget::PromptInput,
                &prompt,
                true,
                "tab",
                false,
                true,
            ),
            Some(JsDialogKeyOutcome::PassToTextInput)
        );
    }

    #[test]
    fn fallback_shortcut_resolves_tab_switching_and_browser_chords_without_eating_typing_or_repeats()
     {
        let ctrl = JsDialogKeyModifiers {
            ctrl_or_platform: true,
            ..Default::default()
        };
        let ctrl_shift = JsDialogKeyModifiers {
            ctrl_or_platform: true,
            shift: true,
            ..Default::default()
        };
        let shift = JsDialogKeyModifiers {
            shift: true,
            ..Default::default()
        };
        let alt = JsDialogKeyModifiers {
            alt: true,
            ..Default::default()
        };
        let none = JsDialogKeyModifiers::default();

        assert_eq!(
            resolve_js_dialog_fallback_shortcut(ctrl, "Tab", false),
            Some("ctrl+tab".to_string())
        );
        assert_eq!(
            resolve_js_dialog_fallback_shortcut(ctrl_shift, "Tab", false),
            Some("ctrl+shift+tab".to_string())
        );
        assert_eq!(
            resolve_js_dialog_fallback_shortcut(ctrl, "w", false),
            Some("ctrl+w".to_string())
        );
        assert_eq!(
            resolve_js_dialog_fallback_shortcut(ctrl, "е", false),
            Some("ctrl+t".to_string())
        );
        assert_eq!(
            resolve_js_dialog_fallback_shortcut(none, "F5", false),
            Some("f5".to_string())
        );
        // Held auto-repeat keys and plain dialog keys/typing must never fire browser shortcuts.
        assert_eq!(resolve_js_dialog_fallback_shortcut(ctrl, "Tab", true), None);
        assert_eq!(
            resolve_js_dialog_fallback_shortcut(none, "Tab", false),
            None
        );
        assert_eq!(
            resolve_js_dialog_fallback_shortcut(shift, "Tab", false),
            None
        );
        assert_eq!(
            resolve_js_dialog_fallback_shortcut(none, "Enter", false),
            None
        );
        assert_eq!(resolve_js_dialog_fallback_shortcut(none, "a", false), None);
        assert_eq!(
            resolve_js_dialog_fallback_shortcut(alt, "F4", false),
            Some("alt+f4".to_string())
        );
        if !cfg!(target_os = "macos") {
            assert!(is_system_close_window_shortcut("alt+f4"));
            assert!(is_system_close_window_shortcut("Alt+F4"));
        }
        assert!(!is_system_close_window_shortcut("ctrl+w"));
        assert!(!is_system_close_window_shortcut("ctrl+shift+w"));
        assert!(!is_system_close_window_shortcut("f4"));
    }
}
