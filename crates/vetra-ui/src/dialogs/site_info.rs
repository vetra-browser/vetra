use gpui::{
    App, Context, Hsla, IntoElement, KeyDownEvent, Render, SharedString, Window, div, prelude::*,
    px, rgba,
};
use std::rc::Rc;
use vetra_core::{
    Language, PermissionDecision, SitePermission, SiteSecurityState, TabSecurityInfo,
    format_cookie_count, format_shortcut, map_key_to_us_qwerty,
};

use super::permission_prompt::permission_icon_glyph;
use super::popup_motion::PopupWindowMotion;
use crate::motion::{InteractiveMotion, apply_press_tint, lerp_hsla};
use crate::widgets::{
    AnimatedCollapse, Button, ButtonSize, ButtonVariant, IconButton, IconGlyph, UiPalette,
    VectorIcon, sync_window_hover_state,
};

pub const SITE_INFO_POPUP_WIDTH_PX: f32 = 340.0;
pub const SITE_INFO_GAP_BELOW_BAR_PX: f32 = 6.0;
pub const SITE_INFO_SLIDE_OFFSET_PX: f32 = 8.0;

const MAX_VISIBLE_SITE_PERMISSIONS: usize = 6;
const PERM_ROW_HEIGHT_PX: f32 = 34.0;
const PERM_ROW_GAP_PX: f32 = 4.0;
const RELOAD_BANNER_HEIGHT_PX: f32 = 52.0;

fn icon_slot(glyph: IconGlyph, size_px: f32, color: Hsla) -> gpui::Div {
    div()
        .w(px(16.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(VectorIcon::new(glyph).size(size_px).color(color))
}

pub type SiteInfoActionHandler = Rc<dyn Fn(&mut App)>;
pub type SiteInfoTogglePermHandler = Rc<dyn Fn(SitePermission, PermissionDecision, &mut App)>;
pub type SiteInfoResetPermHandler = Rc<dyn Fn(SitePermission, &mut App)>;
pub type SiteInfoShortcutHandler = Rc<dyn Fn(String, &mut App)>;
type SiteInfoClickCallback = Rc<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct SiteInfoPopupCallbacks {
    pub open_certificate: SiteInfoActionHandler,
    pub toggle_permission: SiteInfoTogglePermHandler,
    pub reset_permission: SiteInfoResetPermHandler,
    pub open_site_settings: SiteInfoActionHandler,
    pub clear_cookies: SiteInfoActionHandler,
    pub reload_page: SiteInfoActionHandler,
    pub dismiss: SiteInfoActionHandler,
    pub shortcut: SiteInfoShortcutHandler,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteInfoPopupData {
    pub display_host: String,
    pub origin: Option<String>,
    pub security: TabSecurityInfo,
    pub permissions: Vec<(SitePermission, PermissionDecision)>,
    pub cookie_count: Option<usize>,
    pub cookies_cleared: bool,
    pub needs_reload: bool,
    pub is_anonymous: bool,
}

#[must_use]
pub fn site_info_popup_height(data: &SiteInfoPopupData) -> f32 {
    // Base padding (24px) + header (28px) + status block (58px).
    let mut h = 112.0;
    if data.security.certificate.is_some() {
        h += 38.0;
    }
    if data.needs_reload {
        h += RELOAD_BANNER_HEIGHT_PX + 10.0;
    }
    if data.security.state.is_web_origin() && data.origin.is_some() {
        // Permissions section header + divider (34px) + "Site settings" row (38px).
        let visible_perms = data.permissions.len().min(MAX_VISIBLE_SITE_PERMISSIONS);
        let perms_h = if visible_perms == 0 {
            24.0
        } else {
            vetra_core::num::usize_to_f32(visible_perms) * PERM_ROW_HEIGHT_PX
                + vetra_core::num::usize_to_f32(visible_perms.saturating_sub(1)) * PERM_ROW_GAP_PX
        };
        h += 34.0 + perms_h + 44.0;
        // Cookies section divider + row (56px).
        h += 58.0;
    }
    h
}

pub struct SiteInfoPopupView {
    palette: UiPalette,
    language: Language,
    data: SiteInfoPopupData,
    motion: PopupWindowMotion,
    callbacks: SiteInfoPopupCallbacks,
}

impl SiteInfoPopupView {
    #[must_use]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        data: SiteInfoPopupData,
        animations_enabled: bool,
        callbacks: SiteInfoPopupCallbacks,
    ) -> Self {
        let height_logical = site_info_popup_height(&data);
        Self {
            palette: *palette,
            language,
            data,
            motion: PopupWindowMotion::new(
                animations_enabled,
                SITE_INFO_POPUP_WIDTH_PX,
                height_logical,
                SITE_INFO_SLIDE_OFFSET_PX,
            ),
            callbacks,
        }
    }

    pub fn update_data(&mut self, data: SiteInfoPopupData, cx: &mut Context<Self>) {
        self.data = data;
        let next_h = site_info_popup_height(&self.data);
        self.motion
            .set_logical_size(SITE_INFO_POPUP_WIDTH_PX, next_h);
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
        on_complete: SiteInfoActionHandler,
        cx: &mut Context<Self>,
    ) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    fn dispatch_live(&self, cb: &SiteInfoActionHandler, cx: &mut Context<Self>) {
        let cb = cb.clone();
        self.motion.dispatch_live(move |cx| cb(cx), cx);
    }

    fn dispatch_terminal(&mut self, cb: &SiteInfoActionHandler, cx: &mut Context<Self>) {
        let cb = cb.clone();
        self.motion.dispatch_terminal(move |cx| cb(cx), cx);
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _win: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;
        let canonical =
            map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_ascii_lowercase());
        if !ctrl && !alt && !shift && canonical == "escape" {
            let on_dismiss = self.callbacks.dismiss.clone();
            self.dispatch_terminal(&on_dismiss, cx);
            return;
        }
        if !ev.is_held
            && !self.motion.is_closing()
            && let Some(shortcut) = format_shortcut(ctrl, shift, alt, &ks.key)
        {
            let cb = self.callbacks.shortcut.clone();
            cx.defer(move |cx| cb(shortcut, cx));
        }
    }

    fn status_visuals(&self) -> (IconGlyph, Hsla, &'static str, &'static str) {
        let s = self.language.strings();
        let is_light = self.palette.window_bg.l > 0.5;
        let warn_color: Hsla = if is_light {
            rgba(0xd9_77_06_ff).into()
        } else {
            rgba(0xfb_bf_24_ff).into()
        };
        let err_color: Hsla = if is_light {
            rgba(0xdc_26_26_ff).into()
        } else {
            rgba(0xf8_71_71_ff).into()
        };
        let ok_color: Hsla = if is_light {
            rgba(0x16_a3_4a_ff).into()
        } else {
            rgba(0x4a_de_80_ff).into()
        };

        match self.data.security.state {
            SiteSecurityState::Secure => (
                IconGlyph::Lock,
                ok_color,
                s.site_info_conn_secure_title,
                s.site_info_conn_secure_desc,
            ),
            SiteSecurityState::MixedContent => (
                IconGlyph::TriangleAlert,
                warn_color,
                s.site_info_conn_mixed_title,
                s.site_info_conn_mixed_desc,
            ),
            SiteSecurityState::CertificateError => (
                IconGlyph::TriangleAlert,
                err_color,
                s.site_info_conn_cert_error_title,
                s.site_info_conn_cert_error_desc,
            ),
            SiteSecurityState::InsecureHttp => (
                IconGlyph::TriangleAlert,
                warn_color,
                s.site_info_conn_insecure_title,
                s.site_info_conn_insecure_desc,
            ),
            SiteSecurityState::InternalPage => (
                IconGlyph::VetraLogo,
                self.palette.text_secondary,
                s.site_info_internal_title,
                s.site_info_internal_desc,
            ),
            SiteSecurityState::LocalFile | SiteSecurityState::Neutral => (
                IconGlyph::FileText,
                self.palette.text_secondary,
                s.site_info_local_file_title,
                s.site_info_local_file_desc,
            ),
        }
    }

    fn render_header(&self) -> impl IntoElement {
        let palette = self.palette;
        let host = SharedString::from(self.data.display_host.clone());
        let is_anon = self.data.is_anonymous;

        div()
            .w_full()
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .when(is_anon, |row| {
                row.child(icon_slot(
                    IconGlyph::HatGlasses,
                    15.0,
                    palette.accent_border,
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(14.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(palette.text_primary)
                    .child(host),
            )
    }

    fn render_cert_row(&self, label: SharedString, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let on_open_cert = self.callbacks.open_certificate.clone();
        let on_click = cx.listener(move |this, _ev, _win, cx| {
            this.dispatch_terminal(&on_open_cert, cx);
        });
        InteractiveMotion::new("site-info-cert-btn", move |frame| {
            let bg = apply_press_tint(
                lerp_hsla(
                    gpui::transparent_black(),
                    palette.popup_item_hover_bg,
                    frame.hover,
                ),
                frame.press,
            );
            div()
                .id("site-info-cert-btn")
                .debug_selector(|| "site-info-cert-btn".to_string())
                .w_full()
                .h(px(32.0))
                .pl(px(34.0))
                .pr(px(8.0))
                .rounded(px(6.0))
                .bg(bg)
                .cursor_default()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .on_click(on_click)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(12.5))
                        .text_color(palette.text_secondary)
                        .child(label.clone()),
                )
                .child(
                    VectorIcon::new(IconGlyph::ChevronRight)
                        .size(14.0)
                        .color(palette.text_muted),
                )
        })
    }

    fn render_connection_block(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();
        let (icon, icon_color, title, desc) = self.status_visuals();
        let cert_row_label = self.data.security.certificate.as_ref().map(|cert| {
            let base = if cert.cert_error.is_error() {
                strings.site_info_cert_row_invalid
            } else {
                strings.site_info_cert_row_valid
            };
            if let Some(tls) = cert.tls_version.display_label() {
                SharedString::from(format!("{base} ({tls})"))
            } else {
                SharedString::from(base)
            }
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .flex()
                    .items_start()
                    .gap(px(10.0))
                    .child(icon_slot(icon, 16.0, icon_color).mt(px(2.0)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(palette.text_primary)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .line_height(px(16.0))
                                    .text_color(palette.text_muted)
                                    .child(desc),
                            ),
                    ),
            )
            .when_some(cert_row_label, |col, label| {
                col.child(self.render_cert_row(label, cx))
            })
    }

    fn render_reload_banner(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();
        let on_reload = self.callbacks.reload_page.clone();
        let on_reload_click: SiteInfoClickCallback =
            Rc::new(cx.listener(move |this, _ev, _win, cx| {
                this.dispatch_terminal(&on_reload, cx);
            }));

        AnimatedCollapse::new(
            "site-info-reload-banner",
            self.data.needs_reload,
            move || {
                let on_reload_cb = on_reload_click.clone();
                div().w_full().px(px(8.0)).child(
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .bg(palette.accent_bg)
                        .border_1()
                        .border_color(palette.accent_border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(palette.text_primary)
                                .child(strings.site_info_reload_hint),
                        )
                        .child(
                            Button::new("site-info-reload-btn", strings.site_info_reload_btn)
                                .palette(palette)
                                .variant(ButtonVariant::Primary)
                                .size(ButtonSize::Sm)
                                .on_click(move |ev, win, cx| on_reload_cb(ev, win, cx)),
                        ),
                )
            },
        )
        .fast(true)
        .top_gap_px(10.0)
    }

    fn render_permission_row(
        &self,
        perm: SitePermission,
        decision: PermissionDecision,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();
        let language = self.language;
        let next_decision = match decision {
            PermissionDecision::Allow => PermissionDecision::Block,
            PermissionDecision::Block | PermissionDecision::Ask => PermissionDecision::Allow,
        };
        let decision_label = decision.label(language);
        let toggle_cb = self.callbacks.toggle_permission.clone();
        let reset_cb = self.callbacks.reset_permission.clone();
        let toggle_id = SharedString::from(format!("site-info-perm-toggle-{perm:?}"));
        let reset_id = SharedString::from(format!("site-info-perm-reset-{perm:?}"));
        let on_toggle = cx.listener(move |this, _ev, _win, cx| {
            let cb = toggle_cb.clone();
            this.motion
                .dispatch_live(move |cx| cb(perm, next_decision, cx), cx);
        });
        let on_reset = cx.listener(move |this, _ev, _win, cx| {
            let cb = reset_cb.clone();
            this.motion.dispatch_live(move |cx| cb(perm, cx), cx);
        });
        let pill_text_color = if matches!(decision, PermissionDecision::Allow) {
            palette.accent_border
        } else {
            palette.text_muted
        };

        div()
            .w_full()
            .h(px(PERM_ROW_HEIGHT_PX))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(icon_slot(
                        permission_icon_glyph(perm),
                        15.0,
                        palette.text_secondary,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(12.5))
                            .text_color(palette.text_primary)
                            .child(perm.label(language)),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(InteractiveMotion::new(toggle_id.clone(), move |frame| {
                        let bg = apply_press_tint(
                            lerp_hsla(palette.control_bg, palette.popup_item_hover_bg, frame.hover),
                            frame.press,
                        );
                        let toggle_sel = toggle_id.to_string();
                        div()
                            .id(toggle_id.clone())
                            .debug_selector(move || toggle_sel.clone())
                            .h(px(24.0))
                            .px(px(8.0))
                            .rounded(px(5.0))
                            .bg(bg)
                            .border_1()
                            .border_color(palette.control_border)
                            .cursor_default()
                            .flex()
                            .items_center()
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(pill_text_color)
                            .on_click(on_toggle)
                            .child(decision_label)
                    }))
                    .child(
                        IconButton::new(reset_id, IconGlyph::RotateCcw)
                            .palette(palette)
                            .box_size(24.0)
                            .icon_size(12.5)
                            .ghost()
                            .tooltip(strings.site_info_reset_permission_tooltip)
                            .on_click(on_reset),
                    ),
            )
    }

    fn render_site_settings_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();
        let on_open_settings = self.callbacks.open_site_settings.clone();
        let on_open_settings_click = cx.listener(move |this, _ev, _win, cx| {
            this.dispatch_terminal(&on_open_settings, cx);
        });
        InteractiveMotion::new("site-info-open-settings-btn", move |frame| {
            let bg = apply_press_tint(
                lerp_hsla(
                    gpui::transparent_black(),
                    palette.popup_item_hover_bg,
                    frame.hover,
                ),
                frame.press,
            );
            div()
                .id("site-info-open-settings-btn")
                .debug_selector(|| "site-info-open-settings-btn".to_string())
                .w_full()
                .h(px(32.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .bg(bg)
                .cursor_default()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .on_click(on_open_settings_click)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(icon_slot(IconGlyph::Settings, 15.0, palette.text_secondary))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(palette.text_primary)
                                .child(strings.site_info_site_settings_btn),
                        ),
                )
                .child(
                    VectorIcon::new(IconGlyph::ChevronRight)
                        .size(14.0)
                        .color(palette.text_muted),
                )
        })
    }

    fn render_permissions_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();

        let mut list_col = div().w_full().flex().flex_col().gap(px(PERM_ROW_GAP_PX));
        if self.data.permissions.is_empty() {
            list_col = list_col.child(
                div()
                    .w_full()
                    .py(px(2.0))
                    .text_size(px(12.0))
                    .text_color(palette.text_muted)
                    .child(strings.site_info_permissions_empty),
            );
        } else {
            for &(perm, decision) in self
                .data
                .permissions
                .iter()
                .take(MAX_VISIBLE_SITE_PERMISSIONS)
            {
                list_col = list_col.child(self.render_permission_row(perm, decision, cx));
            }
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .mx(px(8.0))
                    .h(px(1.0))
                    .mb(px(4.0))
                    .bg(palette.card_border),
            )
            .child(
                div()
                    .px(px(8.0))
                    .text_size(px(11.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(palette.text_muted)
                    .child(strings.site_info_permissions_heading),
            )
            .child(div().w_full().px(px(8.0)).child(list_col))
            .child(self.render_site_settings_row(cx))
    }

    fn render_cookies_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();
        let subtitle: SharedString = if self.data.cookies_cleared {
            SharedString::from(strings.site_info_cookies_cleared)
        } else if let Some(count) = self.data.cookie_count {
            SharedString::from(format_cookie_count(count, self.language))
        } else {
            SharedString::from(strings.site_info_cookies_loading)
        };
        let btn_label = if self.data.cookies_cleared {
            strings.site_info_cookies_cleared
        } else {
            strings.site_info_cookies_clear
        };
        let on_clear = self.callbacks.clear_cookies.clone();
        let on_clear_click = cx.listener(move |this, _ev, _win, cx| {
            this.dispatch_live(&on_clear, cx);
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(div().mx(px(8.0)).h(px(1.0)).bg(palette.card_border))
            .child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(icon_slot(IconGlyph::Cookie, 15.0, palette.text_secondary))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(palette.text_primary)
                                            .child(strings.site_info_cookies_title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(palette.text_muted)
                                            .child(subtitle),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("site-info-clear-cookies-btn", btn_label)
                            .palette(palette)
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .disabled(self.data.cookies_cleared)
                            .on_click(on_clear_click),
                    ),
            )
    }
}

impl Render for SiteInfoPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);
        let opacity = self.motion.opacity();
        let palette = self.palette;
        let show_web_sections =
            self.data.security.state.is_web_origin() && self.data.origin.is_some();

        div()
            .id("site-info-popup")
            .size_full()
            .rounded(px(8.0))
            .bg(palette.popup_bg)
            .border_1()
            .border_color(palette.popup_border)
            .opacity(opacity)
            .py(px(12.0))
            .px(px(6.0))
            .flex()
            .flex_col()
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(self.render_header())
            .child(
                div()
                    .w_full()
                    .mt(px(10.0))
                    .child(self.render_connection_block(cx)),
            )
            .when(show_web_sections, |col| {
                col.child(
                    div()
                        .w_full()
                        .mt(px(10.0))
                        .child(self.render_permissions_section(cx)),
                )
                .child(
                    div()
                        .w_full()
                        .mt(px(10.0))
                        .child(self.render_cookies_section(cx)),
                )
            })
            .child(self.render_reload_banner(cx))
    }
}
