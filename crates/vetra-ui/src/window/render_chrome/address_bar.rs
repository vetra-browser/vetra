use super::super::*;
use super::window_controls::{
    ADDRESS_INLINE_PILL_HEIGHT_PX, ADDRESS_INLINE_PILL_LEADING_GAP_PX,
    measure_address_inline_pill_width, render_address_inline_pill, resolve_frozen_badge_snapshot,
};
use super::{ChromePanelRenderCtx, ToolbarItemRenderState};
use vetra_core::SiteSecurityState;

const ADDRESS_SITE_INFO_ICON_ONLY_WIDTH_PX: f32 = 24.0;
const ADDRESS_SITE_INFO_TRAILING_GAP_PX: f32 = 4.0;

fn adjust_address_bar_inline_side_insets(padding: &mut Option<vetra_core::Edges>) -> (f32, f32) {
    let css_left_pad = padding.map_or(10.0, |p| p.left);
    let css_right_pad = padding.map_or(10.0, |p| p.right);
    let pill_left_inset = padding.map_or(4.0, |p| p.top.min(p.bottom).clamp(0.0, css_left_pad));
    let pill_right_inset = padding.map_or(4.0, |p| p.top.min(p.bottom).clamp(0.0, css_right_pad));
    let extra_left_pad_px = (css_left_pad - pill_left_inset).max(0.0);
    let extra_right_pad_px = (css_right_pad - pill_right_inset).max(0.0);
    if let Some(pad) = padding.as_mut() {
        if extra_left_pad_px > 0.0 {
            pad.left = pill_left_inset;
        }
        if extra_right_pad_px > 0.0 {
            pad.right = pill_right_inset;
        }
    }
    (extra_left_pad_px, extra_right_pad_px)
}

fn resolve_site_info_indicator_visuals(
    state: SiteSecurityState,
    palette: &UiPalette,
) -> (IconGlyph, Hsla, Hsla, Hsla) {
    let is_light = palette.window_bg.l > 0.5;
    let warning_text: Hsla = if is_light {
        rgba(0xb4_53_09_ff).into()
    } else {
        rgba(0xfb_bf_24_ff).into()
    };
    let warning_fill: Hsla = if is_light {
        rgba(0xf5_9e_0b_22).into()
    } else {
        rgba(0xf5_9e_0b_24).into()
    };
    let danger_text: Hsla = if is_light {
        rgba(0xb9_1c_1c_ff).into()
    } else {
        rgba(0xf8_71_71_ff).into()
    };
    let danger_fill: Hsla = if is_light {
        rgba(0xef_44_44_22).into()
    } else {
        rgba(0xef_44_44_26).into()
    };
    match state {
        SiteSecurityState::CertificateError => (
            IconGlyph::TriangleAlert,
            danger_text,
            danger_fill,
            danger_text,
        ),
        SiteSecurityState::InsecureHttp | SiteSecurityState::MixedContent => (
            IconGlyph::TriangleAlert,
            warning_text,
            warning_fill,
            warning_text,
        ),
        SiteSecurityState::InternalPage => (
            IconGlyph::VetraLogo,
            palette.text_secondary,
            gpui::transparent_black(),
            palette.text_secondary,
        ),
        SiteSecurityState::LocalFile => (
            IconGlyph::FileText,
            palette.text_secondary,
            gpui::transparent_black(),
            palette.text_secondary,
        ),
        SiteSecurityState::Secure | SiteSecurityState::Neutral => (
            IconGlyph::SiteTune,
            palette.text_secondary,
            gpui::transparent_black(),
            palette.text_secondary,
        ),
    }
}

type SiteInfoIndicatorDownHandler = Rc<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App)>;
type AddressBookmarkMouseDownHandler = Rc<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App)>;
type AddressBookmarkHoverHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

fn render_site_info_indicator_pill(
    badge_state: SiteSecurityState,
    label: SharedString,
    badge_anim_w: Option<f32>,
    site_info_open: bool,
    palette: &UiPalette,
    down: SiteInfoIndicatorDownHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let show_label = badge_state.shows_not_secure_label();
    let (icon, icon_color, rest_bg, text_color) =
        resolve_site_info_indicator_visuals(badge_state, &palette);
    InteractiveMotion::new("address-site-info-btn", move |frame| {
        let hover_bg = lerp_hsla(
            rest_bg,
            palette.popup_item_hover_bg,
            frame.hover.max(frame.active),
        );
        let bg = apply_press_tint(hover_bg, frame.press);
        let down_cb = down.clone();
        let mut el = div()
            .id("address-site-info-btn")
            .flex_shrink_0()
            .h(px(ADDRESS_INLINE_PILL_HEIGHT_PX))
            .rounded(px(4.5))
            .bg(bg)
            .cursor_default()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.5))
            .overflow_hidden()
            .on_mouse_down(gpui::MouseButton::Left, move |ev, win, cx| {
                down_cb(ev, win, cx);
            })
            .child(
                VectorIcon::new(icon)
                    .size(if show_label {
                        13.0
                    } else if icon == IconGlyph::SiteTune {
                        16.0
                    } else {
                        14.0
                    })
                    .color(icon_color),
            );
        if show_label {
            el = el.px(px(6.0)).child(
                div()
                    .text_size(px(11.5))
                    .line_height(px(14.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(text_color)
                    .whitespace_nowrap()
                    .child(label.clone()),
            );
        }
        if let Some(w_px) = badge_anim_w {
            el = el.w(px(w_px));
        }
        el
    })
    .active(site_info_open)
}

struct UrlRenderSpan {
    range: std::ops::Range<usize>,
    unfocused_tone: Option<vetra_core::UrlDisplayTone>,
}

struct PaintedUrlSpan {
    range: std::ops::Range<usize>,
    line: gpui::ShapedLine,
    start_x: f32,
    natural_w: f32,
    anim_w: f32,
    hidden: bool,
}

struct AddressTextPaintParams {
    bounds: Bounds<Pixels>,
    font: gpui::Font,
    font_size: Pixels,
    line_height: Pixels,
    text_color: Hsla,
    muted_color: Hsla,
    color_t: f32,
    focused: bool,
    show_caret: bool,
    sel_range: std::ops::Range<usize>,
    cursor_idx: usize,
    caret_active_at: Instant,
    reduce_motion: bool,
}

fn partition_url_render_spans(
    text: &str,
    settings: vetra_core::UrlDisplaySettings,
) -> Vec<UrlRenderSpan> {
    if text.is_empty() {
        return Vec::new();
    }
    let segments = vetra_core::split_url_for_display_highlight(text, settings);
    let mut spans = Vec::with_capacity(segments.len() + 2);
    let mut cursor = 0;
    for seg in segments {
        if seg.range.start > cursor {
            spans.push(UrlRenderSpan {
                range: cursor..seg.range.start,
                unfocused_tone: None,
            });
        }
        cursor = seg.range.end;
        spans.push(UrlRenderSpan {
            range: seg.range,
            unfocused_tone: Some(seg.tone),
        });
    }
    if cursor < text.len() {
        spans.push(UrlRenderSpan {
            range: cursor..text.len(),
            unfocused_tone: None,
        });
    }
    spans
}

fn animated_x_for_byte(spans: &[PaintedUrlSpan], byte_idx: usize, reveal_t: f32) -> f32 {
    for span in spans {
        if byte_idx <= span.range.end {
            let local_idx = byte_idx.saturating_sub(span.range.start);
            let local_x = f32::from(span.line.x_for_index(local_idx));
            return if span.hidden {
                span.start_x + local_x * reveal_t
            } else {
                span.start_x + local_x
            };
        }
    }
    spans.last().map_or(0.0, |s| s.start_x + s.anim_w)
}

fn paint_address_caret(
    caret_x: Pixels,
    box_y: Pixels,
    params: &AddressTextPaintParams,
    window: &mut Window,
) {
    let alpha = caret_blink_alpha(
        Instant::now().saturating_duration_since(params.caret_active_at),
        params.reduce_motion,
    );
    let caret_bounds = Bounds::new(
        point(params.bounds.origin.x + caret_x, box_y),
        size(px(2.0), params.line_height),
    );
    window.paint_quad(fill(
        caret_bounds,
        Hsla::from(rgba(0x93_c5_fd_ff)).opacity(alpha),
    ));
    if !params.reduce_motion {
        window.request_animation_frame();
    }
}

fn shape_animated_url_spans(
    display_text: &str,
    spans: &[UrlRenderSpan],
    reveal_t: f32,
    params: &AddressTextPaintParams,
    window: &Window,
) -> Vec<PaintedUrlSpan> {
    let mut painted = Vec::with_capacity(spans.len());
    let mut cursor_x = 0.0_f32;
    for span in spans {
        let slice = &display_text[span.range.clone()];
        let color = match span.unfocused_tone {
            Some(vetra_core::UrlDisplayTone::Primary) => params.text_color,
            Some(vetra_core::UrlDisplayTone::Muted) => {
                lerp_hsla(params.muted_color, params.text_color, params.color_t)
            }
            None => params.text_color.opacity(reveal_t),
        };
        let run = TextRun {
            len: slice.len(),
            font: params.font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            SharedString::from(slice.to_string()),
            params.font_size,
            &[run],
            None,
        );
        let natural_w = f32::from(line.width);
        let hidden = span.unfocused_tone.is_none();
        let anim_w = if hidden {
            natural_w * reveal_t
        } else {
            natural_w
        };
        painted.push(PaintedUrlSpan {
            range: span.range.clone(),
            line,
            start_x: cursor_x,
            natural_w,
            anim_w,
            hidden,
        });
        cursor_x += anim_w;
    }
    painted
}

fn paint_animated_address_url(
    display_text: &str,
    spans: &[UrlRenderSpan],
    reveal_t: f32,
    params: &AddressTextPaintParams,
    window: &mut Window,
    cx: &mut App,
) -> Option<gpui::ShapedLine> {
    let painted = shape_animated_url_spans(display_text, spans, reveal_t, params, window);
    let ref_line = &painted.first()?.line;
    let delta_y = resolve_optical_baseline_delta(
        ref_line.ascent,
        ref_line.descent,
        params.font_size,
        ref_line.runs.first().map(|r| r.font_id),
        window,
    );
    let (box_y, glyph_paint_y) = address_text_vertical_positions(
        params.bounds.origin.y,
        params.bounds.size.height,
        params.line_height,
        delta_y,
    );

    if params.focused && params.sel_range.start != params.sel_range.end {
        let start_x = animated_x_for_byte(&painted, params.sel_range.start, reveal_t);
        let end_x = animated_x_for_byte(&painted, params.sel_range.end, reveal_t);
        let sel_bounds = Bounds::new(
            point(params.bounds.origin.x + px(start_x), box_y),
            size(px((end_x - start_x).max(2.0)), params.line_height),
        );
        window.paint_quad(fill(sel_bounds, rgba(0x3b_82_f6_66)));
    }

    for span in &painted {
        if !span.hidden {
            let origin = point(params.bounds.origin.x + px(span.start_x), glyph_paint_y);
            let _ = span.line.paint(
                origin,
                params.line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        } else if span.anim_w > 0.5 {
            let clip_bounds = Bounds::new(
                point(
                    params.bounds.origin.x + px(span.start_x),
                    params.bounds.origin.y,
                ),
                size(px(span.anim_w), params.bounds.size.height),
            );
            let paint_x = if span.range.start == 0 {
                span.start_x - (span.natural_w - span.anim_w)
            } else {
                span.start_x
            };
            let origin = point(params.bounds.origin.x + px(paint_x), glyph_paint_y);
            window.with_content_mask(
                Some(gpui::ContentMask {
                    bounds: clip_bounds,
                }),
                |window| {
                    let _ = span.line.paint(
                        origin,
                        params.line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                },
            );
        }
    }

    if params.show_caret {
        let caret_x = px(animated_x_for_byte(&painted, params.cursor_idx, reveal_t));
        paint_address_caret(caret_x, box_y, params, window);
    }
    if params.focused {
        let full_run = TextRun {
            len: display_text.len(),
            font: params.font.clone(),
            color: params.text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        return Some(window.text_system().shape_line(
            SharedString::from(display_text.to_string()),
            params.font_size,
            &[full_run],
            None,
        ));
    }
    None
}

fn build_unfocused_display_and_runs(
    display_text: &str,
    spans: &[UrlRenderSpan],
    font: &gpui::Font,
    primary_color: Hsla,
    muted_color: Hsla,
) -> (SharedString, Vec<TextRun>, Vec<std::ops::Range<usize>>) {
    let mut shown = String::with_capacity(display_text.len());
    let mut runs = Vec::with_capacity(spans.len());
    let mut visible_ranges = Vec::with_capacity(spans.len());
    for span in spans {
        let Some(tone) = span.unfocused_tone else {
            continue;
        };
        let slice = &display_text[span.range.clone()];
        shown.push_str(slice);
        visible_ranges.push(span.range.clone());
        runs.push(TextRun {
            len: slice.len(),
            font: font.clone(),
            color: match tone {
                vetra_core::UrlDisplayTone::Primary => primary_color,
                vetra_core::UrlDisplayTone::Muted => muted_color,
            },
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    (SharedString::from(shown), runs, visible_ranges)
}

fn paint_settled_address_url(
    display_text: &SharedString,
    spans: &[UrlRenderSpan],
    use_unfocused_runs: bool,
    is_placeholder: bool,
    params: &AddressTextPaintParams,
    window: &mut Window,
    cx: &mut App,
) -> (
    Option<gpui::ShapedLine>,
    Option<crate::text_input::UnfocusedUrlHitMap>,
) {
    let (shaped_text, runs, visible_ranges) = if use_unfocused_runs {
        let (shown, runs, ranges) = build_unfocused_display_and_runs(
            display_text,
            spans,
            &params.font,
            params.text_color,
            lerp_hsla(params.muted_color, params.text_color, params.color_t),
        );
        (shown, runs, Some(ranges))
    } else {
        (
            display_text.clone(),
            vec![TextRun {
                len: display_text.len(),
                font: params.font.clone(),
                color: params.text_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        )
    };
    let line = window
        .text_system()
        .shape_line(shaped_text, params.font_size, &runs, None);
    let delta_y = resolve_optical_baseline_delta(
        line.ascent,
        line.descent,
        params.font_size,
        line.runs.first().map(|r| r.font_id),
        window,
    );
    let (box_y, glyph_paint_y) = address_text_vertical_positions(
        params.bounds.origin.y,
        params.bounds.size.height,
        params.line_height,
        delta_y,
    );
    let text_origin = point(params.bounds.origin.x, glyph_paint_y);

    let map_idx = |full_idx: usize| match visible_ranges.as_deref() {
        Some(ranges) => crate::text_input::full_byte_to_shown_byte(ranges, full_idx),
        None => full_idx,
    };

    if params.focused && params.sel_range.start != params.sel_range.end {
        let start_x = line.x_for_index(map_idx(params.sel_range.start));
        let end_x = line.x_for_index(map_idx(params.sel_range.end));
        let sel_bounds = Bounds::new(
            point(params.bounds.origin.x + start_x, box_y),
            size((end_x - start_x).max(px(2.0)), params.line_height),
        );
        window.paint_quad(fill(sel_bounds, rgba(0x3b_82_f6_66)));
    }
    let _ = line.paint(
        text_origin,
        params.line_height,
        TextAlign::Left,
        None,
        window,
        cx,
    );
    if params.show_caret {
        paint_address_caret(
            line.x_for_index(map_idx(params.cursor_idx)),
            box_y,
            params,
            window,
        );
    }
    if is_placeholder {
        (None, None)
    } else if let Some(ranges) = visible_ranges {
        let full_run = TextRun {
            len: display_text.len(),
            font: params.font.clone(),
            color: params.text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let full_line = window.text_system().shape_line(
            display_text.clone(),
            params.font_size,
            &[full_run],
            None,
        );
        (
            Some(full_line),
            Some(crate::text_input::UnfocusedUrlHitMap {
                line,
                visible_ranges: ranges,
            }),
        )
    } else {
        (Some(line), None)
    }
}

fn resolve_address_url_reveal_target(
    focused: bool,
    holds_url_reveal: bool,
) -> crate::motion::AddressUrlRevealTarget {
    if !focused {
        crate::motion::AddressUrlRevealTarget::Unfocused
    } else if holds_url_reveal {
        crate::motion::AddressUrlRevealTarget::BrightenedOnly
    } else {
        crate::motion::AddressUrlRevealTarget::Revealed
    }
}

impl ChromePanelRenderCtx<'_> {
    fn render_address_text_canvas(&self, muted_color: Hsla) -> impl IntoElement {
        let strings = self.window_ref.settings.language.strings();
        let focused = !self.customizing && self.window_ref.address.focused;
        let reveal_target =
            resolve_address_url_reveal_target(focused, self.window_ref.address.holds_url_reveal());
        let show_caret = focused && !self.window_ref.address.is_pending_unfocused();
        let url_display = self.window_ref.settings.url_display;
        let caret_active_at = self.window_ref.address.caret_active_at;
        let text_value = self.window_ref.address.input.text().to_string();
        let is_placeholder = !focused && text_value.is_empty();
        let display_text: SharedString = if is_placeholder {
            SharedString::from(strings.address_placeholder)
        } else {
            SharedString::from(text_value)
        };
        let sel_range = self.window_ref.address.input.selected_range();
        let cursor_idx = self.window_ref.address.input.cursor();
        let address_line = self.window_ref.address.shaped_line.clone();
        let address_unfocused_map = self.window_ref.address.unfocused_hit_map.clone();
        let address_origin_x = self.window_ref.address.text_origin_x.clone();
        let address_url_reveal = self.window_ref.address_url_reveal.clone();

        canvas(
            |_bounds, _window, _cx| {},
            move |bounds, (), window, cx| {
                let text_style = window.text_style();
                let font_size = text_style.font_size.to_pixels(window.rem_size());
                let line_height = (font_size * 1.35).max(px(18.0));
                let text_color = if is_placeholder {
                    rgba(0x9c_a3_af_aa).into()
                } else {
                    text_style.color
                };
                let reduce_motion = cx.reduce_motion();
                *address_origin_x.borrow_mut() = f32::from(bounds.origin.x);

                let spans = if is_placeholder {
                    Vec::new()
                } else {
                    partition_url_render_spans(&display_text, url_display)
                };
                let has_url_formatting = !is_placeholder
                    && spans
                        .iter()
                        .any(|s| s.unfocused_tone != Some(vetra_core::UrlDisplayTone::Primary));
                let anim_frame = address_url_reveal.borrow_mut().step(
                    &display_text,
                    reveal_target,
                    has_url_formatting,
                    Instant::now(),
                    reduce_motion,
                );
                if !anim_frame.settled {
                    window.request_animation_frame();
                }

                let params = AddressTextPaintParams {
                    bounds,
                    font: text_style.font(),
                    font_size,
                    line_height,
                    text_color,
                    muted_color,
                    color_t: anim_frame.color_t,
                    focused,
                    show_caret,
                    sel_range: sel_range.clone(),
                    cursor_idx,
                    caret_active_at,
                    reduce_motion,
                };

                if has_url_formatting
                    && anim_frame.reveal_t > 1e-4
                    && anim_frame.reveal_t < 1.0 - 1e-4
                {
                    *address_line.borrow_mut() = paint_animated_address_url(
                        &display_text,
                        &spans,
                        anim_frame.reveal_t,
                        &params,
                        window,
                        cx,
                    );
                } else {
                    let (full_line, unfocused_map) = paint_settled_address_url(
                        &display_text,
                        &spans,
                        has_url_formatting && anim_frame.reveal_t <= 1e-4,
                        is_placeholder,
                        &params,
                        window,
                        cx,
                    );
                    *address_line.borrow_mut() = full_line;
                    *address_unfocused_map.borrow_mut() = unfocused_map;
                }
            },
        )
        .w_full()
        .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
    }

    fn build_blocked_popups_badge_reveal(
        &self,
        palette: &UiPalette,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> (bool, AnyElement) {
        let palette = *palette;
        let strings = self.window_ref.settings.language.strings();
        let blocked_popups_count = if self.customizing {
            0
        } else {
            self.window_ref.active_tab_blocked_popups_count()
        };
        let blocked_popups_open = !self.customizing && self.window_ref.is_blocked_popups_open(cx);
        let show_blocked_popups_badge =
            !self.customizing && (blocked_popups_count > 0 || blocked_popups_open);
        let live_blocked_badge_text = if blocked_popups_count > 1 {
            SharedString::from(format!(
                "{} ({})",
                strings.popup_blocked_badge, blocked_popups_count
            ))
        } else {
            SharedString::from(strings.popup_blocked_badge)
        };
        let blocked_badge_text = resolve_frozen_badge_snapshot(
            &self.window_ref.blocked_popups.badge_snapshot,
            show_blocked_popups_badge,
            live_blocked_badge_text,
        );
        let blocked_badge_anim_w = if show_blocked_popups_badge
            || self
                .window_ref
                .blocked_popups
                .badge_snapshot
                .borrow()
                .is_some()
        {
            let target_w =
                measure_address_inline_pill_width(&blocked_badge_text, self.scale_factor, window);
            let (w, settled) = self
                .window_ref
                .blocked_popups
                .badge_width_spring
                .borrow_mut()
                .step(target_w, self.now, self.reduce_motion);
            if !settled {
                window.request_animation_frame();
            }
            Some(w)
        } else {
            None
        };
        let blocked_snapshot_slot = self.window_ref.blocked_popups.badge_snapshot.clone();
        let blocked_width_spring_slot = self.window_ref.blocked_popups.badge_width_spring.clone();
        let on_blocked_popups_down = Rc::new(cx.listener(
            |this, _event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.toggle_blocked_popups_popup(window, cx);
            },
        ));
        let mut blocked_reveal = AnimatedHorizontalReveal::new(
            "address-blocked-popups-reveal",
            show_blocked_popups_badge,
            move || {
                render_address_inline_pill(
                    "address-blocked-popups-btn",
                    IconGlyph::PopupBlocked,
                    blocked_badge_text.clone(),
                    blocked_badge_anim_w,
                    blocked_popups_open,
                    &palette,
                    on_blocked_popups_down.clone(),
                )
            },
        )
        .leading_gap_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX)
        .on_settled_closed(move || {
            *blocked_snapshot_slot.borrow_mut() = None;
            blocked_width_spring_slot.borrow_mut().reset();
        });
        if let Some(w) = blocked_badge_anim_w {
            blocked_reveal = blocked_reveal.known_width_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX + w);
        }
        (show_blocked_popups_badge, blocked_reveal.into_any_element())
    }

    fn build_page_zoom_badge_reveal(
        &self,
        palette: &UiPalette,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> (bool, AnyElement) {
        let palette = *palette;
        let (zoom_origin, effective_zoom_pct, default_zoom_pct, has_custom_site_zoom) =
            self.window_ref.active_tab_zoom_snapshot();
        let page_zoom_open = !self.customizing && self.window_ref.is_page_zoom_popup_open(cx);
        let show_zoom_badge = !self.customizing
            && zoom_origin.is_some()
            && (effective_zoom_pct != default_zoom_pct || has_custom_site_zoom || page_zoom_open);
        let live_zoom_glyph = page_zoom_icon_glyph(effective_zoom_pct, default_zoom_pct);
        let live_zoom_text = SharedString::from(format_zoom_percent(effective_zoom_pct));
        let (zoom_badge_glyph, zoom_badge_text) = resolve_frozen_badge_snapshot(
            &self.window_ref.page_zoom.badge_snapshot,
            show_zoom_badge,
            (live_zoom_glyph, live_zoom_text),
        );
        let zoom_badge_anim_w =
            if show_zoom_badge || self.window_ref.page_zoom.badge_snapshot.borrow().is_some() {
                let target_w =
                    measure_address_inline_pill_width(&zoom_badge_text, self.scale_factor, window);
                let (w, settled) = self
                    .window_ref
                    .page_zoom
                    .badge_width_spring
                    .borrow_mut()
                    .step(target_w, self.now, self.reduce_motion);
                if !settled {
                    window.request_animation_frame();
                }
                Some(w)
            } else {
                None
            };
        let zoom_snapshot_slot = self.window_ref.page_zoom.badge_snapshot.clone();
        let zoom_width_spring_slot = self.window_ref.page_zoom.badge_width_spring.clone();
        let zoom_btn_bounds_slot = self.window_ref.page_zoom.btn_bounds.clone();
        let on_page_zoom_down = Rc::new(cx.listener(
            |this, _event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.toggle_page_zoom_popup(window, cx);
            },
        ));
        let mut zoom_reveal =
            AnimatedHorizontalReveal::new("address-page-zoom-reveal", show_zoom_badge, move || {
                let pill = render_address_inline_pill(
                    "address-page-zoom-btn",
                    zoom_badge_glyph,
                    zoom_badge_text.clone(),
                    zoom_badge_anim_w,
                    page_zoom_open,
                    &palette,
                    on_page_zoom_down.clone(),
                );
                BoundsProbe::new(pill, move |b| {
                    *zoom_btn_bounds_slot.borrow_mut() = Some(b);
                })
            })
            .leading_gap_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX)
            .on_settled_closed(move || {
                *zoom_snapshot_slot.borrow_mut() = None;
                zoom_width_spring_slot.borrow_mut().reset();
            });
        if let Some(w) = zoom_badge_anim_w {
            zoom_reveal = zoom_reveal.known_width_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX + w);
        }
        (show_zoom_badge, zoom_reveal.into_any_element())
    }

    fn render_bookmark_button(
        glyph: IconGlyph,
        icon_color: Hsla,
        bookmark_popup_open: bool,
        palette: &UiPalette,
        down: AddressBookmarkMouseDownHandler,
        hover: AddressBookmarkHoverHandler,
    ) -> impl IntoElement {
        let palette = *palette;
        InteractiveMotion::new("address-bookmark-btn", move |frame| {
            let bg = lerp_optional_hsla(
                None,
                Some(palette.popup_item_hover_bg),
                frame.hover.max(frame.active),
            )
            .map(|c| apply_press_tint(c, frame.press));
            let down_cb = down.clone();
            let hover_cb = hover.clone();
            #[cfg_attr(
                not(test),
                expect(
                    unused_mut,
                    reason = "mutated only in #[cfg(test)] to attach debug selectors"
                )
            )]
            let mut el = div()
                .id("address-bookmark-btn")
                .flex_shrink_0()
                .w(px(ADDRESS_SITE_INFO_ICON_ONLY_WIDTH_PX))
                .h(px(ADDRESS_INLINE_PILL_HEIGHT_PX))
                .rounded(px(4.5))
                .cursor_default()
                .flex()
                .items_center()
                .justify_center()
                .when_some(bg, gpui::Styled::bg)
                .on_hover(move |hovered, win, cx| hover_cb(hovered, win, cx))
                .on_mouse_down(gpui::MouseButton::Left, move |ev, win, cx| {
                    down_cb(ev, win, cx);
                })
                .child(VectorIcon::new(glyph).size(14.5).color(icon_color));
            #[cfg(test)]
            {
                el = el.debug_selector(|| "address-bookmark-btn".to_string());
            }
            el
        })
        .active(bookmark_popup_open)
    }

    fn build_bookmark_button_reveal(
        &self,
        palette: &UiPalette,
        cx: &mut Context<VetraWindow>,
    ) -> (bool, AnyElement) {
        let palette = *palette;
        let strings = self.window_ref.settings.language.strings();
        let active_display_url = self
            .window_ref
            .state
            .active_tab()
            .map_or_default(|t| vetra_core::format_url_for_display(&t.url));
        let bookmark_popup_open = !self.customizing && self.window_ref.is_bookmark_popup_open(cx);
        let is_editing_different_text = self.window_ref.address.focused
            && !bookmark_popup_open
            && self.window_ref.address.input.text() != active_display_url;
        let show_bookmark_btn = !self.customizing
            && self.window_ref.active_tab_bookmark_target().is_some()
            && !is_editing_different_text;
        let is_bookmarked = show_bookmark_btn && self.window_ref.is_active_tab_bookmarked();
        let glyph = if is_bookmarked {
            IconGlyph::BookmarkFilled
        } else {
            IconGlyph::Bookmark
        };
        let icon_color = if is_bookmarked {
            palette.accent_border
        } else {
            palette.text_secondary
        };
        let tooltip_label: SharedString = if is_bookmarked {
            strings.bookmarks_tooltip_edit.into()
        } else {
            strings.bookmarks_tooltip_add.into()
        };
        let tooltip_shortcut = self
            .window_ref
            .chrome_tooltip_shortcut_hint(ShortcutAction::BookmarkPage);

        let btn_bounds_slot = self.window_ref.bookmark_popup.btn_bounds.clone();
        let btn_bounds_for_hover = self.window_ref.bookmark_popup.btn_bounds.clone();
        let on_bookmark_down = Rc::new(cx.listener(
            |this, _event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.close_chrome_tooltip(true, cx);
                this.toggle_bookmark_popup(window, cx);
            },
        ));
        let on_bookmark_hover = Rc::new(cx.listener(move |this, hovered: &bool, window, cx| {
            let anchor = *btn_bounds_for_hover.borrow();
            this.set_chrome_tooltip_hover(
                &SharedString::from("address-bookmark-btn"),
                *hovered,
                tooltip_label.clone(),
                tooltip_shortcut.clone(),
                anchor,
                window,
                cx,
            );
        }));

        let reveal = AnimatedHorizontalReveal::new(
            "address-bookmark-btn-reveal",
            show_bookmark_btn,
            move || {
                let btn = Self::render_bookmark_button(
                    glyph,
                    icon_color,
                    bookmark_popup_open,
                    &palette,
                    on_bookmark_down.clone(),
                    on_bookmark_hover.clone(),
                );
                BoundsProbe::new(btn, move |b| {
                    *btn_bounds_slot.borrow_mut() = Some(b);
                })
            },
        )
        .leading_gap_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX)
        .known_width_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX + ADDRESS_SITE_INFO_ICON_ONLY_WIDTH_PX)
        .into_any_element();
        (show_bookmark_btn, reveal)
    }

    fn build_address_mouse_down_listener(
        cx: &mut Context<VetraWindow>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.cancel_active_shortcut_recording();
            this.select_state.dismiss();
            this.blur_active_settings_inputs();
            this.internal_pages.history_search.blur();
            this.set_js_dialog_chrome_focus_override(true, cx);
            this.focus_handle.focus(window, cx);
            let _ = this.engine.focus_host();
            let was_focused = this.address.focused;
            let now = Instant::now();
            if was_focused {
                this.address_url_reveal
                    .borrow_mut()
                    .snap(this.address.input.text(), true, now);
            }
            this.address_suggestions.inline_target_url = None;
            this.address.handle_address_mouse_down(
                f32::from(event.position.x),
                event.click_count,
                event.modifiers.shift,
                now,
            );
            if !was_focused && !this.address.input.text().trim().is_empty() {
                this.refresh_address_suggestions(true, window, cx);
            }
            cx.notify();
        })
    }

    fn resolve_address_input_focus_border(
        st: &ResolvedInteractiveStyle,
        hover: f32,
        active: f32,
        target: Hsla,
    ) -> Hsla {
        let rest_bc = st
            .base
            .border_color
            .or_else(|| st.base.border.map(|b| b.color))
            .map_or(target, crate::style_bridge::to_hsla);
        let hov_bc = st
            .hover
            .border_color
            .or_else(|| st.hover.border.map(|b| b.color))
            .map_or(rest_bc, crate::style_bridge::to_hsla);
        let base_bc = lerp_hsla(rest_bc, hov_bc, hover);
        lerp_hsla(base_bc, target, active)
    }

    fn build_site_info_indicator_reveal(
        &self,
        palette: &UiPalette,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> (bool, AnyElement) {
        let palette = *palette;
        let strings = self.window_ref.settings.language.strings();
        let security = self.window_ref.active_tab_security_snapshot();
        let site_info_open = !self.customizing && self.window_ref.is_site_info_popup_open(cx);
        let active_display_url = self
            .window_ref
            .state
            .active_tab()
            .map_or_default(|t| vetra_core::format_url_for_display(&t.url));
        let is_editing_different_text = self.window_ref.address.focused
            && !site_info_open
            && self.window_ref.address.input.text() != active_display_url;
        let show_indicator = !self.customizing
            && security.state != SiteSecurityState::Neutral
            && !is_editing_different_text;

        let live_label: SharedString = if security.state.shows_not_secure_label() {
            SharedString::from(strings.site_info_not_secure_badge)
        } else {
            SharedString::default()
        };
        let (badge_state, badge_label) = resolve_frozen_badge_snapshot(
            &self.window_ref.site_info.badge_snapshot,
            show_indicator,
            (security.state, live_label),
        );

        let badge_anim_w =
            if show_indicator || self.window_ref.site_info.badge_snapshot.borrow().is_some() {
                let target_w = if badge_state.shows_not_secure_label() {
                    measure_address_inline_pill_width(&badge_label, self.scale_factor, window)
                } else {
                    ADDRESS_SITE_INFO_ICON_ONLY_WIDTH_PX
                };
                let (w, settled) = self
                    .window_ref
                    .site_info
                    .badge_width_spring
                    .borrow_mut()
                    .step(target_w, self.now, self.reduce_motion);
                if !settled {
                    window.request_animation_frame();
                }
                Some(w)
            } else {
                None
            };

        let snapshot_slot = self.window_ref.site_info.badge_snapshot.clone();
        let width_spring_slot = self.window_ref.site_info.badge_width_spring.clone();
        let btn_bounds_slot = self.window_ref.site_info.btn_bounds.clone();
        let on_site_info_down = Rc::new(cx.listener(
            |this, _event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.toggle_site_info_popup(window, cx);
            },
        ));

        let mut reveal =
            AnimatedHorizontalReveal::new("address-site-info-reveal", show_indicator, move || {
                let pill = render_site_info_indicator_pill(
                    badge_state,
                    badge_label.clone(),
                    badge_anim_w,
                    site_info_open,
                    &palette,
                    on_site_info_down.clone(),
                );
                div()
                    .flex_shrink_0()
                    .pr(px(ADDRESS_SITE_INFO_TRAILING_GAP_PX))
                    .flex()
                    .items_center()
                    .child(BoundsProbe::new(pill, move |b| {
                        *btn_bounds_slot.borrow_mut() = Some(b);
                    }))
            })
            .on_settled_closed(move || {
                *snapshot_slot.borrow_mut() = None;
                width_spring_slot.borrow_mut().reset();
            });
        if let Some(w) = badge_anim_w {
            reveal = reveal.known_width_px(w + ADDRESS_SITE_INFO_TRAILING_GAP_PX);
        }
        (show_indicator, reveal.into_any_element())
    }

    fn build_address_inner_row(
        &self,
        palette: &UiPalette,
        extra_left_pad_px: f32,
        extra_right_pad_px: f32,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> gpui::Div {
        let is_anonymous_window = self.window_ref.is_anonymous;
        let (show_site_info_indicator, site_info_reveal) =
            self.build_site_info_indicator_reveal(palette, window, cx);
        let text_canvas = self.render_address_text_canvas(palette.text_secondary);
        let (show_blocked_popups, blocked_reveal) =
            self.build_blocked_popups_badge_reveal(palette, window, cx);
        let (show_page_zoom, zoom_reveal) = self.build_page_zoom_badge_reveal(palette, window, cx);
        let (show_bookmark_btn, bookmark_reveal) = self.build_bookmark_button_reveal(palette, cx);
        let anon_icon_color = palette.accent_border;
        let show_left_pad_spacer =
            extra_left_pad_px > 0.0 && !show_site_info_indicator && !is_anonymous_window;
        let show_right_pad_spacer = extra_right_pad_px > 0.0
            && !show_blocked_popups
            && !show_page_zoom
            && !show_bookmark_btn;
        div()
            .w_full()
            .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
            .flex()
            .flex_row()
            .items_center()
            .when(extra_left_pad_px > 0.0, |row| {
                row.child(
                    AnimatedHorizontalReveal::new(
                        "address-left-pad-spacer",
                        show_left_pad_spacer,
                        move || div().w(px(extra_left_pad_px)).h(px(1.0)),
                    )
                    .known_width_px(extra_left_pad_px),
                )
            })
            .when(is_anonymous_window, |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .mr(px(6.0))
                        .cursor_default()
                        .flex()
                        .items_center()
                        .text_color(anon_icon_color)
                        .child(VectorIcon::new(IconGlyph::HatGlasses).size(14.0)),
                )
            })
            .child(site_info_reveal)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(text_canvas),
            )
            .child(blocked_reveal)
            .child(zoom_reveal)
            .child(bookmark_reveal)
            .when(extra_right_pad_px > 0.0, |row| {
                row.child(
                    AnimatedHorizontalReveal::new(
                        "address-right-pad-spacer",
                        show_right_pad_spacer,
                        move || div().w(px(extra_right_pad_px)).h(px(1.0)),
                    )
                    .known_width_px(extra_right_pad_px),
                )
            })
    }

    pub(super) fn render_address_bar_item(
        &self,
        item_state: &ToolbarItemRenderState,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        if self.is_vertical && self.side_collapsed {
            return self.render_collapsed_address_bar_button(item_state, cx);
        }
        let focused = !self.customizing && self.window_ref.address.focused;
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let mut st = self.input_style.clone();
        let (extra_left_pad_px, extra_right_pad_px) =
            adjust_address_bar_inline_side_insets(&mut st.base.padding);
        let focus_border_target: Hsla = rgba(0x60_a5_fa_ff).into();
        let on_addr_down = Self::build_address_mouse_down_listener(cx);
        let palette = self.window_ref.ui_palette();
        let inner_row = self.build_address_inner_row(
            &palette,
            extra_left_pad_px,
            extra_right_pad_px,
            window,
            cx,
        );
        let input_border_insets = style_border_widths(&st.base);
        let input_radius = st.base.border_radius.unwrap_or(7.0);
        let customizing = self.customizing;
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;

        let addr_box = div()
            .flex_1()
            .min_w_0()
            .pl(px(item_state.leading_gap))
            .child(
                InteractiveMotion::new("address-input", move |frame| {
                    let mut box_el = apply_animated_interactive_style(
                        div().id("address-input").relative(),
                        &st,
                        None,
                        frame,
                    )
                    .w_full();
                    if customizing {
                        box_el = ChromePanelRenderCtx::<'static>::apply_customizing_button_chrome(
                            box_el,
                            is_dragged,
                            customize_border,
                            handlers,
                        );
                    } else {
                        box_el = box_el
                            .cursor_text()
                            .on_mouse_down(gpui::MouseButton::Left, on_addr_down)
                            .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                            .on_mouse_up(gpui::MouseButton::Right, handlers.right_up);
                        if frame.active > 1e-3 {
                            box_el = box_el.border_color(
                                ChromePanelRenderCtx::<'static>::resolve_address_input_focus_border(
                                    &st,
                                    frame.hover,
                                    frame.active,
                                    focus_border_target,
                                ),
                            );
                        }
                    }
                    box_el
                        .child(bounds_probe)
                        .child(inner_row)
                        .when(customizing, |el| {
                            ChromePanelRenderCtx::<'static>::apply_customizing_button_overlays(
                                el,
                                input_border_insets,
                                input_radius,
                                item_customize_border,
                                is_dragged,
                                None,
                            )
                        })
                })
                .active(focused)
                .hover_spring(self.input_hover_spring)
                .active_spring(self.input_active_spring),
            );
        let min_w = if self.is_vertical {
            super::SIDE_PANEL_ADDRESS_MIN_WIDTH_PX
        } else {
            super::ADDRESS_BAR_MIN_WIDTH_PX
        };
        self.wrap_toolbar_item(
            item_state,
            addr_box.into_any_element(),
            super::ToolbarSlotFlex::Grow {
                weight: super::ADDRESS_BAR_FLEX_WEIGHT,
                min_width_px: min_w + item_state.leading_gap,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_text_runs_highlight_and_hide_according_to_url_display_settings() {
        let font = gpui::font("Segoe UI");
        let primary: Hsla = rgba(0xf0_f3_fa_ff).into();
        let muted: Hsla = rgba(0x9c_a6_ba_ff).into();
        let url = "https://www.example.com:8080/docs?a=1#top";

        let default_spans =
            partition_url_render_spans(url, vetra_core::UrlDisplaySettings::default());
        assert_eq!(default_spans.len(), 3);
        assert_eq!(&url[default_spans[0].range.clone()], "https://www.");
        assert_eq!(default_spans[0].unfocused_tone, None);
        assert_eq!(&url[default_spans[1].range.clone()], "example.com:8080");
        assert_eq!(
            default_spans[1].unfocused_tone,
            Some(vetra_core::UrlDisplayTone::Primary)
        );
        assert_eq!(&url[default_spans[2].range.clone()], "/docs?a=1#top");
        assert_eq!(
            default_spans[2].unfocused_tone,
            Some(vetra_core::UrlDisplayTone::Muted)
        );

        let (shown_default, default_runs, default_ranges) =
            build_unfocused_display_and_runs(url, &default_spans, &font, primary, muted);
        assert_eq!(shown_default, "example.com:8080/docs?a=1#top");
        assert_eq!(default_runs.len(), 2);
        assert_eq!(default_runs[0].len, "example.com:8080".len());
        assert_eq!(default_runs[0].color, primary);
        assert_eq!(default_runs[1].len, "/docs?a=1#top".len());
        assert_eq!(default_runs[1].color, muted);
        assert_eq!(default_ranges.len(), 2);

        let dim_spans = partition_url_render_spans(
            url,
            vetra_core::UrlDisplaySettings {
                scheme: vetra_core::UrlPartDisplayMode::Dim,
                www: vetra_core::UrlPartDisplayMode::Dim,
                ..vetra_core::UrlDisplaySettings::default()
            },
        );
        let (shown_dim, dim_runs, _) =
            build_unfocused_display_and_runs(url, &dim_spans, &font, primary, muted);
        assert_eq!(shown_dim, url);
        assert_eq!(dim_runs.len(), 3);
        assert_eq!(dim_runs[0].len, "https://www.".len());
        assert_eq!(dim_runs[0].color, muted);

        assert!(
            partition_url_render_spans("", vetra_core::UrlDisplaySettings::default()).is_empty()
        );
    }

    struct AddressDragHarness {
        address: crate::text_input::TextInputController,
        reveal: Rc<RefCell<crate::motion::AddressUrlRevealState>>,
        url_display: vetra_core::UrlDisplaySettings,
    }

    impl AddressDragHarness {
        fn render_canvas(&self) -> impl gpui::IntoElement {
            let focused = self.address.focused;
            let reveal_target =
                resolve_address_url_reveal_target(focused, self.address.holds_url_reveal());
            let show_caret = focused && !self.address.is_pending_unfocused();
            let display_text = SharedString::from(self.address.input.text().to_string());
            let sel_range = self.address.input.selected_range();
            let cursor_idx = self.address.input.cursor();
            let caret_active_at = self.address.caret_active_at;
            let address_line = self.address.shaped_line.clone();
            let address_unfocused_map = self.address.unfocused_hit_map.clone();
            let address_origin_x = self.address.text_origin_x.clone();
            let reveal = self.reveal.clone();
            let url_display = self.url_display;
            let primary: Hsla = rgba(0xf0_f3_fa_ff).into();
            let muted: Hsla = rgba(0x9c_a6_ba_ff).into();

            canvas(
                |_bounds, _window, _cx| {},
                move |bounds, (), window, cx| {
                    let text_style = window.text_style();
                    let font_size = text_style.font_size.to_pixels(window.rem_size());
                    let line_height = (font_size * 1.35).max(px(18.0));
                    let reduce_motion = cx.reduce_motion();
                    *address_origin_x.borrow_mut() = f32::from(bounds.origin.x);
                    let spans = partition_url_render_spans(&display_text, url_display);
                    let has_url_formatting = spans
                        .iter()
                        .any(|s| s.unfocused_tone != Some(vetra_core::UrlDisplayTone::Primary));
                    let anim_frame = reveal.borrow_mut().step(
                        &display_text,
                        reveal_target,
                        has_url_formatting,
                        Instant::now(),
                        reduce_motion,
                    );
                    let params = AddressTextPaintParams {
                        bounds,
                        font: text_style.font(),
                        font_size,
                        line_height,
                        text_color: primary,
                        muted_color: muted,
                        color_t: anim_frame.color_t,
                        focused,
                        show_caret,
                        sel_range: sel_range.clone(),
                        cursor_idx,
                        caret_active_at,
                        reduce_motion,
                    };
                    if has_url_formatting
                        && anim_frame.reveal_t > 1e-4
                        && anim_frame.reveal_t < 1.0 - 1e-4
                    {
                        *address_line.borrow_mut() = paint_animated_address_url(
                            &display_text,
                            &spans,
                            anim_frame.reveal_t,
                            &params,
                            window,
                            cx,
                        );
                    } else {
                        let (full_line, unfocused_map) = paint_settled_address_url(
                            &display_text,
                            &spans,
                            has_url_formatting && anim_frame.reveal_t <= 1e-4,
                            false,
                            &params,
                            window,
                            cx,
                        );
                        *address_line.borrow_mut() = full_line;
                        *address_unfocused_map.borrow_mut() = unfocused_map;
                    }
                },
            )
            .w_full()
            .h(px(28.0))
        }
    }

    impl gpui::Render for AddressDragHarness {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};

            div()
                .w(px(500.0))
                .h(px(40.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _win, cx| {
                        let now = Instant::now();
                        if this.address.focused {
                            this.reveal
                                .borrow_mut()
                                .snap(this.address.input.text(), true, now);
                        }
                        this.address.handle_address_mouse_down(
                            f32::from(ev.position.x),
                            ev.click_count,
                            ev.modifiers.shift,
                            now,
                        );
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _win, cx| {
                    if ev.pressed_button == Some(MouseButton::Left)
                        && this
                            .address
                            .handle_drag_move(f32::from(ev.position.x), Instant::now())
                    {
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &MouseUpEvent, _win, cx| {
                        if this.address.stop_dragging() {
                            cx.notify();
                        }
                    }),
                )
                .child(self.render_canvas())
        }
    }

    #[gpui::test]
    fn focused_address_bar_press_and_drag_selects_text_after_url_reveal_animation(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::MouseButton;

        let url = "https://www.example.com/docs/page";
        let now = Instant::now();
        let (view, cx) = cx.add_window_view(|_win, _cx| AddressDragHarness {
            address: crate::text_input::TextInputController::new(url, now),
            reveal: Rc::new(RefCell::new(crate::motion::AddressUrlRevealState::new(now))),
            url_display: vetra_core::UrlDisplaySettings::default(),
        });
        cx.simulate_resize(size(px(500.0), px(40.0)));
        cx.run_until_parked();

        // 1st click focuses and selects all.
        cx.simulate_click(point(px(60.0), px(14.0)), gpui::Modifiers::default());
        cx.run_until_parked();
        view.read_with(cx, |this, _| {
            assert!(this.address.focused);
            assert_eq!(this.address.input.selected_text(), url);
        });

        // 2nd press + drag selects a non-empty partial slice (not all, not empty).
        cx.simulate_mouse_down(
            point(px(40.0), px(14.0)),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        cx.simulate_mouse_move(
            point(px(140.0), px(14.0)),
            Some(MouseButton::Left),
            gpui::Modifiers::default(),
        );
        cx.simulate_mouse_up(
            point(px(140.0), px(14.0)),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();

        view.read_with(cx, |this, _| {
            let sel = this.address.input.selected_text();
            assert!(
                !sel.is_empty() && sel != url,
                "expected partial drag selection, got {sel:?}"
            );
        });
    }

    #[gpui::test]
    fn unfocused_address_bar_press_and_drag_selects_visible_slice_without_revealing_until_mouse_up(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::MouseButton;

        let url = "https://www.example.com/docs/page";
        let visible = "example.com/docs/page";
        let now = Instant::now();
        let (view, cx) = cx.add_window_view(|_win, _cx| AddressDragHarness {
            address: crate::text_input::TextInputController::new(url, now),
            reveal: Rc::new(RefCell::new(crate::motion::AddressUrlRevealState::new(now))),
            url_display: vetra_core::UrlDisplaySettings::default(),
        });
        cx.simulate_resize(size(px(500.0), px(40.0)));
        cx.run_until_parked();

        // Press down on the unfocused address bar: must NOT select all yet.
        cx.simulate_mouse_down(
            point(px(10.0), px(14.0)),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        view.read_with(cx, |this, _| {
            assert!(this.address.focused);
            assert!(
                this.address.input.selected_text().is_empty(),
                "mouse_down on unfocused address bar must not select all before release"
            );
        });

        // Drag across part of the visible shortened URL without releasing.
        cx.simulate_mouse_move(
            point(px(90.0), px(14.0)),
            Some(MouseButton::Left),
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        let dragged_sel = view.read_with(cx, |this, _| {
            let sel = this.address.input.selected_text().to_string();
            assert!(
                !sel.is_empty() && visible.contains(&sel),
                "expected drag selection within visible URL {visible:?}, got {sel:?}"
            );
            assert!(
                !sel.contains("https://") && !sel.contains("www."),
                "unfocused drag must select visible text without jumping into hidden prefix, got {sel:?}"
            );
            sel
        });

        // Releasing the mouse keeps the dragged selection (does not overwrite with select_all).
        cx.simulate_mouse_up(
            point(px(90.0), px(14.0)),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        view.read_with(cx, |this, _| {
            assert_eq!(this.address.input.selected_text(), dragged_sel);
        });
    }

    #[gpui::test]
    fn unfocused_address_bar_click_without_drag_reveals_and_selects_all_on_mouse_up(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::MouseButton;

        let url = "https://www.example.com/docs/page";
        let now = Instant::now();
        let (view, cx) = cx.add_window_view(|_win, _cx| AddressDragHarness {
            address: crate::text_input::TextInputController::new(url, now),
            reveal: Rc::new(RefCell::new(crate::motion::AddressUrlRevealState::new(now))),
            url_display: vetra_core::UrlDisplaySettings::default(),
        });
        cx.simulate_resize(size(px(500.0), px(40.0)));
        cx.run_until_parked();

        cx.simulate_mouse_down(
            point(px(60.0), px(14.0)),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        view.read_with(cx, |this, _| {
            assert!(this.address.focused);
            assert_eq!(this.address.input.selected_text(), "");
        });

        cx.simulate_mouse_up(
            point(px(60.0), px(14.0)),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        view.read_with(cx, |this, _| {
            assert_eq!(this.address.input.selected_text(), url);
        });
    }

    #[test]
    fn address_bar_side_insets_shrink_symmetrically_for_left_and_right_inline_pills() {
        let mut padding = Some(vetra_core::Edges {
            top: 4.0,
            right: 10.0,
            bottom: 4.0,
            left: 10.0,
        });
        let (extra_left, extra_right) = adjust_address_bar_inline_side_insets(&mut padding);
        assert_eq!(extra_left, 6.0);
        assert_eq!(extra_right, 6.0);
        let pad = padding.expect("padding preserved");
        assert_eq!(pad.left, 4.0);
        assert_eq!(pad.right, 4.0);
    }
}
