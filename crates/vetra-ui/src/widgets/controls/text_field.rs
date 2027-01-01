use gpui::{
    App, Bounds, ClickEvent, ElementId, Hsla, IntoElement, MouseButton, MouseDownEvent, RenderOnce,
    ShapedLine, SharedString, TextAlign, TextRun, Window, canvas, div, fill, point, prelude::*, px,
    size,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use super::IconButton;
use crate::motion::{
    InteractiveMotion, MotionFrame, caret_blink_alpha, effects_fast_spring, lerp_hsla,
};
use crate::widgets::{
    AnimatedHorizontalReveal, ClickHandler, IconGlyph, UiPalette, VectorIcon,
    resolve_optical_baseline_delta,
};

pub type TextInputMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// Single-line native text input with optional leading icon, horizontal caret auto-scroll,
/// animated focus/validation border, blinking caret, selection highlight, and optional clear button.
#[derive(IntoElement)]
#[must_use]
pub struct TextField {
    id: ElementId,
    value: SharedString,
    placeholder: SharedString,
    leading_icon: Option<IconGlyph>,
    surface_control: bool,
    invalid: bool,
    focused: bool,
    cursor: usize,
    selection: std::ops::Range<usize>,
    caret_active_at: Instant,
    text_line: Option<Rc<RefCell<Option<ShapedLine>>>>,
    text_origin_x: Option<Rc<RefCell<f32>>>,
    palette: UiPalette,
    trailing_badge: Option<(bool, SharedString, Hsla)>,
    on_mouse_down: Option<TextInputMouseDownHandler>,
    on_clear: Option<ClickHandler>,
}

impl TextField {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        let value = value.into();
        let len = value.len();
        Self {
            id: id.into(),
            value,
            placeholder: SharedString::default(),
            leading_icon: None,
            surface_control: false,
            invalid: false,
            focused: false,
            cursor: len,
            selection: len..len,
            caret_active_at: Instant::now(),
            text_line: None,
            text_origin_x: None,
            palette: UiPalette::dark(),
            trailing_badge: None,
            on_mouse_down: None,
            on_clear: None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn leading_icon(mut self, icon: IconGlyph) -> Self {
        self.leading_icon = Some(icon);
        self
    }

    pub fn surface_control(mut self, surface_control: bool) -> Self {
        self.surface_control = surface_control;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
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

    pub fn trailing_badge(
        mut self,
        visible: bool,
        text: impl Into<SharedString>,
        color: Hsla,
    ) -> Self {
        self.trailing_badge = Some((visible, text.into(), color));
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

    fn build_text_canvas(
        &self,
        display_text: SharedString,
        is_empty: bool,
    ) -> impl IntoElement + use<> {
        let palette = self.palette;
        let focused = self.focused;
        let cursor_clamped = self.cursor.min(display_text.len());
        let sel_start = self.selection.start.min(display_text.len());
        let sel_end = self.selection.end.min(display_text.len());
        let caret_active_at = self.caret_active_at;
        let text_line = self.text_line.clone();
        let text_origin_x = self.text_origin_x.clone();

        canvas(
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
                let avail_w = f32::from(bounds.size.width).max(1.0);
                let line_w = f32::from(line.width);
                let caret_x = if is_empty {
                    px(0.0)
                } else {
                    line.x_for_index(cursor_clamped)
                };
                let scroll_x = if focused && !is_empty && line_w > (avail_w - 4.0).max(1.0) {
                    let max_scroll = (line_w - avail_w + 6.0).max(0.0);
                    (f32::from(caret_x) - (avail_w - 8.0).max(0.0)).clamp(0.0, max_scroll)
                } else {
                    0.0
                };
                let draw_origin_x = bounds.origin.x - px(scroll_x);
                let box_y =
                    bounds.origin.y + ((bounds.size.height - line_height) * 0.5).max(px(0.0));
                let text_origin = point(draw_origin_x, box_y + delta_y);

                if let Some(ref origin_cell) = text_origin_x {
                    *origin_cell.borrow_mut() = f32::from(draw_origin_x);
                }

                if focused && !is_empty && sel_start != sel_end {
                    let start_x = line.x_for_index(sel_start);
                    let end_x = line.x_for_index(sel_end);
                    let sel_bounds = Bounds::new(
                        point(draw_origin_x + start_x, box_y),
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
                    let caret_bounds = Bounds::new(
                        point(draw_origin_x + caret_x, box_y + px(1.0)),
                        size(px(1.5), (line_height - px(2.0)).max(px(12.0))),
                    );
                    window.paint_quad(fill(caret_bounds, palette.link_hover.opacity(alpha)));
                    if !reduce_motion {
                        window.request_animation_frame();
                    }
                }

                if let Some(ref line_cell) = text_line {
                    *line_cell.borrow_mut() = (!is_empty).then_some(line);
                }
            },
        )
        .w_full()
        .h(px(22.0))
    }
}

fn resolve_text_field_colors(
    surface_control: bool,
    invalid: bool,
    palette: &UiPalette,
) -> (Hsla, Hsla, Hsla, Hsla) {
    let (bg_rest, bg_hover, base_border_rest) = if surface_control {
        (
            lerp_hsla(palette.window_bg, palette.control_bg, 0.72),
            lerp_hsla(palette.control_bg, palette.control_hover_bg, 0.55),
            palette.control_border,
        )
    } else {
        (
            palette.card_bg,
            lerp_hsla(palette.card_bg, palette.card_hover_bg, 0.55),
            palette.card_border,
        )
    };
    let border_rest = if invalid {
        lerp_hsla(base_border_rest, palette.danger_border, 0.75)
    } else {
        base_border_rest
    };
    let border_focus = if invalid {
        palette.danger_border
    } else {
        palette.accent_border
    };
    (bg_rest, bg_hover, border_rest, border_focus)
}

fn build_text_field_trailing_badge(
    id: &ElementId,
    trailing_badge: Option<(bool, SharedString, Hsla)>,
) -> Option<AnimatedHorizontalReveal> {
    let (visible, badge_text, badge_color) = trailing_badge?;
    let badge_reveal_id = ElementId::Name(SharedString::from(format!("{id:?}-badge-reveal")));
    Some(
        AnimatedHorizontalReveal::new(badge_reveal_id, visible, move || {
            div()
                .flex_shrink_0()
                .cursor_default()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(badge_color)
                .whitespace_nowrap()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(badge_text)
        })
        .leading_gap_px(6.0)
        .fast(true),
    )
}

impl RenderOnce for TextField {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let is_empty = self.value.is_empty();
        let display_text: SharedString = if is_empty {
            self.placeholder.clone()
        } else {
            self.value.clone()
        };
        let text_canvas = self.build_text_canvas(display_text, is_empty);

        let TextField {
            id,
            leading_icon,
            surface_control,
            invalid,
            focused,
            palette,
            trailing_badge,
            on_mouse_down,
            on_clear,
            ..
        } = self;

        let badge_wrap = build_text_field_trailing_badge(&id, trailing_badge);
        let show_clear = !is_empty && on_clear.is_some();
        let clear_id = ElementId::Name(SharedString::from(format!("{id:?}-clear")));
        let clear_reveal_id = ElementId::Name(SharedString::from(format!("{id:?}-clear-reveal")));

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

        let (bg_rest, bg_hover, border_rest, border_focus) =
            resolve_text_field_colors(surface_control, invalid, &palette);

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
                .cursor_text();

            if let Some(glyph) = leading_icon {
                row = row.child(
                    div()
                        .flex_shrink_0()
                        .child(VectorIcon::new(glyph).size(14.0).color(icon_color)),
                );
            }

            row = row
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .child(text_canvas),
                )
                .when_some(badge_wrap, gpui::ParentElement::child)
                .child(clear_wrap);

            if let Some(handler) = on_mouse_down {
                row = row.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event, window, cx);
                });
            }

            row
        })
        .active(focused)
        .pressable(false)
        .hover_spring(Some(effects_fast_spring()))
        .active_spring(Some(effects_fast_spring()))
    }
}

/// Single-line native search input with leading search icon, animated focus border,
/// blinking caret, selection highlight, and animated clear button.
#[derive(IntoElement)]
#[must_use]
pub struct SearchInput {
    inner: TextField,
}

impl SearchInput {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            inner: TextField::new(id, value).leading_icon(IconGlyph::Search),
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.inner = self.inner.placeholder(placeholder);
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.inner = self.inner.focused(focused);
        self
    }

    pub fn cursor(mut self, cursor: usize) -> Self {
        self.inner = self.inner.cursor(cursor);
        self
    }

    pub fn selection(mut self, selection: std::ops::Range<usize>) -> Self {
        self.inner = self.inner.selection(selection);
        self
    }

    pub fn caret_active_at(mut self, at: Instant) -> Self {
        self.inner = self.inner.caret_active_at(at);
        self
    }

    pub fn text_metrics(
        mut self,
        line: Rc<RefCell<Option<ShapedLine>>>,
        origin_x: Rc<RefCell<f32>>,
    ) -> Self {
        self.inner = self.inner.text_metrics(line, origin_x);
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.inner = self.inner.palette(palette);
        self
    }

    pub fn on_mouse_down(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.inner = self.inner.on_mouse_down(handler);
        self
    }

    pub fn on_clear(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.inner = self.inner.on_clear(handler);
        self
    }
}

impl RenderOnce for SearchInput {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        self.inner
    }
}
