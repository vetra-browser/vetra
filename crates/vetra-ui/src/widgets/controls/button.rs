use gpui::{
    App, ClickEvent, Context, ElementId, Hsla, IntoElement, Render, RenderOnce, SharedString,
    Window, div, prelude::*, px,
};
use std::time::Instant;

#[cfg(test)]
use super::element_id_debug_selector;
use crate::motion::{
    InteractiveMotion, apply_press_tint, lerp_hsla, lerp_optional_hsla, spatial_fast_spring,
};
use crate::widgets::{
    ClickHandler, IconGlyph, SELECT_TRIGGER_HEIGHT_PX, UiLabel, UiPalette, VectorIcon,
};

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

#[must_use]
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
#[must_use]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<IconGlyph>,
    variant: ButtonVariant,
    size: ButtonSize,
    danger_hover: bool,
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
            danger_hover: false,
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

    pub fn danger_on_hover(mut self) -> Self {
        self.danger_hover = true;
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

struct ButtonColors {
    bg: Option<Hsla>,
    hover_bg: Hsla,
    border: Option<Hsla>,
    hover_border: Option<Hsla>,
    fg: Hsla,
    hover_fg: Hsla,
}

fn resolve_button_colors(
    variant: ButtonVariant,
    danger_hover: bool,
    p: &UiPalette,
) -> ButtonColors {
    match variant {
        ButtonVariant::Secondary if danger_hover => ButtonColors {
            bg: Some(p.control_bg),
            hover_bg: p.danger_bg.opacity(0.85),
            border: Some(p.control_border),
            hover_border: Some(p.danger_border.opacity(0.85)),
            fg: p.text_primary,
            hover_fg: p.text_strong,
        },
        ButtonVariant::Secondary => ButtonColors {
            bg: Some(p.control_bg),
            hover_bg: p.control_hover_bg,
            border: Some(p.control_border),
            hover_border: Some(p.card_hover_border),
            fg: p.text_primary,
            hover_fg: p.text_strong,
        },
        ButtonVariant::Primary => ButtonColors {
            bg: Some(p.accent_bg),
            hover_bg: p.accent_hover_bg,
            border: Some(p.accent_border),
            hover_border: Some(p.accent_border),
            fg: p.text_strong,
            hover_fg: p.text_strong,
        },
        ButtonVariant::Ghost if danger_hover => ButtonColors {
            bg: None,
            hover_bg: p.danger_bg.opacity(0.85),
            border: None,
            hover_border: None,
            fg: p.text_primary,
            hover_fg: p.text_strong,
        },
        ButtonVariant::Ghost => ButtonColors {
            bg: None,
            hover_bg: p.control_hover_bg,
            border: None,
            hover_border: None,
            fg: p.text_primary,
            hover_fg: p.text_strong,
        },
        ButtonVariant::Danger => ButtonColors {
            bg: Some(p.danger_bg),
            hover_bg: p.danger_hover_bg,
            border: Some(p.danger_border),
            hover_border: Some(p.danger_border),
            fg: p.text_strong,
            hover_fg: p.text_strong,
        },
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let m = button_size_metrics(self.size);
        let radius_px = m.radius_px;
        let colors = resolve_button_colors(self.variant, self.danger_hover, &p);

        let id = self.id;
        let icon = self.icon;
        let label = self.label;
        let disabled = self.disabled;
        let focused = self.focused && !disabled;
        let focus_ring_color = lerp_hsla(p.accent_border, p.text_strong, 0.45);
        let on_click = self.on_click;

        let inner = InteractiveMotion::new(id.clone(), move |frame| {
            let text_color = lerp_hsla(colors.fg, colors.hover_fg, frame.hover);
            let bg_fill = lerp_optional_hsla(colors.bg, Some(colors.hover_bg), frame.hover)
                .map(|c| apply_press_tint(c, frame.press));
            let cur_border = lerp_optional_hsla(colors.border, colors.hover_border, frame.hover);

            #[cfg(test)]
            let debug_sel = element_id_debug_selector(&id);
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
                .text_color(text_color);
            #[cfg(test)]
            {
                el = el.debug_selector(move || debug_sel.clone());
            }
            el = match m.fixed_height_px {
                Some(h_px) => el.h(px(h_px)),
                None => el.py(px(m.py_val)),
            };

            if let Some(bg_color) = bg_fill {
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

struct IconTooltipView {
    text: SharedString,
    shortcut: Option<SharedString>,
    palette: UiPalette,
    created_at: Instant,
}

impl Render for IconTooltipView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let opacity = if cx.reduce_motion() {
            1.0
        } else {
            let elapsed = self.created_at.elapsed().as_secs_f32();
            let raw = (elapsed / 0.11).clamp(0.0, 1.0);
            if raw < 1.0 {
                window.request_animation_frame();
            }
            crate::motion::m3_emphasized_decelerate(raw)
        };
        let mut row = div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(self.palette.popup_bg)
            .border_1()
            .border_color(self.palette.popup_border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .shadow_md()
            .opacity(opacity)
            .child(
                div()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(self.palette.text_primary)
                    .whitespace_nowrap()
                    .child(UiLabel::new(self.text.clone())),
            );
        if let Some(ref sc) = self.shortcut
            && !sc.is_empty()
        {
            row = row.child(
                div()
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(self.palette.text_muted)
                    .whitespace_nowrap()
                    .child(UiLabel::new(sc.clone())),
            );
        }
        row
    }
}

pub(crate) fn make_icon_tooltip(
    text: SharedString,
    palette: &UiPalette,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    make_icon_tooltip_with_shortcut(text, None, palette)
}

pub(crate) fn make_icon_tooltip_with_shortcut(
    text: SharedString,
    shortcut: Option<SharedString>,
    palette: &UiPalette,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let palette = *palette;
    move |_window, cx| {
        let text = text.clone();
        let shortcut = shortcut.clone();
        cx.new(move |_| IconTooltipView {
            text,
            shortcut,
            palette,
            created_at: Instant::now(),
        })
        .into()
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent icon button visual and interaction flags"
)]
#[derive(IntoElement)]
#[must_use]
pub struct IconButton {
    id: ElementId,
    glyph: IconGlyph,
    box_size_px: f32,
    icon_size_px: f32,
    ghost: bool,
    danger_hover: bool,
    active: bool,
    disabled: bool,
    palette: UiPalette,
    tooltip: Option<SharedString>,
    tooltip_shortcut: Option<SharedString>,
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
            danger_hover: false,
            active: false,
            disabled: false,
            palette: UiPalette::default(),
            tooltip: None,
            tooltip_shortcut: None,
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

    pub fn danger_on_hover(mut self) -> Self {
        self.danger_hover = true;
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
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

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn tooltip_shortcut(mut self, shortcut: Option<impl Into<SharedString>>) -> Self {
        self.tooltip_shortcut = shortcut.map(Into::into);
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
        let danger_hover = self.danger_hover;
        let active = self.active;
        let disabled = self.disabled;
        let tooltip = self.tooltip;
        let tooltip_shortcut = self.tooltip_shortcut;
        let on_click = self.on_click;

        InteractiveMotion::new(id.clone(), move |frame| {
            let emph = frame.hover.max(frame.active);
            let base_bg = if ghost { None } else { Some(p.control_bg) };
            let target_hover_bg = if danger_hover {
                p.danger_bg.opacity(0.85)
            } else {
                p.control_hover_bg
            };
            let bg_fill = lerp_optional_hsla(base_bg, Some(target_hover_bg), emph)
                .map(|c| apply_press_tint(c, frame.press));
            let text_color = lerp_hsla(p.text_primary, p.text_strong, emph);

            #[cfg(test)]
            let debug_sel = element_id_debug_selector(&id);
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
                .text_color(text_color)
                .child(VectorIcon::new(glyph).size(icon_size_px));
            #[cfg(test)]
            {
                el = el.debug_selector(move || debug_sel.clone());
            }

            if let Some(bg_color) = bg_fill {
                el = el.bg(bg_color);
            }
            if !ghost {
                let target_hover_border = if danger_hover {
                    p.danger_border.opacity(0.85)
                } else {
                    p.card_hover_border
                };
                let closed_border = lerp_hsla(p.control_border, target_hover_border, frame.hover);
                let border_color = lerp_hsla(closed_border, p.accent_border, frame.active);
                el = el.border_1().border_color(border_color);
            }
            if let Some(tip) = tooltip {
                el = el.tooltip(make_icon_tooltip_with_shortcut(tip, tooltip_shortcut, &p));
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
