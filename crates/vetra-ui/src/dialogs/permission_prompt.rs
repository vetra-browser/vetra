use gpui::{
    App, Context, IntoElement, KeyDownEvent, Render, SharedString, Window, div, prelude::*, px,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{
    Language, SitePermission, format_permission_list, format_permission_origin_for_display,
    map_key_to_us_qwerty,
};

use crate::motion::{
    POPUP_ENTER_DURATION, POPUP_EXIT_DURATION, m3_emphasized_accelerate, m3_standard,
};
use crate::platform::{make_popup_hwnd_clickthrough, sync_popup_hwnd_rect};
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, IconButton, IconGlyph, UiPalette, VectorIcon,
    sync_window_hover_state,
};

pub const PERMISSION_PROMPT_WIDTH_PX: f32 = 348.0;
pub const PERMISSION_PROMPT_HEIGHT_PX: f32 = 144.0;
pub const PERMISSION_PROMPT_ANON_HEIGHT_PX: f32 = 164.0;
pub const PERMISSION_PROMPT_GAP_BELOW_BAR_PX: f32 = 6.0;
pub const PERMISSION_PROMPT_SLIDE_OFFSET_PX: f32 = 8.0;

pub fn permission_prompt_height(is_anonymous: bool) -> f32 {
    if is_anonymous {
        PERMISSION_PROMPT_ANON_HEIGHT_PX
    } else {
        PERMISSION_PROMPT_HEIGHT_PX
    }
}

pub fn permission_icon_glyph(permission: SitePermission) -> IconGlyph {
    match permission {
        SitePermission::Geolocation => IconGlyph::MapPin,
        SitePermission::Camera => IconGlyph::Camera,
        SitePermission::Microphone => IconGlyph::Mic,
        SitePermission::Notifications => IconGlyph::Bell,
        SitePermission::Clipboard => IconGlyph::Clipboard,
        SitePermission::Popups => IconGlyph::ExternalLink,
        SitePermission::ScreenCapture
        | SitePermission::WindowManagement
        | SitePermission::AutoPictureInPicture
        | SitePermission::AutomaticFullscreen
        | SitePermission::CapturedSurfaceControl => IconGlyph::Monitor,
        SitePermission::Sound | SitePermission::Autoplay => IconGlyph::Volume2,
        SitePermission::FileSystemAccess => IconGlyph::FileText,
        SitePermission::KeyboardLock => IconGlyph::Keyboard,
        SitePermission::Cookies
        | SitePermission::StorageAccess
        | SitePermission::LocalNetwork
        | SitePermission::LoopbackNetwork
        | SitePermission::BackgroundSync => IconGlyph::Globe,
        SitePermission::Bluetooth
        | SitePermission::Usb
        | SitePermission::Serial
        | SitePermission::Hid
        | SitePermission::Midi
        | SitePermission::Sensors
        | SitePermission::JavaScript
        | SitePermission::JavaScriptOptimizer
        | SitePermission::LocalFonts => IconGlyph::SlidersHorizontal,
        _ => IconGlyph::Shield,
    }
}

pub type PermissionPromptActionHandler = Rc<dyn Fn(&mut App)>;

pub struct PermissionPromptPopupView {
    palette: UiPalette,
    language: Language,
    origin_display: SharedString,
    permissions_text: SharedString,
    icon: IconGlyph,
    is_anonymous: bool,
    animations_enabled: bool,
    entered: bool,
    closing: bool,
    phase: f32,
    exit_from_phase: f32,
    anim_started_at: Option<Instant>,
    popup_hwnd: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    action_dispatched: bool,
    last_synced_rect_px: Option<(i32, i32, i32, i32)>,
    on_allow: PermissionPromptActionHandler,
    on_block: PermissionPromptActionHandler,
    on_dismiss: PermissionPromptActionHandler,
    on_exit_complete: Option<PermissionPromptActionHandler>,
}

impl PermissionPromptPopupView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        origin: &str,
        permissions: &[SitePermission],
        is_anonymous: bool,
        animations_enabled: bool,
        on_allow: PermissionPromptActionHandler,
        on_block: PermissionPromptActionHandler,
        on_dismiss: PermissionPromptActionHandler,
    ) -> Self {
        let icon = permissions
            .first()
            .copied()
            .map(permission_icon_glyph)
            .unwrap_or(IconGlyph::Shield);
        let origin_display = SharedString::from(format_permission_origin_for_display(origin));
        let permissions_text = SharedString::from(format_permission_list(permissions, language));
        let height_logical = permission_prompt_height(is_anonymous);
        Self {
            palette,
            language,
            origin_display,
            permissions_text,
            icon,
            is_anonymous,
            animations_enabled,
            entered: !animations_enabled,
            closing: false,
            phase: if animations_enabled { 0.0 } else { 1.0 },
            exit_from_phase: 1.0,
            anim_started_at: None,
            popup_hwnd: 0,
            target_x_px: 0,
            target_y_px: 0,
            width_logical: PERMISSION_PROMPT_WIDTH_PX,
            height_logical,
            scale_factor: 1.0,
            action_dispatched: false,
            last_synced_rect_px: None,
            on_allow,
            on_block,
            on_dismiss,
            on_exit_complete: None,
        }
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_x_px: i32,
        target_y_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.popup_hwnd = popup_hwnd;
        self.target_x_px = target_x_px;
        self.target_y_px = target_y_px;
        self.scale_factor = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        self.entered = true;
        if self.animations_enabled && !self.closing {
            self.phase = 0.0;
            self.anim_started_at = Some(Instant::now());
        } else {
            self.phase = 1.0;
            self.anim_started_at = None;
        }
        cx.notify();
    }

    pub fn begin_exit(
        &mut self,
        on_complete: PermissionPromptActionHandler,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.closing {
            return true;
        }
        self.closing = true;
        if self.popup_hwnd != 0 {
            make_popup_hwnd_clickthrough(self.popup_hwnd);
        }
        if !self.animations_enabled || self.phase <= 0.01 {
            self.phase = 0.0;
            self.anim_started_at = None;
            on_complete(cx);
            return false;
        }
        self.exit_from_phase = self.phase.clamp(0.0, 1.0);
        self.anim_started_at = Some(Instant::now());
        self.on_exit_complete = Some(on_complete);
        cx.notify();
        true
    }

    fn dispatch_once(&mut self, cb: &PermissionPromptActionHandler, cx: &mut Context<Self>) {
        if self.closing || self.action_dispatched {
            return;
        }
        self.action_dispatched = true;
        let cb = cb.clone();
        cx.defer(move |cx| {
            cb(cx);
        });
    }

    fn step_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mut needs_frame = false;
        if let Some(started) = self.anim_started_at {
            if self.closing {
                let raw = (now.saturating_duration_since(started).as_secs_f32()
                    / POPUP_EXIT_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                let eased = m3_emphasized_accelerate(raw);
                self.phase = (self.exit_from_phase * (1.0 - eased)).clamp(0.0, 1.0);
                if raw >= 1.0 || self.phase <= 0.005 {
                    self.phase = 0.0;
                    self.anim_started_at = None;
                    if let Some(done) = self.on_exit_complete.take() {
                        cx.defer(move |cx| done(cx));
                    }
                } else {
                    needs_frame = true;
                }
            } else {
                let raw = (now.saturating_duration_since(started).as_secs_f32()
                    / POPUP_ENTER_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                self.phase = m3_standard(raw).clamp(0.0, 1.0);
                if raw >= 1.0 {
                    self.phase = 1.0;
                    self.anim_started_at = None;
                } else {
                    needs_frame = true;
                }
            }
        }

        if self.popup_hwnd != 0 && self.entered {
            let slide_px = if self.animations_enabled {
                -((1.0 - self.phase) * PERMISSION_PROMPT_SLIDE_OFFSET_PX * self.scale_factor)
                    .round() as i32
            } else {
                0
            };
            let rect = (
                self.target_x_px,
                self.target_y_px + slide_px,
                (self.width_logical * self.scale_factor).round().max(1.0) as i32,
                (self.height_logical * self.scale_factor).round().max(1.0) as i32,
            );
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

        if needs_frame {
            window.request_animation_frame();
        }
    }
}

impl Render for PermissionPromptPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.step_motion(window, cx);

        let palette = self.palette;
        let strings = self.language.strings();
        let opacity = if self.entered {
            self.phase.clamp(0.0, 1.0)
        } else {
            0.0
        };

        let on_allow = self.on_allow.clone();
        let on_block = self.on_block.clone();
        let on_dismiss = self.on_dismiss.clone();
        let on_dismiss_key = self.on_dismiss.clone();

        div()
            .id("permission-prompt-popup")
            .size_full()
            .rounded(px(8.0))
            .bg(palette.popup_bg)
            .border_1()
            .border_color(palette.popup_border)
            .text_color(palette.text_primary)
            .opacity(opacity)
            .flex()
            .flex_col()
            .justify_between()
            .p(px(14.0))
            .gap(px(10.0))
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _win, cx| {
                let canonical = map_key_to_us_qwerty(&ev.keystroke.key)
                    .unwrap_or_else(|| ev.keystroke.key.to_ascii_lowercase());
                if canonical == "escape" {
                    this.dispatch_once(&on_dismiss_key, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded(px(6.0))
                                            .bg(palette.control_bg)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                VectorIcon::new(self.icon)
                                                    .size(15.0)
                                                    .color(palette.accent_border),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .text_size(px(14.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(palette.text_strong)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(self.origin_display.clone()),
                                    ),
                            )
                            .child(
                                IconButton::new("permission-prompt-close", IconGlyph::Close)
                                    .palette(palette)
                                    .box_size(24.0)
                                    .icon_size(14.0)
                                    .ghost()
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.dispatch_once(&on_dismiss, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x(px(4.0))
                            .text_size(px(13.0))
                            .text_color(palette.text_secondary)
                            .child(strings.permission_prompt_wants_access)
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(palette.text_primary)
                                    .child(self.permissions_text.clone()),
                            ),
                    )
                    .when(self.is_anonymous, |col| {
                        col.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(palette.text_subtle)
                                .child(strings.permission_prompt_anonymous_hint),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        Button::new("permission-prompt-block", strings.permission_prompt_block)
                            .palette(palette)
                            .size(ButtonSize::Md)
                            .variant(ButtonVariant::Secondary)
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.dispatch_once(&on_block, cx);
                            })),
                    )
                    .child(
                        Button::new("permission-prompt-allow", strings.permission_prompt_allow)
                            .palette(palette)
                            .size(ButtonSize::Md)
                            .variant(ButtonVariant::Primary)
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.dispatch_once(&on_allow, cx);
                            })),
                    ),
            )
    }
}
