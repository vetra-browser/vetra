use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, Render, SharedString, Task,
    TextRun, Window, div, prelude::*, px,
};
use std::rc::Rc;
use std::time::{Duration, Instant};
use vetra_core::{Language, map_key_to_us_qwerty};

use crate::motion::{
    FULLSCREEN_TOAST_HEIGHT_PX, FULLSCREEN_TOAST_TOP_OFFSET_PX, FullscreenToastMotion,
};
use crate::widgets::{
    IconButton, IconGlyph, MENU_POPUP_DEFAULT_WIDTH, MenuItem, PopupShell, TextLink, UiLabel,
    UiPalette, menu_popup_height, sync_window_hover_state,
};
use crate::{raw_window_hwnd_usize, sync_fullscreen_toast_hwnd};

pub const MENU_POPUP_WIDTH: f32 = MENU_POPUP_DEFAULT_WIDTH;
pub const MENU_POPUP_HEIGHT: f32 = menu_popup_height(2, 0);

pub const FULLSCREEN_TOAST_HEIGHT: f32 = FULLSCREEN_TOAST_HEIGHT_PX;
const FULLSCREEN_TOAST_TEXT_SIZE_PX: f32 = 14.0;
const FULLSCREEN_TOAST_CHROME_BUDGET_PX: f32 = 68.0;
const FULLSCREEN_TOAST_MIN_WIDTH_PX: f32 = 220.0;
const FULLSCREEN_TOAST_MAX_WIDTH_PX: f32 = 680.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FullscreenToastCopy {
    pub prefix: &'static str,
    pub action: &'static str,
    pub suffix: &'static str,
}

pub fn fullscreen_toast_copy(
    language: Language,
    is_content_fullscreen: bool,
) -> FullscreenToastCopy {
    let strings = language.strings();
    let prefix = if is_content_fullscreen {
        strings.fullscreen_exit_esc_prefix
    } else {
        strings.fullscreen_exit_f11_prefix
    };
    FullscreenToastCopy {
        prefix,
        action: strings.fullscreen_exit_action,
        suffix: strings.fullscreen_exit_suffix,
    }
}

pub fn measure_fullscreen_toast_width(copy: FullscreenToastCopy, window: &Window) -> f32 {
    let text_style = window.text_style();
    let mut text_width_px = 0.0_f32;
    for segment in [copy.prefix, copy.action, copy.suffix] {
        if segment.is_empty() {
            continue;
        }
        let text: SharedString = segment.into();
        let run = TextRun {
            len: text.len(),
            font: text_style.font(),
            color: text_style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line =
            window
                .text_system()
                .shape_line(text, px(FULLSCREEN_TOAST_TEXT_SIZE_PX), &[run], None);
        text_width_px += f32::from(line.width).ceil();
    }
    (text_width_px + FULLSCREEN_TOAST_CHROME_BUDGET_PX)
        .clamp(FULLSCREEN_TOAST_MIN_WIDTH_PX, FULLSCREEN_TOAST_MAX_WIDTH_PX)
}

pub struct MenuPopupView {
    focus_handle: FocusHandle,
    was_active: bool,
    palette: UiPalette,
    language: Language,
    on_open_settings: Rc<dyn Fn(&mut App)>,
    on_open_about: Rc<dyn Fn(&mut App)>,
}

impl MenuPopupView {
    pub fn new(
        palette: UiPalette,
        language: Language,
        on_open_settings: Rc<dyn Fn(&mut App)>,
        on_open_about: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let was_active = window.is_window_active();

        cx.observe_window_activation(window, |this, window, _cx| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.was_active {
                window.remove_window();
            }
        })
        .detach();

        Self {
            focus_handle,
            was_active,
            palette,
            language,
            on_open_settings,
            on_open_about,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }
}

impl Render for MenuPopupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let strings = self.language.strings();
        let on_settings = self.on_open_settings.clone();
        let on_about = self.on_open_about.clone();

        PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .child(
                MenuItem::new("menu-settings", strings.menu_settings)
                    .palette(p)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.was_active = false;
                        window.remove_window();
                        on_settings(cx);
                    })),
            )
            .child(
                MenuItem::new("menu-about", strings.menu_about)
                    .palette(p)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.was_active = false;
                        window.remove_window();
                        on_about(cx);
                    })),
            )
    }
}

/// Non-focus-stealing top-center fullscreen exit card (`WindowKind::PopUp`) whose outer `HWND`
/// matches the card bounds 1:1 (avoiding Windows 11 DWM outer backdrop boxes) and slides smoothly
/// out of the top monitor edge on fullscreen enter or top-center cursor hover.
pub struct FullscreenToastView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    is_content_fullscreen: bool,
    width_logical_px: f32,
    scale_factor: f32,
    motion: FullscreenToastMotion,
    toast_hwnd_raw: usize,
    parent_hwnd_raw: usize,
    cursor_in_keep_zone: bool,
    last_applied_phase_q: Option<i32>,
    hold_wake_deadline: Option<Instant>,
    _hold_timer: Option<Task<()>>,
    on_exit_fullscreen: Rc<dyn Fn(&mut App)>,
    on_dismiss: Rc<dyn Fn(&mut App)>,
}

impl FullscreenToastView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        is_content_fullscreen: bool,
        opened_by_cursor: bool,
        width_logical_px: f32,
        parent_scale_factor: f32,
        parent_hwnd_raw: usize,
        on_exit_fullscreen: Rc<dyn Fn(&mut App)>,
        on_dismiss: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let motion = FullscreenToastMotion::new(opened_by_cursor, now, reduce_motion);
        let toast_hwnd_raw = raw_window_hwnd_usize(window);
        let scale_factor = if parent_scale_factor.is_finite() && parent_scale_factor > 0.01 {
            parent_scale_factor
        } else {
            window.scale_factor()
        };
        let initial_phase = if reduce_motion { 1.0 } else { 0.0 };

        cx.foreground_executor()
            .spawn(async move {
                sync_fullscreen_toast_hwnd(
                    toast_hwnd_raw,
                    parent_hwnd_raw,
                    width_logical_px,
                    FULLSCREEN_TOAST_HEIGHT,
                    initial_phase,
                    FULLSCREEN_TOAST_TOP_OFFSET_PX,
                    scale_factor,
                    true,
                );
            })
            .detach();

        Self {
            focus_handle,
            palette,
            language,
            is_content_fullscreen,
            width_logical_px,
            scale_factor,
            motion,
            toast_hwnd_raw,
            parent_hwnd_raw,
            cursor_in_keep_zone: opened_by_cursor,
            last_applied_phase_q: None,
            hold_wake_deadline: None,
            _hold_timer: None,
            on_exit_fullscreen,
            on_dismiss,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> f32 {
        self.language = language;
        let width_px = measure_fullscreen_toast_width(
            fullscreen_toast_copy(self.language, self.is_content_fullscreen),
            window,
        );
        self.width_logical_px = width_px;
        self.last_applied_phase_q = None;
        cx.notify();
        width_px
    }

    pub fn set_content_fullscreen(
        &mut self,
        is_content_fullscreen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<f32> {
        if self.is_content_fullscreen == is_content_fullscreen {
            return None;
        }
        self.is_content_fullscreen = is_content_fullscreen;
        let width_px = measure_fullscreen_toast_width(
            fullscreen_toast_copy(self.language, self.is_content_fullscreen),
            window,
        );
        self.width_logical_px = width_px;
        self.last_applied_phase_q = None;
        cx.notify();
        Some(width_px)
    }

    pub fn set_cursor_in_keep_zone(
        &mut self,
        in_keep_zone: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cursor_in_keep_zone = in_keep_zone;
        let pinned = in_keep_zone || window.is_window_hovered();
        if self
            .motion
            .set_cursor_pinned(pinned, Instant::now(), cx.reduce_motion())
        {
            self.hold_wake_deadline = None;
            cx.notify();
        }
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.hold_wake_deadline = None;
        self._hold_timer = None;
        self.motion.dismiss(Instant::now(), cx.reduce_motion());
        (self.on_dismiss)(cx);
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.is_held {
            return;
        }
        let ks = &event.keystroke;
        let has_mods =
            ks.modifiers.control || ks.modifiers.alt || ks.modifiers.shift || ks.modifiers.platform;
        if has_mods {
            return;
        }
        let key = map_key_to_us_qwerty(&ks.key)
            .unwrap_or_else(|| ks.key.to_string())
            .to_ascii_lowercase();
        if key == "f11" || (key == "escape" && self.is_content_fullscreen) {
            window.remove_window();
            (self.on_exit_fullscreen)(cx);
        }
    }
}

impl Render for FullscreenToastView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        if !self.focus_handle.is_focused(window) {
            self.focus_handle.focus(window, cx);
        }
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let pinned = self.cursor_in_keep_zone || window.is_window_hovered();
        if self.motion.set_cursor_pinned(pinned, now, reduce_motion) {
            self.hold_wake_deadline = None;
        }

        let (phase, animating, should_close) = self.motion.step(now, reduce_motion);
        if should_close {
            window.remove_window();
        } else {
            let phase_q = (phase * 2000.0).round() as i32;
            if self.last_applied_phase_q != Some(phase_q) {
                self.last_applied_phase_q = Some(phase_q);
                let toast_hwnd = self.toast_hwnd_raw;
                let parent_hwnd = self.parent_hwnd_raw;
                let width_px = self.width_logical_px;
                let scale = self.scale_factor;
                cx.foreground_executor()
                    .spawn(async move {
                        sync_fullscreen_toast_hwnd(
                            toast_hwnd,
                            parent_hwnd,
                            width_px,
                            FULLSCREEN_TOAST_HEIGHT,
                            phase,
                            FULLSCREEN_TOAST_TOP_OFFSET_PX,
                            scale,
                            false,
                        );
                    })
                    .detach();
            }

            if animating {
                window.request_animation_frame();
            } else if let Some(deadline) = self.motion.auto_hide_deadline()
                && self.hold_wake_deadline != Some(deadline)
            {
                self.hold_wake_deadline = Some(deadline);
                let wait = deadline.saturating_duration_since(now) + Duration::from_millis(8);
                let timer = cx.background_executor().timer(wait);
                self._hold_timer = Some(cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }));
            }
        }

        let p = self.palette;
        let copy = fullscreen_toast_copy(self.language, self.is_content_fullscreen);
        let on_exit = self.on_exit_fullscreen.clone();

        div()
            .size_full()
            .pl(px(14.0))
            .pr(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .rounded(px(8.0))
            .bg(p.popup_bg)
            .border_1()
            .border_color(p.popup_border)
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                }),
            )
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_size(px(FULLSCREEN_TOAST_TEXT_SIZE_PX))
                    .line_height(px(20.0))
                    .text_color(p.text_primary)
                    .child(UiLabel::new(copy.prefix))
                    .child(
                        TextLink::new("fullscreen-toast-exit-link", copy.action)
                            .text_size(FULLSCREEN_TOAST_TEXT_SIZE_PX)
                            .optical_baseline()
                            .palette(p)
                            .on_click(cx.listener(move |_, _, window, cx| {
                                window.remove_window();
                                on_exit(cx);
                            })),
                    )
                    .child(UiLabel::new(copy.suffix)),
            )
            .child(
                IconButton::new("fullscreen-toast-close", IconGlyph::Close)
                    .ghost()
                    .box_size(28.0)
                    .icon_size(14.0)
                    .palette(p)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.dismiss(cx);
                    })),
            )
    }
}
