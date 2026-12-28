use gpui::{
    App, Context, IntoElement, KeyDownEvent, Render, SharedString, Window, div, prelude::*, px,
};
use std::rc::Rc;
use vetra_core::{
    Language, SitePermission, format_permission_list, format_permission_origin_for_display,
    map_key_to_us_qwerty,
};

use super::popup_motion::PopupWindowMotion;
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
    motion: PopupWindowMotion,
    on_allow: PermissionPromptActionHandler,
    on_block: PermissionPromptActionHandler,
    on_dismiss: PermissionPromptActionHandler,
}

impl PermissionPromptPopupView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: &UiPalette,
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
            palette: *palette,
            language,
            origin_display,
            permissions_text,
            icon,
            is_anonymous,
            motion: PopupWindowMotion::new(
                animations_enabled,
                PERMISSION_PROMPT_WIDTH_PX,
                height_logical,
                PERMISSION_PROMPT_SLIDE_OFFSET_PX,
            ),
            on_allow,
            on_block,
            on_dismiss,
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
        self.motion
            .begin_enter(popup_hwnd, target_x_px, target_y_px, scale_factor, cx);
    }

    pub fn begin_exit(
        &mut self,
        on_complete: PermissionPromptActionHandler,
        cx: &mut Context<Self>,
    ) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    fn dispatch_once(&mut self, cb: &PermissionPromptActionHandler, cx: &mut Context<Self>) {
        let cb = cb.clone();
        self.motion.dispatch_terminal(move |cx| cb(cx), cx);
    }
}

impl Render for PermissionPromptPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);

        let palette = self.palette;
        let strings = self.language.strings();
        let opacity = self.motion.opacity();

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
                                    .tooltip(strings.tooltip_close)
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
