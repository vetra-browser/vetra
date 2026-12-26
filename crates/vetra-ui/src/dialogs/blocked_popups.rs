use gpui::{
    App, Context, IntoElement, KeyDownEvent, Render, SharedString, Window, div, prelude::*, px,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{
    Language, format_permission_origin_for_display, format_url_for_display, map_key_to_us_qwerty,
};

use crate::motion::{
    POPUP_ENTER_DURATION, POPUP_EXIT_DURATION, m3_emphasized_accelerate, m3_standard,
};
use crate::platform::{make_popup_hwnd_clickthrough, sync_popup_hwnd_rect};
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, IconButton, IconGlyph, UiPalette, VectorIcon,
    sync_window_hover_state,
};

pub const BLOCKED_POPUPS_WIDTH_PX: f32 = 368.0;
pub const BLOCKED_POPUPS_GAP_BELOW_BAR_PX: f32 = 6.0;
pub const BLOCKED_POPUPS_SLIDE_OFFSET_PX: f32 = 8.0;
const MAX_VISIBLE_BLOCKED_LINKS: usize = 5;
const LINK_ROW_HEIGHT_PX: f32 = 30.0;
const LINK_ROW_GAP_PX: f32 = 4.0;

pub fn blocked_popups_popup_height(openable_link_count: usize, is_anonymous: bool) -> f32 {
    let visible = openable_link_count.min(MAX_VISIBLE_BLOCKED_LINKS);
    let links_h = if visible > 0 {
        visible as f32 * LINK_ROW_HEIGHT_PX + (visible - 1) as f32 * LINK_ROW_GAP_PX + 22.0
    } else {
        24.0
    };
    let anon_h = if is_anonymous { 20.0 } else { 0.0 };
    132.0 + links_h + anon_h
}

pub type BlockedPopupsActionHandler = Rc<dyn Fn(&mut App)>;
pub type BlockedPopupsOpenUrlHandler = Rc<dyn Fn(String, &mut App)>;
pub type BlockedPopupsToggleAllowHandler = Rc<dyn Fn(bool, &mut App)>;

pub struct BlockedPopupsPopupView {
    palette: UiPalette,
    language: Language,
    origin_display: SharedString,
    has_origin: bool,
    currently_allowed: bool,
    openable_urls: Vec<String>,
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
    on_open_url: BlockedPopupsOpenUrlHandler,
    on_toggle_allow: BlockedPopupsToggleAllowHandler,
    on_manage: BlockedPopupsActionHandler,
    on_dismiss: BlockedPopupsActionHandler,
    on_exit_complete: Option<BlockedPopupsActionHandler>,
}

impl BlockedPopupsPopupView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        source_origin: &str,
        currently_allowed: bool,
        openable_urls: Vec<String>,
        is_anonymous: bool,
        animations_enabled: bool,
        on_open_url: BlockedPopupsOpenUrlHandler,
        on_toggle_allow: BlockedPopupsToggleAllowHandler,
        on_manage: BlockedPopupsActionHandler,
        on_dismiss: BlockedPopupsActionHandler,
    ) -> Self {
        let has_origin = !source_origin.trim().is_empty();
        let origin_display = if has_origin {
            SharedString::from(format_permission_origin_for_display(source_origin))
        } else {
            SharedString::default()
        };
        let height_logical = blocked_popups_popup_height(openable_urls.len(), is_anonymous);
        Self {
            palette,
            language,
            origin_display,
            has_origin,
            currently_allowed,
            openable_urls,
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
            width_logical: BLOCKED_POPUPS_WIDTH_PX,
            height_logical,
            scale_factor: 1.0,
            action_dispatched: false,
            last_synced_rect_px: None,
            on_open_url,
            on_toggle_allow,
            on_manage,
            on_dismiss,
            on_exit_complete: None,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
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
        on_complete: BlockedPopupsActionHandler,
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

    fn dispatch_once(&mut self, cb: &BlockedPopupsActionHandler, cx: &mut Context<Self>) {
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
                -((1.0 - self.phase) * BLOCKED_POPUPS_SLIDE_OFFSET_PX * self.scale_factor).round()
                    as i32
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

impl Render for BlockedPopupsPopupView {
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

        let on_dismiss = self.on_dismiss.clone();
        let on_dismiss_key = self.on_dismiss.clone();
        let on_manage = self.on_manage.clone();
        let on_toggle_allow = self.on_toggle_allow.clone();
        let next_allow = !self.currently_allowed;
        let toggle_label = if self.currently_allowed {
            strings.popup_blocked_continue_blocking
        } else {
            strings.popup_blocked_always_allow
        };

        let visible_urls: Vec<String> = self
            .openable_urls
            .iter()
            .rev()
            .take(MAX_VISIBLE_BLOCKED_LINKS)
            .cloned()
            .collect();

        let mut links_col = div().flex().flex_col().gap(px(LINK_ROW_GAP_PX));
        if visible_urls.is_empty() {
            links_col = links_col.child(
                div()
                    .text_size(px(12.5))
                    .text_color(palette.text_secondary)
                    .child(strings.popup_blocked_blank_hint),
            );
        } else {
            links_col = links_col.child(
                div()
                    .text_size(px(12.5))
                    .text_color(palette.text_secondary)
                    .pb(px(2.0))
                    .child(strings.popup_blocked_open_hint),
            );
            for (idx, url) in visible_urls.into_iter().enumerate() {
                let display_url = SharedString::from(format_url_for_display(&url));
                let on_open = self.on_open_url.clone();
                links_col = links_col.child(
                    div()
                        .id(("blocked-popup-link", idx))
                        .h(px(LINK_ROW_HEIGHT_PX))
                        .px(px(8.0))
                        .rounded(px(6.0))
                        .bg(palette.control_bg)
                        .hover(|s| s.bg(palette.popup_item_hover_bg))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, _ev, _win, cx| {
                                if this.closing || this.action_dispatched {
                                    return;
                                }
                                this.action_dispatched = true;
                                let cb = on_open.clone();
                                let target = url.clone();
                                cx.defer(move |cx| cb(target, cx));
                            }),
                        )
                        .child(
                            VectorIcon::new(IconGlyph::ExternalLink)
                                .size(13.0)
                                .color(palette.accent_border),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.5))
                                .text_color(palette.text_primary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(display_url),
                        ),
                );
            }
        }

        div()
            .id("blocked-popups-popup")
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
                    .gap(px(8.0))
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
                                                VectorIcon::new(IconGlyph::PopupBlocked)
                                                    .size(15.0)
                                                    .color(palette.accent_border),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(palette.text_strong)
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .child(strings.popup_blocked_title),
                                            )
                                            .when(self.has_origin, |col| {
                                                col.child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .text_color(palette.text_subtle)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(self.origin_display.clone()),
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                IconButton::new("blocked-popups-close", IconGlyph::Close)
                                    .palette(palette)
                                    .box_size(24.0)
                                    .icon_size(14.0)
                                    .ghost()
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.dispatch_once(&on_dismiss, cx);
                                    })),
                            ),
                    )
                    .child(links_col)
                    .when(self.is_anonymous, |col| {
                        col.child(
                            div()
                                .text_size(px(11.5))
                                .text_color(palette.text_subtle)
                                .child(strings.permission_prompt_anonymous_hint),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        Button::new("blocked-popups-manage", strings.popup_blocked_manage)
                            .palette(palette)
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.dispatch_once(&on_manage, cx);
                            })),
                    )
                    .when(self.has_origin, |row| {
                        row.child(
                            Button::new("blocked-popups-toggle-allow", toggle_label)
                                .palette(palette)
                                .size(ButtonSize::Sm)
                                .variant(if self.currently_allowed {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Primary
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if this.closing || this.action_dispatched {
                                        return;
                                    }
                                    this.action_dispatched = true;
                                    let cb = on_toggle_allow.clone();
                                    cx.defer(move |cx| cb(next_allow, cx));
                                })),
                        )
                    }),
            )
    }
}
