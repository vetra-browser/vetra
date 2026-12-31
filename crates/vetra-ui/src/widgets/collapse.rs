use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, Pixels, SharedString, Size, Style, Window, div, prelude::*, px,
    relative,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use super::{ClickHandler, Divider, IconGlyph, UiPalette, VectorIcon};
use crate::motion::{CollapseMotionState, InteractiveMotion, apply_press_tint, lerp_hsla};

pub const DISCLOSURE_CARD_OUTER_RADIUS_PX: f32 = 10.0;
pub const DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX: f32 = 9.0;

#[must_use]
pub fn disclosure_header_corner_radii_for_body_height(body_height_px: f32) -> (f32, f32, f32, f32) {
    let r = DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX;
    let bottom = (r - body_height_px.max(0.0)).clamp(0.0, r);
    (r, r, bottom, bottom)
}

#[must_use]
pub fn disclosure_divider_docking_metrics(body_height_px: f32) -> (f32, f32) {
    let r = DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX;
    let h = body_height_px.max(0.0);
    let inset_px = if h >= r {
        0.0
    } else {
        let dy = r - h;
        (r - (r * r - dy * dy).max(0.0).sqrt()).ceil()
    };
    let opacity = (h / (r + 3.0)).clamp(0.0, 1.0);
    (inset_px, opacity)
}

#[must_use]
pub fn disclosure_header_corner_radii_px(expanded: bool) -> (f32, f32, f32, f32) {
    disclosure_header_corner_radii_for_body_height(if expanded {
        DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX
    } else {
        0.0
    })
}

#[must_use]
pub fn disclosure_header_fill(
    palette: UiPalette,
    hover: f32,
    active: f32,
    press: f32,
) -> Option<Hsla> {
    let emph = hover.clamp(0.0, 1.0).max(active.clamp(0.0, 1.0) * 0.35);
    let press_clamped = press.clamp(0.0, 1.0);
    if emph <= 1e-3 && press_clamped <= 1e-3 {
        None
    } else {
        Some(apply_press_tint(
            lerp_hsla(palette.card_bg, palette.card_hover_bg, emph),
            press_clamped * 0.65,
        ))
    }
}

pub struct BoundsProbe {
    inner: Option<AnyElement>,
    on_bounds: Box<dyn Fn(Bounds<Pixels>)>,
}

impl BoundsProbe {
    pub fn new(inner: impl IntoElement, on_bounds: impl Fn(Bounds<Pixels>) + 'static) -> Self {
        Self {
            inner: Some(inner.into_any_element()),
            on_bounds: Box::new(on_bounds),
        }
    }
}

impl Element for BoundsProbe {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut inner = self
            .inner
            .take()
            .expect("BoundsProbe::request_layout called once");
        let layout_id = inner.request_layout(window, cx);
        (layout_id, inner)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        inner: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        (self.on_bounds)(bounds);
        inner.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        inner: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        inner.paint(window, cx);
    }
}

/// Critically damped vertical height + opacity spring container that smoothly expands (`0 -> H`)
/// and collapses (`H -> 0`) arbitrary content without mounting children when settled closed.
#[must_use]
pub struct AnimatedCollapse {
    id: ElementId,
    open: bool,
    top_gap_px: f32,
    fast: bool,
    animate_on_mount: bool,
    on_settled_closed: Option<Box<dyn FnOnce()>>,
    builder: Option<Box<dyn FnOnce() -> AnyElement>>,
}

impl AnimatedCollapse {
    pub fn new<E: IntoElement + 'static>(
        id: impl Into<ElementId>,
        open: bool,
        builder: impl FnOnce() -> E + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            open,
            top_gap_px: 0.0,
            fast: false,
            animate_on_mount: false,
            on_settled_closed: None,
            builder: Some(Box::new(move || builder().into_any_element())),
        }
    }

    pub fn top_gap_px(mut self, top_gap_px: f32) -> Self {
        self.top_gap_px = top_gap_px.max(0.0);
        self
    }

    /// Uses a crisp ~135ms critically damped spring with no slow ramp lag (ideal for live search filtering).
    pub fn fast(mut self, fast: bool) -> Self {
        self.fast = fast;
        self
    }

    /// Starts collapsed on first mount and expands smoothly when `open == true`.
    pub fn animate_on_mount(mut self, animate: bool) -> Self {
        self.animate_on_mount = animate;
        self
    }

    /// Invoked once when the collapse animation finishes settling at `0px`.
    pub fn on_settled_closed(mut self, callback: impl FnOnce() + 'static) -> Self {
        self.on_settled_closed = Some(Box::new(callback));
        self
    }
}

impl Element for AnimatedCollapse {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let reduce_motion = cx.reduce_motion();
        let open = self.open;
        let top_gap_px = self.top_gap_px;
        let fast = self.fast;
        let animate_on_mount = self.animate_on_mount;

        window.with_element_state(
            global_id.expect("AnimatedCollapse has ElementId"),
            |state: Option<(CollapseMotionState, Rc<Cell<Option<f32>>>)>, window| {
                let now = Instant::now();
                let (mut motion, cell) = state.unwrap_or_else(|| {
                    let initial_open = if animate_on_mount { false } else { open };
                    let m = if fast {
                        CollapseMotionState::new_fast(initial_open, now)
                    } else {
                        CollapseMotionState::new(initial_open, now)
                    };
                    (m, Rc::new(Cell::new(None)))
                });
                let frame = motion.step(open, cell.get(), now, reduce_motion);
                if !frame.settled {
                    window.request_animation_frame();
                }

                if !frame.should_render {
                    if let Some(cb) = self.on_settled_closed.take() {
                        cb();
                    }
                    let style = Style {
                        size: Size {
                            width: relative(1.0).into(),
                            height: px(0.0).into(),
                        },
                        ..Default::default()
                    };
                    let layout_id = window.request_layout(style, [], cx);
                    return ((layout_id, None), (motion, cell));
                }

                let content = (self
                    .builder
                    .take()
                    .expect("AnimatedCollapse::request_layout called once"))(
                );
                let mut inner_div = div().w_full().flex_shrink_0();
                if top_gap_px > 0.0 {
                    inner_div = inner_div.pt(px(top_gap_px));
                }
                if !frame.settled {
                    inner_div = inner_div.opacity(frame.content_opacity);
                }
                let cell_probe = cell.clone();
                let probed = BoundsProbe::new(inner_div.child(content), move |b| {
                    let h = f32::from(b.size.height);
                    if h > 0.5 {
                        cell_probe.set(Some(h));
                    }
                });

                let mut outer = if let Some(h_px) = frame.explicit_extent_px {
                    let child_el = if frame.slide_offset_px > 0.01 {
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .mt(px(-frame.slide_offset_px))
                            .child(probed)
                            .into_any_element()
                    } else {
                        probed.into_any_element()
                    };
                    div()
                        .w_full()
                        .h(px(h_px))
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(child_el)
                        .into_any_element()
                } else {
                    probed.into_any_element()
                };
                let layout_id = outer.request_layout(window, cx);
                ((layout_id, Some(outer)), (motion, cell))
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(el) = child {
            el.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(el) = child {
            el.paint(window, cx);
        }
    }
}

/// Critically damped horizontal width + opacity spring container for inline action controls
/// (such as per-row shortcut `↻` reset buttons and `"Press keys..."` append chips).
#[must_use]
pub struct AnimatedHorizontalReveal {
    id: ElementId,
    open: bool,
    leading_gap_px: f32,
    known_width_px: Option<f32>,
    animate_on_mount: bool,
    fast: bool,
    on_settled_closed: Option<Box<dyn FnOnce()>>,
    builder: Option<Box<dyn FnOnce() -> AnyElement>>,
}

impl AnimatedHorizontalReveal {
    pub fn new<E: IntoElement + 'static>(
        id: impl Into<ElementId>,
        open: bool,
        builder: impl FnOnce() -> E + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            open,
            leading_gap_px: 0.0,
            known_width_px: None,
            animate_on_mount: false,
            fast: false,
            on_settled_closed: None,
            builder: Some(Box::new(move || builder().into_any_element())),
        }
    }

    pub fn fast(mut self, fast: bool) -> Self {
        self.fast = fast;
        self
    }

    pub fn leading_gap_px(mut self, gap_px: f32) -> Self {
        self.leading_gap_px = gap_px.max(0.0);
        self
    }

    pub fn known_width_px(mut self, width_px: f32) -> Self {
        if width_px.is_finite() && width_px > 0.5 {
            self.known_width_px = Some(width_px);
        }
        self
    }

    pub fn animate_on_mount(mut self, animate: bool) -> Self {
        self.animate_on_mount = animate;
        self
    }

    pub fn on_settled_closed(mut self, callback: impl FnOnce() + 'static) -> Self {
        self.on_settled_closed = Some(Box::new(callback));
        self
    }
}

impl Element for AnimatedHorizontalReveal {
    type RequestLayoutState = Option<AnyElement>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let reduce_motion = cx.reduce_motion();
        let open = self.open;
        let leading_gap_px = self.leading_gap_px;
        let known_width_px = self.known_width_px;
        let animate_on_mount = self.animate_on_mount;
        let fast = self.fast;

        window.with_element_state(
            global_id.expect("AnimatedHorizontalReveal has ElementId"),
            |state: Option<(CollapseMotionState, Rc<Cell<Option<f32>>>)>, window| {
                let now = Instant::now();
                let (mut motion, cell) = state.unwrap_or_else(|| {
                    let initial_open = if animate_on_mount { false } else { open };
                    let motion = if fast {
                        CollapseMotionState::new_fast(initial_open, now)
                    } else {
                        CollapseMotionState::new_inline(initial_open, now)
                    };
                    (motion, Rc::new(Cell::new(None)))
                });
                if let Some(w) = known_width_px {
                    cell.set(Some(w));
                }
                let frame = motion.step(open, cell.get(), now, reduce_motion);
                if !frame.settled {
                    window.request_animation_frame();
                }

                if !frame.should_render {
                    if let Some(cb) = self.on_settled_closed.take() {
                        cb();
                    }
                    let style = Style {
                        size: Size {
                            width: px(0.0).into(),
                            height: px(0.0).into(),
                        },
                        ..Default::default()
                    };
                    let layout_id = window.request_layout(style, [], cx);
                    return ((layout_id, None), (motion, cell));
                }

                let content = (self
                    .builder
                    .take()
                    .expect("AnimatedHorizontalReveal::request_layout called once"))(
                );
                let mut inner_div = div().flex_shrink_0().flex().flex_row().items_center();
                if leading_gap_px > 0.0 {
                    inner_div = inner_div.pl(px(leading_gap_px));
                }
                if !frame.settled {
                    let p = frame.phase.clamp(0.0, 1.0);
                    inner_div = inner_div.opacity(p * p * (3.0 - 2.0 * p));
                }
                let cell_probe = cell.clone();
                let probed = BoundsProbe::new(inner_div.child(content), move |b| {
                    let w = f32::from(b.size.width);
                    if w > 0.5 {
                        cell_probe.set(Some(w));
                    }
                });

                let mut outer = if let Some(w_px) = frame.explicit_extent_px {
                    div()
                        .w(px(w_px))
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .overflow_hidden()
                        .child(probed)
                        .into_any_element()
                } else {
                    probed.into_any_element()
                };
                let layout_id = outer.request_layout(window, cx);
                ((layout_id, Some(outer)), (motion, cell))
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(el) = child {
            el.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(el) = child {
            el.paint(window, cx);
        }
    }
}

#[must_use]
pub struct DisclosureCard {
    id: ElementId,
    title: SharedString,
    badge: Option<SharedString>,
    expanded: bool,
    palette: UiPalette,
    on_toggle: Option<ClickHandler>,
    body: Option<Box<dyn FnOnce() -> AnyElement>>,
}

impl DisclosureCard {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, expanded: bool) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            badge: None,
            expanded,
            palette: UiPalette::default(),
            on_toggle: None,
            body: None,
        }
    }

    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }

    pub fn body(self, body: impl IntoElement + 'static) -> Self {
        self.body_fn(move || body)
    }

    pub fn body_fn<E: IntoElement + 'static>(
        mut self,
        builder: impl FnOnce() -> E + 'static,
    ) -> Self {
        self.body = Some(Box::new(move || builder().into_any_element()));
        self
    }
}

struct DisclosureCardElementState {
    collapse: CollapseMotionState,
    divider_height_cell: Rc<Cell<f32>>,
    body_height_cell: Rc<Cell<Option<f32>>>,
}

struct DisclosureHeaderSpec {
    header_id: ElementId,
    title: SharedString,
    badge: Option<SharedString>,
    phase: f32,
    radii: (f32, f32, f32, f32),
    palette: UiPalette,
}

impl DisclosureHeaderSpec {
    fn build<F>(self, on_toggle: Option<F>) -> impl IntoElement
    where
        F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    {
        let Self {
            header_id,
            title,
            badge,
            phase,
            radii: (tl, tr, br, bl),
            palette: p,
        } = self;

        InteractiveMotion::new(header_id.clone(), move |frame| {
            let header_bg = disclosure_header_fill(p, frame.hover, phase, frame.press);
            let chevron_color = lerp_hsla(p.text_secondary, p.text_strong, frame.hover);
            let chevron_angle = phase * std::f32::consts::PI;

            let mut row = div()
                .id(header_id)
                .w_full()
                .px(px(16.0))
                .py(px(13.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .rounded_tl(px(tl))
                .rounded_tr(px(tr))
                .rounded_br(px(br))
                .rounded_bl(px(bl))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(p.text_strong)
                        .child(title),
                );

            if let Some(bg_color) = header_bg {
                row = row.bg(bg_color);
            }

            if let Some(badge_str) = badge {
                row = row.child(
                    div()
                        .flex_shrink_0()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .bg(p.control_bg)
                        .border_1()
                        .border_color(p.control_border)
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(p.text_secondary)
                        .child(badge_str),
                );
            }

            row = row.child(
                VectorIcon::new(IconGlyph::ChevronDown)
                    .size(16.0)
                    .color(chevron_color)
                    .rotate(chevron_angle),
            );

            if let Some(handler) = on_toggle {
                row = row.on_click(handler);
            }
            row
        })
    }
}

#[derive(Clone, Copy)]
struct DisclosureBodySpec {
    div_inset_px: f32,
    div_opacity: f32,
    settled: bool,
    content_opacity: f32,
    explicit_extent_px: Option<f32>,
    slide_offset_px: f32,
}

impl DisclosureCardElementState {
    fn build_body(&self, body: AnyElement, spec: DisclosureBodySpec, p: &UiPalette) -> AnyElement {
        let divider_wrap = div()
            .w_full()
            .flex_shrink_0()
            .px(px(spec.div_inset_px))
            .opacity(spec.div_opacity)
            .child(Divider::dialog().palette(*p));
        let div_h_probe = self.divider_height_cell.clone();
        let probed_divider = BoundsProbe::new(divider_wrap, move |b| {
            let dh = f32::from(b.size.height);
            if dh > 0.1 {
                div_h_probe.set(dh);
            }
        });

        let mut content_div = div().w_full().flex_shrink_0().p(px(16.0)).child(body);
        if !spec.settled {
            content_div = content_div.opacity(spec.content_opacity);
        }

        let cell_probe = self.body_height_cell.clone();
        let div_h_for_total = self.divider_height_cell.clone();
        let probed_content = BoundsProbe::new(content_div, move |b| {
            let ch = f32::from(b.size.height);
            if ch > 0.5 {
                cell_probe.set(Some(div_h_for_total.get() + ch));
            }
        });

        if let Some(h_px) = spec.explicit_extent_px {
            let shifted_content = if spec.slide_offset_px > 0.01 {
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .mt(px(-spec.slide_offset_px))
                            .child(probed_content),
                    )
                    .into_any_element()
            } else {
                probed_content.into_any_element()
            };
            div()
                .w_full()
                .h(px(h_px))
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(probed_divider)
                .child(shifted_content)
                .into_any_element()
        } else {
            div()
                .w_full()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .child(probed_divider)
                .child(probed_content)
                .into_any_element()
        }
    }
}

impl Element for DisclosureCard {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let p = self.palette;
        let base_id = self.id.clone();
        let header_id =
            ElementId::NamedChild(Arc::new(base_id.clone()), SharedString::from("header"));
        let expanded = self.expanded;
        let title = self.title.clone();
        let badge = self.badge.clone();
        let on_toggle = self.on_toggle.take();
        let body_builder = self.body.take();
        let has_body = body_builder.is_some();
        let reduce_motion = cx.reduce_motion();

        window.with_element_state(
            global_id.expect("DisclosureCard has ElementId"),
            |state: Option<DisclosureCardElementState>, window| {
                let now = Instant::now();
                let mut st = state.unwrap_or_else(|| DisclosureCardElementState {
                    collapse: CollapseMotionState::new(expanded && has_body, now),
                    divider_height_cell: Rc::new(Cell::new(1.0)),
                    body_height_cell: Rc::new(Cell::new(None)),
                });

                let collapse_frame = st.collapse.step(
                    expanded && has_body,
                    st.body_height_cell.get(),
                    now,
                    reduce_motion,
                );
                if !collapse_frame.settled {
                    window.request_animation_frame();
                }

                let phase = collapse_frame.phase;
                let current_body_height_px = if !has_body || !collapse_frame.should_render {
                    0.0
                } else if let Some(h_px) = collapse_frame.explicit_extent_px {
                    h_px
                } else {
                    st.collapse
                        .measured_extent_px()
                        .unwrap_or(DISCLOSURE_CARD_HEADER_INNER_RADIUS_PX)
                };

                let border_color = lerp_hsla(p.card_border, p.card_hover_border, phase);
                let radii = disclosure_header_corner_radii_for_body_height(current_body_height_px);
                let (div_inset_px, div_opacity) =
                    disclosure_divider_docking_metrics(current_body_height_px);

                let header = DisclosureHeaderSpec {
                    header_id,
                    title,
                    badge,
                    phase,
                    radii,
                    palette: p,
                }
                .build(on_toggle);

                let mut card = div()
                    .id(base_id)
                    .w_full()
                    .flex()
                    .flex_col()
                    .rounded(px(DISCLOSURE_CARD_OUTER_RADIUS_PX))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(border_color)
                    .overflow_hidden()
                    .child(header);

                if collapse_frame.should_render
                    && let Some(body_fn) = body_builder
                {
                    let body_el = st.build_body(
                        body_fn(),
                        DisclosureBodySpec {
                            div_inset_px,
                            div_opacity,
                            settled: collapse_frame.settled,
                            content_opacity: collapse_frame.content_opacity,
                            explicit_extent_px: collapse_frame.explicit_extent_px,
                            slide_offset_px: collapse_frame.slide_offset_px,
                        },
                        &p,
                    );
                    card = card.child(body_el);
                }

                let mut any = card.into_any_element();
                let layout_id = any.request_layout(window, cx);
                ((layout_id, any), st)
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}
