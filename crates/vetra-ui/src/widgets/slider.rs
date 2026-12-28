use gpui::{
    App, Bounds, Corners, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, SharedString, Size, SpringState, Style,
    Window, div, fill, prelude::*, px,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use super::{SliderChangeEvent, SliderChangeHandler, UiLabel, UiPalette, bounds_from_xywh};
use crate::motion::{
    SPRING_SETTLE_EPSILON, apply_press_tint, effects_fast_spring, lerp_hsla, spatial_fast_spring,
};

const SLIDER_TRACK_BOX_WIDTH_PX: f32 = 176.0;
const SLIDER_TRACK_BOX_HEIGHT_PX: f32 = 24.0;
const SLIDER_RAIL_HEIGHT_PX: f32 = 6.0;
const SLIDER_HORIZONTAL_INSET_PX: f32 = 8.0;
const SLIDER_THUMB_REST_RADIUS_PX: f32 = 7.0;
const SLIDER_THUMB_ACTIVE_RADIUS_PX: f32 = 8.0;

#[must_use]
pub fn slider_ratio_for_value(value: u16, min_value: u16, max_value: u16) -> f32 {
    if max_value <= min_value {
        return 0.0;
    }
    let clamped = value.clamp(min_value, max_value);
    f32::from(clamped - min_value) / f32::from(max_value - min_value)
}

#[must_use]
pub fn slider_value_for_local_x(
    local_x_px: f32,
    track_width_px: f32,
    min_value: u16,
    max_value: u16,
) -> u16 {
    slider_value_for_local_x_stepped(local_x_px, track_width_px, min_value, max_value, 1)
}

#[must_use]
pub fn slider_value_for_local_x_stepped(
    local_x_px: f32,
    track_width_px: f32,
    min_value: u16,
    max_value: u16,
    step: u16,
) -> u16 {
    if max_value <= min_value || track_width_px <= 1e-3 {
        return min_value;
    }
    let ratio = (local_x_px / track_width_px).clamp(0.0, 1.0);
    if ratio <= 0.0 {
        return min_value;
    }
    if ratio >= 1.0 {
        return max_value;
    }
    let raw = f32::from(min_value) + ratio * f32::from(max_value - min_value);
    let snapped = if step > 1 {
        let s = f32::from(step);
        vetra_core::num::f32_to_i32((raw / s).round()) * i32::from(step)
    } else {
        vetra_core::num::f32_to_i32(raw.round())
    };
    vetra_core::num::i32_to_u16(snapped.clamp(i32::from(min_value), i32::from(max_value)))
}

#[derive(Clone, Copy, Default)]
struct SliderInteractionFlags {
    hovered: bool,
    pressed: bool,
    drag_moved: bool,
    down_x: f32,
}

struct SliderElementState {
    flags: Rc<Cell<SliderInteractionFlags>>,
    ratio_spring: SpringState,
    hover_spring: SpringState,
    press_spring: SpringState,
    initialized: bool,
    was_animating: bool,
    updated_at: Instant,
}

struct SliderLayoutState {
    flags: Rc<Cell<SliderInteractionFlags>>,
    ratio: f32,
    hover: f32,
    press: f32,
}

struct SliderTrackElement {
    id: ElementId,
    value: u16,
    min_value: u16,
    max_value: u16,
    step: u16,
    track_width_px: f32,
    disabled: bool,
    palette: UiPalette,
    on_change: Option<SliderChangeHandler>,
}

fn step_slider_spring_channel(
    sp: &mut SpringState,
    target: f32,
    cfg: gpui::SpringConfig,
    dt: f32,
    snap: bool,
) -> bool {
    if snap {
        *sp = SpringState {
            position: target,
            velocity: 0.0,
        };
        return true;
    }
    if dt > 0.0 {
        *sp = cfg.step(*sp, target, dt);
    }
    if cfg.is_settled(*sp, target, SPRING_SETTLE_EPSILON) {
        *sp = SpringState {
            position: target,
            velocity: 0.0,
        };
        true
    } else {
        false
    }
}

impl SliderElementState {
    fn step_springs(
        &mut self,
        target_ratio: f32,
        disabled: bool,
        dt: f32,
        reduce_motion: bool,
    ) -> bool {
        let flags = self.flags.get();
        let snap_ratio = reduce_motion || flags.drag_moved;
        let ratio_settled = step_slider_spring_channel(
            &mut self.ratio_spring,
            target_ratio,
            spatial_fast_spring(),
            dt,
            snap_ratio,
        );
        let hover_target = if !disabled && (flags.hovered || flags.pressed) {
            1.0
        } else {
            0.0
        };
        let press_target = if !disabled && flags.pressed { 1.0 } else { 0.0 };
        let hover_settled = step_slider_spring_channel(
            &mut self.hover_spring,
            hover_target,
            effects_fast_spring(),
            dt,
            reduce_motion,
        );
        let press_settled = step_slider_spring_channel(
            &mut self.press_spring,
            press_target,
            effects_fast_spring(),
            dt,
            reduce_motion,
        );
        ratio_settled && hover_settled && press_settled
    }
}

impl SliderTrackElement {
    fn paint_track_and_thumb(
        &self,
        bounds: Bounds<Pixels>,
        layout_state: &SliderLayoutState,
        window: &mut Window,
    ) {
        let p = self.palette;
        let origin_x = f32::from(bounds.origin.x);
        let origin_y = f32::from(bounds.origin.y);
        let box_w = f32::from(bounds.size.width);
        let box_h = f32::from(bounds.size.height);
        let rail_x = origin_x + SLIDER_HORIZONTAL_INSET_PX;
        let usable_w = (box_w - 2.0 * SLIDER_HORIZONTAL_INSET_PX).max(1.0);
        let rail_y = origin_y + (box_h - SLIDER_RAIL_HEIGHT_PX) * 0.5;
        let center_y = origin_y + box_h * 0.5;
        let thumb_cx = rail_x + usable_w * layout_state.ratio;

        let hover_t = layout_state.hover;
        let press_t = layout_state.press;
        let alpha_mul = if self.disabled { 0.45 } else { 1.0 };

        let rail_bg = lerp_hsla(p.control_bg, p.control_hover_bg, hover_t);
        let rail_border = lerp_hsla(p.control_border, p.card_hover_border, hover_t);
        let fill_bg = apply_press_tint(lerp_hsla(p.accent_bg, p.accent_hover_bg, hover_t), press_t);

        let rail_bounds = bounds_from_xywh(rail_x, rail_y, usable_w, SLIDER_RAIL_HEIGHT_PX);
        window.paint_quad(
            fill(rail_bounds, rail_bg.opacity(rail_bg.a * alpha_mul))
                .corner_radii(Corners::all(px(SLIDER_RAIL_HEIGHT_PX * 0.5)))
                .border_widths(gpui::Edges::all(px(1.0)))
                .border_color(rail_border.opacity(rail_border.a * alpha_mul)),
        );

        let active_w = (thumb_cx - rail_x).clamp(0.0, usable_w);
        if active_w > 0.5 {
            let active_bounds = bounds_from_xywh(rail_x, rail_y, active_w, SLIDER_RAIL_HEIGHT_PX);
            window.paint_quad(
                fill(active_bounds, fill_bg.opacity(fill_bg.a * alpha_mul))
                    .corner_radii(Corners::all(px(SLIDER_RAIL_HEIGHT_PX * 0.5))),
            );
        }

        let halo_t = hover_t.max(press_t);
        if halo_t > 0.01 && !self.disabled {
            let halo_r = SLIDER_THUMB_ACTIVE_RADIUS_PX + 3.5 * halo_t;
            let halo_bounds = bounds_from_xywh(
                thumb_cx - halo_r,
                center_y - halo_r,
                halo_r * 2.0,
                halo_r * 2.0,
            );
            window.paint_quad(
                fill(halo_bounds, p.accent_bg.opacity(0.22 * halo_t))
                    .corner_radii(Corners::all(px(halo_r))),
            );
        }

        let thumb_r = SLIDER_THUMB_REST_RADIUS_PX
            + (SLIDER_THUMB_ACTIVE_RADIUS_PX - SLIDER_THUMB_REST_RADIUS_PX)
                * press_t.max(hover_t * 0.45);
        let thumb_border = lerp_hsla(p.accent_border, p.accent_hover_bg, press_t.max(hover_t));
        let thumb_bounds = bounds_from_xywh(
            thumb_cx - thumb_r,
            center_y - thumb_r,
            thumb_r * 2.0,
            thumb_r * 2.0,
        );
        window.paint_quad(
            fill(
                thumb_bounds,
                p.text_strong.opacity(p.text_strong.a * alpha_mul),
            )
            .corner_radii(Corners::all(px(thumb_r)))
            .border_widths(gpui::Edges::all(px(1.5)))
            .border_color(thumb_border.opacity(thumb_border.a * alpha_mul)),
        );
    }

    fn register_mouse_down_listener(
        &self,
        rail_x: f32,
        usable_w: f32,
        layout_state: &SliderLayoutState,
        hitbox: Hitbox,
        window: &mut Window,
    ) {
        let current_view = window.current_view();
        let min_val = self.min_value;
        let max_val = self.max_value;
        let step = self.step;
        let flags_down = layout_state.flags.clone();
        let cb_down = self.on_change.clone();

        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && hitbox.is_hovered(window)
            {
                cx.stop_propagation();
                let mx = f32::from(event.position.x);
                let val =
                    slider_value_for_local_x_stepped(mx - rail_x, usable_w, min_val, max_val, step);
                let mut cur = flags_down.get();
                cur.hovered = true;
                cur.pressed = true;
                cur.drag_moved = false;
                cur.down_x = mx;
                flags_down.set(cur);
                if let Some(ref cb) = cb_down {
                    cb(
                        &SliderChangeEvent {
                            value: val,
                            is_dragging: true,
                        },
                        window,
                        cx,
                    );
                }
                cx.notify(current_view);
            }
        });
    }

    fn register_mouse_move_listener(
        &self,
        rail_x: f32,
        usable_w: f32,
        layout_state: &SliderLayoutState,
        hitbox: Hitbox,
        window: &mut Window,
    ) {
        let current_view = window.current_view();
        let min_val = self.min_value;
        let max_val = self.max_value;
        let step = self.step;
        let cur_val = self.value;
        let flags_move = layout_state.flags.clone();
        let cb_move = self.on_change.clone();

        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let hovered = hitbox.is_hovered(window);
            let mut cur = flags_move.get();
            let mut changed = false;
            if cur.hovered != hovered {
                cur.hovered = hovered;
                changed = true;
            }
            if cur.pressed {
                let mx = f32::from(event.position.x);
                if (mx - cur.down_x).abs() >= 1.5 {
                    cur.drag_moved = true;
                }
                flags_move.set(cur);
                let val =
                    slider_value_for_local_x_stepped(mx - rail_x, usable_w, min_val, max_val, step);
                if val != cur_val
                    && let Some(ref cb) = cb_move
                {
                    cb(
                        &SliderChangeEvent {
                            value: val,
                            is_dragging: true,
                        },
                        window,
                        cx,
                    );
                }
                cx.notify(current_view);
            } else {
                flags_move.set(cur);
                if changed {
                    cx.notify(current_view);
                }
            }
        });
    }

    fn register_mouse_up_listener(
        &self,
        rail_x: f32,
        usable_w: f32,
        layout_state: &SliderLayoutState,
        hitbox: Hitbox,
        window: &mut Window,
    ) {
        let current_view = window.current_view();
        let min_val = self.min_value;
        let max_val = self.max_value;
        let step = self.step;
        let flags_up = layout_state.flags.clone();
        let cb_up = self.on_change.clone();

        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                let mut cur = flags_up.get();
                if cur.pressed {
                    cur.pressed = false;
                    cur.drag_moved = false;
                    cur.hovered = hitbox.is_hovered(window);
                    flags_up.set(cur);
                    let mx = f32::from(event.position.x);
                    let val = slider_value_for_local_x_stepped(
                        mx - rail_x,
                        usable_w,
                        min_val,
                        max_val,
                        step,
                    );
                    if let Some(ref cb) = cb_up {
                        cb(
                            &SliderChangeEvent {
                                value: val,
                                is_dragging: false,
                            },
                            window,
                            cx,
                        );
                    }
                    cx.notify(current_view);
                }
            }
        });
    }
}

impl Element for SliderTrackElement {
    type RequestLayoutState = SliderLayoutState;
    type PrepaintState = Hitbox;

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
        let target_ratio = slider_ratio_for_value(self.value, self.min_value, self.max_value);
        let disabled = self.disabled;

        window.with_element_state(
            global_id.expect("SliderTrackElement has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state = state.unwrap_or_else(|| SliderElementState {
                    flags: Rc::new(Cell::new(SliderInteractionFlags::default())),
                    ratio_spring: SpringState {
                        position: target_ratio,
                        velocity: 0.0,
                    },
                    hover_spring: SpringState::default(),
                    press_spring: SpringState::default(),
                    initialized: true,
                    was_animating: false,
                    updated_at: now,
                });
                if !state.initialized {
                    state.ratio_spring.position = target_ratio;
                    state.initialized = true;
                }

                let dt = if state.was_animating {
                    now.saturating_duration_since(state.updated_at)
                        .as_secs_f32()
                        .min(0.05)
                } else {
                    1.0 / 120.0
                };
                state.updated_at = now;

                let settled = state.step_springs(target_ratio, disabled, dt, reduce_motion);
                state.was_animating = !settled;
                if !settled {
                    window.request_animation_frame();
                }

                let style = Style {
                    size: Size {
                        width: px(self.track_width_px).into(),
                        height: px(SLIDER_TRACK_BOX_HEIGHT_PX).into(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                let layout_id = window.request_layout(style, [], cx);
                (
                    (
                        layout_id,
                        SliderLayoutState {
                            flags: state.flags.clone(),
                            ratio: state.ratio_spring.position.clamp(0.0, 1.0),
                            hover: state.hover_spring.position.clamp(0.0, 1.0),
                            press: state.press_spring.position.clamp(0.0, 1.0),
                        },
                    ),
                    state,
                )
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout_state: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        self.paint_track_and_thumb(bounds, layout_state, window);
        if self.disabled {
            return;
        }
        let rail_x = f32::from(bounds.origin.x) + SLIDER_HORIZONTAL_INSET_PX;
        let usable_w = (f32::from(bounds.size.width) - 2.0 * SLIDER_HORIZONTAL_INSET_PX).max(1.0);
        self.register_mouse_down_listener(rail_x, usable_w, layout_state, hitbox.clone(), window);
        self.register_mouse_move_listener(rail_x, usable_w, layout_state, hitbox.clone(), window);
        self.register_mouse_up_listener(rail_x, usable_w, layout_state, hitbox.clone(), window);
    }
}

#[must_use]
pub fn format_slider_readout(
    value: u16,
    min_value: u16,
    unit: Option<&str>,
    min_label: Option<&str>,
) -> String {
    format_slider_readout_with_bounds(value, min_value, u16::MAX, unit, min_label, None)
}

#[must_use]
pub fn format_slider_readout_with_bounds(
    value: u16,
    min_value: u16,
    max_value: u16,
    unit: Option<&str>,
    min_label: Option<&str>,
    max_label: Option<&str>,
) -> String {
    if let Some(label) = min_label
        && !label.is_empty()
        && value <= min_value
    {
        return label.to_string();
    }
    if let Some(label) = max_label
        && !label.is_empty()
        && value >= max_value
    {
        return label.to_string();
    }
    match unit {
        Some(u) if !u.is_empty() => format!("{value} {u}"),
        _ => value.to_string(),
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct Slider {
    id: ElementId,
    value: u16,
    min_value: u16,
    max_value: u16,
    step: u16,
    track_width_px: f32,
    unit: Option<SharedString>,
    min_label: Option<SharedString>,
    max_label: Option<SharedString>,
    hide_readout: bool,
    disabled: bool,
    palette: UiPalette,
    on_change: Option<SliderChangeHandler>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: u16, min_value: u16, max_value: u16) -> Self {
        Self {
            id: id.into(),
            value,
            min_value,
            max_value,
            step: 1,
            track_width_px: SLIDER_TRACK_BOX_WIDTH_PX,
            unit: None,
            min_label: None,
            max_label: None,
            hide_readout: false,
            disabled: false,
            palette: UiPalette::default(),
            on_change: None,
        }
    }

    pub fn step(mut self, step: u16) -> Self {
        self.step = step.max(1);
        self
    }

    pub fn track_width(mut self, width_px: f32) -> Self {
        self.track_width_px = width_px.max(40.0);
        self
    }

    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn min_label(mut self, label: impl Into<SharedString>) -> Self {
        self.min_label = Some(label.into());
        self
    }

    pub fn max_label(mut self, label: impl Into<SharedString>) -> Self {
        self.max_label = Some(label.into());
        self
    }

    pub fn hide_readout(mut self, hide: bool) -> Self {
        self.hide_readout = hide;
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

    pub fn on_change(mut self, handler: SliderChangeHandler) -> Self {
        self.on_change = Some(handler);
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let track = SliderTrackElement {
            id: self.id,
            value: self.value,
            min_value: self.min_value,
            max_value: self.max_value,
            step: self.step,
            track_width_px: self.track_width_px,
            disabled: self.disabled,
            palette: p,
            on_change: self.on_change,
        };

        if self.hide_readout {
            return div().flex_shrink_0().child(track);
        }

        let readout = format_slider_readout_with_bounds(
            self.value,
            self.min_value,
            self.max_value,
            self.unit.as_deref(),
            self.min_label.as_deref(),
            self.max_label.as_deref(),
        );

        div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(track)
            .child(
                div()
                    .min_w(px(72.0))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(p.text_strong)
                    .child(UiLabel::new(readout)),
            )
    }
}
