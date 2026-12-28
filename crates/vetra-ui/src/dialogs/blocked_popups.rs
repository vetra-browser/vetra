use gpui::{
    App, Context, IntoElement, KeyDownEvent, Render, SharedString, Window, div, prelude::*, px,
};
use std::rc::Rc;
use vetra_core::{Language, format_url_for_display, map_key_to_us_qwerty};

use super::popup_motion::PopupWindowMotion;
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, IconGlyph, UiPalette, VectorIcon, sync_window_hover_state,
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
        vetra_core::num::usize_to_f32(visible) * LINK_ROW_HEIGHT_PX
            + vetra_core::num::usize_to_f32(visible - 1) * LINK_ROW_GAP_PX
            + 24.0
    } else {
        20.0
    };
    let anon_h = if is_anonymous { 24.0 } else { 0.0 };
    62.0 + links_h + anon_h
}

pub type BlockedPopupsActionHandler = Rc<dyn Fn(&mut App)>;
pub type BlockedPopupsOpenUrlHandler = Rc<dyn Fn(String, &mut App)>;
pub type BlockedPopupsToggleAllowHandler = Rc<dyn Fn(bool, &mut App)>;

pub struct BlockedPopupsPopupView {
    palette: UiPalette,
    language: Language,
    has_origin: bool,
    currently_allowed: bool,
    openable_urls: Vec<String>,
    is_anonymous: bool,
    motion: PopupWindowMotion,
    on_open_url: BlockedPopupsOpenUrlHandler,
    on_toggle_allow: BlockedPopupsToggleAllowHandler,
    on_manage: BlockedPopupsActionHandler,
    on_dismiss: BlockedPopupsActionHandler,
}

impl BlockedPopupsPopupView {
    #[expect(
        clippy::too_many_arguments,
        reason = "popup view constructor receives flat UI state, palette, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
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
        let height_logical = blocked_popups_popup_height(openable_urls.len(), is_anonymous);
        Self {
            palette: *palette,
            language,
            has_origin,
            currently_allowed,
            openable_urls,
            is_anonymous,
            motion: PopupWindowMotion::new(
                animations_enabled,
                BLOCKED_POPUPS_WIDTH_PX,
                height_logical,
                BLOCKED_POPUPS_SLIDE_OFFSET_PX,
            ),
            on_open_url,
            on_toggle_allow,
            on_manage,
            on_dismiss,
        }
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_left_px, target_top_px, scale_factor, cx);
    }

    pub fn begin_exit(
        &mut self,
        on_complete: BlockedPopupsActionHandler,
        cx: &mut Context<Self>,
    ) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    fn dispatch_once(&mut self, cb: &BlockedPopupsActionHandler, cx: &mut Context<Self>) {
        let cb = cb.clone();
        self.motion.dispatch_terminal(move |cx| cb(cx), cx);
    }
    fn render_links_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();
        let visible_urls: Vec<String> = self
            .openable_urls
            .iter()
            .rev()
            .take(MAX_VISIBLE_BLOCKED_LINKS)
            .cloned()
            .collect();

        let mut links_col = div().flex().flex_col().gap(px(LINK_ROW_GAP_PX));
        if visible_urls.is_empty() {
            return links_col.child(
                div()
                    .text_size(px(12.5))
                    .line_height(px(18.0))
                    .text_color(palette.text_secondary)
                    .child(strings.popup_blocked_blank_hint),
            );
        }

        links_col = links_col.child(
            div()
                .text_size(px(12.5))
                .line_height(px(18.0))
                .text_color(palette.text_secondary)
                .pb(px(2.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(strings.popup_blocked_open_hint),
        );
        for (idx, url) in visible_urls.into_iter().enumerate() {
            let display_url = SharedString::from(format_url_for_display(&url));
            let on_open = self.on_open_url.clone();
            #[cfg_attr(
                not(test),
                expect(
                    unused_mut,
                    reason = "mutated only in #[cfg(test)] to attach debug selectors"
                )
            )]
            let mut link_row = div()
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
                        let cb = on_open.clone();
                        let target = url.clone();
                        this.motion.dispatch_terminal(move |cx| cb(target, cx), cx);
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
                );
            #[cfg(test)]
            {
                link_row = link_row.debug_selector(move || format!("blocked-popup-link:{idx}"));
            }
            links_col = links_col.child(link_row);
        }
        links_col
    }

    fn render_footer_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();
        let on_manage = self.on_manage.clone();
        let on_toggle_allow = self.on_toggle_allow.clone();
        let next_allow = !self.currently_allowed;
        let toggle_label = if self.currently_allowed {
            strings.popup_blocked_continue_blocking
        } else {
            strings.popup_blocked_always_allow
        };

        div()
            .min_h(px(27.0))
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
                            let cb = on_toggle_allow.clone();
                            this.motion
                                .dispatch_terminal(move |cx| cb(next_allow, cx), cx);
                        })),
                )
            })
    }
}

impl Render for BlockedPopupsPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);

        let palette = self.palette;
        let strings = self.language.strings();
        let opacity = self.motion.opacity();
        let on_dismiss_key = self.on_dismiss.clone();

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
            .px(px(12.0))
            .py(px(10.0))
            .gap(px(12.0))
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
                    .child(self.render_links_section(cx))
                    .when(self.is_anonymous, |col| {
                        col.child(
                            div()
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .text_color(palette.text_subtle)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(strings.permission_prompt_anonymous_hint),
                        )
                    }),
            )
            .child(self.render_footer_actions(cx))
    }
}
