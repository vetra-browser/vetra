use gpui::{
    AnyElement, App, Bounds, Corners, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, ScrollDelta, ScrollEvent, ScrollHandle,
    SharedString, Size, SpringState, Style, Task, TransformationMatrix, Window, bounds, div, fill,
    linear_color_stop, linear_gradient, point, prelude::*, px, relative, size,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{IconGlyph, MENU_POPUP_PADDING_PX, UiPalette};
use crate::motion::{
    SPRING_SETTLE_EPSILON, effects_fast_spring, effects_standard_spring, lerp_hsla,
    spatial_fast_spring,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarThumbMetrics {
    pub thumb_top_offset_px: f32,
    pub thumb_height_px: f32,
    pub travel_px: f32,
}

pub const FLUENT_SCROLLBAR_THICKNESS_PX: f32 = 15.0;
pub const FLUENT_SCROLLBAR_BUTTON_LENGTH_PX: f32 = 18.0;
pub const FLUENT_SCROLLBAR_OVERLAY_INSET_PX: f32 = 1.0;
pub const FLUENT_SCROLLBAR_THUMB_WIDTH_EXPANDED_PX: f32 = 9.0;
pub const FLUENT_SCROLLBAR_THUMB_WIDTH_PRESSED_PX: f32 = 10.0;
pub const FLUENT_SCROLLBAR_THUMB_WIDTH_MINIMAL_PX: f32 = 4.0;
pub const FLUENT_SCROLLBAR_MIN_THUMB_HEIGHT_PX: f32 = 18.0;
pub const FLUENT_SCROLLBAR_ARROW_SIZE_PX: f32 = 9.0;
pub const FLUENT_SCROLLBAR_ARROW_PRESSED_SIZE_PX: f32 = 8.0;
pub const FLUENT_SCROLLBAR_ARROW_STEP_PX: f32 = 40.0;
pub const FLUENT_SCROLLBAR_PAGE_STEP_RATIO: f32 = 0.875;
pub const WHEEL_PIXELS_PER_LINE_PX: f32 = 100.0 / 3.0;

const FLUENT_SCROLLBAR_FADE_DELAY: Duration = Duration::from_millis(750);
const FLUENT_SCROLLBAR_HOLD_INITIAL_DELAY: Duration = Duration::from_millis(300);
const FLUENT_SCROLLBAR_HOLD_REPEAT_INTERVAL: Duration = Duration::from_millis(55);
const SMOOTH_SCROLL_SETTLE_PX: f32 = 0.35;
const SMOOTH_SCROLL_SETTLE_VEL: f32 = 4.0;
const TAB_STRIP_EDGE_FADE_WIDTH_PX: f32 = 16.0;

pub type SmoothScrollHandle = Rc<RefCell<SmoothScrollState>>;

#[must_use]
pub fn new_smooth_scroll_handle() -> SmoothScrollHandle {
    Rc::new(RefCell::new(SmoothScrollState::default()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollbarPart {
    UpButton,
    DownButton,
    Thumb,
    TrackAbove,
    TrackBelow,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluentScrollbarLayout {
    pub strip_width_px: f32,
    pub capsule_inset_px: f32,
    pub capsule_width_px: f32,
    pub button_height_px: f32,
    pub track_top_px: f32,
    pub track_height_px: f32,
    pub thumb_top_px: f32,
    pub thumb_height_px: f32,
    pub thumb_width_px: f32,
    pub thumb_right_offset_px: f32,
    pub travel_px: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluentScrollbarMotion {
    pub visibility: f32,
    pub expand: f32,
    pub thumb_hover: f32,
    pub thumb_press: f32,
    pub up_hover: f32,
    pub up_press: f32,
    pub down_hover: f32,
    pub down_press: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluentScrollbarVisuals {
    pub track_color: Hsla,
    pub track_has_border: bool,
    pub track_border_color: Hsla,
    pub thumb_color: Hsla,
    pub up_arrow_color: Hsla,
    pub down_arrow_color: Hsla,
    pub up_arrow_size_px: f32,
    pub down_arrow_size_px: f32,
}

#[must_use]
pub fn resolve_fluent_scrollbar_visuals(
    palette: UiPalette,
    overlay: bool,
    motion: FluentScrollbarMotion,
) -> FluentScrollbarVisuals {
    let vis = if overlay {
        motion.visibility.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let expand = if overlay {
        motion.expand.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let cap_alpha = (vis * expand).clamp(0.0, 1.0);
    let track_base = lerp_hsla(palette.window_bg, palette.text_primary, 0.06);
    let track_color = if overlay {
        track_base.opacity(track_base.a * 0.94 * cap_alpha)
    } else {
        track_base
    };
    let track_border_color = palette.divider.opacity(0.45 * cap_alpha);

    // Match Chromium 158 `CompleteFluentScrollbarColorsDefinition` behavior while preserving
    // Vetra's themed `UiPalette`: arrows share the exact resting and active foreground colors
    // of the thumb, never dim at scroll top/bottom bounds, and have no button hover box.
    let resting_fg = lerp_hsla(
        palette.text_secondary.opacity(0.55),
        palette.text_secondary.opacity(0.78),
        expand,
    );
    let active_fg = palette.text_primary.opacity(0.88);

    let thumb_t = motion.thumb_hover.max(motion.thumb_press).clamp(0.0, 1.0);
    let thumb_base = lerp_hsla(resting_fg, active_fg, thumb_t);
    let thumb_color = thumb_base.opacity(thumb_base.a * vis);

    let up_press = motion.up_press.clamp(0.0, 1.0);
    let up_t = motion.up_hover.max(up_press).clamp(0.0, 1.0);
    let up_base = lerp_hsla(resting_fg, active_fg, up_t);
    let up_arrow_color = up_base.opacity(up_base.a * cap_alpha);

    let down_press = motion.down_press.clamp(0.0, 1.0);
    let down_t = motion.down_hover.max(down_press).clamp(0.0, 1.0);
    let down_base = lerp_hsla(resting_fg, active_fg, down_t);
    let down_arrow_color = down_base.opacity(down_base.a * cap_alpha);

    let arrow_delta = FLUENT_SCROLLBAR_ARROW_PRESSED_SIZE_PX - FLUENT_SCROLLBAR_ARROW_SIZE_PX;
    let up_arrow_size_px = FLUENT_SCROLLBAR_ARROW_SIZE_PX + arrow_delta * up_press;
    let down_arrow_size_px = FLUENT_SCROLLBAR_ARROW_SIZE_PX + arrow_delta * down_press;

    FluentScrollbarVisuals {
        track_color,
        track_has_border: overlay,
        track_border_color,
        thumb_color,
        up_arrow_color,
        down_arrow_color,
        up_arrow_size_px,
        down_arrow_size_px,
    }
}

#[must_use]
pub fn parse_overlay_scrollbar_override(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

/// Returns whether scrollable GPUI views should use floating overlay scrollbars.
/// Defaults to `false` (permanent Vivaldi/Chromium-matched Fluent scrollbar) unless explicitly
/// overridden in tests via `VETRA_TEST_OVERLAY_SCROLLBARS=1`.
#[must_use]
pub fn system_prefers_overlay_scrollbars() -> bool {
    std::env::var("VETRA_TEST_OVERLAY_SCROLLBARS")
        .ok()
        .and_then(|raw| parse_overlay_scrollbar_override(&raw))
        .unwrap_or(false)
}

#[must_use]
pub fn compute_fluent_scrollbar_layout(
    viewport_height_px: f32,
    max_scroll_px: f32,
    current_scroll_offset_y_px: f32,
    overlay: bool,
    expand: f32,
    thumb_pressed: bool,
) -> Option<FluentScrollbarLayout> {
    compute_fluent_scrollbar_layout_with_press(
        viewport_height_px,
        max_scroll_px,
        current_scroll_offset_y_px,
        overlay,
        expand,
        if thumb_pressed { 1.0 } else { 0.0 },
    )
}

#[must_use]
pub fn compute_fluent_scrollbar_layout_with_press(
    viewport_height_px: f32,
    max_scroll_px: f32,
    current_scroll_offset_y_px: f32,
    overlay: bool,
    expand: f32,
    thumb_press: f32,
) -> Option<FluentScrollbarLayout> {
    if max_scroll_px <= 0.5 || viewport_height_px <= 16.0 {
        return None;
    }
    let expand_t = if overlay { expand.clamp(0.0, 1.0) } else { 1.0 };
    let press_t = thumb_press.clamp(0.0, 1.0);
    let button_height_px = if viewport_height_px >= 72.0 {
        FLUENT_SCROLLBAR_BUTTON_LENGTH_PX
    } else {
        0.0
    };
    let track_top_px = if button_height_px > 0.0 {
        button_height_px
    } else {
        3.0
    };
    let track_height_px = (viewport_height_px - track_top_px * 2.0).max(1.0);
    let content_h = viewport_height_px + max_scroll_px;
    let min_thumb_h = FLUENT_SCROLLBAR_MIN_THUMB_HEIGHT_PX.min(track_height_px);
    let thumb_height_px =
        ((viewport_height_px / content_h) * track_height_px).clamp(min_thumb_h, track_height_px);
    let travel_px = (track_height_px - thumb_height_px).max(0.0);
    let progress = (-current_scroll_offset_y_px / max_scroll_px).clamp(0.0, 1.0);
    let thumb_top_px = track_top_px + travel_px * progress;

    let capsule_inset_px = if overlay {
        FLUENT_SCROLLBAR_OVERLAY_INSET_PX
    } else {
        0.0
    };
    let capsule_width_px = FLUENT_SCROLLBAR_THICKNESS_PX - 2.0 * capsule_inset_px;
    let expanded_thumb_w = FLUENT_SCROLLBAR_THUMB_WIDTH_EXPANDED_PX
        + (FLUENT_SCROLLBAR_THUMB_WIDTH_PRESSED_PX - FLUENT_SCROLLBAR_THUMB_WIDTH_EXPANDED_PX)
            * press_t;
    let expanded_right_off = (FLUENT_SCROLLBAR_THICKNESS_PX - expanded_thumb_w) * 0.5;
    let (thumb_width_px, thumb_right_offset_px) = if overlay {
        let minimal_w = FLUENT_SCROLLBAR_THUMB_WIDTH_MINIMAL_PX;
        let minimal_right_off = 2.0;
        (
            minimal_w + (expanded_thumb_w - minimal_w) * expand_t,
            minimal_right_off + (expanded_right_off - minimal_right_off) * expand_t,
        )
    } else {
        (expanded_thumb_w, expanded_right_off)
    };

    Some(FluentScrollbarLayout {
        strip_width_px: FLUENT_SCROLLBAR_THICKNESS_PX,
        capsule_inset_px,
        capsule_width_px,
        button_height_px,
        track_top_px,
        track_height_px,
        thumb_top_px,
        thumb_height_px,
        thumb_width_px,
        thumb_right_offset_px,
        travel_px,
    })
}

#[must_use]
pub fn hit_test_fluent_scrollbar(local_y: f32, layout: &FluentScrollbarLayout) -> ScrollbarPart {
    if layout.button_height_px > 0.0 {
        if local_y < layout.button_height_px {
            return ScrollbarPart::UpButton;
        }
        let bottom_btn_top = layout.track_top_px + layout.track_height_px;
        if local_y >= bottom_btn_top {
            return ScrollbarPart::DownButton;
        }
    }
    if local_y < layout.thumb_top_px {
        ScrollbarPart::TrackAbove
    } else if local_y <= layout.thumb_top_px + layout.thumb_height_px {
        ScrollbarPart::Thumb
    } else {
        ScrollbarPart::TrackBelow
    }
}

#[must_use]
pub fn step_scroll_for_scrollbar_part(
    part: ScrollbarPart,
    current_scroll_top_px: f32,
    max_scroll_px: f32,
    viewport_height_px: f32,
    click_local_y: Option<f32>,
    layout: &FluentScrollbarLayout,
    shift_jump: bool,
) -> Option<f32> {
    if max_scroll_px <= 0.5 {
        return None;
    }
    let cur = current_scroll_top_px.clamp(0.0, max_scroll_px);
    let page_step =
        (viewport_height_px * FLUENT_SCROLLBAR_PAGE_STEP_RATIO).max(FLUENT_SCROLLBAR_ARROW_STEP_PX);

    let next = match part {
        ScrollbarPart::Thumb => return None,
        ScrollbarPart::UpButton => (cur - FLUENT_SCROLLBAR_ARROW_STEP_PX).max(0.0),
        ScrollbarPart::DownButton => (cur + FLUENT_SCROLLBAR_ARROW_STEP_PX).min(max_scroll_px),
        ScrollbarPart::TrackAbove | ScrollbarPart::TrackBelow if shift_jump => {
            let click_y = click_local_y?;
            if layout.travel_px <= 0.0 {
                return None;
            }
            let target_thumb_top = click_y - layout.track_top_px - layout.thumb_height_px * 0.5;
            let ratio = (target_thumb_top / layout.travel_px).clamp(0.0, 1.0);
            ratio * max_scroll_px
        }
        ScrollbarPart::TrackAbove => {
            if let Some(click_y) = click_local_y
                && click_y >= layout.thumb_top_px
            {
                return None;
            }
            (cur - page_step).max(0.0)
        }
        ScrollbarPart::TrackBelow => {
            if let Some(click_y) = click_local_y
                && click_y <= layout.thumb_top_px + layout.thumb_height_px
            {
                return None;
            }
            (cur + page_step).min(max_scroll_px)
        }
    };

    ((next - cur).abs() > 0.1).then_some(next)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SmoothScrollState {
    pub current_top_px: f32,
    pub target_top_px: f32,
    pub velocity: f32,
    pub active: bool,
}

impl SmoothScrollState {
    pub fn sync_direct(&mut self, top_px: f32) {
        self.current_top_px = top_px;
        self.target_top_px = top_px;
        self.velocity = 0.0;
        self.active = false;
    }

    pub fn apply_wheel_lines(
        &mut self,
        lines_y: f32,
        actual_top_px: f32,
        max_scroll_px: f32,
        reduce_motion: bool,
    ) -> f32 {
        let max_s = max_scroll_px.max(0.0);
        let base = if self.active {
            self.target_top_px
        } else {
            self.current_top_px = actual_top_px.clamp(0.0, max_s);
            self.current_top_px
        };
        let delta_top = -lines_y * WHEEL_PIXELS_PER_LINE_PX;
        let next_target = (base + delta_top).clamp(0.0, max_s);
        self.animate_to_target(next_target, actual_top_px, max_s, reduce_motion)
    }

    pub fn apply_precise_pixels(
        &mut self,
        pixels_y: f32,
        actual_top_px: f32,
        max_scroll_px: f32,
    ) -> f32 {
        let max_s = max_scroll_px.max(0.0);
        let next = (actual_top_px - pixels_y).clamp(0.0, max_s);
        self.sync_direct(next);
        next
    }

    pub fn animate_to_target(
        &mut self,
        next_target_top_px: f32,
        actual_top_px: f32,
        max_scroll_px: f32,
        reduce_motion: bool,
    ) -> f32 {
        let max_s = max_scroll_px.max(0.0);
        let clamped_target = next_target_top_px.clamp(0.0, max_s);
        if !self.active {
            self.current_top_px = actual_top_px.clamp(0.0, max_s);
            self.velocity = 0.0;
        }
        self.target_top_px = clamped_target;
        if reduce_motion
            || (self.target_top_px - self.current_top_px).abs() <= SMOOTH_SCROLL_SETTLE_PX
        {
            self.sync_direct(clamped_target);
        } else {
            self.active = true;
        }
        self.target_top_px
    }

    pub fn step(&mut self, dt_secs: f32, max_scroll_px: f32, reduce_motion: bool) -> (f32, bool) {
        let max_s = max_scroll_px.max(0.0);
        self.target_top_px = self.target_top_px.clamp(0.0, max_s);
        self.current_top_px = self.current_top_px.clamp(0.0, max_s);

        if !self.active || reduce_motion {
            let final_top = self.target_top_px;
            self.sync_direct(final_top);
            return (final_top, false);
        }

        let dt = dt_secs.clamp(0.0, 0.1);
        if dt > 0.0 {
            let prev_diff = self.target_top_px - self.current_top_px;
            let stepped = effects_standard_spring().step(
                SpringState {
                    position: self.current_top_px,
                    velocity: self.velocity,
                },
                self.target_top_px,
                dt,
            );
            let next_pos = stepped.position.clamp(0.0, max_s);
            let next_diff = self.target_top_px - next_pos;
            if prev_diff * next_diff < 0.0 {
                self.sync_direct(self.target_top_px);
                return (self.target_top_px, false);
            }
            self.current_top_px = next_pos;
            self.velocity = if next_pos <= 0.0 || next_pos >= max_s {
                0.0
            } else {
                stepped.velocity
            };
        }

        if (self.target_top_px - self.current_top_px).abs() <= SMOOTH_SCROLL_SETTLE_PX
            && self.velocity.abs() <= SMOOTH_SCROLL_SETTLE_VEL
        {
            let settled_top = self.target_top_px;
            self.sync_direct(settled_top);
            (settled_top, false)
        } else {
            (self.current_top_px, true)
        }
    }
}

#[must_use]
pub fn keyboard_scroll_target_top(
    key_canonical: &str,
    shift: bool,
    base_top_px: f32,
    viewport_height_px: f32,
    max_scroll_px: f32,
) -> Option<f32> {
    if max_scroll_px <= 0.5 {
        return None;
    }
    let max_s = max_scroll_px.max(0.0);
    let cur = base_top_px.clamp(0.0, max_s);
    let page_step =
        (viewport_height_px * FLUENT_SCROLLBAR_PAGE_STEP_RATIO).max(FLUENT_SCROLLBAR_ARROW_STEP_PX);

    let next = match (key_canonical, shift) {
        ("down", false) => (cur + FLUENT_SCROLLBAR_ARROW_STEP_PX).min(max_s),
        ("up", false) => (cur - FLUENT_SCROLLBAR_ARROW_STEP_PX).max(0.0),
        ("pagedown" | "space", false) => (cur + page_step).min(max_s),
        ("pageup", false) | ("space", true) => (cur - page_step).max(0.0),
        ("home", false) => 0.0,
        ("end", false) => max_s,
        _ => return None,
    };
    Some(next)
}

pub(super) struct SelectMenuScrollHost {
    pub id: ElementId,
    pub scroll_id: ElementId,
    pub scrollbar_id: ElementId,
    pub palette: UiPalette,
    pub overlay: bool,
    pub scroll_handle: Option<ScrollHandle>,
    pub rows: Option<Vec<AnyElement>>,
}

impl Element for SelectMenuScrollHost {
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
        let rows = self.rows.take().unwrap_or_default();
        let scroll_id = self.scroll_id.clone();
        let scrollbar_id = self.scrollbar_id.clone();
        let palette = self.palette;
        let overlay = self.overlay;
        let ext_scroll_handle = self.scroll_handle.clone();
        window.with_element_state(
            global_id.expect("SelectMenuScrollHost has ElementId"),
            |state: Option<(ScrollHandle, SmoothScrollHandle)>, window| {
                let (mut scroll_handle, smooth_scroll) = state.unwrap_or_else(|| {
                    (
                        ext_scroll_handle.clone().unwrap_or_default(),
                        new_smooth_scroll_handle(),
                    )
                });
                if let Some(ext) = ext_scroll_handle {
                    scroll_handle = ext;
                }
                let right_pad = if overlay {
                    MENU_POPUP_PADDING_PX
                } else {
                    MENU_POPUP_PADDING_PX + FLUENT_SCROLLBAR_THICKNESS_PX
                };
                let mut child = div()
                    .relative()
                    .size_full()
                    .child(
                        div()
                            .id(scroll_id)
                            .size_full()
                            .pt(px(MENU_POPUP_PADDING_PX))
                            .pb(px(MENU_POPUP_PADDING_PX))
                            .pl(px(MENU_POPUP_PADDING_PX))
                            .pr(px(right_pad))
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .track_scroll(&scroll_handle)
                            .children(rows),
                    )
                    .child(
                        VerticalScrollbar::new(scrollbar_id, scroll_handle.clone())
                            .smooth_scroll(smooth_scroll.clone())
                            .overlay(overlay)
                            .palette(palette),
                    )
                    .into_any_element();
                let layout_id = child.request_layout(window, cx);
                ((layout_id, child), (scroll_handle, smooth_scroll))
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

#[must_use]
pub fn compute_scrollbar_thumb(
    viewport_height_px: f32,
    max_scroll_px: f32,
    current_scroll_px: f32,
    track_pad_px: f32,
) -> Option<ScrollbarThumbMetrics> {
    if max_scroll_px <= 0.5 || viewport_height_px <= track_pad_px * 2.0 + 8.0 {
        return None;
    }
    let track_h = (viewport_height_px - track_pad_px * 2.0).max(1.0);
    let content_h = viewport_height_px + max_scroll_px;
    let min_thumb_h = 32.0_f32.min(track_h);
    let thumb_height_px = ((viewport_height_px / content_h) * track_h).clamp(min_thumb_h, track_h);
    let travel_px = (track_h - thumb_height_px).max(0.0);
    let progress = (-current_scroll_px / max_scroll_px).clamp(0.0, 1.0);
    let thumb_top_offset_px = track_pad_px + travel_px * progress;
    Some(ScrollbarThumbMetrics {
        thumb_top_offset_px,
        thumb_height_px,
        travel_px,
    })
}

#[derive(Clone, Copy, Default)]
struct ScrollbarInteractionFlags {
    viewport_hovered: bool,
    strip_hovered: bool,
    hovered_part: Option<ScrollbarPart>,
    pressed_part: Option<ScrollbarPart>,
    drag_anchor: Option<(f32, f32)>,
    cursor_local_y: f32,
    reveal_requested: bool,
}

struct ScrollbarElementState {
    flags: Rc<Cell<ScrollbarInteractionFlags>>,
    smooth_scroll: SmoothScrollHandle,
    last_observed_top_px: Option<f32>,
    reveal_until: Option<Instant>,
    armed_fade_until: Rc<Cell<Option<Instant>>>,
    fade_timer_task: Rc<RefCell<Option<Task<()>>>>,
    repeat_timer_task: Rc<RefCell<Option<Task<()>>>>,
    visibility_spring: SpringState,
    expand_spring: SpringState,
    thumb_hover_spring: SpringState,
    thumb_press_spring: SpringState,
    up_hover_spring: SpringState,
    up_press_spring: SpringState,
    down_hover_spring: SpringState,
    down_press_spring: SpringState,
    was_animating: bool,
    updated_at: Instant,
}

struct VerticalScrollbarTrack {
    id: ElementId,
    scroll_handle: ScrollHandle,
    smooth_scroll: Option<SmoothScrollHandle>,
    palette: UiPalette,
    overlay: bool,
}

struct ScrollbarLayoutState {
    flags: Rc<Cell<ScrollbarInteractionFlags>>,
    smooth_scroll: SmoothScrollHandle,
    reveal_until: Option<Instant>,
    armed_fade_until: Rc<Cell<Option<Instant>>>,
    fade_timer_task: Rc<RefCell<Option<Task<()>>>>,
    repeat_timer_task: Rc<RefCell<Option<Task<()>>>>,
    visibility: f32,
    expand: f32,
    thumb_hover: f32,
    thumb_press: f32,
    up_hover: f32,
    up_press: f32,
    down_hover: f32,
    down_press: f32,
}

struct ScrollbarPrepaintState {
    viewport_hitbox: Option<Hitbox>,
    strip_hitbox: Option<Hitbox>,
    layout: Option<FluentScrollbarLayout>,
    max_scroll_px: f32,
}

fn step_scrollbar_spring_channel(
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

impl ScrollbarElementState {
    fn new(smooth_scroll: SmoothScrollHandle, now: Instant) -> Self {
        Self {
            flags: Rc::new(Cell::new(ScrollbarInteractionFlags::default())),
            smooth_scroll,
            last_observed_top_px: None,
            reveal_until: None,
            armed_fade_until: Rc::new(Cell::new(None)),
            fade_timer_task: Rc::new(RefCell::new(None)),
            repeat_timer_task: Rc::new(RefCell::new(None)),
            visibility_spring: SpringState::default(),
            expand_spring: SpringState::default(),
            thumb_hover_spring: SpringState::default(),
            thumb_press_spring: SpringState::default(),
            up_hover_spring: SpringState::default(),
            up_press_spring: SpringState::default(),
            down_hover_spring: SpringState::default(),
            down_press_spring: SpringState::default(),
            was_animating: false,
            updated_at: now,
        }
    }

    fn step_springs(
        &mut self,
        flags: ScrollbarInteractionFlags,
        overlay_targets: (f32, f32),
        overlay: bool,
        dt: f32,
        reduce_motion: bool,
    ) -> bool {
        let (vis_target, expand_target) = overlay_targets;
        let snap_overlay = reduce_motion || !overlay;
        let vis_settled = step_scrollbar_spring_channel(
            &mut self.visibility_spring,
            vis_target,
            effects_fast_spring(),
            dt,
            snap_overlay,
        );
        let expand_settled = step_scrollbar_spring_channel(
            &mut self.expand_spring,
            expand_target,
            spatial_fast_spring(),
            dt,
            snap_overlay,
        );

        let thumb_pressed =
            flags.pressed_part == Some(ScrollbarPart::Thumb) || flags.drag_anchor.is_some();
        let thumb_hovered = thumb_pressed || flags.hovered_part == Some(ScrollbarPart::Thumb);
        let up_pressed = flags.pressed_part == Some(ScrollbarPart::UpButton);
        let down_pressed = flags.pressed_part == Some(ScrollbarPart::DownButton);
        let up_hovered = up_pressed || flags.hovered_part == Some(ScrollbarPart::UpButton);
        let down_hovered = down_pressed || flags.hovered_part == Some(ScrollbarPart::DownButton);

        let part_channels = [
            (&mut self.thumb_hover_spring, thumb_hovered),
            (&mut self.thumb_press_spring, thumb_pressed),
            (&mut self.up_hover_spring, up_hovered),
            (&mut self.up_press_spring, up_pressed),
            (&mut self.down_hover_spring, down_hovered),
            (&mut self.down_press_spring, down_pressed),
        ];
        let mut parts_settled = true;
        for (spring, active) in part_channels {
            let settled = step_scrollbar_spring_channel(
                spring,
                if active { 1.0 } else { 0.0 },
                effects_fast_spring(),
                dt,
                reduce_motion,
            );
            parts_settled &= settled;
        }
        vis_settled && expand_settled && parts_settled
    }

    fn to_layout_state(&self) -> ScrollbarLayoutState {
        ScrollbarLayoutState {
            flags: self.flags.clone(),
            smooth_scroll: self.smooth_scroll.clone(),
            reveal_until: self.reveal_until,
            armed_fade_until: self.armed_fade_until.clone(),
            fade_timer_task: self.fade_timer_task.clone(),
            repeat_timer_task: self.repeat_timer_task.clone(),
            visibility: self.visibility_spring.position.clamp(0.0, 1.0),
            expand: self.expand_spring.position.clamp(0.0, 1.0),
            thumb_hover: self.thumb_hover_spring.position.clamp(0.0, 1.0),
            thumb_press: self.thumb_press_spring.position.clamp(0.0, 1.0),
            up_hover: self.up_hover_spring.position.clamp(0.0, 1.0),
            up_press: self.up_press_spring.position.clamp(0.0, 1.0),
            down_hover: self.down_hover_spring.position.clamp(0.0, 1.0),
            down_press: self.down_press_spring.position.clamp(0.0, 1.0),
        }
    }
}

impl Element for VerticalScrollbarTrack {
    type RequestLayoutState = ScrollbarLayoutState;
    type PrepaintState = ScrollbarPrepaintState;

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
        let overlay = self.overlay;
        let external_smooth = self.smooth_scroll.clone();
        let scroll_handle = self.scroll_handle.clone();

        window.with_element_state(
            global_id.expect("VerticalScrollbarTrack has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state = state.unwrap_or_else(|| {
                    ScrollbarElementState::new(
                        external_smooth
                            .clone()
                            .unwrap_or_else(new_smooth_scroll_handle),
                        now,
                    )
                });
                if let Some(ext) = external_smooth {
                    state.smooth_scroll = ext;
                }

                // When waking from idle after a pause, use a single 120Hz frame step (~8.3ms)
                // rather than the clamped idle gap (100ms) so the very first frame of wheel,
                // keyboard, or hover motion starts smoothly without lurching ahead.
                let dt = if state.was_animating {
                    now.saturating_duration_since(state.updated_at)
                        .as_secs_f32()
                        .min(0.05)
                } else {
                    1.0 / 120.0
                };
                state.updated_at = now;

                let max_scroll_est = f32::from(scroll_handle.max_offset().y).max(0.0);
                let mut smooth_active = false;
                {
                    let mut smooth = state.smooth_scroll.borrow_mut();
                    if smooth.active {
                        let (next_top, still_active) =
                            smooth.step(dt, max_scroll_est, reduce_motion);
                        scroll_handle.set_offset(point(px(0.0), px(-next_top)));
                        smooth_active = still_active;
                    }
                }

                let cur_top = (-f32::from(scroll_handle.offset().y)).max(0.0);
                let mut flags = state.flags.get();
                match state.last_observed_top_px {
                    None => state.last_observed_top_px = Some(cur_top),
                    Some(prev) if (cur_top - prev).abs() > 0.25 => {
                        state.last_observed_top_px = Some(cur_top);
                        flags.reveal_requested = true;
                    }
                    _ => {}
                }
                if flags.reveal_requested {
                    flags.reveal_requested = false;
                    state.flags.set(flags);
                    if overlay {
                        state.reveal_until = Some(now + FLUENT_SCROLLBAR_FADE_DELAY);
                    }
                }

                let interacting = flags.strip_hovered
                    || flags.drag_anchor.is_some()
                    || flags.pressed_part.is_some();
                if overlay && interacting {
                    state.reveal_until = Some(now + FLUENT_SCROLLBAR_FADE_DELAY);
                }

                let overlay_targets = if overlay {
                    let revealed = interacting
                        || smooth_active
                        || state.reveal_until.is_some_and(|until| now < until);
                    (
                        if revealed { 1.0 } else { 0.0 },
                        if interacting { 1.0 } else { 0.0 },
                    )
                } else {
                    state.reveal_until = None;
                    (1.0, 1.0)
                };

                let springs_settled =
                    state.step_springs(flags, overlay_targets, overlay, dt, reduce_motion);
                let still_animating = !springs_settled || smooth_active;
                state.was_animating = still_animating;
                if still_animating {
                    window.request_animation_frame();
                }

                let style = Style {
                    size: Size {
                        width: relative(1.0).into(),
                        height: relative(1.0).into(),
                    },
                    ..Default::default()
                };
                let layout_id = window.request_layout(style, [], cx);
                let layout_state = state.to_layout_state();
                ((layout_id, layout_state), state)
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
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let view_h = f32::from(bounds.size.height);
        let max_scroll_px = f32::from(self.scroll_handle.max_offset().y).max(0.0);
        let raw_offset_y = f32::from(self.scroll_handle.offset().y);
        let clamped_top = (-raw_offset_y).clamp(0.0, max_scroll_px);
        if (clamped_top + raw_offset_y).abs() > 0.25 {
            self.scroll_handle
                .set_offset(point(px(0.0), px(-clamped_top)));
        }

        let layout = compute_fluent_scrollbar_layout_with_press(
            view_h,
            max_scroll_px,
            -clamped_top,
            self.overlay,
            layout_state.expand,
            layout_state.thumb_press,
        );

        let (viewport_hitbox, strip_hitbox) = if let Some(ref l) = layout {
            let vp_hb = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            let strip_x =
                f32::from(bounds.origin.x) + f32::from(bounds.size.width) - l.strip_width_px;
            let strip_bounds = bounds_from_xywh(
                strip_x,
                f32::from(bounds.origin.y),
                l.strip_width_px,
                view_h,
            );
            let strip_behavior = if !self.overlay || layout_state.visibility > 0.05 {
                HitboxBehavior::BlockMouseExceptScroll
            } else {
                HitboxBehavior::Normal
            };
            let st_hb = window.insert_hitbox(strip_bounds, strip_behavior);
            (Some(vp_hb), Some(st_hb))
        } else {
            // Even when content currently fits, keep a harmless viewport hitbox unnecessary;
            // wheel events have nowhere to scroll (`max_scroll_px == 0`).
            (None, None)
        };

        ScrollbarPrepaintState {
            viewport_hitbox,
            strip_hitbox,
            layout,
            max_scroll_px,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Some(viewport_hitbox), Some(strip_hitbox), Some(layout)) = (
            prepaint.viewport_hitbox.clone(),
            prepaint.strip_hitbox.clone(),
            prepaint.layout,
        ) else {
            clear_inactive_scrollbar_state(layout_state);
            return;
        };

        let current_view = window.current_view();
        sync_overlay_fade_timer(self.overlay, layout_state, current_view, cx);

        let paint_ctx = ScrollbarPaintContext {
            scroll_handle: &self.scroll_handle,
            palette: self.palette,
            overlay: self.overlay,
            bounds,
            max_scroll_px: prepaint.max_scroll_px,
            layout,
            current_view,
            reduce_motion: cx.reduce_motion(),
        };
        paint_ctx.paint_visuals(layout_state, window, cx);
        paint_ctx.register_wheel_listener(viewport_hitbox.clone(), layout_state, window);
        paint_ctx.register_move_listener(
            viewport_hitbox,
            strip_hitbox.clone(),
            layout_state,
            window,
        );
        paint_ctx.register_mouse_down_listener(strip_hitbox.clone(), layout_state, window);
        paint_ctx.register_mouse_up_listener(strip_hitbox, layout_state, window);
    }
}

fn clear_inactive_scrollbar_state(layout_state: &ScrollbarLayoutState) {
    let mut cur = layout_state.flags.get();
    if cur.strip_hovered
        || cur.viewport_hovered
        || cur.drag_anchor.is_some()
        || cur.pressed_part.is_some()
    {
        cur = ScrollbarInteractionFlags::default();
        layout_state.flags.set(cur);
    }
    layout_state.armed_fade_until.set(None);
    *layout_state.fade_timer_task.borrow_mut() = None;
    *layout_state.repeat_timer_task.borrow_mut() = None;
}

fn sync_overlay_fade_timer(
    overlay: bool,
    layout_state: &ScrollbarLayoutState,
    current_view: gpui::EntityId,
    cx: &mut App,
) {
    let now = Instant::now();
    let cur_flags = layout_state.flags.get();
    let interacting = cur_flags.strip_hovered
        || cur_flags.drag_anchor.is_some()
        || cur_flags.pressed_part.is_some();

    if overlay
        && !interacting
        && let Some(until) = layout_state.reveal_until
        && until > now
    {
        let needs_arm = layout_state
            .armed_fade_until
            .get()
            .is_none_or(|armed| until > armed + Duration::from_millis(20));
        if needs_arm {
            layout_state.armed_fade_until.set(Some(until));
            let armed_cell = layout_state.armed_fade_until.clone();
            let wait = until.saturating_duration_since(now) + Duration::from_millis(12);
            let timer = cx.background_executor().timer(wait);
            *layout_state.fade_timer_task.borrow_mut() = Some(cx.spawn(async move |cx| {
                timer.await;
                armed_cell.set(None);
                cx.update(|app| app.notify(current_view));
            }));
        }
    } else if !overlay || interacting {
        layout_state.armed_fade_until.set(None);
        *layout_state.fade_timer_task.borrow_mut() = None;
    }
}

struct ScrollbarPaintContext<'a> {
    scroll_handle: &'a ScrollHandle,
    palette: UiPalette,
    overlay: bool,
    bounds: Bounds<Pixels>,
    max_scroll_px: f32,
    layout: FluentScrollbarLayout,
    current_view: gpui::EntityId,
    reduce_motion: bool,
}

impl ScrollbarPaintContext<'_> {
    fn paint_track_capsule(
        &self,
        visuals: &FluentScrollbarVisuals,
        window: &mut Window,
        cx: &mut App,
    ) {
        let origin_x = f32::from(self.bounds.origin.x);
        let origin_y = f32::from(self.bounds.origin.y);
        let view_w = f32::from(self.bounds.size.width);
        let view_h = f32::from(self.bounds.size.height);
        let right_x = origin_x + view_w;
        let layout = self.layout;

        let cap_x = right_x - layout.capsule_inset_px - layout.capsule_width_px;
        let cap_y = origin_y + layout.capsule_inset_px;
        let cap_h = (view_h - 2.0 * layout.capsule_inset_px).max(1.0);
        let cap_radius = if self.overlay {
            layout.capsule_width_px * 0.5
        } else {
            0.0
        };
        let cap_bounds = bounds_from_xywh(cap_x, cap_y, layout.capsule_width_px, cap_h);
        let mut track_quad =
            fill(cap_bounds, visuals.track_color).corner_radii(Corners::all(px(cap_radius)));
        if visuals.track_has_border {
            track_quad = track_quad
                .border_widths(gpui::Edges::all(px(1.0)))
                .border_color(visuals.track_border_color);
        }
        window.paint_quad(track_quad);

        if layout.button_height_px <= 0.0 {
            return;
        }
        let btn_h = (layout.button_height_px - layout.capsule_inset_px).max(1.0);
        let arrows = [
            (
                cap_y,
                true,
                IconGlyph::ScrollbarCaretUp,
                visuals.up_arrow_size_px,
                visuals.up_arrow_color,
            ),
            (
                origin_y + view_h - layout.button_height_px,
                false,
                IconGlyph::ScrollbarCaretDown,
                visuals.down_arrow_size_px,
                visuals.down_arrow_color,
            ),
        ];
        for (btn_y, is_up, glyph, icon_side, fg_color) in arrows {
            let icon_x = cap_x + (layout.capsule_width_px - icon_side) * 0.5;
            let nudge_y =
                (if is_up { -0.5 } else { 0.5 }) * (icon_side / FLUENT_SCROLLBAR_ARROW_SIZE_PX);
            let icon_y = btn_y + (btn_h - icon_side) * 0.5 + nudge_y;
            let _ = window.paint_svg(
                bounds_from_xywh(icon_x, icon_y, icon_side, icon_side),
                SharedString::from(glyph.cache_key()),
                Some(glyph.svg_bytes()),
                TransformationMatrix::unit(),
                fg_color,
                cx,
            );
        }
    }

    fn paint_visuals(
        &self,
        layout_state: &ScrollbarLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let vis = if self.overlay {
            layout_state.visibility
        } else {
            1.0
        };
        if vis <= 0.004 {
            return;
        }
        let expand = if self.overlay {
            layout_state.expand
        } else {
            1.0
        };
        let visuals = resolve_fluent_scrollbar_visuals(
            self.palette,
            self.overlay,
            FluentScrollbarMotion {
                visibility: vis,
                expand,
                thumb_hover: layout_state.thumb_hover,
                thumb_press: layout_state.thumb_press,
                up_hover: layout_state.up_hover,
                up_press: layout_state.up_press,
                down_hover: layout_state.down_hover,
                down_press: layout_state.down_press,
            },
        );
        if vis * expand > 0.004 {
            self.paint_track_capsule(&visuals, window, cx);
        }

        let right_x = f32::from(self.bounds.origin.x) + f32::from(self.bounds.size.width);
        let origin_y = f32::from(self.bounds.origin.y);
        let layout = self.layout;
        let thumb_x = right_x - layout.thumb_right_offset_px - layout.thumb_width_px;
        let thumb_y = origin_y + layout.thumb_top_px;
        let thumb_bounds = bounds_from_xywh(
            thumb_x,
            thumb_y,
            layout.thumb_width_px,
            layout.thumb_height_px,
        );
        window.paint_quad(
            fill(thumb_bounds, visuals.thumb_color)
                .corner_radii(Corners::all(px(layout.thumb_width_px * 0.5))),
        );
    }

    fn register_wheel_listener(
        &self,
        viewport_hitbox: Hitbox,
        layout_state: &ScrollbarLayoutState,
        window: &mut Window,
    ) {
        // Smooth mouse-wheel & precision trackpad listener. Running in `Capture` phase intercepts
        // wheel notches before GPUI's instantaneous `Bubble`-phase `div` jump AND lets nested
        // scrollable lists (painted inside an outer scrollable page before the outer scrollbar)
        // capture wheel input first while `.occlude()` overlays still block hitboxes below.
        let flags_scroll = layout_state.flags.clone();
        let handle_scroll = self.scroll_handle.clone();
        let smooth_scroll = layout_state.smooth_scroll.clone();
        let max_scroll_px = self.max_scroll_px;
        let reduce_motion = self.reduce_motion;
        let current_view = self.current_view;

        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && viewport_hitbox.should_handle_scroll(window) {
                let actual_top = (-f32::from(handle_scroll.offset().y)).clamp(0.0, max_scroll_px);
                match event.delta {
                    ScrollDelta::Lines(lines) if lines.y.abs() > f32::EPSILON => {
                        cx.stop_propagation();
                        let target = smooth_scroll.borrow_mut().apply_wheel_lines(
                            lines.y,
                            actual_top,
                            max_scroll_px,
                            reduce_motion,
                        );
                        if reduce_motion {
                            handle_scroll.set_offset(point(px(0.0), px(-target)));
                        }
                        let mut cur = flags_scroll.get();
                        cur.reveal_requested = true;
                        flags_scroll.set(cur);
                        cx.notify(current_view);
                    }
                    ScrollDelta::Pixels(px_delta) if f32::from(px_delta.y).abs() > f32::EPSILON => {
                        cx.stop_propagation();
                        let next = smooth_scroll.borrow_mut().apply_precise_pixels(
                            f32::from(px_delta.y),
                            actual_top,
                            max_scroll_px,
                        );
                        handle_scroll.set_offset(point(px(0.0), px(-next)));
                        let mut cur = flags_scroll.get();
                        cur.reveal_requested = true;
                        flags_scroll.set(cur);
                        cx.notify(current_view);
                    }
                    _ => {}
                }
            }
        });
    }

    fn register_move_listener(
        &self,
        viewport_hitbox: Hitbox,
        strip_hitbox: Hitbox,
        layout_state: &ScrollbarLayoutState,
        window: &mut Window,
    ) {
        let flags_move = layout_state.flags.clone();
        let handle_move = self.scroll_handle.clone();
        let smooth_move = layout_state.smooth_scroll.clone();
        let origin_y = f32::from(self.bounds.origin.y);
        let view_h = f32::from(self.bounds.size.height);
        let max_scroll_px = self.max_scroll_px;
        let layout = self.layout;
        let current_view = self.current_view;

        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let vp_hovered = viewport_hitbox.is_hovered(window);
            let strip_hovered = strip_hitbox.is_hovered(window);
            let local_y = (f32::from(event.position.y) - origin_y).clamp(0.0, view_h);
            let hovered_part = strip_hovered.then(|| hit_test_fluent_scrollbar(local_y, &layout));

            let mut cur = flags_move.get();
            let mut changed = false;
            if cur.viewport_hovered != vp_hovered {
                if vp_hovered && !cur.viewport_hovered {
                    cur.reveal_requested = true;
                }
                cur.viewport_hovered = vp_hovered;
                changed = true;
            }
            if cur.strip_hovered != strip_hovered || cur.hovered_part != hovered_part {
                cur.strip_hovered = strip_hovered;
                cur.hovered_part = hovered_part;
                changed = true;
            }
            cur.cursor_local_y = local_y;

            if let Some((grab_y, start_scroll)) = cur.drag_anchor
                && layout.travel_px > 0.0
            {
                let delta_y = f32::from(event.position.y) - grab_y;
                let next_scroll = (start_scroll + (delta_y / layout.travel_px) * max_scroll_px)
                    .clamp(0.0, max_scroll_px);
                smooth_move.borrow_mut().sync_direct(next_scroll);
                handle_move.set_offset(point(px(0.0), px(-next_scroll)));
                changed = true;
            }
            flags_move.set(cur);
            if changed {
                cx.notify(current_view);
            }
        });
    }

    fn register_mouse_down_listener(
        &self,
        strip_hitbox: Hitbox,
        layout_state: &ScrollbarLayoutState,
        window: &mut Window,
    ) {
        let flags_down = layout_state.flags.clone();
        let handle_down = self.scroll_handle.clone();
        let smooth_down = layout_state.smooth_scroll.clone();
        let repeat_slot_down = layout_state.repeat_timer_task.clone();
        let origin_y = f32::from(self.bounds.origin.y);
        let view_h = f32::from(self.bounds.size.height);
        let max_scroll_px = self.max_scroll_px;
        let layout = self.layout;
        let overlay_mode = self.overlay;
        let reduce_motion = self.reduce_motion;
        let current_view = self.current_view;

        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || event.button != MouseButton::Left
                || !strip_hitbox.is_hovered(window)
            {
                return;
            }
            cx.stop_propagation();
            let mouse_y = f32::from(event.position.y);
            let local_y = (mouse_y - origin_y).clamp(0.0, view_h);
            let part = hit_test_fluent_scrollbar(local_y, &layout);
            let actual_top = (-f32::from(handle_down.offset().y)).clamp(0.0, max_scroll_px);

            let mut cur = flags_down.get();
            cur.strip_hovered = true;
            cur.hovered_part = Some(part);
            cur.pressed_part = Some(part);
            cur.cursor_local_y = local_y;
            *repeat_slot_down.borrow_mut() = None;

            if part == ScrollbarPart::Thumb {
                smooth_down.borrow_mut().sync_direct(actual_top);
                cur.drag_anchor = Some((mouse_y, actual_top));
                flags_down.set(cur);
            } else {
                cur.drag_anchor = None;
                flags_down.set(cur);
                let base_top = {
                    let s = smooth_down.borrow();
                    if s.active {
                        s.target_top_px
                    } else {
                        actual_top
                    }
                };
                let shift_jump = event.modifiers.shift;
                if let Some(target) = step_scroll_for_scrollbar_part(
                    part,
                    base_top,
                    max_scroll_px,
                    view_h,
                    Some(local_y),
                    &layout,
                    shift_jump,
                ) {
                    let snap = reduce_motion || shift_jump;
                    let out = smooth_down.borrow_mut().animate_to_target(
                        target,
                        actual_top,
                        max_scroll_px,
                        snap,
                    );
                    if snap {
                        handle_down.set_offset(point(px(0.0), px(-out)));
                    }
                }
                if !shift_jump {
                    let task = spawn_scrollbar_hold_repeat(
                        ScrollbarHoldRepeatParams {
                            part,
                            view_h,
                            overlay_mode,
                            reduce_motion,
                            current_view,
                            flags: flags_down.clone(),
                            handle: handle_down.clone(),
                            smooth: smooth_down.clone(),
                        },
                        cx,
                    );
                    *repeat_slot_down.borrow_mut() = Some(task);
                }
            }
            cx.notify(current_view);
        });
    }

    fn register_mouse_up_listener(
        &self,
        strip_hitbox: Hitbox,
        layout_state: &ScrollbarLayoutState,
        window: &mut Window,
    ) {
        let flags_up = layout_state.flags.clone();
        let repeat_slot_up = layout_state.repeat_timer_task.clone();
        let origin_y = f32::from(self.bounds.origin.y);
        let view_h = f32::from(self.bounds.size.height);
        let layout = self.layout;
        let current_view = self.current_view;

        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                *repeat_slot_up.borrow_mut() = None;
                let strip_hovered = strip_hitbox.is_hovered(window);
                let local_y = (f32::from(event.position.y) - origin_y).clamp(0.0, view_h);
                let hovered_part =
                    strip_hovered.then(|| hit_test_fluent_scrollbar(local_y, &layout));
                let mut cur = flags_up.get();
                if cur.drag_anchor.is_some()
                    || cur.pressed_part.is_some()
                    || cur.strip_hovered != strip_hovered
                    || cur.hovered_part != hovered_part
                {
                    cur.drag_anchor = None;
                    cur.pressed_part = None;
                    cur.strip_hovered = strip_hovered;
                    cur.hovered_part = hovered_part;
                    flags_up.set(cur);
                    cx.notify(current_view);
                }
            }
        });
    }
}

struct ScrollbarHoldRepeatParams {
    part: ScrollbarPart,
    view_h: f32,
    overlay_mode: bool,
    reduce_motion: bool,
    current_view: gpui::EntityId,
    flags: Rc<Cell<ScrollbarInteractionFlags>>,
    handle: ScrollHandle,
    smooth: SmoothScrollHandle,
}

fn spawn_scrollbar_hold_repeat(params: ScrollbarHoldRepeatParams, cx: &mut App) -> Task<()> {
    let exec = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        exec.timer(FLUENT_SCROLLBAR_HOLD_INITIAL_DELAY).await;
        loop {
            let should_continue = cx.update(|app| {
                let f = params.flags.get();
                if f.pressed_part != Some(params.part) {
                    return false;
                }
                let is_arrow = matches!(
                    params.part,
                    ScrollbarPart::UpButton | ScrollbarPart::DownButton
                );
                if is_arrow && f.hovered_part != Some(params.part) {
                    return true;
                }
                let max_s = f32::from(params.handle.max_offset().y).max(0.0);
                let cur_offset_y = f32::from(params.handle.offset().y);
                let cur_actual = (-cur_offset_y).clamp(0.0, max_s);
                let base = {
                    let s = params.smooth.borrow();
                    if s.active {
                        s.target_top_px
                    } else {
                        cur_actual
                    }
                };
                if let Some(live_layout) = compute_fluent_scrollbar_layout(
                    params.view_h,
                    max_s,
                    -base,
                    params.overlay_mode,
                    1.0,
                    false,
                ) && let Some(next_target) = step_scroll_for_scrollbar_part(
                    params.part,
                    base,
                    max_s,
                    params.view_h,
                    Some(f.cursor_local_y),
                    &live_layout,
                    false,
                ) {
                    let out = params.smooth.borrow_mut().animate_to_target(
                        next_target,
                        cur_actual,
                        max_s,
                        params.reduce_motion,
                    );
                    if params.reduce_motion {
                        params.handle.set_offset(point(px(0.0), px(-out)));
                    }
                    app.notify(params.current_view);
                }
                true
            });
            if !should_continue {
                break;
            }
            exec.timer(FLUENT_SCROLLBAR_HOLD_REPEAT_INTERVAL).await;
        }
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HorizontalWheelGesture {
    Lines(f32),
    Pixels(f32),
}

#[must_use]
pub fn resolve_horizontal_wheel_gesture(delta: ScrollDelta) -> Option<HorizontalWheelGesture> {
    match delta {
        ScrollDelta::Lines(lines) => {
            let dominant = if lines.x.abs() >= lines.y.abs() {
                lines.x
            } else {
                lines.y
            };
            (dominant.abs() > f32::EPSILON).then_some(HorizontalWheelGesture::Lines(dominant))
        }
        ScrollDelta::Pixels(px_delta) => {
            let dx = f32::from(px_delta.x);
            let dy = f32::from(px_delta.y);
            let dominant = if dx.abs() >= dy.abs() { dx } else { dy };
            (dominant.abs() > f32::EPSILON).then_some(HorizontalWheelGesture::Pixels(dominant))
        }
    }
}

pub(super) fn resolve_tab_strip_overlay_scroll_bounds(
    scrollable: bool,
    live_max_px: f32,
    target_max_px: f32,
    handle_max_px: f32,
) -> Option<(f32, f32)> {
    if !scrollable {
        return None;
    }
    let apply_max = live_max_px.max(handle_max_px.max(0.0)).max(0.0);
    let target_max = target_max_px.max(apply_max);
    (target_max > 0.5).then_some((apply_max, target_max))
}

struct TabStripOverlayElementState {
    was_animating: bool,
    updated_at: Instant,
}

pub struct TabStripScrollOverlay {
    id: ElementId,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    scrollable: bool,
    wheel_enabled: bool,
    target_max_scroll_px: f32,
    live_max_scroll_px: f32,
    fade_color: Hsla,
}

impl TabStripScrollOverlay {
    pub fn new(
        id: impl Into<ElementId>,
        scroll_handle: ScrollHandle,
        smooth_scroll: SmoothScrollHandle,
    ) -> Self {
        Self {
            id: id.into(),
            scroll_handle,
            smooth_scroll,
            scrollable: true,
            wheel_enabled: true,
            target_max_scroll_px: 0.0,
            live_max_scroll_px: 0.0,
            fade_color: Hsla::transparent_black(),
        }
    }

    #[must_use]
    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }

    #[must_use]
    pub fn wheel_enabled(mut self, enabled: bool) -> Self {
        self.wheel_enabled = enabled;
        self
    }

    #[must_use]
    pub fn max_scroll(mut self, live_max_px: f32, settled_max_px: f32) -> Self {
        self.live_max_scroll_px = live_max_px.max(0.0);
        self.target_max_scroll_px = settled_max_px.max(self.live_max_scroll_px);
        self
    }

    #[must_use]
    pub fn fade_color(mut self, color: Hsla) -> Self {
        self.fade_color = color;
        self
    }
}

impl Element for TabStripScrollOverlay {
    type RequestLayoutState = ();
    type PrepaintState = (Option<Hitbox>, f32, f32);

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
        let scroll_handle = self.scroll_handle.clone();
        let smooth_scroll = self.smooth_scroll.clone();
        let scroll_bounds = resolve_tab_strip_overlay_scroll_bounds(
            self.scrollable,
            self.live_max_scroll_px,
            self.target_max_scroll_px,
            f32::from(scroll_handle.max_offset().x),
        );

        window.with_element_state(
            global_id.expect("TabStripScrollOverlay has ElementId"),
            |state, window| {
                let now = Instant::now();
                let mut state = state.unwrap_or(TabStripOverlayElementState {
                    was_animating: false,
                    updated_at: now,
                });
                let dt = if state.was_animating {
                    now.saturating_duration_since(state.updated_at)
                        .as_secs_f32()
                        .min(0.05)
                } else {
                    1.0 / 120.0
                };
                state.updated_at = now;

                let mut smooth_active = false;
                if let Some((apply_max, target_max)) = scroll_bounds {
                    let mut smooth = smooth_scroll.borrow_mut();
                    if smooth.active {
                        let (next_left, still_active) = smooth.step(dt, target_max, reduce_motion);
                        scroll_handle
                            .set_offset(point(px(-next_left.clamp(0.0, apply_max)), px(0.0)));
                        smooth_active = still_active;
                    }
                } else {
                    let mut smooth = smooth_scroll.borrow_mut();
                    if smooth.active {
                        smooth.sync_direct(0.0);
                    }
                }
                state.was_animating = smooth_active;
                if smooth_active {
                    window.request_animation_frame();
                }

                let style = Style {
                    position: gpui::Position::Absolute,
                    inset: gpui::Edges::all(px(0.0).into()),
                    ..Default::default()
                };
                let layout_id = window.request_layout(style, [], cx);
                ((layout_id, ()), state)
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
        let Some((apply_max, target_max)) = resolve_tab_strip_overlay_scroll_bounds(
            self.scrollable,
            self.live_max_scroll_px,
            self.target_max_scroll_px,
            f32::from(self.scroll_handle.max_offset().x),
        ) else {
            if f32::from(self.scroll_handle.offset().x).abs() > 0.05 {
                self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
            }
            return (None, 0.0, 0.0);
        };
        let raw_offset_x = f32::from(self.scroll_handle.offset().x);
        let clamped_left = (-raw_offset_x).clamp(0.0, apply_max);
        if (clamped_left + raw_offset_x).abs() > 0.25 {
            self.scroll_handle
                .set_offset(point(px(-clamped_left), px(0.0)));
            if !self.smooth_scroll.borrow().active {
                self.smooth_scroll.borrow_mut().sync_direct(clamped_left);
            }
        }
        let hitbox = Some(window.insert_hitbox(bounds, HitboxBehavior::Normal));
        (hitbox, clamped_left, target_max)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout_state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Some(hitbox), cur_left, max_scroll_px) = prepaint.clone() else {
            return;
        };

        let origin_x = f32::from(bounds.origin.x);
        let origin_y = f32::from(bounds.origin.y);
        let view_w = f32::from(bounds.size.width);
        let view_h = f32::from(bounds.size.height);
        let fade_w = TAB_STRIP_EDGE_FADE_WIDTH_PX.min(view_w * 0.25);

        if self.fade_color.a > 0.01 && fade_w >= 2.0 {
            let left_alpha = (cur_left / 18.0).clamp(0.0, 1.0);
            if left_alpha > 0.01 {
                let solid = self.fade_color.opacity(self.fade_color.a * left_alpha);
                let clear = self.fade_color.opacity(0.0);
                window.paint_quad(fill(
                    bounds_from_xywh(origin_x, origin_y, fade_w, view_h),
                    linear_gradient(
                        90.0,
                        linear_color_stop(solid, 0.0),
                        linear_color_stop(clear, 1.0),
                    ),
                ));
            }

            let right_rem = (max_scroll_px - cur_left).max(0.0);
            let right_alpha = (right_rem / 18.0).clamp(0.0, 1.0);
            if right_alpha > 0.01 {
                let solid = self.fade_color.opacity(self.fade_color.a * right_alpha);
                let clear = self.fade_color.opacity(0.0);
                window.paint_quad(fill(
                    bounds_from_xywh(origin_x + view_w - fade_w, origin_y, fade_w, view_h),
                    linear_gradient(
                        270.0,
                        linear_color_stop(solid, 0.0),
                        linear_color_stop(clear, 1.0),
                    ),
                ));
            }
        }

        if !self.wheel_enabled {
            return;
        }
        let current_view = window.current_view();
        let reduce_motion = cx.reduce_motion();
        let handle_scroll = self.scroll_handle.clone();
        let smooth_scroll = self.smooth_scroll.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                let Some(gesture) = resolve_horizontal_wheel_gesture(event.delta) else {
                    return;
                };
                cx.stop_propagation();
                let actual_left = (-f32::from(handle_scroll.offset().x)).clamp(0.0, max_scroll_px);
                match gesture {
                    HorizontalWheelGesture::Lines(lines) => {
                        let target = smooth_scroll.borrow_mut().apply_wheel_lines(
                            lines,
                            actual_left,
                            max_scroll_px,
                            reduce_motion,
                        );
                        if reduce_motion {
                            handle_scroll.set_offset(point(px(-target), px(0.0)));
                        }
                    }
                    HorizontalWheelGesture::Pixels(pixels) => {
                        let next = smooth_scroll.borrow_mut().apply_precise_pixels(
                            pixels,
                            actual_left,
                            max_scroll_px,
                        );
                        handle_scroll.set_offset(point(px(-next), px(0.0)));
                    }
                }
                cx.notify(current_view);
            }
        });
    }
}

pub(super) fn bounds_from_xywh(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    bounds(point(px(x), px(y)), size(px(w), px(h)))
}

#[derive(IntoElement)]
#[must_use]
pub struct VerticalScrollbar {
    id: ElementId,
    scroll_handle: ScrollHandle,
    smooth_scroll: Option<SmoothScrollHandle>,
    palette: UiPalette,
    overlay: bool,
}

impl VerticalScrollbar {
    pub fn new(id: impl Into<ElementId>, scroll_handle: ScrollHandle) -> Self {
        Self {
            id: id.into(),
            scroll_handle,
            smooth_scroll: None,
            palette: UiPalette::default(),
            overlay: system_prefers_overlay_scrollbars(),
        }
    }

    pub fn smooth_scroll(mut self, smooth_scroll: SmoothScrollHandle) -> Self {
        self.smooth_scroll = Some(smooth_scroll);
        self
    }

    pub fn overlay(mut self, overlay: bool) -> Self {
        self.overlay = overlay;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for VerticalScrollbar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div().absolute().inset_0().child(VerticalScrollbarTrack {
            id: self.id,
            scroll_handle: self.scroll_handle,
            smooth_scroll: self.smooth_scroll,
            palette: self.palette,
            overlay: self.overlay,
        })
    }
}
