use gpui::{
    App, ClipboardItem, Context, FocusHandle, Hsla, IntoElement, KeyDownEvent, MouseButton, Render,
    SharedString, Window, div, prelude::*, px, rgba,
};
use std::rc::Rc;
use vetra_core::{CertificateInfo, Language, format_cert_date, map_key_to_us_qwerty};

use super::modal::ModalOverlayDriver;
use crate::text_input::text_drag_capture_canvas;
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, DialogShell, IconGlyph, SelectableTextGroup, UiPalette,
    VectorIcon, sync_window_hover_state,
};

pub const CERT_MODAL_WIDTH_PX: f32 = 468.0;
pub const CERT_MODAL_HEIGHT_PX: f32 = 564.0;

const FIELD_HOST: usize = 0;
const FIELD_SUBJECT_CN: usize = 1;
const FIELD_SUBJECT_O: usize = 2;
const FIELD_ISSUER_CN: usize = 3;
const FIELD_ISSUER_O: usize = 4;
const FIELD_VALID_FROM: usize = 5;
const FIELD_VALID_TO: usize = 6;
const FIELD_PROTOCOL: usize = 7;
const FIELD_SERIAL: usize = 8;
const FIELD_SHA256: usize = 9;

pub struct CertificateModalView {
    palette: UiPalette,
    language: Language,
    host: SharedString,
    cert: CertificateInfo,
    copied_fingerprint: bool,
    selection: SelectableTextGroup,
    focus_handle: FocusHandle,
    overlay: ModalOverlayDriver,
    on_close: Rc<dyn Fn(&mut App)>,
}

#[derive(Clone, Copy)]
struct SelectableFieldSpec {
    id: usize,
    selector: &'static str,
    font_size: f32,
    line_height: f32,
    color: Hsla,
}

impl CertificateModalView {
    #[expect(
        clippy::too_many_arguments,
        reason = "certificate modal constructor takes palette, language, host, cert, window, and close callback"
    )]
    #[must_use]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        host: impl Into<SharedString>,
        cert: CertificateInfo,
        reduce_motion: bool,
        on_close: Rc<dyn Fn(&mut App)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            palette: *palette,
            language,
            host: host.into(),
            cert,
            copied_fingerprint: false,
            selection: SelectableTextGroup::new(),
            focus_handle: cx.focus_handle(),
            overlay: ModalOverlayDriver::with_top_slide(window, reduce_motion, false),
            on_close,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors ModalOverlayDriver::attach_host parameters"
    )]
    pub fn attach_host_overlay(
        &mut self,
        popup_hwnd_raw: usize,
        scrim_hwnd_raw: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        background_test: bool,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        self.overlay.attach_host(
            popup_hwnd_raw,
            scrim_hwnd_raw,
            target_left_px,
            target_top_px,
            scale_factor,
            background_test,
            reduce_motion,
        );
        cx.notify();
    }

    pub fn begin_exit(
        &mut self,
        scrim_hwnd_raw: usize,
        on_complete: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (bool, usize) {
        self.overlay
            .begin_exit(scrim_hwnd_raw, on_complete, window, cx)
    }

    pub fn disarm_exit_callback(&mut self) {
        self.overlay.disarm_exit_callback();
    }

    fn dispatch_close(&mut self, cx: &mut Context<Self>) {
        if !self.overlay.try_dispatch_action() {
            return;
        }
        let cb = self.on_close.clone();
        cx.defer(move |cx| cb(cx));
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _win: &mut Window, cx: &mut Context<Self>) {
        if !self.overlay.can_accept_input() {
            return;
        }
        let ks = &ev.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let alt = ks.modifiers.alt;
        let shift = ks.modifiers.shift;
        let canonical =
            map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_ascii_lowercase());
        if ctrl && !alt && !shift {
            match canonical.as_str() {
                "c" => {
                    if let Some(selected) = self.selection.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
                    }
                    return;
                }
                "a" => {
                    if self.selection.select_all_active() {
                        cx.notify();
                    }
                    return;
                }
                _ => {}
            }
        }
        if !ctrl && !alt && !shift && (canonical == "escape" || canonical == "enter") {
            self.dispatch_close(cx);
        }
    }

    fn render_selectable_value(
        &self,
        spec: SelectableFieldSpec,
        value: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let click_text = value.to_string();
        let on_down = cx.listener(move |this, ev: &gpui::MouseDownEvent, win, cx| {
            cx.stop_propagation();
            this.focus_handle.focus(win, cx);
            this.selection.handle_mouse_down(
                spec.id,
                &click_text,
                ev.position,
                ev.click_count,
                ev.modifiers.shift,
            );
            cx.notify();
        });
        div()
            .debug_selector(move || spec.selector.to_string())
            .flex_1()
            .min_w(px(0.0))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, on_down)
            .child(self.selection.element(
                spec.id,
                value,
                spec.font_size,
                spec.line_height,
                spec.color,
            ))
    }

    fn render_kv_row(
        &self,
        field_id: usize,
        selector: &'static str,
        label: &'static str,
        value: SharedString,
        mono: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = &self.palette;
        div()
            .w_full()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(138.0))
                    .text_size(px(12.5))
                    .text_color(palette.text_muted)
                    .child(label),
            )
            .child(self.render_selectable_value(
                SelectableFieldSpec {
                    id: field_id,
                    selector,
                    font_size: if mono { 11.5 } else { 12.5 },
                    line_height: 16.0,
                    color: palette.text_primary,
                },
                value,
                cx,
            ))
    }

    fn render_section_title(palette: &UiPalette, title: &'static str) -> impl IntoElement {
        div()
            .w_full()
            .pt(px(6.0))
            .text_size(px(11.5))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(palette.text_muted)
            .child(title)
    }

    fn render_status_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = &self.palette;
        let is_error = self.cert.cert_error.is_error();
        let is_light = palette.window_bg.l > 0.5;
        let status_color: Hsla = if is_error {
            if is_light {
                rgba(0xdc_26_26_ff).into()
            } else {
                rgba(0xf8_71_71_ff).into()
            }
        } else if is_light {
            rgba(0x16_a3_4a_ff).into()
        } else {
            rgba(0x4a_de_80_ff).into()
        };
        let status_label = self.cert.cert_error.label(self.language);

        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .pb(px(4.0))
            .border_b_1()
            .border_color(palette.card_border)
            .child(self.render_selectable_value(
                SelectableFieldSpec {
                    id: FIELD_HOST,
                    selector: "cert-modal-host",
                    font_size: 13.0,
                    line_height: 18.0,
                    color: palette.text_secondary,
                },
                self.host.clone(),
                cx,
            ))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        VectorIcon::new(if is_error {
                            IconGlyph::TriangleAlert
                        } else {
                            IconGlyph::Lock
                        })
                        .size(13.0)
                        .color(status_color),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(status_color)
                            .child(status_label),
                    ),
            )
    }

    fn render_sha256_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let strings = self.language.strings();
        let sha256_text = if self.cert.sha256_fingerprint_hex.trim().is_empty() {
            SharedString::from(strings.cert_modal_not_specified)
        } else {
            SharedString::from(self.cert.sha256_fingerprint_hex.clone())
        };
        let can_copy_sha = !self.cert.sha256_fingerprint_hex.is_empty();
        let sha_to_copy = self.cert.sha256_fingerprint_hex.clone();
        let copy_label = if self.copied_fingerprint {
            strings.cert_modal_copied
        } else {
            strings.cert_modal_copy
        };
        let on_copy_sha = cx.listener(move |this, _ev, _win, cx| {
            if !sha_to_copy.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(sha_to_copy.clone()));
                this.copied_fingerprint = true;
                cx.notify();
            }
        });

        div()
            .w_full()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(8.0))
            .child(div().flex_1().min_w(px(0.0)).child(self.render_kv_row(
                FIELD_SHA256,
                "cert-modal-sha256",
                strings.cert_modal_sha256,
                sha256_text,
                true,
                cx,
            )))
            .when(can_copy_sha, |row| {
                row.child(
                    Button::new("cert-modal-copy-sha256", copy_label)
                        .palette(palette)
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Sm)
                        .on_click(on_copy_sha),
                )
            })
    }

    fn format_or_fallback(&self, value: &str) -> SharedString {
        if value.trim().is_empty() {
            SharedString::from(self.language.strings().cert_modal_not_specified)
        } else {
            SharedString::from(value.to_string())
        }
    }

    fn render_party_section(
        &self,
        title: &'static str,
        cn_field: (usize, &'static str, &str),
        org_field: (usize, &'static str, &str),
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let strings = self.language.strings();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(Self::render_section_title(&self.palette, title))
            .child(self.render_kv_row(
                cn_field.0,
                cn_field.1,
                strings.cert_modal_common_name,
                self.format_or_fallback(cn_field.2),
                false,
                cx,
            ))
            .child(self.render_kv_row(
                org_field.0,
                org_field.1,
                strings.cert_modal_organization,
                self.format_or_fallback(org_field.2),
                false,
                cx,
            ))
    }

    fn render_validity_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = self.language.strings();
        let not_spec = strings.cert_modal_not_specified;
        let valid_from = self.cert.valid_from_unix_secs.map_or_else(
            || SharedString::from(not_spec),
            |ts| SharedString::from(format_cert_date(ts, self.language)),
        );
        let valid_to = self.cert.valid_to_unix_secs.map_or_else(
            || SharedString::from(not_spec),
            |ts| SharedString::from(format_cert_date(ts, self.language)),
        );
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(Self::render_section_title(
                &self.palette,
                strings.cert_modal_validity_section,
            ))
            .child(self.render_kv_row(
                FIELD_VALID_FROM,
                "cert-modal-valid-from",
                strings.cert_modal_valid_from,
                valid_from,
                false,
                cx,
            ))
            .child(self.render_kv_row(
                FIELD_VALID_TO,
                "cert-modal-valid-to",
                strings.cert_modal_valid_to,
                valid_to,
                false,
                cx,
            ))
    }

    fn render_details_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = self.language.strings();
        let protocol = SharedString::from(
            self.cert
                .tls_version
                .display_label()
                .unwrap_or(strings.cert_modal_not_specified),
        );
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(Self::render_section_title(
                &self.palette,
                strings.cert_modal_details_section,
            ))
            .child(self.render_kv_row(
                FIELD_PROTOCOL,
                "cert-modal-protocol",
                strings.cert_modal_protocol,
                protocol,
                false,
                cx,
            ))
            .child(self.render_kv_row(
                FIELD_SERIAL,
                "cert-modal-serial",
                strings.cert_modal_serial,
                self.format_or_fallback(&self.cert.serial_number_hex),
                true,
                cx,
            ))
            .child(self.render_sha256_row(cx))
    }

    fn render_cert_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = self.language.strings();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(self.render_status_header(cx))
            .child(self.render_party_section(
                strings.cert_modal_subject_section,
                (
                    FIELD_SUBJECT_CN,
                    "cert-modal-subject-cn",
                    &self.cert.subject_common_name,
                ),
                (
                    FIELD_SUBJECT_O,
                    "cert-modal-subject-org",
                    &self.cert.subject_organization,
                ),
                cx,
            ))
            .child(self.render_party_section(
                strings.cert_modal_issuer_section,
                (
                    FIELD_ISSUER_CN,
                    "cert-modal-issuer-cn",
                    &self.cert.issuer_common_name,
                ),
                (
                    FIELD_ISSUER_O,
                    "cert-modal-issuer-org",
                    &self.cert.issuer_organization,
                ),
                cx,
            ))
            .child(self.render_validity_section(cx))
            .child(self.render_details_section(cx))
    }
}

impl Render for CertificateModalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let frame = self.overlay.step_in_render(window, cx);
        let palette = self.palette;
        let strings = self.language.strings();
        let on_close = cx.listener(|this, _ev, _win, cx| {
            this.dispatch_close(cx);
        });

        let on_bg_down = cx.listener(|this, _ev, _win, cx| {
            if this.selection.clear() {
                cx.notify();
            }
        });
        let on_drag_move = cx.listener(|this, ev: &gpui::MouseMoveEvent, _win, cx| {
            if this.selection.is_dragging() && this.selection.handle_drag_move(ev.position) {
                cx.notify();
            }
        });
        let on_drag_up = cx.listener(|this, _ev: &gpui::MouseUpEvent, _win, _cx| {
            this.selection.stop_dragging();
        });

        div()
            .size_full()
            .relative()
            .on_mouse_down(MouseButton::Left, on_bg_down)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_0()
                    .child(text_drag_capture_canvas(on_drag_move, on_drag_up)),
            )
            .child(
                DialogShell::new(
                    "certificate-modal-dialog",
                    self.focus_handle.clone(),
                    strings.cert_modal_title,
                )
                .palette(palette)
                .phase(frame.phase)
                .closing(!self.overlay.can_accept_input())
                .on_key_down(cx.listener(Self::handle_key_down))
                .child(self.render_cert_body(cx))
                .footer_action(
                    Button::new("cert-modal-close-btn", strings.cert_modal_close)
                        .palette(palette)
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Md)
                        .on_click(on_close),
                ),
            )
    }
}
