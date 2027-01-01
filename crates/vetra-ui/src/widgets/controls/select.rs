use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, ElementId, IntoElement, MouseDownEvent,
    RenderOnce, SharedString, Window, anchored, deferred, div, point, prelude::*, px,
};
use std::sync::Arc;

#[cfg(test)]
use super::element_id_debug_selector;
use crate::motion::{
    InteractiveMotion, POPUP_ENTER_DURATION, apply_press_tint, lerp_hsla, lerp_optional_hsla,
    m3_emphasized_decelerate, spatial_fast_spring,
};
use crate::widgets::{
    ClickHandler, DismissHandler, IconGlyph, MENU_ITEM_HEIGHT_PX, MENU_POPUP_PADDING_PX,
    SELECT_DEFAULT_WIDTH_PX, SELECT_MAX_VISIBLE_ITEMS, SELECT_TRIGGER_HEIGHT_PX,
    SelectMenuScrollHost, UiLabel, UiPalette, VectorIcon, select_popup_height,
    system_prefers_overlay_scrollbars,
};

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
