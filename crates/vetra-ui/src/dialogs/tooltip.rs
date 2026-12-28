use gpui::{Context, IntoElement, Render, SharedString, TextRun, Window, div, prelude::*, px};

use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::widgets::{UiLabel, UiPalette};

pub const CHROME_TOOLTIP_HEIGHT_PX: f32 = 26.0;
pub const CHROME_TOOLTIP_GAP_BELOW_ANCHOR_PX: f32 = 6.0;

const CHROME_TOOLTIP_SLIDE_OFFSET_PX: f32 = 4.0;

const CHROME_TOOLTIP_PAD_X_PX: f32 = 8.0;
const CHROME_TOOLTIP_HINT_GAP_PX: f32 = 8.0;
const CHROME_TOOLTIP_FONT_SIZE_PX: f32 = 12.0;
const CHROME_TOOLTIP_HINT_FONT_SIZE_PX: f32 = 11.5;
const CHROME_TOOLTIP_MIN_WIDTH_PX: f32 = 36.0;
const CHROME_TOOLTIP_MAX_WIDTH_PX: f32 = 360.0;

pub fn measure_chrome_tooltip_width(label: &str, shortcut: Option<&str>, window: &Window) -> f32 {
    let font = window.text_style().font();
    let color = gpui::white();

    let label_run = TextRun {
        len: label.len(),
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let label_w = f32::from(
        window
            .text_system()
            .shape_line(
                SharedString::from(label.to_string()),
                px(CHROME_TOOLTIP_FONT_SIZE_PX),
                &[label_run],
                None,
            )
            .width,
    );

    let shortcut_w = shortcut.filter(|s| !s.is_empty()).map_or(0.0, |sc| {
        let run = TextRun {
            len: sc.len(),
            font,
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        f32::from(
            window
                .text_system()
                .shape_line(
                    SharedString::from(sc.to_string()),
                    px(CHROME_TOOLTIP_HINT_FONT_SIZE_PX),
                    &[run],
                    None,
                )
                .width,
        ) + CHROME_TOOLTIP_HINT_GAP_PX
    });

    (label_w + shortcut_w + CHROME_TOOLTIP_PAD_X_PX * 2.0 + 4.0)
        .ceil()
        .clamp(CHROME_TOOLTIP_MIN_WIDTH_PX, CHROME_TOOLTIP_MAX_WIDTH_PX)
}

/// Click-through, non-focus-stealing floating tooltip (`WindowKind::PopUp`) rendered above
/// native CEF child `HWND`s when hovering browser chrome buttons.
pub struct ChromeTooltipPopupView {
    palette: UiPalette,
    label: SharedString,
    shortcut: Option<SharedString>,
    motion: PopupWindowMotion,
}

impl ChromeTooltipPopupView {
    pub fn new(
        palette: &UiPalette,
        label: SharedString,
        shortcut: Option<SharedString>,
        width_logical: f32,
        animations_enabled: bool,
    ) -> Self {
        Self {
            palette: *palette,
            label,
            shortcut,
            motion: PopupWindowMotion::new(
                animations_enabled,
                width_logical,
                CHROME_TOOLTIP_HEIGHT_PX,
                CHROME_TOOLTIP_SLIDE_OFFSET_PX,
            ),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "tooltip update receives flat label, shortcut, palette, and layout metrics"
    )]
    pub fn update_content(
        &mut self,
        label: SharedString,
        shortcut: Option<SharedString>,
        target_left_px: i32,
        target_top_px: i32,
        width_logical: f32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.label = label;
        self.shortcut = shortcut;
        self.motion.set_anchor_and_size(
            target_left_px,
            target_top_px,
            width_logical,
            CHROME_TOOLTIP_HEIGHT_PX,
            scale_factor,
        );
        cx.notify();
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_left_px, target_top_px, scale_factor, cx);
    }

    pub fn begin_exit(&mut self, on_complete: PopupAppCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }
}

impl Render for ChromeTooltipPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.motion.step_motion(window, cx);
        let p = self.palette;
        let opacity = self.motion.opacity();

        let mut row = div()
            .size_full()
            .rounded(px(6.0))
            .bg(p.popup_bg)
            .border_1()
            .border_color(p.popup_border)
            .px(px(CHROME_TOOLTIP_PAD_X_PX))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(CHROME_TOOLTIP_HINT_GAP_PX))
            .overflow_hidden()
            .opacity(opacity)
            .child(
                div()
                    .text_size(px(CHROME_TOOLTIP_FONT_SIZE_PX))
                    .line_height(px(16.0))
                    .text_color(p.text_primary)
                    .whitespace_nowrap()
                    .child(UiLabel::new(self.label.clone())),
            );

        if let Some(ref sc) = self.shortcut
            && !sc.is_empty()
        {
            row = row.child(
                div()
                    .text_size(px(CHROME_TOOLTIP_HINT_FONT_SIZE_PX))
                    .line_height(px(16.0))
                    .text_color(p.text_muted)
                    .whitespace_nowrap()
                    .child(UiLabel::new(sc.clone())),
            );
        }

        row
    }
}
