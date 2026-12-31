use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClickEvent, Context, ElementId, Hsla,
    IntoElement, MouseButton, MouseDownEvent, Render, RenderOnce, ShapedLine, SharedString,
    TextAlign, TextRun, Window, anchored, canvas, deferred, div, fill, point, prelude::*, px, size,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use super::{
    AnimatedHorizontalReveal, ClickHandler, DismissHandler, IconGlyph, LinkClickDisposition,
    MENU_DIVIDER_HEIGHT_PX, MENU_DIVIDER_MARGIN_Y_PX, MENU_ITEM_HEIGHT_PX, MENU_POPUP_PADDING_PX,
    SELECT_DEFAULT_WIDTH_PX, SELECT_MAX_VISIBLE_ITEMS, SELECT_TRIGGER_HEIGHT_PX,
    SelectMenuScrollHost, SharedLinkClickHandler, UiLabel, UiPalette, VectorIcon,
    resolve_optical_baseline_delta, select_popup_height, system_prefers_overlay_scrollbars,
};
use crate::motion::{
    InteractiveMotion, MotionFrame, POPUP_ENTER_DURATION, apply_press_tint, caret_blink_alpha,
    effects_fast_spring, lerp_hsla, lerp_optional_hsla, m3_emphasized_decelerate,
    spatial_fast_spring,
};

#[cfg(test)]
pub(crate) fn element_id_debug_selector(id: &ElementId) -> String {
    match id {
        ElementId::Name(name) => name.to_string(),
        ElementId::NamedInteger(name, n) => format!("{name}:{n}"),
        other => format!("{other:?}"),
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

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent checkbox value, focus, and disabled flags"
)]
#[derive(IntoElement)]
#[must_use]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    indeterminate: bool,
    focused: bool,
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
            focused: false,
            disabled: false,
            palette: UiPalette::default(),
            on_click: None,
        }
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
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
        let focused = self.focused && !disabled;
        let focus_ring_color = lerp_hsla(p.accent_border, p.text_strong, 0.45);
        let ring_id = ElementId::Name(SharedString::from(format!("{id:?}-focus-ring")));
        let on_click = self.on_click;
        let glyph = if indeterminate {
            IconGlyph::Minus
        } else {
            IconGlyph::Check
        };

        let box_el = InteractiveMotion::new(id.clone(), move |frame| {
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
        .disabled(disabled);

        InteractiveMotion::new(ring_id.clone(), move |ring_frame| {
            let mut wrap = div().id(ring_id).relative().flex_shrink_0();
            if ring_frame.active > 0.01 {
                wrap = wrap.child(
                    div()
                        .absolute()
                        .top(px(-3.0))
                        .left(px(-3.0))
                        .right(px(-3.0))
                        .bottom(px(-3.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(focus_ring_color.opacity(ring_frame.active)),
                );
            }
            wrap.child(box_el)
        })
        .active(focused)
        .pressable(false)
        .active_spring(Some(effects_fast_spring()))
    }
}

#[derive(IntoElement)]
#[must_use]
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
#[must_use]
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

            #[cfg(test)]
            let debug_sel = element_id_debug_selector(&id);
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
            #[cfg(test)]
            {
                row = row.debug_selector(move || debug_sel.clone());
            }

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
    #[must_use]
    pub fn new() -> Self {
        Self { open_id: None }
    }

    pub fn is_open(&self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.open_id.as_ref() == Some(&id)
    }

    #[must_use]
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

#[must_use]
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
#[must_use]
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

    #[must_use]
    pub fn selected_label(&self) -> SharedString {
        self.options
            .iter()
            .find(|opt| opt.selected)
            .map_or_else(|| self.placeholder.clone(), |opt| opt.label.clone())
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
            let trigger_text = lerp_hsla(p.text_primary, p.text_strong, emph);
            let chevron_color = lerp_hsla(p.text_secondary, p.text_primary, emph);
            let chevron_angle = frame.active * std::f32::consts::PI;

            #[cfg(test)]
            let debug_sel = element_id_debug_selector(&trigger_id);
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
                .text_color(trigger_text)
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
            #[cfg(test)]
            {
                el = el.debug_selector(move || debug_sel.clone());
            }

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
            wrapper = wrapper.child(build_anchored_select_menu(
                &self.id,
                self.width_px,
                &p,
                self.options,
                self.on_dismiss,
            ));
        }

        wrapper
    }
}

fn render_select_option_row(opt: SelectOption, p: &UiPalette) -> AnyElement {
    let row_fg = if opt.selected {
        p.text_strong
    } else {
        p.text_primary
    };
    let hover_bg = p.popup_item_hover_bg;
    let hover_text = p.text_strong;
    let opt_id = opt.id;
    let opt_label = opt.label;
    let opt_selected = opt.selected;
    let opt_disabled = opt.disabled;
    let opt_click = opt.on_click;
    let link_color = p.link;

    InteractiveMotion::new(opt_id.clone(), move |frame| {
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

        let text_color = lerp_hsla(row_fg, hover_text, frame.hover);
        let bg_fill = lerp_optional_hsla(None, Some(hover_bg), frame.hover)
            .map(|c| apply_press_tint(c, frame.press));

        #[cfg(test)]
        let debug_sel = element_id_debug_selector(&opt_id);
        let mut r = div().id(opt_id).w_full();
        #[cfg(test)]
        {
            r = r.debug_selector(move || debug_sel.clone());
        }
        r = r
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
            .text_color(text_color)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(UiLabel::new(opt_label)),
            )
            .child(check_slot);

        if let Some(bg_c) = bg_fill {
            r = r.bg(bg_c);
        }
        if opt_disabled {
            r = r.opacity(0.45);
        } else if let Some(handler) = opt_click {
            r = r.on_click(handler);
        }
        r
    })
    .disabled(opt_disabled)
    .into_any_element()
}

pub(crate) fn build_anchored_select_menu(
    base_id: &ElementId,
    width_px: f32,
    p: &UiPalette,
    options: Vec<SelectOption>,
    on_dismiss: Option<DismissHandler>,
) -> gpui::Div {
    let p = *p;
    let menu_id = ElementId::NamedChild(Arc::new(base_id.clone()), SharedString::from("menu"));
    let menu_scroll_id =
        ElementId::NamedChild(Arc::new(base_id.clone()), SharedString::from("menu-scroll"));
    let menu_scrollbar_id = ElementId::NamedChild(
        Arc::new(base_id.clone()),
        SharedString::from("menu-scrollbar"),
    );
    let menu_host_id = ElementId::NamedChild(
        Arc::new(base_id.clone()),
        SharedString::from("menu-scroll-host"),
    );
    let menu_anim_id =
        ElementId::NamedChild(Arc::new(base_id.clone()), SharedString::from("menu-enter"));
    let max_h = select_popup_height(SELECT_MAX_VISIBLE_ITEMS);
    let needs_scroll = options.len() > SELECT_MAX_VISIBLE_ITEMS;
    let overlay = system_prefers_overlay_scrollbars();

    let rows: Vec<AnyElement> = options
        .into_iter()
        .map(|opt| render_select_option_row(opt, &p))
        .collect();

    let mut menu_panel = div()
        .id(menu_id)
        .occlude()
        .relative()
        .w(px(width_px))
        .max_h(px(max_h))
        .bg(p.popup_bg)
        .border_1()
        .border_color(p.popup_border)
        .rounded(px(8.0))
        .overflow_hidden();

    if let Some(on_dismiss) = on_dismiss {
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
            scroll_handle: None,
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

    div().absolute().left_0().bottom_0().child(
        deferred(
            anchored()
                .snap_to_window_with_margin(px(8.0))
                .offset(point(px(0.0), px(4.0)))
                .child(animated_panel),
        )
        .with_priority(10),
    )
}

#[derive(IntoElement)]
#[must_use]
pub struct SettingRow {
    id: ElementId,
    title: SharedString,
    description: Option<SettingRowDescription>,
    control: AnyElement,
    palette: UiPalette,
}

enum SettingRowDescription {
    Text(SharedString),
    Element(AnyElement),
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
        self.description = Some(SettingRowDescription::Text(description.into()));
        self
    }

    pub fn description_element(mut self, element: impl IntoElement) -> Self {
        self.description = Some(SettingRowDescription::Element(element.into_any_element()));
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

        match self.description {
            Some(SettingRowDescription::Text(desc)) => {
                text_col = text_col.child(
                    div()
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(p.text_secondary)
                        .child(desc),
                );
            }
            Some(SettingRowDescription::Element(el)) => {
                text_col = text_col.child(el);
            }
            None => {}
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
    #[must_use]
    pub fn dialog() -> Self {
        Self {
            scope: DividerScope::Dialog,
            palette: UiPalette::default(),
        }
    }

    #[must_use]
    pub fn menu() -> Self {
        Self {
            scope: DividerScope::Menu,
            palette: UiPalette::default(),
        }
    }

    #[must_use]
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

    #[must_use]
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

    #[must_use]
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

    #[must_use]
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

enum SidebarNavActivation {
    PrimaryOnly(ClickHandler),
    Navigation(SharedLinkClickHandler),
}

#[derive(IntoElement)]
#[must_use]
pub struct SidebarNavItem {
    id: ElementId,
    label: SharedString,
    icon: Option<IconGlyph>,
    selected: bool,
    palette: UiPalette,
    activation: Option<SidebarNavActivation>,
}

impl SidebarNavItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            selected,
            palette: UiPalette::default(),
            activation: None,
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
        self.activation = Some(SidebarNavActivation::PrimaryOnly(Box::new(handler)));
        self
    }

    pub fn on_link_click(
        mut self,
        handler: impl Fn(&LinkClickDisposition, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.activation = Some(SidebarNavActivation::Navigation(Rc::new(handler)));
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SidebarNavItemVisuals {
    pub bg: Option<Hsla>,
    pub border: Option<Hsla>,
    pub text_color: Hsla,
    pub icon_color: Hsla,
    pub indicator_height_px: f32,
    pub indicator_alpha: f32,
}

pub(super) fn resolve_sidebar_nav_item_visuals(
    p: &UiPalette,
    frame: MotionFrame,
) -> SidebarNavItemVisuals {
    let active_t = frame.active.clamp(0.0, 1.0);
    let hover_t = frame.hover.clamp(0.0, 1.0);
    let active_rest_bg = lerp_hsla(p.card_hover_bg, p.accent_bg, 0.22);
    let active_border = lerp_hsla(p.card_hover_border, p.accent_border, 0.38);

    let idle_bg = lerp_optional_hsla(None, Some(p.card_hover_bg), hover_t);
    let bg = lerp_optional_hsla(idle_bg, Some(active_rest_bg), active_t);
    let border = lerp_optional_hsla(None, Some(active_border), active_t);
    let idle_text = lerp_hsla(p.text_secondary, p.text_strong, hover_t);
    let text_color = lerp_hsla(idle_text, p.text_strong, active_t);
    let icon_active_fg = lerp_hsla(p.link, p.text_strong, 0.45);
    let icon_color = lerp_hsla(idle_text, icon_active_fg, active_t);

    SidebarNavItemVisuals {
        bg,
        border,
        text_color,
        icon_color,
        indicator_height_px: 16.0 * active_t,
        indicator_alpha: active_t,
    }
}

pub(super) fn configure_sidebar_nav_motion(
    motion: InteractiveMotion,
    selected: bool,
) -> InteractiveMotion {
    motion.active(selected).pressable(false)
}

impl RenderOnce for SidebarNavItem {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let label = self.label;
        let icon = self.icon;
        let selected = self.selected;
        let activation = self.activation;

        configure_sidebar_nav_motion(
            InteractiveMotion::new(id.clone(), move |frame| {
                let vis = resolve_sidebar_nav_item_visuals(&p, frame);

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

                match activation {
                    Some(SidebarNavActivation::PrimaryOnly(handler)) => row.on_click(handler),
                    Some(SidebarNavActivation::Navigation(shared_cb)) => {
                        let primary_cb = shared_cb.clone();
                        let aux_cb = shared_cb;
                        row.on_click(move |event, window, cx| {
                            let disp = LinkClickDisposition::from_primary_click(event);
                            primary_cb(&disp, window, cx);
                        })
                        .on_aux_click(move |event, window, cx| {
                            if let Some(disp) = LinkClickDisposition::from_aux_click(event) {
                                aux_cb(&disp, window, cx);
                            }
                        })
                    }
                    None => row,
                }
            }),
            selected,
        )
    }
}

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
