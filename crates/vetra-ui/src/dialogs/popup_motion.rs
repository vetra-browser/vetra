use gpui::{App, Context, Window};
use std::rc::Rc;
use std::time::Instant;

use crate::motion::PopupMotionState;
use crate::platform::{make_popup_hwnd_clickthrough, sync_popup_hwnd_rect};

pub(super) type PopupAppCallback = Rc<dyn Fn(&mut App)>;

/// Shared `WindowKind::PopUp` entrance/exit motion driver for frameless menus and anchored panels.
///
/// Drives frame-stepped opacity (`PopupMotionState`), off-borrow `HWND` vertical glide, immediate
/// click-through on exit (`make_popup_hwnd_clickthrough`), and single-dispatch terminal callbacks.
pub(super) struct PopupWindowMotion {
    state: PopupMotionState,
    slide_offset_px: f32,
    popup_hwnd: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    action_dispatched: bool,
    last_synced_rect_px: Option<(i32, i32, i32, i32)>,
    on_exit_complete: Option<PopupAppCallback>,
}

impl PopupWindowMotion {
    pub(super) fn new(
        animations_enabled: bool,
        width_logical: f32,
        height_logical: f32,
        slide_offset_px: f32,
    ) -> Self {
        Self {
            state: PopupMotionState::new(animations_enabled),
            slide_offset_px,
            popup_hwnd: 0,
            target_x_px: 0,
            target_y_px: 0,
            width_logical,
            height_logical,
            scale_factor: 1.0,
            action_dispatched: false,
            last_synced_rect_px: None,
            on_exit_complete: None,
        }
    }

    pub(super) fn opacity(&self) -> f32 {
        self.state.opacity()
    }

    pub(super) fn is_closing(&self) -> bool {
        self.state.is_closing()
    }

    pub(super) fn can_accept_input(&self) -> bool {
        !self.state.is_closing() && !self.action_dispatched
    }

    pub(super) fn set_logical_size(&mut self, width_logical: f32, height_logical: f32) {
        self.width_logical = width_logical;
        self.height_logical = height_logical;
        self.last_synced_rect_px = None;
    }

    pub(super) fn set_anchor_and_size(
        &mut self,
        target_left_px: i32,
        target_top_px: i32,
        width_logical: f32,
        height_logical: f32,
        scale_factor: f32,
    ) {
        self.target_x_px = target_left_px;
        self.target_y_px = target_top_px;
        self.width_logical = width_logical;
        self.height_logical = height_logical;
        if scale_factor.is_finite() && scale_factor > 0.01 {
            self.scale_factor = scale_factor;
        }
        self.last_synced_rect_px = None;
    }

    fn current_rect_px(&self) -> (i32, i32, i32, i32) {
        let phase = self.state.opacity();
        let slide_px = if self.state.animations_enabled() {
            -vetra_core::num::f32_to_i32(
                ((1.0 - phase) * self.slide_offset_px * self.scale_factor).round(),
            )
        } else {
            0
        };
        (
            self.target_x_px,
            self.target_y_px + slide_px,
            vetra_core::num::f32_to_i32((self.width_logical * self.scale_factor).round().max(1.0)),
            vetra_core::num::f32_to_i32((self.height_logical * self.scale_factor).round().max(1.0)),
        )
    }

    pub(super) fn begin_enter<V: 'static>(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<V>,
    ) {
        self.popup_hwnd = popup_hwnd;
        self.target_x_px = target_left_px;
        self.target_y_px = target_top_px;
        self.scale_factor = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        self.state.begin_enter(Instant::now());
        self.last_synced_rect_px = Some(self.current_rect_px());
        cx.notify();
    }

    pub(super) fn begin_exit<V: 'static>(
        &mut self,
        on_complete: PopupAppCallback,
        cx: &mut Context<V>,
    ) -> bool {
        if self.state.is_closing() {
            return true;
        }
        if self.popup_hwnd != 0 {
            make_popup_hwnd_clickthrough(self.popup_hwnd);
        }
        if !self.state.begin_exit(Instant::now()) {
            on_complete(cx);
            return false;
        }
        self.on_exit_complete = Some(on_complete);
        cx.notify();
        true
    }

    pub(super) fn dispatch_live<V: 'static>(
        &self,
        cb: impl FnOnce(&mut App) + 'static,
        cx: &mut Context<V>,
    ) {
        if !self.can_accept_input() {
            return;
        }
        cx.defer(move |cx| cb(cx));
    }

    pub(super) fn dispatch_terminal<V: 'static>(
        &mut self,
        cb: impl FnOnce(&mut App) + 'static,
        cx: &mut Context<V>,
    ) {
        if !self.can_accept_input() {
            return;
        }
        self.action_dispatched = true;
        cx.defer(move |cx| cb(cx));
    }

    pub(super) fn step_motion<V: 'static>(&mut self, window: &mut Window, cx: &mut Context<V>) {
        let frame = self.state.step(Instant::now());
        if frame.should_close
            && let Some(done) = self.on_exit_complete.take()
        {
            cx.defer(move |cx| done(cx));
        }

        if self.popup_hwnd != 0 && self.state.is_entered() {
            let rect = self.current_rect_px();
            if self.last_synced_rect_px != Some(rect) {
                self.last_synced_rect_px = Some(rect);
                let hwnd = self.popup_hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        sync_popup_hwnd_rect(hwnd, rect.0, rect.1, rect.2, rect.3, true, true);
                    })
                    .detach();
            }
        }

        if frame.animating {
            window.request_animation_frame();
        }
    }
}
