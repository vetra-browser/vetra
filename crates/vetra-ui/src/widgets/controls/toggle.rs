use gpui::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, RenderOnce, SharedString, Window, div,
    prelude::*, px,
};
use std::sync::Arc;

#[cfg(test)]
use super::element_id_debug_selector;
use crate::motion::{
    InteractiveMotion, apply_press_tint, effects_fast_spring, lerp_hsla, spatial_fast_spring,
};
use crate::widgets::{ClickHandler, IconGlyph, UiPalette, VectorIcon};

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
