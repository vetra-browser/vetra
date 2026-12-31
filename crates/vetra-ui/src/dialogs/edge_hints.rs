use gpui::{AnyElement, Context, Hsla, IntoElement, Render, Window, div, prelude::*, px, rgba};
use vetra_core::{Language, PanelEdge};

use crate::motion::{lerp_hsla, m3_emphasized_decelerate};
use crate::widgets::{IconGlyph, UiLabel, UiPalette, VectorIcon};

pub const EMPTY_EDGE_HINT_BAND_PX: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmptyEdgeHintSnapshot {
    pub edge: PanelEdge,
    pub visibility: f32,
    pub hover: f32,
}

pub struct EmptyEdgeHintsOverlayView {
    palette: UiPalette,
    language: Language,
    hints: Vec<EmptyEdgeHintSnapshot>,
    reduce_motion: bool,
}

impl EmptyEdgeHintsOverlayView {
    #[must_use]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        hints: Vec<EmptyEdgeHintSnapshot>,
        reduce_motion: bool,
    ) -> Self {
        Self {
            palette: *palette,
            language,
            hints,
            reduce_motion,
        }
    }

    pub fn set_state(
        &mut self,
        palette: &UiPalette,
        language: Language,
        hints: Vec<EmptyEdgeHintSnapshot>,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        let changed =
            self.language != language || self.reduce_motion != reduce_motion || self.hints != hints;
        self.palette = *palette;
        self.language = language;
        self.hints = hints;
        self.reduce_motion = reduce_motion;
        if changed {
            cx.notify();
        }
    }

    fn build_horizontal_pill(
        label: &'static str,
        fill_col: Hsla,
        border_col: Hsla,
        text_col: Hsla,
    ) -> gpui::Div {
        div()
            .relative()
            .px(px(10.0))
            .py(px(2.0))
            .rounded_full()
            .border_1()
            .border_color(border_col)
            .bg(fill_col)
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(5.0))
            .text_color(text_col)
            .child(VectorIcon::new(IconGlyph::Plus).size(12.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(16.0))
                    .child(UiLabel::new(label)),
            )
    }

    fn render_horizontal_hint(&self, hint: EmptyEdgeHintSnapshot) -> Option<AnyElement> {
        let vis_phase = if self.reduce_motion {
            hint.visibility
        } else {
            m3_emphasized_decelerate(hint.visibility)
        };
        if vis_phase <= 0.005 {
            return None;
        }
        let hover_phase = if self.reduce_motion {
            hint.hover
        } else {
            m3_emphasized_decelerate(hint.hover)
        };
        let accent: Hsla = rgba(0x60_a5_fa_ff).into();
        let band_bg = lerp_hsla(
            rgba(0x0f_17_2a_88).into(),
            rgba(0x1e_3a_5f_cc).into(),
            hover_phase,
        );
        let fill_col = lerp_hsla(
            self.palette.popup_bg.opacity(0.92),
            rgba(0x1e_3a_5f_f2).into(),
            hover_phase,
        );
        let border_col = lerp_hsla(
            self.palette.text_strong.opacity(0.28),
            accent.opacity(0.95),
            hover_phase,
        );
        let text_col = lerp_hsla(
            self.palette.text_strong.opacity(0.85),
            rgba(0xdb_ea_fe_ff).into(),
            hover_phase,
        );
        let label = self.language.strings().toolbar_new_panel;
        let mut row = div()
            .relative()
            .w_full()
            .h(px(EMPTY_EDGE_HINT_BAND_PX))
            .bg(band_bg)
            .flex()
            .items_center()
            .justify_center();
        if hover_phase > 0.005 {
            row = row.child(
                div()
                    .absolute()
                    .left(px(8.0))
                    .right(px(8.0))
                    .h(px(3.0))
                    .rounded_full()
                    .bg(accent.opacity(hover_phase)),
            );
        }
        row = row.child(Self::build_horizontal_pill(
            label, fill_col, border_col, text_col,
        ));
        let row_h = (EMPTY_EDGE_HINT_BAND_PX * vis_phase).max(0.0);
        let shifted = match hint.edge {
            PanelEdge::Bottom => div().w_full().child(row),
            _ => div()
                .w_full()
                .mt(px(-EMPTY_EDGE_HINT_BAND_PX * (1.0 - vis_phase)))
                .child(row),
        };
        let mut wrapper = div()
            .absolute()
            .left_0()
            .right_0()
            .h(px(row_h))
            .overflow_hidden()
            .opacity(vis_phase)
            .child(shifted);
        wrapper = match hint.edge {
            PanelEdge::Bottom => wrapper.bottom_0(),
            _ => wrapper.top_0(),
        };
        Some(wrapper.into_any_element())
    }

    fn render_vertical_hint(&self, hint: EmptyEdgeHintSnapshot) -> Option<AnyElement> {
        let vis_phase = if self.reduce_motion {
            hint.visibility
        } else {
            m3_emphasized_decelerate(hint.visibility)
        };
        if vis_phase <= 0.005 {
            return None;
        }
        let hover_phase = if self.reduce_motion {
            hint.hover
        } else {
            m3_emphasized_decelerate(hint.hover)
        };
        let accent: Hsla = rgba(0x60_a5_fa_ff).into();
        let band_bg = lerp_hsla(
            rgba(0x0f_17_2a_88).into(),
            rgba(0x1e_3a_5f_cc).into(),
            hover_phase,
        );
        let fill_col = lerp_hsla(
            self.palette.popup_bg.opacity(0.92),
            rgba(0x1e_3a_5f_f2).into(),
            hover_phase,
        );
        let border_col = lerp_hsla(
            self.palette.text_strong.opacity(0.28),
            accent.opacity(0.95),
            hover_phase,
        );
        let text_col = lerp_hsla(
            self.palette.text_strong.opacity(0.85),
            rgba(0xdb_ea_fe_ff).into(),
            hover_phase,
        );
        let badge = div()
            .w(px(22.0))
            .h(px(22.0))
            .rounded_full()
            .border_1()
            .border_color(border_col)
            .bg(fill_col)
            .flex()
            .items_center()
            .justify_center()
            .text_color(text_col)
            .child(VectorIcon::new(IconGlyph::Plus).size(12.0));
        let mut col = div()
            .relative()
            .w(px(EMPTY_EDGE_HINT_BAND_PX))
            .h_full()
            .bg(band_bg)
            .flex()
            .items_center()
            .justify_center();
        if hover_phase > 0.005 {
            col = col.child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .bottom(px(8.0))
                    .w(px(3.0))
                    .rounded_full()
                    .bg(accent.opacity(hover_phase)),
            );
        }
        col = col.child(badge);
        let col_w = (EMPTY_EDGE_HINT_BAND_PX * vis_phase).max(0.0);
        let shifted = match hint.edge {
            PanelEdge::Right => div().h_full().child(col),
            _ => div()
                .h_full()
                .ml(px(-EMPTY_EDGE_HINT_BAND_PX * (1.0 - vis_phase)))
                .child(col),
        };
        let mut wrapper = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(col_w))
            .overflow_hidden()
            .opacity(vis_phase)
            .child(shifted);
        wrapper = match hint.edge {
            PanelEdge::Right => wrapper.right_0(),
            _ => wrapper.left_0(),
        };
        Some(wrapper.into_any_element())
    }
}

impl Render for EmptyEdgeHintsOverlayView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div().relative().size_full();
        for &hint in &self.hints {
            let el = if hint.edge.is_vertical() {
                self.render_vertical_hint(hint)
            } else {
                self.render_horizontal_hint(hint)
            };
            if let Some(el) = el {
                root = root.child(el);
            }
        }
        root
    }
}
