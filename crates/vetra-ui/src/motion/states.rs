use gpui::{SpringConfig, SpringState};
use std::time::Instant;
use vetra_core::TabId;

use super::curves::{
    FULLSCREEN_TOAST_ENTER, FULLSCREEN_TOAST_HOLD, FULLSCREEN_TOAST_HOVER_DISMISS_DELAY,
    MODAL_SLIDE_OFFSET_PX, SPRING_SETTLE_EPSILON, TAB_CLOSE_DURATION, TAB_UNLOADED_FAVICON_OPACITY,
    effects_fast_spring, effects_standard_spring, m3_emphasized_accelerate, spatial_fast_spring,
    spring_for_duration_ms,
};

/// Spring-driven opacity tracker for a tab's cached site favicon:
/// - Restored/pre-cached tabs start settled (`0.55` when unloaded, `1.0` when live) with zero boot flash.
/// - Freshly downloaded favicons fade in smoothly from `0.0 -> target`.
/// - Unloading or activating a tab smoothly springs opacity between `1.0` and `0.55` with zero idle frames.
#[derive(Clone, Copy, Debug)]
pub struct TabFaviconOpacityState {
    target: f32,
    spring: SpringState,
    settled: bool,
    updated_at: Instant,
}

impl TabFaviconOpacityState {
    fn opacity_for(is_unloaded: bool) -> f32 {
        if is_unloaded {
            TAB_UNLOADED_FAVICON_OPACITY
        } else {
            1.0
        }
    }

    #[must_use]
    pub fn new_settled(is_unloaded: bool, now: Instant) -> Self {
        let target = Self::opacity_for(is_unloaded);
        Self {
            target,
            spring: SpringState {
                position: target,
                velocity: 0.0,
            },
            settled: true,
            updated_at: now,
        }
    }

    #[must_use]
    pub fn new_entering(is_unloaded: bool, now: Instant, reduce_motion: bool) -> Self {
        let target = Self::opacity_for(is_unloaded);
        let initial = if reduce_motion { target } else { 0.0 };
        Self {
            target,
            spring: SpringState {
                position: initial,
                velocity: 0.0,
            },
            settled: reduce_motion,
            updated_at: now,
        }
    }

    #[must_use]
    pub fn current_opacity(&self) -> f32 {
        self.spring.position.clamp(0.0, 1.0)
    }

    pub fn step(
        &mut self,
        is_unloaded: bool,
        spring_cfg: Option<SpringConfig>,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, bool) {
        let target = Self::opacity_for(is_unloaded);
        let dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .min(0.1);
        self.updated_at = now;

        if (self.target - target).abs() > 1e-5 {
            self.target = target;
            if !reduce_motion && spring_cfg.is_some() {
                self.settled = false;
            }
        }

        if reduce_motion || spring_cfg.is_none() {
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            return (target, true);
        }

        let cfg = spring_cfg.unwrap_or_else(effects_standard_spring);
        if dt > 0.0 && !self.settled {
            self.spring = cfg.step(self.spring, target, dt);
            if cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.settled = true;
            }
        }
        (self.spring.position.clamp(0.0, 1.0), self.settled)
    }
}

/// Target visual state for the address-bar URL reveal & color transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressUrlRevealTarget {
    /// Unfocused: hidden parts collapsed, dimmed parts muted.
    Unfocused,
    /// Focused while holding press/drag on an unfocused bar: hidden parts stay collapsed,
    /// dimmed parts brighten to primary color.
    BrightenedOnly,
    /// Focused and revealed: hidden parts expanded, all parts primary color.
    Revealed,
}

impl AddressUrlRevealTarget {
    fn channel_targets(self) -> (f32, f32) {
        match self {
            Self::Unfocused => (0.0, 0.0),
            Self::BrightenedOnly => (0.0, 1.0),
            Self::Revealed => (1.0, 1.0),
        }
    }
}

/// Sampled frame for the address-bar URL reveal & color transition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AddressUrlRevealFrame {
    /// `0.0` = hidden URL parts collapsed, `1.0` = hidden URL parts fully revealed.
    pub reveal_t: f32,
    /// `0.0` = dimmed URL parts muted, `1.0` = all visible URL parts bright primary color.
    pub color_t: f32,
    /// `true` once both springs have settled.
    pub settled: bool,
}

/// Critically damped springs driving the address-bar URL reveal (hidden parts) and
/// muted-to-primary color transition independently so pressing/dragging on an unfocused
/// address bar can brighten dimmed parts immediately while keeping hidden parts collapsed
/// until release.
#[derive(Clone, Debug)]
pub struct AddressUrlRevealState {
    initialized: bool,
    last_text: String,
    reveal_target: f32,
    reveal_spring: SpringState,
    color_target: f32,
    color_spring: SpringState,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl AddressUrlRevealState {
    #[must_use]
    pub fn new(now: Instant) -> Self {
        Self {
            initialized: false,
            last_text: String::new(),
            reveal_target: 0.0,
            reveal_spring: SpringState {
                position: 0.0,
                velocity: 0.0,
            },
            color_target: 0.0,
            color_spring: SpringState {
                position: 0.0,
                velocity: 0.0,
            },
            settled: true,
            was_animating: false,
            updated_at: now,
        }
    }

    pub fn snap(&mut self, text: &str, focused: bool, now: Instant) {
        let target = if focused {
            AddressUrlRevealTarget::Revealed
        } else {
            AddressUrlRevealTarget::Unfocused
        };
        self.snap_target(text, target, now);
    }

    fn snap_target(&mut self, text: &str, target: AddressUrlRevealTarget, now: Instant) {
        let (reveal_target, color_target) = target.channel_targets();
        self.initialized = true;
        self.last_text.clear();
        self.last_text.push_str(text);
        self.reveal_target = reveal_target;
        self.reveal_spring = SpringState {
            position: reveal_target,
            velocity: 0.0,
        };
        self.color_target = color_target;
        self.color_spring = SpringState {
            position: color_target,
            velocity: 0.0,
        };
        self.settled = true;
        self.was_animating = false;
        self.updated_at = now;
    }

    pub fn step(
        &mut self,
        text: &str,
        target: AddressUrlRevealTarget,
        has_url_formatting: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> AddressUrlRevealFrame {
        let (reveal_target, color_target) = target.channel_targets();
        if !self.initialized || self.last_text != text || reduce_motion || !has_url_formatting {
            self.snap_target(text, target, now);
            return AddressUrlRevealFrame {
                reveal_t: reveal_target,
                color_t: color_target,
                settled: true,
            };
        }

        if (self.reveal_target - reveal_target).abs() > 1e-5
            || (self.color_target - color_target).abs() > 1e-5
        {
            self.reveal_target = reveal_target;
            self.color_target = color_target;
            self.settled = false;
        }

        if self.settled {
            self.updated_at = now;
            self.was_animating = false;
            return AddressUrlRevealFrame {
                reveal_t: self.reveal_target,
                color_t: self.color_target,
                settled: true,
            };
        }

        let raw_dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .max(0.0);
        let dt = if self.was_animating {
            raw_dt.min(1.0 / 30.0)
        } else {
            raw_dt.min(1.0 / 120.0)
        };
        self.updated_at = now;
        if dt > 0.0 {
            self.was_animating = true;
            let cfg = effects_fast_spring();
            self.reveal_spring = cfg.step(self.reveal_spring, self.reveal_target, dt);
            self.color_spring = cfg.step(self.color_spring, self.color_target, dt);
            let reveal_done = cfg.is_settled(
                self.reveal_spring,
                self.reveal_target,
                SPRING_SETTLE_EPSILON,
            );
            let color_done =
                cfg.is_settled(self.color_spring, self.color_target, SPRING_SETTLE_EPSILON);
            if reveal_done {
                self.reveal_spring = SpringState {
                    position: self.reveal_target,
                    velocity: 0.0,
                };
            }
            if color_done {
                self.color_spring = SpringState {
                    position: self.color_target,
                    velocity: 0.0,
                };
            }
            if reveal_done && color_done {
                self.settled = true;
                self.was_animating = false;
            }
        }
        AddressUrlRevealFrame {
            reveal_t: self.reveal_spring.position.clamp(0.0, 1.0),
            color_t: self.color_spring.position.clamp(0.0, 1.0),
            settled: self.settled,
        }
    }
}

/// Sampled frame channels for an animated modal dialog card and its backdrop dimming scrim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalMotionFrame {
    /// Normalized visibility (`0.0..=1.0`) driving card opacity and backdrop scrim alpha factor.
    pub phase: f32,
    /// Downward vertical slide offset in logical pixels (`MODAL_SLIDE_OFFSET_PX -> 0.0` on enter).
    pub y_offset_px: f32,
    /// `true` while `window.request_animation_frame()` must continue ticking.
    pub animating: bool,
    /// `true` once a closing modal has settled at `0.0` and its window/scrim can be destroyed.
    pub should_close: bool,
}

/// Asymmetric critically damped spring controller for modal dialogs and their backdrop scrims,
/// supporting zero-flash entrance, zero idle frames while open, first-frame `dt` capping after
/// long user reading pauses, smooth mid-flight reversal, and `reduce_motion`.
#[derive(Clone, Debug)]
pub struct ModalMotionState {
    target_open: bool,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl ModalMotionState {
    #[must_use]
    pub fn new(now: Instant, reduce_motion: bool) -> Self {
        let initial = if reduce_motion { 1.0 } else { 0.0 };
        Self {
            target_open: true,
            spring: SpringState {
                position: initial,
                velocity: 0.0,
            },
            settled: reduce_motion,
            was_animating: false,
            updated_at: now,
        }
    }

    #[must_use]
    pub fn is_closing(&self) -> bool {
        !self.target_open
    }

    #[must_use]
    pub fn current_phase(&self) -> f32 {
        self.spring.position.clamp(0.0, 1.0)
    }

    pub fn reopen(&mut self, now: Instant, reduce_motion: bool) {
        if reduce_motion {
            self.target_open = true;
            self.spring = SpringState {
                position: 1.0,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return;
        }
        if self.target_open {
            return;
        }
        if !self.settled {
            let _ = self.step(now, false);
        }
        let was_midflight = !self.settled && self.was_animating;
        self.target_open = true;
        self.updated_at = now;
        if (1.0 - self.spring.position) <= SPRING_SETTLE_EPSILON {
            self.spring = SpringState {
                position: 1.0,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
        } else {
            self.settled = false;
            self.was_animating = was_midflight;
        }
    }

    /// Re-anchors the entrance timestamp and resets any hidden pre-show spring steps right when
    /// the `WindowKind::PopUp` is revealed on screen so swapchain/window setup time neither eats
    /// initial entrance frames nor starts mid-curve.
    pub fn restart_entrance(&mut self, now: Instant, reduce_motion: bool) {
        if !self.target_open {
            return;
        }
        let initial = if reduce_motion { 1.0 } else { 0.0 };
        self.spring = SpringState {
            position: initial,
            velocity: 0.0,
        };
        self.settled = reduce_motion;
        self.was_animating = false;
        self.updated_at = now;
    }

    /// Transitions the modal toward its closed state (`0.0`). Returns `true` on the first close
    /// transition and `false` if already closing.
    pub fn begin_close(&mut self, now: Instant, reduce_motion: bool) -> bool {
        if !self.target_open {
            return false;
        }
        if !reduce_motion && !self.settled {
            let _ = self.step(now, false);
        }
        let was_midflight = !self.settled && self.was_animating;
        self.target_open = false;
        self.updated_at = now;
        if reduce_motion || self.spring.position <= SPRING_SETTLE_EPSILON {
            self.spring = SpringState {
                position: 0.0,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
        } else {
            self.settled = false;
            self.was_animating = was_midflight;
        }
        true
    }

    pub fn step(&mut self, now: Instant, reduce_motion: bool) -> ModalMotionFrame {
        let target = if self.target_open { 1.0 } else { 0.0 };
        if reduce_motion {
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return ModalMotionFrame {
                phase: target,
                y_offset_px: (1.0 - target) * MODAL_SLIDE_OFFSET_PX,
                animating: false,
                should_close: !self.target_open,
            };
        }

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

        if dt > 0.0 && !self.settled {
            let cfg = if self.target_open {
                super::curves::modal_enter_spring()
            } else {
                super::curves::modal_exit_spring()
            };
            self.spring = cfg.step(self.spring, target, dt);
            if cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.settled = true;
            }
        }
        self.was_animating = !self.settled && dt > 0.0;

        let phase = self.spring.position.clamp(0.0, 1.0);
        ModalMotionFrame {
            phase,
            y_offset_px: (1.0 - phase) * MODAL_SLIDE_OFFSET_PX,
            animating: !self.settled,
            should_close: !self.target_open && self.settled,
        }
    }
}

/// Spring-driven slide & hold controller for the fullscreen exit banner, supporting automatic
/// enter hold, top-center cursor pinning, mid-flight reversal, and `reduce_motion`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent toast visibility, pinning, dismissal, and spring-settle flags"
)]
#[derive(Clone, Debug)]
pub struct FullscreenToastMotion {
    target_visible: bool,
    dismissed: bool,
    pinned_by_cursor: bool,
    auto_hide_at: Option<Instant>,
    spring: SpringState,
    settled: bool,
    last_step: Instant,
}

impl FullscreenToastMotion {
    #[must_use]
    pub fn new(opened_by_cursor: bool, now: Instant, reduce_motion: bool) -> Self {
        let auto_hide_at = if opened_by_cursor {
            None
        } else {
            Some(now + FULLSCREEN_TOAST_ENTER + FULLSCREEN_TOAST_HOLD)
        };
        Self {
            target_visible: true,
            dismissed: false,
            pinned_by_cursor: opened_by_cursor,
            auto_hide_at,
            spring: SpringState {
                position: if reduce_motion { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            settled: reduce_motion,
            last_step: now,
        }
    }

    #[must_use]
    pub fn auto_hide_deadline(&self) -> Option<Instant> {
        if self.pinned_by_cursor || !self.target_visible {
            None
        } else {
            self.auto_hide_at
        }
    }

    fn set_target(&mut self, visible: bool, now: Instant, reduce_motion: bool) {
        if self.target_visible == visible {
            return;
        }
        let _ = self.step_spring_only(now, reduce_motion);
        self.target_visible = visible;
        self.last_step = now;
        if reduce_motion {
            self.spring = SpringState {
                position: if visible { 1.0 } else { 0.0 },
                velocity: 0.0,
            };
            self.settled = true;
        } else {
            self.settled = false;
        }
    }

    /// Explicitly dismisses the banner (e.g. via the `×` close button), smoothly sliding it up
    /// even while the cursor remains over the banner.
    pub fn dismiss(&mut self, now: Instant, reduce_motion: bool) {
        if self.dismissed {
            return;
        }
        self.dismissed = true;
        self.pinned_by_cursor = false;
        self.auto_hide_at = None;
        self.set_target(false, now, reduce_motion);
    }

    /// Updates cursor keep-zone pinning, returning `true` when visibility target or deadline changed.
    pub fn set_cursor_pinned(&mut self, pinned: bool, now: Instant, reduce_motion: bool) -> bool {
        if self.dismissed {
            return false;
        }
        if pinned {
            let changed =
                !self.pinned_by_cursor || !self.target_visible || self.auto_hide_at.is_some();
            self.pinned_by_cursor = true;
            self.auto_hide_at = None;
            self.set_target(true, now, reduce_motion);
            changed
        } else if self.pinned_by_cursor {
            self.pinned_by_cursor = false;
            let hover_deadline = now + FULLSCREEN_TOAST_HOVER_DISMISS_DELAY;
            self.auto_hide_at = Some(
                self.auto_hide_at
                    .map_or(hover_deadline, |prev| prev.max(hover_deadline)),
            );
            true
        } else {
            false
        }
    }

    fn step_spring_only(&mut self, now: Instant, reduce_motion: bool) -> (f32, bool) {
        let target = if self.target_visible { 1.0 } else { 0.0 };
        if reduce_motion {
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            self.last_step = now;
            return (target, true);
        }

        let dt = now
            .saturating_duration_since(self.last_step)
            .as_secs_f32()
            .min(1.0);
        self.last_step = now;
        if dt > 0.0 && !self.settled {
            let cfg = spring_for_duration_ms(175, 1.0).unwrap_or_else(effects_standard_spring);
            self.spring = cfg.step(self.spring, target, dt);
            if cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.settled = true;
            }
        }
        (self.spring.position.clamp(0.0, 1.0), self.settled)
    }

    /// Advances toast motion to `now`, returning `(phase, animating, should_close)`.
    pub fn step(&mut self, now: Instant, reduce_motion: bool) -> (f32, bool, bool) {
        if !self.pinned_by_cursor
            && self.target_visible
            && let Some(deadline) = self.auto_hide_at
            && now >= deadline
        {
            self.auto_hide_at = None;
            self.set_target(false, deadline, reduce_motion);
        }

        let (phase, settled) = self.step_spring_only(now, reduce_motion);
        let should_close = !self.target_visible && settled;
        let animating = !settled && !reduce_motion;
        (phase, animating, should_close)
    }
}

/// Motion profile for [`TabBarSlideState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelSlideDynamics {
    /// Crisp spatial spring for compact horizontal top/bottom bars (~36px travel).
    #[default]
    HorizontalBar,
    /// Jerk-limited S-curve (ramped lead target + critically damped follower) with first-frame
    /// `dt` capping for wide floating side-panel overlays (190-370px travel).
    SideOverlay,
}

/// Coordinates smooth GPUI slide/opacity animation of `#tab-bar` with single-shot native CEF
/// child-HWND viewport updates (avoiding 120Hz `SetWindowPos` Chromium reflow thrashing).
#[derive(Clone, Debug)]
pub struct TabBarSlideState {
    target_visible: bool,
    dynamics: PanelSlideDynamics,
    lead_target: f32,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    last_step: Instant,
}

impl TabBarSlideState {
    #[must_use]
    pub fn new(initial_visible: bool, now: Instant) -> Self {
        Self::new_with_dynamics(initial_visible, PanelSlideDynamics::HorizontalBar, now)
    }

    #[must_use]
    pub fn new_with_dynamics(
        initial_visible: bool,
        dynamics: PanelSlideDynamics,
        now: Instant,
    ) -> Self {
        let pos = if initial_visible { 1.0 } else { 0.0 };
        Self {
            target_visible: initial_visible,
            dynamics,
            lead_target: pos,
            spring: SpringState {
                position: pos,
                velocity: 0.0,
            },
            settled: true,
            was_animating: false,
            last_step: now,
        }
    }

    pub fn set_dynamics(&mut self, dynamics: PanelSlideDynamics) {
        if self.dynamics != dynamics {
            self.dynamics = dynamics;
            self.lead_target = self.spring.position.clamp(0.0, 1.0);
        }
    }

    #[must_use]
    pub fn target_visible(&self) -> bool {
        self.target_visible
    }

    #[must_use]
    pub fn phase(&self) -> f32 {
        self.spring.position.clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn set_target(&mut self, visible: bool, now: Instant, reduce_motion: bool) {
        if self.target_visible == visible {
            return;
        }
        let _ = self.step(now, reduce_motion);
        self.target_visible = visible;
        self.last_step = now;
        if reduce_motion {
            let pos = if visible { 1.0 } else { 0.0 };
            self.lead_target = pos;
            self.spring = SpringState {
                position: pos,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
        } else {
            self.settled = false;
        }
    }

    /// Steps the slide spring to `now`, returning `(clamped_phase, settled)`.
    pub fn step(&mut self, now: Instant, reduce_motion: bool) -> (f32, bool) {
        let target = if self.target_visible { 1.0 } else { 0.0 };
        if reduce_motion {
            self.lead_target = target;
            self.spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
            self.last_step = now;
            return (target, true);
        }

        let raw_dt = now
            .saturating_duration_since(self.last_step)
            .as_secs_f32()
            .max(0.0);
        self.last_step = now;
        if self.settled {
            self.was_animating = false;
            return (self.spring.position.clamp(0.0, 1.0), true);
        }

        match self.dynamics {
            PanelSlideDynamics::HorizontalBar => {
                let dt = raw_dt.min(0.1);
                if dt > 0.0 {
                    self.was_animating = true;
                    let cfg = spatial_fast_spring();
                    self.spring = cfg.step(self.spring, target, dt);
                    if cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON) {
                        self.spring = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        self.settled = true;
                        self.was_animating = false;
                    }
                    self.lead_target = self.spring.position.clamp(0.0, 1.0);
                }
            }
            PanelSlideDynamics::SideOverlay => {
                let dt = if self.was_animating {
                    raw_dt.min(1.0 / 30.0)
                } else {
                    raw_dt.min(1.0 / 120.0)
                };
                if dt > 0.0 {
                    self.was_animating = true;
                    let (ramp_s, follow_ms) = if self.target_visible {
                        (0.085_f32, 110_u32)
                    } else {
                        (0.070_f32, 100_u32)
                    };
                    let cfg = spring_for_duration_ms(follow_ms, 1.0)
                        .unwrap_or_else(effects_standard_spring);
                    let substeps = vetra_core::num::f32_to_u32((dt / 0.004).ceil()).clamp(1, 16);
                    let sub_dt = dt / vetra_core::num::u32_to_f32(substeps);
                    let max_lead_delta = sub_dt / ramp_s;
                    for _ in 0..substeps {
                        let diff = target - self.lead_target;
                        if diff.abs() <= max_lead_delta {
                            self.lead_target = target;
                        } else {
                            self.lead_target += diff.signum() * max_lead_delta;
                        }
                        self.spring = cfg.step(self.spring, self.lead_target, sub_dt);
                    }
                    if (self.lead_target - target).abs() <= 1e-6
                        && cfg.is_settled(self.spring, target, SPRING_SETTLE_EPSILON)
                    {
                        self.lead_target = target;
                        self.spring = SpringState {
                            position: target,
                            velocity: 0.0,
                        };
                        self.settled = true;
                        self.was_animating = false;
                    }
                }
            }
        }
        (self.spring.position.clamp(0.0, 1.0), self.settled)
    }

    /// Whether the GPUI `#tab-bar` node should remain mounted in the layout tree.
    #[must_use]
    pub fn should_render_panel(&self) -> bool {
        self.target_visible || !self.settled || self.spring.position > SPRING_SETTLE_EPSILON
    }

    /// Whether the native CEF child `HWND` should reserve top space for the expanded `#tab-bar`.
    ///
    /// - Expands immediately when revealing (`target_visible == true`) so CEF steps down once and
    ///   never clips the sliding-down GPUI `#tab-bar`.
    /// - Holds the expanded offset while hiding (`!settled`) so CEF never clips the sliding-up
    ///   `#tab-bar`, then collapses in a single `SetWindowPos` once settled at `0.0`.
    #[must_use]
    pub fn cef_reserves_tab_bar(&self) -> bool {
        self.target_visible || self.should_render_panel()
    }
}

/// Visual snapshot of a closed tab collapsing smoothly in `#tab-bar` after `BrowserState` has
/// already closed the tab synchronously.
#[derive(Clone, Debug)]
pub struct ClosingTabGhost {
    pub id: TabId,
    pub visual_index: usize,
    pub initial_width_px: f32,
    pub gap_px: f32,
    pub started_at: Instant,
}

impl ClosingTabGhost {
    #[must_use]
    pub fn progress(&self, now: Instant, reduce_motion: bool) -> f32 {
        if reduce_motion {
            return 1.0;
        }
        let elapsed = now.saturating_duration_since(self.started_at).as_secs_f32();
        let raw = (elapsed / TAB_CLOSE_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        m3_emphasized_accelerate(raw)
    }

    #[must_use]
    pub fn is_finished(&self, now: Instant, reduce_motion: bool) -> bool {
        if reduce_motion {
            return true;
        }
        now.saturating_duration_since(self.started_at) >= TAB_CLOSE_DURATION
    }

    /// Returns `(current_width_px, right_margin_compensation_px, opacity)`.
    #[must_use]
    pub fn metrics(&self, now: Instant, reduce_motion: bool) -> (f32, f32, f32) {
        let p = self.progress(now, reduce_motion);
        let remain = (1.0 - p).clamp(0.0, 1.0);
        let width_px = (self.initial_width_px * remain).max(0.0);
        let margin_right_px = -self.gap_px * p;
        let opacity = (1.0 - p * 1.15).clamp(0.0, 1.0);
        (width_px, margin_right_px, opacity)
    }
}

/// Snapshot returned on each frame by [`CollapseMotionState::step`] (used for both vertical
/// height expand/collapse and horizontal width reveal/collapse).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollapseFrame {
    pub phase: f32,
    pub content_opacity: f32,
    pub slide_offset_px: f32,
    pub settled: bool,
    pub should_render: bool,
    pub explicit_extent_px: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CollapseDynamicsKind {
    VerticalSpoiler,
    InlineHorizontal,
    FastFilter,
}

/// Physical expand/collapse motion state for vertical spoilers (`DisclosureCard`, `AnimatedCollapse`)
/// and inline horizontal action reveals (`AnimatedHorizontalReveal`).
///
/// Vertical spoilers use a jerk-limited ramped spring (smooth S-curve ease-in, steady readable
/// sweep across the visible viewport, and critically damped landing with extent-adaptive open/close
/// durations, upward-to-resting content glide, and front-loaded legibility fade), while inline
/// horizontal buttons keep a crisp direct critically damped spring.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent collapse target, kick, settle, and animation-tracking flags"
)]
#[derive(Clone, Debug)]
pub struct CollapseMotionState {
    kind: CollapseDynamicsKind,
    target_open: bool,
    lead_target: f32,
    pending_kick: bool,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    measured_extent_px: Option<f32>,
    updated_at: Instant,
}

impl CollapseMotionState {
    #[must_use]
    pub fn new(initial_open: bool, now: Instant) -> Self {
        Self::with_kind(CollapseDynamicsKind::VerticalSpoiler, initial_open, now)
    }

    #[must_use]
    pub fn new_inline(initial_open: bool, now: Instant) -> Self {
        Self::with_kind(CollapseDynamicsKind::InlineHorizontal, initial_open, now)
    }

    #[must_use]
    pub fn new_fast(initial_open: bool, now: Instant) -> Self {
        Self::with_kind(CollapseDynamicsKind::FastFilter, initial_open, now)
    }

    fn with_kind(kind: CollapseDynamicsKind, initial_open: bool, now: Instant) -> Self {
        let pos = if initial_open { 1.0 } else { 0.0 };
        Self {
            kind,
            target_open: initial_open,
            lead_target: pos,
            pending_kick: false,
            spring: SpringState {
                position: pos,
                velocity: 0.0,
            },
            settled: true,
            was_animating: false,
            measured_extent_px: None,
            updated_at: now,
        }
    }

    #[must_use]
    pub fn measured_extent_px(&self) -> Option<f32> {
        self.measured_extent_px
    }

    fn snap_reduced_motion(&mut self, open: bool, target: f32, now: Instant) -> CollapseFrame {
        self.target_open = open;
        self.lead_target = target;
        self.pending_kick = false;
        self.spring = SpringState {
            position: target,
            velocity: 0.0,
        };
        self.settled = true;
        self.was_animating = false;
        self.updated_at = now;
        CollapseFrame {
            phase: target,
            content_opacity: target,
            slide_offset_px: 0.0,
            settled: true,
            should_render: open,
            explicit_extent_px: if open { None } else { Some(0.0) },
        }
    }

    fn advance_collapse_spring(&mut self, target: f32, dt: f32, settle_eps: f32) {
        match self.kind {
            CollapseDynamicsKind::InlineHorizontal | CollapseDynamicsKind::FastFilter => {
                self.pending_kick = false;
                self.lead_target = target;
                let cfg = match self.kind {
                    CollapseDynamicsKind::InlineHorizontal => {
                        spring_for_duration_ms(190, 1.0).unwrap_or_else(effects_standard_spring)
                    }
                    _ => spring_for_duration_ms(135, 1.0).unwrap_or_else(effects_fast_spring),
                };
                self.spring = cfg.step(self.spring, target, dt);
                if cfg.is_settled(self.spring, target, settle_eps) {
                    self.spring = SpringState {
                        position: target,
                        velocity: 0.0,
                    };
                    self.settled = true;
                }
            }
            CollapseDynamicsKind::VerticalSpoiler => {
                let ext = self.measured_extent_px.unwrap_or(240.0).max(1.0);
                if self.pending_kick {
                    self.pending_kick = false;
                    let kick = (28.0 / ext).clamp(0.010, 0.075);
                    if self.target_open {
                        self.lead_target = (self.lead_target + kick).min(1.0);
                    } else {
                        self.lead_target = (self.lead_target - kick).max(0.0);
                    }
                }
                let scale_ln = (ext / 150.0).max(1.0).ln();
                let (ramp_s, follow_ms) = if self.target_open {
                    ((0.220 + 0.065 * scale_ln).clamp(0.220, 0.420), 143)
                } else {
                    ((0.145 + 0.032 * scale_ln).clamp(0.145, 0.240), 135)
                };
                let cfg =
                    spring_for_duration_ms(follow_ms, 1.0).unwrap_or_else(effects_standard_spring);
                let substeps = vetra_core::num::f32_to_u32((dt / 0.004).ceil()).clamp(1, 16);
                let sub_dt = dt / vetra_core::num::u32_to_f32(substeps);
                let max_lead_delta = sub_dt / ramp_s;
                for _ in 0..substeps {
                    let diff = target - self.lead_target;
                    if diff.abs() <= max_lead_delta {
                        self.lead_target = target;
                    } else {
                        self.lead_target += diff.signum() * max_lead_delta;
                    }
                    self.spring = cfg.step(self.spring, self.lead_target, sub_dt);
                }
                if (self.lead_target - target).abs() <= 1e-6
                    && cfg.is_settled(self.spring, target, settle_eps)
                {
                    self.lead_target = target;
                    self.spring = SpringState {
                        position: target,
                        velocity: 0.0,
                    };
                    self.settled = true;
                }
            }
        }
    }

    fn content_opacity_and_slide(&self, phase: f32, should_render: bool) -> (f32, f32) {
        if !should_render {
            return (0.0, 0.0);
        }
        if self.settled && self.target_open {
            return (1.0, 0.0);
        }
        match (self.kind, self.measured_extent_px) {
            (CollapseDynamicsKind::VerticalSpoiler, Some(ext)) if ext > 0.5 => {
                let current_px = (ext * phase).max(0.0);
                let fade_span_px = ext.clamp(1.0, 160.0);
                let opacity = (current_px / fade_span_px).clamp(0.0, 1.0);
                let max_slide_px = ((ext - 4.0).max(0.0) * 0.28).clamp(0.0, 22.0);
                let slide_px = (max_slide_px * (1.0 - phase)).max(0.0);
                (opacity, slide_px)
            }
            _ => (phase, 0.0),
        }
    }

    pub fn step(
        &mut self,
        open: bool,
        measured_extent_px: Option<f32>,
        now: Instant,
        reduce_motion: bool,
    ) -> CollapseFrame {
        if let Some(ext) = measured_extent_px
            && ext > 0.5
        {
            self.measured_extent_px = Some(ext);
        }

        let target = if open { 1.0 } else { 0.0 };
        if reduce_motion {
            return self.snap_reduced_motion(open, target, now);
        }

        if self.target_open != open {
            let from_rest = self.settled || self.spring.velocity.abs() < 0.05;
            self.target_open = open;
            self.lead_target = self.spring.position.clamp(0.0, 1.0);
            self.pending_kick = from_rest;
            self.settled = false;
        }

        let raw_dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .min(0.05);
        let dt = if self.settled {
            0.0
        } else if self.was_animating {
            raw_dt
        } else if self.measured_extent_px.is_some() {
            raw_dt.min(1.0 / 60.0)
        } else {
            // First-ever expand frame mounts at 0px so `prepaint` measures the exact natural
            // extent without guessing or flashing, then begins moving on the very next frame.
            0.0
        };
        self.updated_at = now;

        let settle_eps = match self.measured_extent_px {
            Some(ext) if ext > 1.0 => (0.35 / ext).clamp(0.00002, SPRING_SETTLE_EPSILON),
            _ => SPRING_SETTLE_EPSILON,
        };

        if !self.settled && dt > 0.0 {
            self.advance_collapse_spring(target, dt, settle_eps);
        }
        self.was_animating = !self.settled && dt > 0.0;

        let phase = self.spring.position.clamp(0.0, 1.0);
        let should_render = self.target_open || !self.settled || phase > settle_eps;
        let explicit_extent_px = if !should_render {
            Some(0.0)
        } else if self.target_open && self.settled {
            None
        } else {
            Some((self.measured_extent_px.unwrap_or(0.0) * phase).max(0.0))
        };
        let (content_opacity, slide_offset_px) =
            self.content_opacity_and_slide(phase, should_render);

        CollapseFrame {
            phase,
            content_opacity,
            slide_offset_px,
            settled: self.settled,
            should_render,
            explicit_extent_px,
        }
    }
}

const AUTO_HEIGHT_CHANGE_THRESHOLD_PX: f32 = 0.35;
const AUTO_HEIGHT_SETTLE_POS_EPSILON_PX: f32 = 0.35;
const AUTO_HEIGHT_SETTLE_VEL_EPSILON_PX: f32 = 4.0;

/// Critically damped physical spring state for containers whose natural height changes dynamically
/// (such as multi-line `flex_wrap` shortcut chip rows wrapping onto a new line or unwrapping).
#[derive(Clone, Debug)]
pub struct AutoHeightSpringState {
    target_height_px: Option<f32>,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl AutoHeightSpringState {
    #[must_use]
    pub fn new(now: Instant) -> Self {
        Self {
            target_height_px: None,
            spring: SpringState::default(),
            settled: true,
            was_animating: false,
            updated_at: now,
        }
    }

    #[must_use]
    pub fn target_height_px(&self) -> Option<f32> {
        self.target_height_px
    }

    #[must_use]
    pub fn needs_reframe(
        active_target_height_px: Option<f32>,
        measured_height_px: Option<f32>,
        reduce_motion: bool,
    ) -> bool {
        if reduce_motion {
            return false;
        }
        match (active_target_height_px, measured_height_px) {
            (Some(target_h), Some(measured_h)) if measured_h > 0.5 => {
                (measured_h - target_h).abs() > AUTO_HEIGHT_CHANGE_THRESHOLD_PX
            }
            _ => false,
        }
    }

    pub fn step(
        &mut self,
        measured_height_px: Option<f32>,
        now: Instant,
        reduce_motion: bool,
    ) -> (Option<f32>, bool) {
        if reduce_motion {
            if let Some(h) = measured_height_px
                && h > 0.5
            {
                self.target_height_px = Some(h);
                self.spring = SpringState {
                    position: h,
                    velocity: 0.0,
                };
            }
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (None, true);
        }

        let Some(prev_target) = self.target_height_px else {
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            if let Some(h) = measured_height_px
                && h > 0.5
            {
                self.target_height_px = Some(h);
                self.spring = SpringState {
                    position: h,
                    velocity: 0.0,
                };
                return (Some(h), true);
            }
            return (None, true);
        };

        if let Some(h) = measured_height_px
            && h > 0.5
        {
            if (h - prev_target).abs() > AUTO_HEIGHT_CHANGE_THRESHOLD_PX {
                self.target_height_px = Some(h);
                self.settled = false;
            } else {
                self.target_height_px = Some(h);
                if self.settled {
                    self.spring.position = h;
                }
            }
        }

        let target_h = self.target_height_px.unwrap_or(prev_target);
        if !self.settled {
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
            let cfg = spring_for_duration_ms(190, 1.0).unwrap_or_else(effects_standard_spring);
            if dt > 0.0 {
                self.spring = cfg.step(self.spring, target_h, dt);
            }
            if dt > 0.0
                && (self.spring.position - target_h).abs() <= AUTO_HEIGHT_SETTLE_POS_EPSILON_PX
                && self.spring.velocity.abs() <= AUTO_HEIGHT_SETTLE_VEL_EPSILON_PX
            {
                self.spring = SpringState {
                    position: target_h,
                    velocity: 0.0,
                };
                self.settled = true;
                self.was_animating = false;
                return (Some(target_h), true);
            }
            self.was_animating = true;
            return (Some(self.spring.position.max(1.0)), false);
        }

        self.updated_at = now;
        self.was_animating = false;
        (Some(target_h), true)
    }
}

const SCROLL_BTN_DISABLED_OPACITY: f32 = 0.38;

/// Coordinates smooth entrance/exit of the `#tab-bar` overflow scroll buttons (`‹` / `›`)
/// and smooth opacity transitions (`0.38 <-> 1.0`) when reaching or leaving scroll bounds.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent reveal and per-side scroll-button settle flags"
)]
#[derive(Clone, Debug)]
pub struct TabScrollButtonsState {
    target_visible: bool,
    reveal_spring: SpringState,
    reveal_settled: bool,
    reveal_last_step: Instant,
    left_enabled_target: Option<bool>,
    left_enabled_spring: SpringState,
    left_settled: bool,
    right_enabled_target: Option<bool>,
    right_enabled_spring: SpringState,
    right_settled: bool,
    enabled_last_step: Instant,
}

impl TabScrollButtonsState {
    #[must_use]
    pub fn new(now: Instant) -> Self {
        Self {
            target_visible: false,
            reveal_spring: SpringState::default(),
            reveal_settled: true,
            reveal_last_step: now,
            left_enabled_target: None,
            left_enabled_spring: SpringState::default(),
            left_settled: true,
            right_enabled_target: None,
            right_enabled_spring: SpringState::default(),
            right_settled: true,
            enabled_last_step: now,
        }
    }

    #[must_use]
    pub fn reveal_phase(&self) -> f32 {
        if self.reveal_settled && !self.target_visible {
            0.0
        } else {
            self.reveal_spring.position.clamp(0.0, 1.0)
        }
    }

    #[must_use]
    pub fn should_render(&self) -> bool {
        self.target_visible
            || !self.reveal_settled
            || self.reveal_spring.position > SPRING_SETTLE_EPSILON
    }

    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.reveal_settled && self.left_settled && self.right_settled
    }

    pub fn snap_to_targets(&mut self, now: Instant) {
        let rev_target = if self.target_visible { 1.0 } else { 0.0 };
        self.reveal_spring = SpringState {
            position: rev_target,
            velocity: 0.0,
        };
        self.reveal_settled = true;
        self.reveal_last_step = now;

        if let Some(left) = self.left_enabled_target {
            self.left_enabled_spring = SpringState {
                position: if left { 1.0 } else { 0.0 },
                velocity: 0.0,
            };
        }
        self.left_settled = true;

        if let Some(right) = self.right_enabled_target {
            self.right_enabled_spring = SpringState {
                position: if right { 1.0 } else { 0.0 },
                velocity: 0.0,
            };
        }
        self.right_settled = true;
        self.enabled_last_step = now;
    }

    fn advance_reveal_only(&mut self, now: Instant, reduce_motion: bool) {
        let target = if self.target_visible { 1.0 } else { 0.0 };
        if reduce_motion {
            self.reveal_spring = SpringState {
                position: target,
                velocity: 0.0,
            };
            self.reveal_settled = true;
            self.reveal_last_step = now;
            return;
        }
        let dt = now
            .saturating_duration_since(self.reveal_last_step)
            .as_secs_f32()
            .min(0.1);
        self.reveal_last_step = now;
        if dt > 0.0 && !self.reveal_settled {
            let cfg = spatial_fast_spring();
            self.reveal_spring = cfg.step(self.reveal_spring, target, dt);
            if cfg.is_settled(self.reveal_spring, target, SPRING_SETTLE_EPSILON) {
                self.reveal_spring = SpringState {
                    position: target,
                    velocity: 0.0,
                };
                self.reveal_settled = true;
            }
        }
    }

    /// Updates visibility target (`wants_scroll_buttons`) and advances the reveal spring (`0.0..=1.0`).
    pub fn step_reveal(&mut self, visible: bool, now: Instant, reduce_motion: bool) -> f32 {
        if self.target_visible == visible {
            self.advance_reveal_only(now, reduce_motion);
        } else {
            self.advance_reveal_only(now, reduce_motion);
            self.target_visible = visible;
            self.reveal_last_step = now;
            if reduce_motion {
                self.reveal_spring = SpringState {
                    position: if visible { 1.0 } else { 0.0 },
                    velocity: 0.0,
                };
                self.reveal_settled = true;
            } else {
                self.reveal_settled = false;
            }
        }

        if !self.should_render() {
            self.left_enabled_target = None;
            self.right_enabled_target = None;
            self.left_settled = true;
            self.right_settled = true;
        }
        self.reveal_phase()
    }

    /// Advances enabled/disabled opacity springs for `‹` and `›`, returning `(left_opacity, right_opacity)`.
    pub fn step_enabled(
        &mut self,
        can_scroll_left: bool,
        can_scroll_right: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, f32) {
        let dt = now
            .saturating_duration_since(self.enabled_last_step)
            .as_secs_f32()
            .min(0.1);
        self.enabled_last_step = now;

        let step_one = |slot_target: &mut Option<bool>,
                        spring: &mut SpringState,
                        settled: &mut bool,
                        enabled: bool|
         -> f32 {
            let target_val = if enabled { 1.0 } else { 0.0 };
            match *slot_target {
                None => {
                    *slot_target = Some(enabled);
                    *spring = SpringState {
                        position: target_val,
                        velocity: 0.0,
                    };
                    *settled = true;
                }
                Some(prev) => {
                    if prev != enabled {
                        *slot_target = Some(enabled);
                        if reduce_motion {
                            *spring = SpringState {
                                position: target_val,
                                velocity: 0.0,
                            };
                            *settled = true;
                        } else {
                            *settled = false;
                        }
                    }
                    if reduce_motion {
                        *spring = SpringState {
                            position: target_val,
                            velocity: 0.0,
                        };
                        *settled = true;
                    } else if dt > 0.0 && !*settled {
                        let cfg = effects_fast_spring();
                        *spring = cfg.step(*spring, target_val, dt);
                        if cfg.is_settled(*spring, target_val, SPRING_SETTLE_EPSILON) {
                            *spring = SpringState {
                                position: target_val,
                                velocity: 0.0,
                            };
                            *settled = true;
                        }
                    }
                }
            }
            let t = spring.position.clamp(0.0, 1.0);
            SCROLL_BTN_DISABLED_OPACITY + (1.0 - SCROLL_BTN_DISABLED_OPACITY) * t
        };

        let left_op = step_one(
            &mut self.left_enabled_target,
            &mut self.left_enabled_spring,
            &mut self.left_settled,
            can_scroll_left,
        );
        let right_op = step_one(
            &mut self.right_enabled_target,
            &mut self.right_enabled_spring,
            &mut self.right_settled,
            can_scroll_right,
        );
        (left_op, right_op)
    }
}

const INLINE_WIDTH_CHANGE_THRESHOLD_PX: f32 = 0.25;
const INLINE_WIDTH_SETTLE_POS_EPSILON_PX: f32 = 0.25;
const INLINE_WIDTH_SETTLE_VEL_EPSILON_PX: f32 = 3.0;

/// Critically damped horizontal width spring for live inline pills/badges (such as the address-bar
/// zoom percentage and blocked-popup count badges) so digit/count changes morph smoothly in place
/// without snapping width, while mounting directly at target width when opening from closed.
#[derive(Clone, Debug)]
pub struct InlineWidthSpringState {
    target_width_px: Option<f32>,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl Default for InlineWidthSpringState {
    fn default() -> Self {
        Self::new()
    }
}

impl InlineWidthSpringState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            target_width_px: None,
            spring: SpringState::default(),
            settled: true,
            was_animating: false,
            updated_at: Instant::now(),
        }
    }

    pub fn reset(&mut self) {
        self.target_width_px = None;
        self.spring = SpringState::default();
        self.settled = true;
        self.was_animating = false;
    }

    pub fn step(&mut self, target_width_px: f32, now: Instant, reduce_motion: bool) -> (f32, bool) {
        let target_w = target_width_px.max(0.0);
        if reduce_motion {
            self.target_width_px = Some(target_w);
            self.spring = SpringState {
                position: target_w,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (target_w, true);
        }

        let Some(prev_target) = self.target_width_px else {
            self.target_width_px = Some(target_w);
            self.spring = SpringState {
                position: target_w,
                velocity: 0.0,
            };
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (target_w, true);
        };

        if (target_w - prev_target).abs() > INLINE_WIDTH_CHANGE_THRESHOLD_PX {
            self.target_width_px = Some(target_w);
            self.settled = false;
        } else {
            self.target_width_px = Some(target_w);
            if self.settled {
                self.spring.position = target_w;
            }
        }

        if !self.settled {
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
            let cfg = spring_for_duration_ms(150, 1.0).unwrap_or_else(effects_standard_spring);
            if dt > 0.0 {
                self.spring = cfg.step(self.spring, target_w, dt);
            }
            if dt > 0.0
                && (self.spring.position - target_w).abs() <= INLINE_WIDTH_SETTLE_POS_EPSILON_PX
                && self.spring.velocity.abs() <= INLINE_WIDTH_SETTLE_VEL_EPSILON_PX
            {
                self.spring = SpringState {
                    position: target_w,
                    velocity: 0.0,
                };
                self.settled = true;
                self.was_animating = false;
                return (target_w, true);
            }
            self.was_animating = true;
            return (self.spring.position.max(0.0), false);
        }

        self.updated_at = now;
        self.was_animating = false;
        (target_w, true)
    }
}

/// Sampled per-frame channels for `WindowKind::PopUp` menu and anchored-panel transitions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupMotionFrame {
    pub phase: f32,
    pub animating: bool,
    pub should_close: bool,
}

/// Frame-stepped entrance/exit controller for `WindowKind::PopUp` menus and anchored tool panels.
///
/// Caps the first rendered frame's `dt` (`<= 1/120s`) and per-frame `dt` (`<= 1/30s`) so synchronous
/// Win32/DXGI swapchain setup or sibling `open_window` stalls never skip the initial fade-in or
/// fade-out frames.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent popup animation lifecycle and frame-tracking flags"
)]
#[derive(Clone, Debug)]
pub struct PopupMotionState {
    animations_enabled: bool,
    entered: bool,
    closing: bool,
    phase: f32,
    exit_from_phase: f32,
    elapsed_s: f32,
    animating: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl PopupMotionState {
    #[must_use]
    pub fn new(animations_enabled: bool) -> Self {
        Self {
            animations_enabled,
            entered: !animations_enabled,
            closing: false,
            phase: if animations_enabled { 0.0 } else { 1.0 },
            exit_from_phase: 1.0,
            elapsed_s: 0.0,
            animating: false,
            was_animating: false,
            updated_at: Instant::now(),
        }
    }

    #[must_use]
    pub fn animations_enabled(&self) -> bool {
        self.animations_enabled
    }

    #[must_use]
    pub fn is_entered(&self) -> bool {
        self.entered
    }

    #[must_use]
    pub fn is_closing(&self) -> bool {
        self.closing
    }

    #[must_use]
    pub fn opacity(&self) -> f32 {
        if self.entered || self.closing {
            self.phase.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    #[cfg(test)]
    pub fn force_settled_open(&mut self) {
        self.entered = true;
        self.closing = false;
        self.phase = 1.0;
        self.elapsed_s = 0.0;
        self.animating = false;
        self.was_animating = false;
    }

    pub fn begin_enter(&mut self, now: Instant) {
        self.entered = true;
        if self.closing {
            return;
        }
        self.elapsed_s = 0.0;
        self.was_animating = false;
        self.updated_at = now;
        if self.animations_enabled {
            self.phase = 0.0;
            self.animating = true;
        } else {
            self.phase = 1.0;
            self.animating = false;
        }
    }

    /// Starts an animated exit from the current visible phase. Returns `true` when an animated
    /// fade-out is active (which will emit `should_close = true` once settled), or `false` when
    /// the popup can be removed immediately.
    pub fn begin_exit(&mut self, now: Instant) -> bool {
        if self.closing {
            return self.animating;
        }
        self.closing = true;
        if !self.animations_enabled || !self.entered || self.phase <= SPRING_SETTLE_EPSILON {
            self.phase = 0.0;
            self.elapsed_s = 0.0;
            self.animating = false;
            self.was_animating = false;
            self.updated_at = now;
            return false;
        }
        self.exit_from_phase = self.phase.clamp(0.0, 1.0);
        self.elapsed_s = 0.0;
        self.animating = true;
        self.was_animating = false;
        self.updated_at = now;
        true
    }

    pub fn step(&mut self, now: Instant) -> PopupMotionFrame {
        if !self.animations_enabled {
            self.phase = if self.closing { 0.0 } else { 1.0 };
            self.animating = false;
            self.was_animating = false;
            self.updated_at = now;
            return PopupMotionFrame {
                phase: self.phase,
                animating: false,
                should_close: self.closing,
            };
        }
        if !self.animating {
            self.updated_at = now;
            return PopupMotionFrame {
                phase: self.opacity(),
                animating: false,
                should_close: self.closing,
            };
        }

        let raw_dt = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f32()
            .max(0.0);
        let dt = if self.was_animating {
            raw_dt.min(1.0 / 30.0)
        } else {
            raw_dt.min(1.0 / 120.0)
        };
        self.updated_at = now;
        self.elapsed_s += dt;
        if dt > 0.0 {
            self.was_animating = true;
        }

        if self.closing {
            let dur = super::curves::POPUP_EXIT_DURATION.as_secs_f32().max(0.001);
            let raw = (self.elapsed_s / dur).clamp(0.0, 1.0);
            let eased = super::curves::m3_emphasized_accelerate(raw);
            self.phase = (self.exit_from_phase * (1.0 - eased)).clamp(0.0, 1.0);
            if raw >= 1.0 || self.phase <= SPRING_SETTLE_EPSILON {
                self.phase = 0.0;
                self.animating = false;
                self.was_animating = false;
                return PopupMotionFrame {
                    phase: 0.0,
                    animating: false,
                    should_close: true,
                };
            }
            PopupMotionFrame {
                phase: self.phase,
                animating: true,
                should_close: false,
            }
        } else {
            let dur = super::curves::POPUP_ENTER_DURATION.as_secs_f32().max(0.001);
            let raw = (self.elapsed_s / dur).clamp(0.0, 1.0);
            self.phase = super::curves::m3_standard(raw).clamp(0.0, 1.0);
            if raw >= 1.0 {
                self.phase = 1.0;
                self.animating = false;
                self.was_animating = false;
                return PopupMotionFrame {
                    phase: 1.0,
                    animating: false,
                    should_close: false,
                };
            }
            PopupMotionFrame {
                phase: self.phase,
                animating: true,
                should_close: false,
            }
        }
    }
}
