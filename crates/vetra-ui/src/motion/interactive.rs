use gpui::{
    AnyElement, App, Bounds, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, SharedString, SpringConfig, SpringState, Window,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use super::curves::{
    SPRING_SETTLE_EPSILON, effects_fast_spring, effects_standard_spring, spatial_fast_spring,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct MotionFrame {
    pub hover: f32,
    pub press: f32,
    pub active: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PointerFlags {
    pub(crate) hovered: bool,
    pub(crate) pressed: bool,
}

pub(super) fn reconcile_stationary_pointer(
    flags: &Cell<PointerFlags>,
    cursor_in_window: bool,
    hitbox_hovered: bool,
    left_button_still_down: bool,
) -> bool {
    let hovered_now = cursor_in_window && hitbox_hovered;
    let mut cur = flags.get();
    let pressed_now = cur.pressed && left_button_still_down;
    if cur.hovered != hovered_now || cur.pressed != pressed_now {
        cur.hovered = hovered_now;
        cur.pressed = pressed_now;
        flags.set(cur);
        true
    } else {
        false
    }
}

pub(crate) struct InteractiveMotionState {
    flags: Rc<Cell<PointerFlags>>,
    hover_spring: SpringState,
    press_spring: SpringState,
    active_spring: SpringState,
    was_animating: bool,
    updated_at: Instant,
}

impl InteractiveMotionState {
    pub(crate) fn new(is_active: bool, now: Instant) -> Self {
        Self {
            flags: Rc::new(Cell::new(PointerFlags::default())),
            hover_spring: SpringState::default(),
            press_spring: SpringState::default(),
            active_spring: SpringState {
                position: if is_active { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            was_animating: false,
            updated_at: now,
        }
    }

    #[cfg(test)]
    pub(crate) fn flags(&self) -> &Cell<PointerFlags> {
        &self.flags
    }
}

fn step_channel(
    spring: &mut SpringState,
    target: f32,
    cfg: Option<SpringConfig>,
    dt: f32,
    reduce_motion: bool,
) -> bool {
    let Some(cfg) = cfg.filter(|_| !reduce_motion) else {
        *spring = SpringState {
            position: target,
            velocity: 0.0,
        };
        return true;
    };
    if dt > 0.0 {
        *spring = cfg.step(*spring, target, dt);
    }
    if cfg.is_settled(*spring, target, SPRING_SETTLE_EPSILON) {
        *spring = SpringState {
            position: target,
            velocity: 0.0,
        };
        true
    } else {
        false
    }
}

/// Stateful GPUI element wrapper driving continuous `hover`, `press`, and `active` springs
/// with automatic velocity preservation on mid-flight interruption and `reduce_motion` support.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent interactive element state and pressability flags"
)]
#[must_use]
pub struct InteractiveMotion {
    motion_id: ElementId,
    is_active: bool,
    disabled: bool,
    pressable: bool,
    middle_pressable: bool,
    hover_spring: Option<SpringConfig>,
    press_spring: Option<SpringConfig>,
    active_spring: Option<SpringConfig>,
    on_bounds: Option<Box<dyn Fn(Bounds<Pixels>)>>,
    builder: Option<Box<dyn FnOnce(MotionFrame) -> AnyElement>>,
}

impl InteractiveMotion {
    pub fn new<E: IntoElement + 'static>(
        base_id: impl Into<ElementId>,
        builder: impl FnOnce(MotionFrame) -> E + 'static,
    ) -> Self {
        let base: ElementId = base_id.into();
        let motion_id = ElementId::NamedChild(Arc::new(base), SharedString::from("motion"));
        Self {
            motion_id,
            is_active: false,
            disabled: false,
            pressable: true,
            middle_pressable: false,
            hover_spring: Some(effects_fast_spring()),
            press_spring: Some(spatial_fast_spring()),
            active_spring: Some(effects_standard_spring()),
            on_bounds: None,
            builder: Some(Box::new(move |frame| builder(frame).into_any_element())),
        }
    }

    pub fn active(mut self, is_active: bool) -> Self {
        self.is_active = is_active;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn pressable(mut self, pressable: bool) -> Self {
        self.pressable = pressable;
        self
    }

    pub fn middle_pressable(mut self, middle_pressable: bool) -> Self {
        self.middle_pressable = middle_pressable;
        self
    }

    pub fn hover_spring(mut self, spring: Option<SpringConfig>) -> Self {
        self.hover_spring = spring;
        self
    }

    pub fn press_spring(mut self, spring: Option<SpringConfig>) -> Self {
        self.press_spring = spring;
        self
    }

    pub fn active_spring(mut self, spring: Option<SpringConfig>) -> Self {
        self.active_spring = spring;
        self
    }

    pub fn on_bounds(mut self, probe: impl Fn(Bounds<Pixels>) + 'static) -> Self {
        self.on_bounds = Some(Box::new(probe));
        self
    }

    pub(crate) fn handle_pointer_down(
        pressable: bool,
        flags: &Cell<PointerFlags>,
        hovered: bool,
    ) -> bool {
        if !hovered {
            return false;
        }
        let mut cur = flags.get();
        let next_pressed = cur.pressed || pressable;
        if !cur.hovered || cur.pressed != next_pressed {
            cur.hovered = true;
            cur.pressed = next_pressed;
            flags.set(cur);
            true
        } else {
            false
        }
    }

    pub(crate) fn handle_pointer_up(flags: &Cell<PointerFlags>, hovered: bool) -> bool {
        let mut cur = flags.get();
        if cur.pressed || cur.hovered != hovered {
            cur.pressed = false;
            cur.hovered = hovered;
            flags.set(cur);
            true
        } else {
            false
        }
    }

    pub(crate) fn handle_pointer_move(
        flags: &Cell<PointerFlags>,
        hovered: bool,
        left_button_down: bool,
    ) -> bool {
        let mut cur = flags.get();
        let next_pressed = cur.pressed && left_button_down;
        if cur.hovered != hovered || cur.pressed != next_pressed {
            cur.hovered = hovered;
            cur.pressed = next_pressed;
            flags.set(cur);
            true
        } else {
            false
        }
    }

    pub(crate) fn step_state(
        &self,
        state: &mut InteractiveMotionState,
        now: Instant,
        reduce_motion: bool,
    ) -> (MotionFrame, bool) {
        let active_target = if self.is_active { 1.0 } else { 0.0 };
        if self.disabled {
            state.flags.set(PointerFlags::default());
        } else if !self.pressable {
            let mut cur = state.flags.get();
            if cur.pressed {
                cur.pressed = false;
                state.flags.set(cur);
            }
        }
        let flags = state.flags.get();
        let hover_target = if flags.hovered { 1.0 } else { 0.0 };
        let press_target = if self.pressable && flags.pressed {
            1.0
        } else {
            0.0
        };
        let raw_dt = now
            .saturating_duration_since(state.updated_at)
            .as_secs_f32()
            .min(0.05);
        let dt = if state.was_animating {
            raw_dt
        } else {
            raw_dt.min(1.0 / 60.0)
        };
        state.updated_at = now;

        let hover_settled = step_channel(
            &mut state.hover_spring,
            hover_target,
            self.hover_spring,
            dt,
            reduce_motion,
        );
        let press_settled = step_channel(
            &mut state.press_spring,
            press_target,
            self.press_spring,
            dt,
            reduce_motion,
        );
        let active_settled = step_channel(
            &mut state.active_spring,
            active_target,
            self.active_spring,
            dt,
            reduce_motion,
        );
        let all_settled = hover_settled && press_settled && active_settled;
        state.was_animating = !all_settled;

        let frame = MotionFrame {
            hover: state.hover_spring.position.clamp(0.0, 1.0),
            press: state.press_spring.position.clamp(0.0, 1.15),
            active: state.active_spring.position.clamp(0.0, 1.0),
        };
        (frame, all_settled)
    }

    #[cfg(test)]
    pub(crate) fn is_pressable(&self) -> bool {
        self.pressable
    }
}

pub struct MotionLayoutState {
    inner: AnyElement,
    flags: Rc<Cell<PointerFlags>>,
}

impl Element for InteractiveMotion {
    type RequestLayoutState = MotionLayoutState;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.motion_id.clone())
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
        let is_active = self.is_active;

        window.with_element_state(
            global_id.expect("InteractiveMotion has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state =
                    state.unwrap_or_else(|| InteractiveMotionState::new(is_active, now));
                let (frame, all_settled) = self.step_state(&mut state, now, reduce_motion);

                let builder = self
                    .builder
                    .take()
                    .expect("InteractiveMotion::request_layout called once");
                let mut inner = builder(frame);
                let layout_id = inner.request_layout(window, cx);

                if !all_settled {
                    window.request_animation_frame();
                }

                (
                    (
                        layout_id,
                        MotionLayoutState {
                            inner,
                            flags: state.flags.clone(),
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
        layout_state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(ref probe) = self.on_bounds {
            probe(bounds);
        }
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        layout_state.inner.prepaint(window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.disabled {
            let current_view = window.current_view();
            let flags = &layout_state.flags;

            // `gpui_platform_windows` suppresses synthetic `WM_MOUSEMOVE` events when the cursor
            // coordinates have not changed, while `window.mouse_hit_test` is recomputed right
            // before `paint()`. Reconciling `hovered` here ensures controls that slide or mount
            // under a stationary cursor (such as the next tab's `×` after closing a tab, or tabs
            // scrolling past the pointer) highlight immediately without wiggling the mouse.
            let has_active_drag = cx.has_active_drag();
            let cursor_in_window = if has_active_drag {
                false
            } else if cfg!(test) {
                window.is_window_hovered()
                    || f32::from(window.mouse_position().x) > 0.5
                    || f32::from(window.mouse_position().y) > 0.5
            } else {
                window.is_window_hovered()
            };
            let middle_pressable = self.middle_pressable;
            let press_button_still_down =
                if cfg!(all(target_os = "windows", not(test))) && flags.get().pressed {
                    crate::platform::left_mouse_button_down()
                        || (middle_pressable && crate::platform::middle_mouse_button_down())
                } else {
                    true
                };
            if reconcile_stationary_pointer(
                flags,
                cursor_in_window,
                hitbox.is_hovered(window),
                press_button_still_down,
            ) {
                window.request_animation_frame();
            }

            // Register BEFORE `inner.paint` so any nested child calling `cx.stop_propagation()`
            // in `DispatchPhase::Bubble` (which iterates listeners in reverse paint order)
            // suppresses parent `pressed` state cleanly (e.g. `#tab-close` inside `.tab`).
            let hb_move = hitbox.clone();
            let flags_move = flags.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let hovered = !cx.has_active_drag() && hb_move.is_hovered(window);
                    let press_down = !cx.has_active_drag()
                        && (event.pressed_button == Some(MouseButton::Left)
                            || (middle_pressable
                                && event.pressed_button == Some(MouseButton::Middle)));
                    if Self::handle_pointer_move(&flags_move, hovered, press_down) {
                        cx.notify(current_view);
                    }
                }
            });

            let pressable = self.pressable;
            let hb_down = hitbox.clone();
            let flags_down = flags.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                let matches_btn = event.button == MouseButton::Left
                    || (middle_pressable && event.button == MouseButton::Middle);
                if phase == DispatchPhase::Bubble && matches_btn {
                    let hovered = hb_down.is_hovered(window);
                    if Self::handle_pointer_down(pressable, &flags_down, hovered) {
                        cx.notify(current_view);
                    }
                }
            });

            let hb_up = hitbox.clone();
            let flags_up = flags.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                let matches_btn = event.button == MouseButton::Left
                    || (middle_pressable && event.button == MouseButton::Middle);
                if phase == DispatchPhase::Capture && matches_btn {
                    let hovered = hb_up.is_hovered(window);
                    if Self::handle_pointer_up(&flags_up, hovered) {
                        cx.notify(current_view);
                    }
                }
            });
        }

        layout_state.inner.paint(window, cx);
    }
}

pub(crate) struct AnimatedPhaseState {
    spring: SpringState,
    was_animating: bool,
    updated_at: Instant,
}

impl AnimatedPhaseState {
    pub(crate) fn new(initial: f32, now: Instant) -> Self {
        Self {
            spring: SpringState {
                position: initial,
                velocity: 0.0,
            },
            was_animating: false,
            updated_at: now,
        }
    }

    pub(crate) fn step(
        &mut self,
        target: f32,
        spring_cfg: Option<SpringConfig>,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, bool) {
        let raw_dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .min(0.05);
        let dt = if self.was_animating {
            raw_dt
        } else {
            raw_dt.min(1.0 / 60.0)
        };
        self.updated_at = now;

        let settled = step_channel(&mut self.spring, target, spring_cfg, dt, reduce_motion);
        self.was_animating = !settled;
        (self.spring.position.clamp(0.0, 1.0), settled)
    }
}

/// Lightweight hitbox-free GPUI element wrapper driving a single `0.0..=1.0` physical spring
/// (for chevron rotations, folder icon morphs, and similar disclosure indicators) with
/// mid-flight velocity preservation and automatic `reduce_motion` support.
#[must_use]
pub struct AnimatedPhase {
    id: ElementId,
    target: f32,
    spring: Option<SpringConfig>,
    builder: Option<Box<dyn FnOnce(f32) -> AnyElement>>,
}

impl AnimatedPhase {
    pub fn new<E: IntoElement + 'static>(
        id: impl Into<ElementId>,
        target: f32,
        builder: impl FnOnce(f32) -> E + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            target: target.clamp(0.0, 1.0),
            spring: Some(spatial_fast_spring()),
            builder: Some(Box::new(move |phase| builder(phase).into_any_element())),
        }
    }

    pub fn spring(mut self, spring: Option<SpringConfig>) -> Self {
        self.spring = spring;
        self
    }
}

impl Element for AnimatedPhase {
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
        let reduce_motion = cx.reduce_motion();
        let target = self.target;
        let spring_cfg = self.spring;

        window.with_element_state(
            global_id.expect("AnimatedPhase has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state = state.unwrap_or_else(|| AnimatedPhaseState::new(target, now));
                let (phase, settled) = state.step(target, spring_cfg, now, reduce_motion);
                let builder = self
                    .builder
                    .take()
                    .expect("AnimatedPhase::request_layout called once");
                let mut inner = builder(phase);
                let layout_id = inner.request_layout(window, cx);
                if !settled {
                    window.request_animation_frame();
                }
                ((layout_id, inner), state)
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        inner: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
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
