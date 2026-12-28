use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Render, ScrollHandle, SharedString, TextRun, Window, div, prelude::*, px,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{
    JS_DIALOG_MAX_MESSAGE_VIEWPORT_HEIGHT_PX, JsDialogFocusTarget, JsDialogKeyModifiers,
    JsDialogKeyOutcome, JsDialogKind, JsDialogLayoutMetrics, JsDialogRequest, JsDialogResponse,
    Language, TextInputState, compute_js_dialog_layout, format_js_dialog_title, format_shortcut,
    initial_js_dialog_focus, js_dialog_focus_order, map_key_to_us_qwerty,
    resolve_js_dialog_fallback_shortcut, resolve_js_dialog_key,
};

use crate::dialogs::ModalOverlayDriver;
use crate::motion::{InteractiveMotion, effects_fast_spring, lerp_hsla};
use crate::text_input::{TextInputController, TextInputKeyOutcome, text_drag_capture_canvas};
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, Checkbox, DialogShell, FLUENT_SCROLLBAR_THICKNESS_PX,
    SmoothScrollHandle, TextField, UiLabel, UiPalette, VerticalScrollbar,
};

const JS_DIALOG_MESSAGE_FONT_SIZE_PX: f32 = 13.5;
const JS_DIALOG_MESSAGE_LINE_HEIGHT_PX: f32 = 20.0;
const JS_DIALOG_HORIZONTAL_PADDING_PX: f32 = 36.0;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JsDialogDraft {
    pub prompt_input: Option<TextInputState>,
    pub suppress_additional: bool,
    pub focused_target: Option<JsDialogFocusTarget>,
    pub message_scroll_top_px: i32,
}

pub type JsDialogResponseHandler = Rc<dyn Fn(JsDialogResponse, &mut App)>;
pub type JsDialogShortcutHandler = Rc<dyn Fn(String, &mut App)>;
pub type JsDialogActivatedHandler = Rc<dyn Fn(&mut App)>;
pub type JsDialogWindowCloseHandler = Rc<dyn Fn(&mut App)>;

#[derive(Clone)]
pub struct JsDialogHostCallbacks {
    pub respond: JsDialogResponseHandler,
    pub shortcut: JsDialogShortcutHandler,
    pub activated: JsDialogActivatedHandler,
    pub close_window: JsDialogWindowCloseHandler,
}

fn resolve_state_from_draft(
    request: &JsDialogRequest,
    draft: JsDialogDraft,
    now: Instant,
) -> (JsDialogFocusTarget, Option<TextInputController>, bool, f32) {
    let valid_targets = js_dialog_focus_order(&request.kind, request.can_suppress);
    let focused_target = draft
        .focused_target
        .filter(|target| valid_targets.contains(target))
        .unwrap_or_else(|| initial_js_dialog_focus(&request.kind));
    let prompt_ctrl = match &request.kind {
        JsDialogKind::Prompt { default_text } => {
            if let Some(saved_input) = draft.prompt_input {
                let mut ctrl = TextInputController::new("", now);
                ctrl.input = saved_input;
                ctrl.focused = focused_target == JsDialogFocusTarget::PromptInput;
                ctrl.caret_active_at = now;
                Some(ctrl)
            } else {
                let mut ctrl = TextInputController::new(default_text.clone(), now);
                ctrl.focus_select_all(now);
                if focused_target != JsDialogFocusTarget::PromptInput {
                    ctrl.blur();
                }
                Some(ctrl)
            }
        }
        JsDialogKind::Alert | JsDialogKind::Confirm => None,
    };
    let suppress_additional = request.can_suppress && draft.suppress_additional;
    let scroll_top_px = vetra_core::num::i32_to_f32(draft.message_scroll_top_px.max(0));
    (
        focused_target,
        prompt_ctrl,
        suppress_additional,
        scroll_top_px,
    )
}

fn measure_wrapped_message_height(window: &Window, message: &str, wrap_width_px: f32) -> f32 {
    if message.is_empty() {
        return 0.0;
    }
    let wrap_w = wrap_width_px.max(80.0);
    let text_style = window.text_style();
    let mut total_lines = 0usize;

    for raw_para in message.split('\n') {
        let para = raw_para.strip_suffix('\r').unwrap_or(raw_para);
        if para.is_empty() {
            total_lines += 1;
            continue;
        }
        let shared: SharedString = para.to_string().into();
        let run = TextRun {
            len: shared.len(),
            font: text_style.font(),
            color: text_style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            shared,
            px(JS_DIALOG_MESSAGE_FONT_SIZE_PX),
            &[run],
            None,
        );
        let full_w = f32::from(line.width);
        if full_w <= wrap_w {
            total_lines += 1;
            continue;
        }

        let mut lines_in_para = 1usize;
        let mut line_start_x = 0.0_f32;
        let mut idx = 0usize;
        let bytes = para.as_bytes();
        while idx < bytes.len() {
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx >= bytes.len() {
                break;
            }
            let w_start = idx;
            while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            let w_end = idx;
            let word_start_x = f32::from(line.x_for_index(w_start));
            let word_end_x = f32::from(line.x_for_index(w_end));
            let word_w = (word_end_x - word_start_x).max(0.0);

            if word_end_x - line_start_x > wrap_w {
                if word_start_x > line_start_x + 0.5 {
                    lines_in_para += 1;
                    line_start_x = word_start_x;
                }
                if word_w > wrap_w {
                    let span = (word_end_x - line_start_x).max(0.0);
                    let wrapped = vetra_core::num::f32_to_usize((span / wrap_w).ceil().max(1.0));
                    lines_in_para += wrapped.saturating_sub(1);
                    let rem = span % wrap_w;
                    line_start_x = if rem > 0.01 {
                        word_end_x - rem
                    } else {
                        word_end_x
                    };
                }
            }
        }
        total_lines += lines_in_para.max(1);
    }

    vetra_core::num::usize_to_f32(total_lines) * JS_DIALOG_MESSAGE_LINE_HEIGHT_PX
}

pub fn resolve_js_dialog_metrics_for_window(
    window: &Window,
    request: &JsDialogRequest,
    avail_viewport_width_px: f32,
    avail_viewport_height_px: f32,
    prefers_overlay_scrollbars: bool,
) -> JsDialogLayoutMetrics {
    let probe = compute_js_dialog_layout(
        &request.kind,
        request.can_suppress,
        0.0,
        avail_viewport_width_px,
        avail_viewport_height_px,
    );
    let inner_w = (probe.width_px - JS_DIALOG_HORIZONTAL_PADDING_PX).max(100.0);
    let mut measured_h = measure_wrapped_message_height(window, &request.message, inner_w);
    if !prefers_overlay_scrollbars && measured_h > JS_DIALOG_MAX_MESSAGE_VIEWPORT_HEIGHT_PX {
        let scroll_inner_w = (inner_w - FLUENT_SCROLLBAR_THICKNESS_PX - 4.0).max(80.0);
        measured_h = measure_wrapped_message_height(window, &request.message, scroll_inner_w);
    }
    compute_js_dialog_layout(
        &request.kind,
        request.can_suppress,
        measured_h,
        avail_viewport_width_px,
        avail_viewport_height_px,
    )
}

pub struct JsDialogView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    request: JsDialogRequest,
    focused_target: JsDialogFocusTarget,
    prompt_ctrl: Option<TextInputController>,
    suppress_additional: bool,
    chrome_focus_override: bool,
    metrics: JsDialogLayoutMetrics,
    prefers_overlay_scrollbars: bool,
    msg_scroll: ScrollHandle,
    msg_smooth_scroll: SmoothScrollHandle,
    callbacks: JsDialogHostCallbacks,
    overlay: ModalOverlayDriver,
}

impl JsDialogView {
    #[expect(
        clippy::too_many_arguments,
        reason = "JS dialog view wires dialog state, host anchor geometry, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        request: JsDialogRequest,
        draft: JsDialogDraft,
        metrics: JsDialogLayoutMetrics,
        slide_from_top: bool,
        prefers_overlay_scrollbars: bool,
        callbacks: JsDialogHostCallbacks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let now = Instant::now();
        let (focused_target, prompt_ctrl, suppress_additional, scroll_top_px) =
            resolve_state_from_draft(&request, draft, now);
        let msg_scroll = ScrollHandle::new();
        if scroll_top_px > 0.5 {
            msg_scroll.set_offset(gpui::point(px(0.0), px(-scroll_top_px)));
        }
        let overlay =
            ModalOverlayDriver::with_top_slide(window, cx.reduce_motion(), slide_from_top);

        let on_close_win = callbacks.close_window.clone();
        window.on_window_should_close(cx, move |_win, cx| {
            (on_close_win)(cx);
            false
        });

        cx.observe_window_activation(window, |this, win, cx| {
            if win.is_window_active() && this.overlay.can_accept_input() {
                let was_override = std::mem::replace(&mut this.chrome_focus_override, false);
                if this.focused_target == JsDialogFocusTarget::PromptInput
                    && let Some(ref mut ctrl) = this.prompt_ctrl
                {
                    ctrl.focused = true;
                    ctrl.caret_active_at = Instant::now();
                }
                (this.callbacks.activated)(cx);
                if was_override {
                    cx.notify();
                }
            }
        })
        .detach();

        Self {
            focus_handle,
            palette: *palette,
            language,
            request,
            focused_target,
            prompt_ctrl,
            suppress_additional,
            chrome_focus_override: false,
            metrics,
            prefers_overlay_scrollbars,
            msg_scroll,
            msg_smooth_scroll: SmoothScrollHandle::default(),
            callbacks,
            overlay,
        }
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_chrome_focus_override(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.chrome_focus_override != active {
            self.chrome_focus_override = active;
            if !active
                && self.focused_target == JsDialogFocusTarget::PromptInput
                && let Some(ref mut ctrl) = self.prompt_ctrl
            {
                ctrl.focused = true;
                ctrl.caret_active_at = Instant::now();
            }
            cx.notify();
        }
    }

    pub fn snapshot_draft(&self) -> JsDialogDraft {
        let scroll_top_px = if self.metrics.message_needs_scroll {
            vetra_core::num::f32_to_i32((-f32::from(self.msg_scroll.offset().y)).round().max(0.0))
        } else {
            0
        };
        JsDialogDraft {
            prompt_input: self.prompt_ctrl.as_ref().map(|ctrl| ctrl.input.clone()),
            suppress_additional: self.suppress_additional,
            focused_target: Some(self.focused_target),
            message_scroll_top_px: scroll_top_px,
        }
    }

    pub fn focus_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.can_accept_input() {
            self.chrome_focus_override = false;
            self.focus_handle.focus(window, cx);
            if self.focused_target == JsDialogFocusTarget::PromptInput
                && let Some(ref mut ctrl) = self.prompt_ctrl
            {
                ctrl.focused = true;
                ctrl.caret_active_at = Instant::now();
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "JS dialog view wires dialog state, host anchor geometry, and callbacks"
    )]
    pub fn replace_dialog(
        &mut self,
        palette: &UiPalette,
        language: Language,
        request: JsDialogRequest,
        draft: JsDialogDraft,
        metrics: JsDialogLayoutMetrics,
        prefers_overlay_scrollbars: bool,
        on_respond: JsDialogResponseHandler,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        slide_from_top: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(i32, u8)> {
        if self.overlay.is_close_scheduled() {
            return None;
        }
        let now = Instant::now();
        let (focused_target, prompt_ctrl, suppress_additional, scroll_top_px) =
            resolve_state_from_draft(&request, draft, now);
        self.palette = *palette;
        self.language = language;
        self.request = request;
        self.focused_target = focused_target;
        self.prompt_ctrl = prompt_ctrl;
        self.suppress_additional = suppress_additional;
        self.chrome_focus_override = false;
        self.metrics = metrics;
        self.prefers_overlay_scrollbars = prefers_overlay_scrollbars;
        self.callbacks.respond = on_respond;
        self.msg_smooth_scroll = SmoothScrollHandle::default();
        self.msg_scroll
            .set_offset(gpui::point(px(0.0), px(-scroll_top_px)));
        let (y_px, scrim_factor) = self.overlay.reopen_at_anchor(
            target_left_px,
            target_top_px,
            scale_factor,
            slide_from_top,
            cx.reduce_motion(),
        );
        self.focus_dialog(window, cx);
        window.refresh();
        cx.notify();
        Some((y_px, scrim_factor))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "JS dialog view wires dialog state, host anchor geometry, and callbacks"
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

    #[expect(
        clippy::too_many_arguments,
        reason = "JS dialog view wires dialog state, host anchor geometry, and callbacks"
    )]
    pub fn sync_host_anchor(
        &mut self,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        slide_from_top: bool,
        animate_y: bool,
        metrics: JsDialogLayoutMetrics,
        cx: &mut Context<Self>,
    ) {
        self.metrics = metrics;
        self.overlay.update_host_anchor_with_direction(
            target_left_px,
            target_top_px,
            scale_factor,
            slide_from_top,
            animate_y,
            cx.reduce_motion(),
        );
        cx.notify();
    }

    pub fn begin_exit_animation(
        &mut self,
        scrim_hwnd_raw: usize,
        on_exit_complete: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (bool, usize) {
        if let Some(ref mut ctrl) = self.prompt_ctrl {
            ctrl.blur();
        }
        self.overlay
            .begin_exit(scrim_hwnd_raw, on_exit_complete, window, cx)
    }

    pub fn disarm_exit_callback(&mut self) {
        self.overlay.disarm_exit_callback();
    }

    fn build_response(&self, confirmed: bool) -> JsDialogResponse {
        let user_input = if confirmed {
            self.prompt_ctrl
                .as_ref()
                .map(|ctrl| ctrl.input.text().to_string())
        } else {
            None
        };
        JsDialogResponse {
            confirmed: match self.request.kind {
                JsDialogKind::Alert => true,
                JsDialogKind::Confirm | JsDialogKind::Prompt { .. } => confirmed,
            },
            user_input,
            suppress_additional: self.request.can_suppress && self.suppress_additional,
        }
    }

    fn set_focused_target(&mut self, next: JsDialogFocusTarget) {
        self.focused_target = next;
        if let Some(ref mut ctrl) = self.prompt_ctrl {
            if next == JsDialogFocusTarget::PromptInput {
                ctrl.focused = true;
                ctrl.caret_active_at = Instant::now();
            } else {
                ctrl.blur();
            }
        }
    }

    fn dispatch_confirm(&mut self, cx: &mut App) {
        if self.overlay.try_dispatch_action() {
            if let Some(ref mut ctrl) = self.prompt_ctrl {
                ctrl.blur();
            }
            let resp = self.build_response(true);
            (self.callbacks.respond)(resp, cx);
        }
    }

    fn dispatch_cancel(&mut self, cx: &mut App) {
        if self.overlay.try_dispatch_action() {
            if let Some(ref mut ctrl) = self.prompt_ctrl {
                ctrl.blur();
            }
            let resp = self.build_response(false);
            (self.callbacks.respond)(resp, cx);
        }
    }

    fn scroll_message_by(&self, delta_y_px: f32, reduce_motion: bool, window: &mut Window) {
        if !self.metrics.message_needs_scroll {
            return;
        }
        let max_y = f32::from(self.msg_scroll.max_offset().y).max(0.0);
        if max_y <= 0.5 {
            return;
        }
        let cur_y = (-f32::from(self.msg_scroll.offset().y)).clamp(0.0, max_y);
        let next_y = (cur_y + delta_y_px).clamp(0.0, max_y);
        let _ = reduce_motion;
        self.msg_scroll
            .set_offset(gpui::point(px(0.0), px(-next_y)));
        window.refresh();
    }

    fn try_handle_message_scroll_key(
        &mut self,
        canonical: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let page_step = (self.metrics.message_viewport_height_px - 24.0).max(40.0);
        let delta = match canonical {
            "up" => -28.0,
            "down" => 28.0,
            "pageup" => -page_step,
            "pagedown" => page_step,
            _ => return false,
        };
        cx.stop_propagation();
        self.scroll_message_by(delta, cx.reduce_motion(), window);
        cx.notify();
        true
    }

    fn handle_dialog_key_outcome(
        &mut self,
        outcome: JsDialogKeyOutcome,
        event: &KeyDownEvent,
        canonical: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        match outcome {
            JsDialogKeyOutcome::PassToTextInput => {
                let Some(ref mut ctrl_input) = self.prompt_ctrl else {
                    return false;
                };
                match ctrl_input.handle_key_down(event, canonical, cx) {
                    TextInputKeyOutcome::Ignored => false,
                    TextInputKeyOutcome::Handled | TextInputKeyOutcome::TextChanged => {
                        cx.stop_propagation();
                        cx.notify();
                        true
                    }
                    TextInputKeyOutcome::Submitted => {
                        cx.stop_propagation();
                        self.dispatch_confirm(cx);
                        true
                    }
                    TextInputKeyOutcome::Escaped => {
                        cx.stop_propagation();
                        self.dispatch_cancel(cx);
                        true
                    }
                }
            }
            JsDialogKeyOutcome::Focus(next) => {
                cx.stop_propagation();
                self.set_focused_target(next);
                cx.notify();
                true
            }
            JsDialogKeyOutcome::ToggleSuppress => {
                cx.stop_propagation();
                if self.request.can_suppress {
                    self.suppress_additional = !self.suppress_additional;
                    cx.notify();
                }
                true
            }
            JsDialogKeyOutcome::Confirm => {
                cx.stop_propagation();
                self.dispatch_confirm(cx);
                true
            }
            JsDialogKeyOutcome::Cancel => {
                cx.stop_propagation();
                self.dispatch_cancel(cx);
                true
            }
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.overlay.can_accept_input() {
            cx.stop_propagation();
            return;
        }
        self.chrome_focus_override = false;
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let has_mods = ctrl || ks.modifiers.alt;
        let canonical =
            map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_ascii_lowercase());

        if self.metrics.message_needs_scroll
            && self.focused_target != JsDialogFocusTarget::PromptInput
            && !has_mods
            && !ks.modifiers.shift
            && self.try_handle_message_scroll_key(&canonical, window, cx)
        {
            return;
        }

        if let Some(outcome) = resolve_js_dialog_key(
            self.focused_target,
            &self.request.kind,
            self.request.can_suppress,
            &ks.key,
            ks.modifiers.shift,
            has_mods,
        ) && self.handle_dialog_key_outcome(outcome, event, &canonical, cx)
        {
            return;
        }

        if format_shortcut(ctrl, ks.modifiers.shift, ks.modifiers.alt, &ks.key).is_some() {
            cx.stop_propagation();
            if let Some(shortcut) = resolve_js_dialog_fallback_shortcut(
                JsDialogKeyModifiers {
                    ctrl_or_platform: ctrl,
                    shift: ks.modifiers.shift,
                    alt: ks.modifiers.alt,
                },
                &ks.key,
                event.is_held,
            ) {
                (self.callbacks.shortcut)(shortcut, cx);
            }
        }
    }

    fn render_message_section(&self) -> Option<impl IntoElement> {
        if self.request.message.is_empty() || self.metrics.message_viewport_height_px <= 0.0 {
            return None;
        }
        let p = self.palette;
        let mut paragraphs = div().w_full().flex().flex_col();
        for raw_para in self.request.message.split('\n') {
            let para = raw_para.strip_suffix('\r').unwrap_or(raw_para);
            if para.is_empty() {
                paragraphs =
                    paragraphs.child(div().w_full().h(px(JS_DIALOG_MESSAGE_LINE_HEIGHT_PX)));
            } else {
                paragraphs = paragraphs.child(
                    div()
                        .w_full()
                        .text_size(px(JS_DIALOG_MESSAGE_FONT_SIZE_PX))
                        .line_height(px(JS_DIALOG_MESSAGE_LINE_HEIGHT_PX))
                        .text_color(p.text_muted)
                        .child(UiLabel::new(para.to_string())),
                );
            }
        }

        let msg_h = self.metrics.message_viewport_height_px;
        if self.metrics.message_needs_scroll {
            let gutter = if self.prefers_overlay_scrollbars {
                0.0
            } else {
                FLUENT_SCROLLBAR_THICKNESS_PX + 4.0
            };
            Some(
                div()
                    .relative()
                    .w_full()
                    .h(px(msg_h))
                    .child(
                        div()
                            .id("js-dialog-message-scroll")
                            .w_full()
                            .h_full()
                            .pr(px(gutter))
                            .overflow_y_scroll()
                            .track_scroll(&self.msg_scroll)
                            .child(paragraphs),
                    )
                    .child(
                        VerticalScrollbar::new(
                            "js-dialog-message-scrollbar",
                            self.msg_scroll.clone(),
                        )
                        .smooth_scroll(self.msg_smooth_scroll.clone())
                        .overlay(self.prefers_overlay_scrollbars)
                        .palette(p),
                    )
                    .into_any_element(),
            )
        } else {
            Some(
                div()
                    .w_full()
                    .h(px(msg_h))
                    .overflow_hidden()
                    .child(paragraphs)
                    .into_any_element(),
            )
        }
    }

    fn render_prompt_field(
        &self,
        show_focus: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let ctrl = self.prompt_ctrl.as_ref()?;
        let p = self.palette;
        let prompt_focused =
            show_focus && self.focused_target == JsDialogFocusTarget::PromptInput && ctrl.focused;
        let val: SharedString = ctrl.input.text().to_string().into();
        let cursor = ctrl.input.cursor();
        let selection = ctrl.input.selected_range();
        let caret_at = ctrl.caret_active_at;
        let line_cell = ctrl.shaped_line.clone();
        let origin_cell = ctrl.text_origin_x.clone();

        let weak_md = cx.entity().downgrade();
        let weak_clr = cx.entity().downgrade();
        Some(
            TextField::new("js-dialog-prompt-input", val)
                .surface_control(true)
                .focused(prompt_focused)
                .cursor(cursor)
                .selection(selection)
                .caret_active_at(caret_at)
                .text_metrics(line_cell, origin_cell)
                .palette(p)
                .on_mouse_down(move |ev: &MouseDownEvent, _win, cx| {
                    cx.stop_propagation();
                    let _ = weak_md.update(cx, |this, cx| {
                        if !this.overlay.can_accept_input() {
                            return;
                        }
                        this.chrome_focus_override = false;
                        this.focused_target = JsDialogFocusTarget::PromptInput;
                        if let Some(ref mut ctrl) = this.prompt_ctrl {
                            ctrl.handle_mouse_down(
                                f32::from(ev.position.x),
                                ev.click_count,
                                ev.modifiers.shift,
                                Instant::now(),
                            );
                        }
                        cx.notify();
                    });
                })
                .on_clear(move |_, _win, cx| {
                    let _ = weak_clr.update(cx, |this, cx| {
                        if !this.overlay.can_accept_input() {
                            return;
                        }
                        this.chrome_focus_override = false;
                        this.focused_target = JsDialogFocusTarget::PromptInput;
                        if let Some(ref mut ctrl) = this.prompt_ctrl {
                            ctrl.focused = true;
                            ctrl.stop_dragging();
                            ctrl.input.set_text("");
                            ctrl.caret_active_at = Instant::now();
                        }
                        cx.notify();
                    });
                }),
        )
    }

    fn render_suppress_checkbox_row(
        &self,
        show_focus: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.request.can_suppress {
            return None;
        }
        let p = self.palette;
        let checked = self.suppress_additional;
        let checkbox_focused =
            show_focus && self.focused_target == JsDialogFocusTarget::SuppressCheckbox;
        let suppress_text = self.language.strings().js_dialog_suppress_additional;
        let weak_cb = cx.entity().downgrade();
        let weak_lbl = cx.entity().downgrade();
        let checkbox = Checkbox::new("js-dialog-suppress-checkbox", checked)
            .focused(checkbox_focused)
            .palette(p)
            .on_click(move |_, _win, cx| {
                let _ = weak_cb.update(cx, |this, cx| {
                    if this.overlay.can_accept_input() {
                        this.chrome_focus_override = false;
                        this.set_focused_target(JsDialogFocusTarget::SuppressCheckbox);
                        this.suppress_additional = !this.suppress_additional;
                        cx.notify();
                    }
                });
            });
        let label = InteractiveMotion::new("js-dialog-suppress-label", move |lbl_frame| {
            let blend = lbl_frame.hover.max(lbl_frame.active);
            let color = lerp_hsla(p.text_primary, p.text_strong, blend);
            let weak_click = weak_lbl.clone();
            div()
                .id("js-dialog-suppress-label")
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(color)
                .cursor_default()
                .on_click(move |_, _win, cx| {
                    let _ = weak_click.update(cx, |this, cx| {
                        if this.overlay.can_accept_input() {
                            this.chrome_focus_override = false;
                            this.set_focused_target(JsDialogFocusTarget::SuppressCheckbox);
                            this.suppress_additional = !this.suppress_additional;
                            cx.notify();
                        }
                    });
                })
                .child(UiLabel::new(suppress_text))
        })
        .active(checkbox_focused)
        .pressable(false)
        .hover_spring(Some(effects_fast_spring()))
        .active_spring(Some(effects_fast_spring()));
        Some(
            div()
                .w_full()
                .h(px(22.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(checkbox)
                .child(label),
        )
    }

    fn render_drag_capture_layer(cx: &mut Context<Self>) -> impl IntoElement {
        let weak_move = cx.entity().downgrade();
        let weak_up = cx.entity().downgrade();
        div()
            .absolute()
            .left_0()
            .top_0()
            .size(px(0.0))
            .child(text_drag_capture_canvas(
                move |ev, _win, cx| {
                    let ex = f32::from(ev.position.x);
                    let ey = f32::from(ev.position.y);
                    if ev.pressed_button.is_none()
                        && ex == crate::widgets::OFF_WINDOW_CURSOR_COORD
                        && ey == crate::widgets::OFF_WINDOW_CURSOR_COORD
                    {
                        return;
                    }
                    let _ = weak_move.update(cx, |this, cx| {
                        if let Some(ref mut ctrl) = this.prompt_ctrl {
                            if ev.pressed_button == Some(MouseButton::Left) {
                                if ctrl.handle_drag_move(ex, Instant::now()) {
                                    cx.notify();
                                }
                            } else {
                                ctrl.stop_dragging();
                            }
                        }
                    });
                },
                move |_ev, _win, cx| {
                    let _ = weak_up.update(cx, |this, _cx| {
                        if let Some(ref mut ctrl) = this.prompt_ctrl {
                            ctrl.stop_dragging();
                        }
                    });
                },
            ))
    }
    fn attach_prompt_drag_handlers(root: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        root.on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _win, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                if let Some(ref mut ctrl) = this.prompt_ctrl
                    && ctrl.handle_drag_move(f32::from(ev.position.x), Instant::now())
                {
                    cx.notify();
                }
            } else if let Some(ref mut ctrl) = this.prompt_ctrl
                && ctrl.is_dragging()
            {
                let ex = f32::from(ev.position.x);
                let ey = f32::from(ev.position.y);
                if ex != crate::widgets::OFF_WINDOW_CURSOR_COORD
                    || ey != crate::widgets::OFF_WINDOW_CURSOR_COORD
                {
                    ctrl.stop_dragging();
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _win, _cx| {
                if let Some(ref mut ctrl) = this.prompt_ctrl {
                    ctrl.stop_dragging();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, _win, _cx| {
                if let Some(ref mut ctrl) = this.prompt_ctrl {
                    ctrl.stop_dragging();
                }
            }),
        )
    }
}

impl Render for JsDialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.overlay.can_accept_input() && !self.focus_handle.is_focused(window) {
            self.focus_handle.focus(window, cx);
        }
        let frame = self.overlay.step_in_render(window, cx);
        let closing = !self.overlay.can_accept_input();
        let show_focus = !closing && !self.chrome_focus_override;
        let p = self.palette;
        let strings = self.language.strings();
        let title = format_js_dialog_title(&self.request.origin_url, self.language);
        let focused_target = self.focused_target;

        let weak_key = cx.entity().downgrade();
        let mut shell = DialogShell::new("js-dialog", self.focus_handle.clone(), title)
            .body_gap(10.0)
            .palette(p)
            .phase(frame.phase)
            .closing(closing)
            .on_key_down(move |event: &KeyDownEvent, win, cx| {
                let _ = weak_key.update(cx, |this, cx| {
                    this.handle_key_down(event, win, cx);
                });
            });

        if let Some(message) = self.render_message_section() {
            shell = shell.child(message);
        }
        if let Some(field) = self.render_prompt_field(show_focus, cx) {
            shell = shell.child(field);
        }
        if let Some(row) = self.render_suppress_checkbox_row(show_focus, cx) {
            shell = shell.child(row);
        }

        if !matches!(self.request.kind, JsDialogKind::Alert) {
            let cancel_btn = Button::new("js-dialog-cancel", strings.close_confirm_cancel)
                .palette(p)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Md)
                .focused(show_focus && focused_target == JsDialogFocusTarget::CancelButton)
                .on_click(cx.listener(|this, _, _win, cx| {
                    this.dispatch_cancel(cx);
                }));
            shell = shell.footer_action(cancel_btn);
        }

        let ok_btn = Button::new("js-dialog-ok", strings.js_dialog_ok)
            .palette(p)
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Md)
            .focused(show_focus && focused_target == JsDialogFocusTarget::OkButton)
            .on_click(cx.listener(|this, _, _win, cx| {
                this.dispatch_confirm(cx);
            }));
        shell = shell.footer_action(ok_btn);

        let prompt_dragging = self
            .prompt_ctrl
            .as_ref()
            .is_some_and(TextInputController::is_dragging);
        let mut root =
            Self::attach_prompt_drag_handlers(div().relative().size_full().rounded(px(8.0)), cx)
                .child(shell);

        if prompt_dragging {
            root = root.child(Self::render_drag_capture_layer(cx));
        }

        root
    }
}
