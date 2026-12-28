use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, Render, SharedString, SpringState, Window,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{Language, compute_js_dialog_local_y, map_key_to_us_qwerty};

use crate::motion::{
    MODAL_SLIDE_OFFSET_PX, ModalMotionFrame, ModalMotionState, modal_enter_spring,
};
use crate::widgets::{Button, ButtonSize, ButtonVariant, DialogShell, UiPalette};
use crate::{raw_window_hwnd_usize, sync_modal_overlay_hwnds};

pub const MODAL_CONFIRM_DIALOG_WIDTH: f32 = 420.0;
pub const MODAL_CONFIRM_DIALOG_HEIGHT: f32 = 172.0;
pub const CLOSE_CONFIRM_DIALOG_WIDTH: f32 = MODAL_CONFIRM_DIALOG_WIDTH;
pub const CLOSE_CONFIRM_DIALOG_HEIGHT: f32 = MODAL_CONFIRM_DIALOG_HEIGHT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalConfirmPlacement {
    /// Centered over the entire browser window (app/window-level prompts).
    WindowCenter,
    /// Positioned below the toolbar inside the tab content area, matching `alert`/`confirm`/`prompt`.
    PageDialog,
}

/// Computes `(local_x, local_y, slide_from_top)` in logical pixels for a modal confirmation dialog.
pub fn compute_modal_confirm_layout(
    placement: ModalConfirmPlacement,
    parent_w: f32,
    parent_h: f32,
    chrome_bottom: f32,
    dlg_w: f32,
    dlg_h: f32,
) -> (f32, f32, bool) {
    match placement {
        ModalConfirmPlacement::WindowCenter => (
            ((parent_w - dlg_w) * 0.5).max(0.0),
            ((parent_h - dlg_h) * 0.5).max(0.0),
            false,
        ),
        ModalConfirmPlacement::PageDialog => {
            let chrome_bottom = chrome_bottom.max(0.0);
            let avail_h = (parent_h - chrome_bottom).max(140.0);
            (
                ((parent_w - dlg_w) * 0.5).max(8.0),
                compute_js_dialog_local_y(chrome_bottom, avail_h, dlg_h),
                true,
            )
        }
    }
}

#[derive(Clone)]
pub struct ModalConfirmActionSpec {
    pub id: &'static str,
    pub label: SharedString,
    pub variant: ButtonVariant,
    pub on_confirm: Rc<dyn Fn(&mut App)>,
}

#[derive(Clone)]
pub struct ModalConfirmSpec {
    pub dialog_id: &'static str,
    pub title: SharedString,
    pub message: SharedString,
    pub cancel_id: &'static str,
    pub cancel_label: SharedString,
    pub on_cancel: Rc<dyn Fn(&mut App)>,
    pub actions: Vec<ModalConfirmActionSpec>,
    /// Index across `[Cancel (0), actions[0] (1), actions[1] (2), ...]`.
    pub initial_focus: usize,
    pub placement: ModalConfirmPlacement,
}

impl ModalConfirmSpec {
    pub fn close_multiple_windows(
        language: Language,
        on_close_window: Rc<dyn Fn(&mut App)>,
        on_exit_browser: Rc<dyn Fn(&mut App)>,
        on_cancel: Rc<dyn Fn(&mut App)>,
    ) -> Self {
        let strings = language.strings();
        Self {
            dialog_id: "close-confirm-dialog",
            title: SharedString::from(strings.close_confirm_title),
            message: SharedString::from(strings.close_confirm_message),
            cancel_id: "close-confirm-cancel",
            cancel_label: SharedString::from(strings.close_confirm_cancel),
            on_cancel,
            actions: vec![
                ModalConfirmActionSpec {
                    id: "close-confirm-window",
                    label: SharedString::from(strings.close_confirm_close_window),
                    variant: ButtonVariant::Secondary,
                    on_confirm: on_close_window,
                },
                ModalConfirmActionSpec {
                    id: "close-confirm-exit",
                    label: SharedString::from(strings.close_confirm_exit_browser),
                    variant: ButtonVariant::Danger,
                    on_confirm: on_exit_browser,
                },
            ],
            initial_focus: 1,
            placement: ModalConfirmPlacement::WindowCenter,
        }
    }

    pub fn before_unload(
        language: Language,
        is_reload: bool,
        on_proceed: Rc<dyn Fn(&mut App)>,
        on_cancel: Rc<dyn Fn(&mut App)>,
    ) -> Self {
        let strings = language.strings();
        let (title, action_label) = if is_reload {
            (
                strings.before_unload_reload_title,
                strings.before_unload_reload,
            )
        } else {
            (
                strings.before_unload_leave_title,
                strings.before_unload_leave,
            )
        };
        Self {
            dialog_id: "before-unload-dialog",
            title: SharedString::from(title),
            message: SharedString::from(strings.before_unload_message),
            cancel_id: "before-unload-cancel",
            cancel_label: SharedString::from(strings.close_confirm_cancel),
            on_cancel,
            actions: vec![ModalConfirmActionSpec {
                id: "before-unload-proceed",
                label: SharedString::from(action_label),
                variant: ButtonVariant::Danger,
                on_confirm: on_proceed,
            }],
            initial_focus: 1,
            placement: ModalConfirmPlacement::PageDialog,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalConfirmKeyOutcome {
    Focus(usize),
    Trigger(usize),
    Cancel,
}

pub fn resolve_modal_confirm_key(
    current: usize,
    button_count: usize,
    key: &str,
    shift: bool,
    ctrl_or_alt_or_platform: bool,
) -> Option<ModalConfirmKeyOutcome> {
    if ctrl_or_alt_or_platform || button_count == 0 {
        return None;
    }
    let cur = current % button_count;
    let next = (cur + 1) % button_count;
    let prev = (cur + button_count - 1) % button_count;
    let canonical = map_key_to_us_qwerty(key).unwrap_or_else(|| key.to_ascii_lowercase());
    match canonical.as_str() {
        "escape" => Some(ModalConfirmKeyOutcome::Cancel),
        "tab" => Some(ModalConfirmKeyOutcome::Focus(if shift {
            prev
        } else {
            next
        })),
        "right" if !shift => Some(ModalConfirmKeyOutcome::Focus(next)),
        "left" if !shift => Some(ModalConfirmKeyOutcome::Focus(prev)),
        "enter" | "space" | " " if !shift => Some(ModalConfirmKeyOutcome::Trigger(cur)),
        _ => None,
    }
}

/// Reusable entrance/exit coordinator for owned modal `WindowKind::PopUp` views (`DialogShell` +
/// per-pixel rounded backdrop dimming scrim). Synchronizes card opacity, off-borrow `HWND`
/// vertical glide, scrim `SourceConstantAlpha`, single-dispatch action locking, and final window
/// teardown across all modal dialogs.
#[expect(
    clippy::struct_excessive_bools,
    reason = "modal overlay lifecycle, animation, and dispatch state flags"
)]
pub struct ModalOverlayDriver {
    motion: ModalMotionState,
    popup_hwnd_raw: usize,
    scrim_hwnd_raw: usize,
    host_attached: bool,
    target_x_px: i32,
    target_y_px: i32,
    scale_factor: f32,
    slide_sign: f32,
    anchor_y_spring: SpringState,
    anchor_y_settled: bool,
    anchor_y_was_animating: bool,
    anchor_y_updated_at: Instant,
    background_test: bool,
    action_dispatched: bool,
    close_scheduled: bool,
    last_synced: Option<(i32, u8)>,
    on_exit_complete: Option<ModalAppCallback>,
}

type ModalAppCallback = Rc<dyn Fn(&mut App)>;

impl ModalOverlayDriver {
    pub fn with_top_slide(window: &Window, reduce_motion: bool, slide_from_top: bool) -> Self {
        let scale_factor = window.scale_factor();
        let now = Instant::now();
        Self {
            motion: ModalMotionState::new(now, reduce_motion),
            popup_hwnd_raw: raw_window_hwnd_usize(window),
            scrim_hwnd_raw: 0,
            host_attached: false,
            target_x_px: 0,
            target_y_px: 0,
            scale_factor: if scale_factor.is_finite() && scale_factor > 0.01 {
                scale_factor
            } else {
                1.0
            },
            slide_sign: if slide_from_top { -1.0 } else { 1.0 },
            anchor_y_spring: SpringState {
                position: 0.0,
                velocity: 0.0,
            },
            anchor_y_settled: true,
            anchor_y_was_animating: false,
            anchor_y_updated_at: now,
            background_test: false,
            action_dispatched: false,
            close_scheduled: false,
            last_synced: None,
            on_exit_complete: None,
        }
    }

    pub fn initial_y_offset_for_direction(reduce_motion: bool, slide_from_top: bool) -> f32 {
        if reduce_motion {
            0.0
        } else if slide_from_top {
            -MODAL_SLIDE_OFFSET_PX
        } else {
            MODAL_SLIDE_OFFSET_PX
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "modal overlay host attachment takes explicit parent HWND, bounds, and callbacks"
    )]
    pub fn attach_host(
        &mut self,
        popup_hwnd_raw: usize,
        scrim_hwnd_raw: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        background_test: bool,
        reduce_motion: bool,
    ) {
        if popup_hwnd_raw != 0 {
            self.popup_hwnd_raw = popup_hwnd_raw;
        }
        self.scrim_hwnd_raw = scrim_hwnd_raw;
        self.target_x_px = target_left_px;
        self.target_y_px = target_top_px;
        if scale_factor.is_finite() && scale_factor > 0.01 {
            self.scale_factor = scale_factor;
        }
        self.background_test = background_test;
        self.host_attached = true;
        self.last_synced = None;
        self.motion.restart_entrance(Instant::now(), reduce_motion);
    }

    pub fn update_host_anchor_with_direction(
        &mut self,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        slide_from_top: bool,
        animate_y: bool,
        reduce_motion: bool,
    ) {
        let next_sf = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            self.scale_factor
        };
        if animate_y && !reduce_motion && self.host_attached && self.target_y_px != target_top_px {
            let delta_logical =
                vetra_core::num::i32_to_f32(self.target_y_px - target_top_px) / next_sf;
            self.anchor_y_spring.position += delta_logical;
            if self.anchor_y_settled {
                self.anchor_y_updated_at = Instant::now();
            }
            self.anchor_y_settled = false;
        } else if reduce_motion {
            self.anchor_y_spring = SpringState {
                position: 0.0,
                velocity: 0.0,
            };
            self.anchor_y_settled = true;
            self.anchor_y_was_animating = false;
        }
        self.target_x_px = target_left_px;
        self.target_y_px = target_top_px;
        self.scale_factor = next_sf;
        self.slide_sign = if slide_from_top { -1.0 } else { 1.0 };
        self.last_synced = None;
    }

    pub fn can_accept_input(&self) -> bool {
        !self.action_dispatched && !self.motion.is_closing()
    }

    pub fn is_close_scheduled(&self) -> bool {
        self.close_scheduled
    }

    pub fn reopen_at_anchor(
        &mut self,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        slide_from_top: bool,
        reduce_motion: bool,
    ) -> (i32, u8) {
        let next_sf = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            self.scale_factor
        };
        self.action_dispatched = false;
        self.on_exit_complete = None;
        self.anchor_y_spring = SpringState {
            position: 0.0,
            velocity: 0.0,
        };
        self.anchor_y_settled = true;
        self.anchor_y_was_animating = false;
        self.target_x_px = target_left_px;
        self.target_y_px = target_top_px;
        self.scale_factor = next_sf;
        self.slide_sign = if slide_from_top { -1.0 } else { 1.0 };
        self.motion.reopen(Instant::now(), reduce_motion);
        let phase = self.motion.current_phase();
        let y_offset_px = (1.0 - phase) * MODAL_SLIDE_OFFSET_PX * self.slide_sign;
        let y_px = self.target_y_px
            + vetra_core::num::f32_to_i32((y_offset_px * self.scale_factor).round());
        let scrim_factor = vetra_core::num::f32_to_u8((phase * 255.0).round().clamp(0.0, 255.0));
        self.last_synced = None;
        (y_px, scrim_factor)
    }

    pub fn try_dispatch_action(&mut self) -> bool {
        if !self.can_accept_input() {
            return false;
        }
        self.action_dispatched = true;
        true
    }

    pub fn disarm_exit_callback(&mut self) {
        self.on_exit_complete = None;
    }

    pub fn begin_exit<V: 'static>(
        &mut self,
        scrim_hwnd_raw: usize,
        on_exit_complete: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> (bool, usize) {
        self.action_dispatched = true;
        if scrim_hwnd_raw != 0 {
            self.scrim_hwnd_raw = scrim_hwnd_raw;
        }
        if self.popup_hwnd_raw == 0 {
            self.popup_hwnd_raw = raw_window_hwnd_usize(window);
        }
        let reduce_motion = cx.reduce_motion();
        let _ = self.motion.begin_close(Instant::now(), reduce_motion);
        let frame = self.motion.step(Instant::now(), reduce_motion);
        if frame.should_close {
            self.on_exit_complete = None;
            return (false, self.popup_hwnd_raw);
        }
        self.on_exit_complete = Some(on_exit_complete);
        self.last_synced = None;
        window.refresh();
        cx.notify();
        (true, self.popup_hwnd_raw)
    }

    pub fn step_in_render<V: 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> ModalMotionFrame {
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let frame = self.motion.step(now, reduce_motion);
        if frame.should_close {
            if !self.close_scheduled {
                self.close_scheduled = true;
                let cb = self.on_exit_complete.take();
                let handle = window.window_handle();
                cx.spawn(async move |_, cx| {
                    let _ = handle.update(cx, |_, win, _| {
                        crate::platform::remove_gpui_window_cleanly(win);
                    });
                    if let Some(cb) = cb {
                        cx.update(|app| cb(app));
                    }
                })
                .detach();
            }
            return frame;
        }

        if reduce_motion {
            self.anchor_y_spring = SpringState {
                position: 0.0,
                velocity: 0.0,
            };
            self.anchor_y_settled = true;
            self.anchor_y_was_animating = false;
        } else if !self.anchor_y_settled {
            let raw_dt = now
                .saturating_duration_since(self.anchor_y_updated_at)
                .as_secs_f32()
                .min(0.05);
            let dt = if self.anchor_y_was_animating {
                raw_dt
            } else {
                raw_dt.min(1.0 / 60.0)
            };
            self.anchor_y_updated_at = now;
            if dt > 0.0 {
                let cfg = modal_enter_spring();
                self.anchor_y_spring = cfg.step(self.anchor_y_spring, 0.0, dt);
                if cfg.is_settled(self.anchor_y_spring, 0.0, 0.35) {
                    self.anchor_y_spring = SpringState {
                        position: 0.0,
                        velocity: 0.0,
                    };
                    self.anchor_y_settled = true;
                }
            }
            self.anchor_y_was_animating = !self.anchor_y_settled && dt > 0.0;
        }

        if self.host_attached {
            let total_y_offset =
                frame.y_offset_px * self.slide_sign + self.anchor_y_spring.position;
            let y_px = self.target_y_px
                + vetra_core::num::f32_to_i32((total_y_offset * self.scale_factor).round());
            let scrim_factor =
                vetra_core::num::f32_to_u8((frame.phase * 255.0).round().clamp(0.0, 255.0));
            let key = (y_px, scrim_factor);
            if self.last_synced != Some(key) {
                self.last_synced = Some(key);
                let popup_hwnd = self.popup_hwnd_raw;
                let scrim_hwnd = self.scrim_hwnd_raw;
                let x_px = self.target_x_px;
                let bg_test = self.background_test;
                cx.foreground_executor()
                    .spawn(async move {
                        sync_modal_overlay_hwnds(
                            popup_hwnd,
                            scrim_hwnd,
                            x_px,
                            y_px,
                            scrim_factor,
                            bg_test,
                        );
                    })
                    .detach();
            }
        }

        if frame.animating || !self.anchor_y_settled {
            window.request_animation_frame();
        }
        frame
    }
}

pub struct ModalConfirmDialogView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    spec: ModalConfirmSpec,
    focused_button: usize,
    overlay: ModalOverlayDriver,
}

pub type CloseConfirmDialogView = ModalConfirmDialogView;

impl ModalConfirmDialogView {
    pub fn new(
        palette: &UiPalette,
        spec: ModalConfirmSpec,
        slide_from_top: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let total = 1 + spec.actions.len();
        let focused_button = spec.initial_focus.min(total.saturating_sub(1));
        let overlay =
            ModalOverlayDriver::with_top_slide(window, cx.reduce_motion(), slide_from_top);
        Self {
            focus_handle,
            palette: *palette,
            spec,
            focused_button,
            overlay,
        }
    }

    pub fn focus_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.can_accept_input() {
            self.focus_handle.focus(window, cx);
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "modal overlay host attachment takes explicit parent HWND, bounds, and callbacks"
    )]
    pub fn attach_host_overlay(
        &mut self,
        popup_hwnd_raw: usize,
        scrim_hwnd_raw: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        background_test: bool,
        cx: &mut Context<Self>,
    ) {
        self.overlay.attach_host(
            popup_hwnd_raw,
            scrim_hwnd_raw,
            target_left_px,
            target_top_px,
            scale_factor,
            background_test,
            cx.reduce_motion(),
        );
    }

    pub fn begin_exit_animation(
        &mut self,
        scrim_hwnd_raw: usize,
        on_exit_complete: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (bool, usize) {
        self.overlay
            .begin_exit(scrim_hwnd_raw, on_exit_complete, window, cx)
    }

    pub fn disarm_exit_callback(&mut self) {
        self.overlay.disarm_exit_callback();
    }
}

impl Render for ModalConfirmDialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.overlay.can_accept_input() && !self.focus_handle.is_focused(window) {
            self.focus_handle.focus(window, cx);
        }
        let frame = self.overlay.step_in_render(window, cx);
        let closing = !self.overlay.can_accept_input();
        let p = self.palette;
        let total_buttons = 1 + self.spec.actions.len();
        let focused_btn = self.focused_button.min(total_buttons.saturating_sub(1));
        let on_cancel = self.spec.on_cancel.clone();
        let on_cancel_key = on_cancel.clone();
        let key_actions: Vec<ModalAppCallback> = self
            .spec
            .actions
            .iter()
            .map(|a| a.on_confirm.clone())
            .collect();

        let cancel_btn = Button::new(self.spec.cancel_id, self.spec.cancel_label.clone())
            .palette(p)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Md)
            .focused(focused_btn == 0)
            .on_click(cx.listener(move |this, _, _window, cx| {
                if this.overlay.try_dispatch_action() {
                    on_cancel(cx);
                }
            }));

        let weak_entity = cx.entity().downgrade();
        let mut shell = DialogShell::new(
            self.spec.dialog_id,
            self.focus_handle.clone(),
            self.spec.title.clone(),
        )
        .description(self.spec.message.clone())
        .palette(p)
        .phase(frame.phase)
        .closing(closing)
        .on_key_down(move |event: &KeyDownEvent, _window, cx| {
            let ks = &event.keystroke;
            let has_mods = ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt;
            let current = weak_entity
                .read_with(cx, |this, _| this.focused_button)
                .unwrap_or(0);
            let Some(outcome) = resolve_modal_confirm_key(
                current,
                total_buttons,
                &ks.key,
                ks.modifiers.shift,
                has_mods,
            ) else {
                return;
            };
            cx.stop_propagation();
            match outcome {
                ModalConfirmKeyOutcome::Focus(next) => {
                    let _ = weak_entity.update(cx, |this, cx| {
                        if this.overlay.can_accept_input() {
                            this.focused_button = next;
                            cx.notify();
                        }
                    });
                }
                ModalConfirmKeyOutcome::Cancel => {
                    let allowed = weak_entity
                        .update(cx, |this, _| this.overlay.try_dispatch_action())
                        .unwrap_or(false);
                    if allowed {
                        on_cancel_key(cx);
                    }
                }
                ModalConfirmKeyOutcome::Trigger(target) => {
                    let allowed = weak_entity
                        .update(cx, |this, _| this.overlay.try_dispatch_action())
                        .unwrap_or(false);
                    if allowed {
                        if target == 0 {
                            on_cancel_key(cx);
                        } else if let Some(cb) = key_actions.get(target - 1) {
                            cb(cx);
                        }
                    }
                }
            }
        })
        .footer_action(cancel_btn);

        for (idx, action) in self.spec.actions.iter().enumerate() {
            let slot = idx + 1;
            let cb = action.on_confirm.clone();
            let btn = Button::new(action.id, action.label.clone())
                .palette(p)
                .variant(action.variant)
                .size(ButtonSize::Md)
                .focused(focused_btn == slot)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    if this.overlay.try_dispatch_action() {
                        cb(cx);
                    }
                }));
            shell = shell.footer_action(btn);
        }

        shell
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_y_offset_slides_down_from_toolbar_when_top_anchored_and_up_when_centered() {
        assert_eq!(
            ModalOverlayDriver::initial_y_offset_for_direction(false, true),
            -MODAL_SLIDE_OFFSET_PX
        );
        assert_eq!(
            ModalOverlayDriver::initial_y_offset_for_direction(false, false),
            MODAL_SLIDE_OFFSET_PX
        );
        assert_eq!(
            ModalOverlayDriver::initial_y_offset_for_direction(true, true),
            0.0
        );
        assert_eq!(
            ModalOverlayDriver::initial_y_offset_for_direction(true, false),
            0.0
        );
    }

    #[test]
    fn compute_modal_confirm_layout_places_page_dialogs_below_toolbar_and_window_dialogs_centered()
    {
        let (x_win, y_win, slide_win) = compute_modal_confirm_layout(
            ModalConfirmPlacement::WindowCenter,
            1200.0,
            800.0,
            96.0,
            420.0,
            172.0,
        );
        assert_eq!(x_win, 390.0);
        assert_eq!(y_win, 314.0);
        assert!(!slide_win);

        let (x_top, y_top, slide_top) = compute_modal_confirm_layout(
            ModalConfirmPlacement::PageDialog,
            1200.0,
            800.0,
            96.0,
            420.0,
            172.0,
        );
        assert_eq!(x_top, 390.0);
        assert_eq!(y_top, compute_js_dialog_local_y(96.0, 704.0, 172.0));
        assert!(slide_top);
    }
}
