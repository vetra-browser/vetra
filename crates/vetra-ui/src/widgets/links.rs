use gpui::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, MouseButton, RenderOnce, SharedString,
    Window, div, prelude::*, px,
};
use std::rc::Rc;
use vetra_core::{LinkClickBindings, LinkClickGesture};
use vetra_engine::OpenTabDisposition;

use super::{ClickHandler, UiLabel, UiPalette};
use crate::motion::{InteractiveMotion, apply_press_tint, lerp_hsla};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkClickDisposition {
    /// Unmodified primary click (or keyboard activation).
    Default,
    /// User-configurable modified link-click gesture (`СКМ`, `Shift + СКМ`, `Ctrl + ЛКМ`,
    /// `Shift + ЛКМ`, or `Ctrl + Shift + ЛКМ`).
    Gesture(LinkClickGesture),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedLinkClick {
    /// Unmodified primary click (handle via the link's normal behavior, e.g. same-tab navigation).
    Default,
    /// Open the link using the resolved tab/window disposition.
    Open(OpenTabDisposition),
    /// Modified link gesture that the user explicitly unbound (`×`) in settings.
    Ignored,
}

impl LinkClickDisposition {
    #[must_use]
    pub fn from_primary_click(event: &ClickEvent) -> Self {
        let mods = event.modifiers();
        let accel = mods.control || mods.platform;
        if accel && mods.shift {
            Self::Gesture(LinkClickGesture::CtrlShiftClick)
        } else if accel {
            Self::Gesture(LinkClickGesture::CtrlClick)
        } else if mods.shift {
            Self::Gesture(LinkClickGesture::ShiftClick)
        } else {
            Self::Default
        }
    }

    #[must_use]
    pub fn from_aux_click(event: &ClickEvent) -> Option<Self> {
        match event {
            ClickEvent::Mouse(m)
                if m.down.button == MouseButton::Middle && m.up.button == MouseButton::Middle =>
            {
                if m.up.modifiers.shift {
                    Some(Self::Gesture(LinkClickGesture::ShiftMiddleClick))
                } else {
                    Some(Self::Gesture(LinkClickGesture::MiddleClick))
                }
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn resolve_link_click(
        self,
        bindings: &LinkClickBindings,
        default_disposition: Option<OpenTabDisposition>,
    ) -> ResolvedLinkClick {
        match self {
            Self::Default => match default_disposition {
                Some(disp) => ResolvedLinkClick::Open(disp),
                None => ResolvedLinkClick::Default,
            },
            Self::Gesture(gesture) => match bindings.action_for(gesture) {
                Some(action) => {
                    ResolvedLinkClick::Open(OpenTabDisposition::from_link_open_action(action))
                }
                None => ResolvedLinkClick::Ignored,
            },
        }
    }
}

pub type LinkClickHandler = Box<dyn Fn(&LinkClickDisposition, &mut Window, &mut App)>;
pub(super) type SharedLinkClickHandler = Rc<dyn Fn(&LinkClickDisposition, &mut Window, &mut App)>;

enum LinkActivation {
    PrimaryOnly(ClickHandler),
    Navigation(SharedLinkClickHandler),
}

#[derive(IntoElement)]
#[must_use]
pub struct TextLink {
    id: ElementId,
    label: SharedString,
    text_size_px: Option<f32>,
    optical_baseline: bool,
    palette: UiPalette,
    activation: Option<LinkActivation>,
}

impl TextLink {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            text_size_px: None,
            optical_baseline: false,
            palette: UiPalette::default(),
            activation: None,
        }
    }

    pub fn text_size(mut self, text_size_px: f32) -> Self {
        self.text_size_px = Some(text_size_px);
        self
    }

    pub fn optical_baseline(mut self) -> Self {
        self.optical_baseline = true;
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
        self.activation = Some(LinkActivation::PrimaryOnly(Box::new(handler)));
        self
    }

    pub fn on_link_click(
        mut self,
        handler: impl Fn(&LinkClickDisposition, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.activation = Some(LinkActivation::Navigation(Rc::new(handler)));
        self
    }
}

impl RenderOnce for TextLink {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let label = self.label;
        let text_size_px = self.text_size_px;
        let optical_baseline = self.optical_baseline;
        let activation = self.activation;
        let middle_pressable = matches!(activation, Some(LinkActivation::Navigation(_)));

        InteractiveMotion::new(id.clone(), move |frame| {
            let cur_fg =
                apply_press_tint(lerp_hsla(p.link, p.link_hover, frame.hover), frame.press);
            let mut el = div()
                .id(id)
                .min_w(px(0.0))
                .cursor_pointer()
                .text_color(cur_fg)
                .underline();

            if optical_baseline {
                el = el.flex_shrink_0();
            }
            if let Some(sz) = text_size_px {
                el = el.text_size(px(sz));
            }
            match activation {
                Some(LinkActivation::PrimaryOnly(handler)) => {
                    el = el.on_click(handler);
                }
                Some(LinkActivation::Navigation(shared_cb)) => {
                    let primary_cb = shared_cb.clone();
                    let aux_cb = shared_cb;
                    el = el
                        .on_click(move |event, window, cx| {
                            let disp = LinkClickDisposition::from_primary_click(event);
                            primary_cb(&disp, window, cx);
                        })
                        .on_aux_click(move |event, window, cx| {
                            if let Some(disp) = LinkClickDisposition::from_aux_click(event) {
                                aux_cb(&disp, window, cx);
                            }
                        });
                }
                None => {}
            }

            if optical_baseline {
                el.child(UiLabel::new(label))
            } else {
                el.child(label)
            }
        })
        .middle_pressable(middle_pressable)
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct KeyValueRow {
    label: SharedString,
    value: SharedString,
    label_width_px: f32,
    palette: UiPalette,
    link: Option<(ElementId, LinkActivation)>,
}

impl KeyValueRow {
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            label_width_px: 108.0,
            palette: UiPalette::default(),
            link: None,
        }
    }

    pub fn label_width(mut self, label_width_px: f32) -> Self {
        self.label_width_px = label_width_px;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn link(
        mut self,
        id: impl Into<ElementId>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.link = Some((id.into(), LinkActivation::PrimaryOnly(Box::new(handler))));
        self
    }

    pub fn url_link(
        mut self,
        id: impl Into<ElementId>,
        handler: impl Fn(&LinkClickDisposition, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.link = Some((id.into(), LinkActivation::Navigation(Rc::new(handler))));
        self
    }
}

impl RenderOnce for KeyValueRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let value_el: AnyElement = if let Some((id, activation)) = self.link
            && !self.value.is_empty()
        {
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .child(TextLink {
                    id,
                    label: self.value,
                    text_size_px: None,
                    optical_baseline: false,
                    palette: p,
                    activation: Some(activation),
                })
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_color(p.text_primary)
                .child(self.value)
                .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(10.0))
            .text_size(px(15.0))
            .line_height(px(22.0))
            .child(
                div()
                    .w(px(self.label_width_px))
                    .flex_shrink_0()
                    .text_color(p.text_muted)
                    .child(self.label),
            )
            .child(value_el)
    }
}
