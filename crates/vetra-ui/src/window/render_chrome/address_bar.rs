use super::super::*;
use super::window_controls::{
    ADDRESS_INLINE_PILL_HEIGHT_PX, ADDRESS_INLINE_PILL_LEADING_GAP_PX,
    measure_address_inline_pill_width, render_address_inline_pill, resolve_frozen_badge_snapshot,
};
use super::{ChromePanelRenderCtx, ToolbarItemRenderState};
use vetra_core::SiteSecurityState;

const ADDRESS_SITE_INFO_ICON_ONLY_WIDTH_PX: f32 = 24.0;
const ADDRESS_SITE_INFO_TRAILING_GAP_PX: f32 = 6.0;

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

fn build_address_text_runs(
    display_text: &str,
    font: &gpui::Font,
    primary_color: Hsla,
    muted_color: Hsla,
    url_display: Option<vetra_core::UrlDisplaySettings>,
) -> Vec<TextRun> {
    let Some(settings) = url_display.filter(|_| !display_text.is_empty()) else {
        return vec![TextRun {
            len: display_text.len(),
            font: font.clone(),
            color: primary_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
    };
    vetra_core::split_url_for_display_highlight(display_text, settings)
        .into_iter()
        .map(|seg| TextRun {
            len: seg.range.len(),
            font: font.clone(),
            color: match seg.tone {
                vetra_core::UrlDisplayTone::Primary => primary_color,
                vetra_core::UrlDisplayTone::Muted => muted_color,
            },
            background_color: None,
            underline: None,
            strikethrough: None,
        })
        .collect()
}

impl ChromePanelRenderCtx<'_> {
    fn render_address_text_canvas(&self, muted_color: Hsla) -> impl IntoElement {
        let strings = self.window_ref.settings.language.strings();
        let focused = !self.customizing && self.window_ref.address.focused;
        let url_display = (!focused).then_some(self.window_ref.settings.url_display);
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
        let address_origin_x = self.window_ref.address.text_origin_x.clone();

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
                let runs = build_address_text_runs(
                    &display_text,
                    &text_style.font(),
                    text_color,
                    muted_color,
                    if is_placeholder { None } else { url_display },
                );
                let line =
                    window
                        .text_system()
                        .shape_line(display_text.clone(), font_size, &runs, None);
                let delta_y = resolve_optical_baseline_delta(
                    line.ascent,
                    line.descent,
                    font_size,
                    line.runs.first().map(|r| r.font_id),
                    window,
                );
                let (box_y, glyph_paint_y) = address_text_vertical_positions(
                    bounds.origin.y,
                    bounds.size.height,
                    line_height,
                    delta_y,
                );
                let text_origin = point(bounds.origin.x, glyph_paint_y);

                *address_origin_x.borrow_mut() = f32::from(bounds.origin.x);

                if focused && sel_range.start != sel_range.end {
                    let start_x = line.x_for_index(sel_range.start);
                    let end_x = line.x_for_index(sel_range.end);
                    let sel_bounds = Bounds::new(
                        point(bounds.origin.x + start_x, box_y),
                        size((end_x - start_x).max(px(2.0)), line_height),
                    );
                    window.paint_quad(fill(sel_bounds, rgba(0x3b_82_f6_66)));
                }
                let _ = line.paint(text_origin, line_height, TextAlign::Left, None, window, cx);
                if focused {
                    let reduce_motion = cx.reduce_motion();
                    let alpha = caret_blink_alpha(
                        Instant::now().saturating_duration_since(caret_active_at),
                        reduce_motion,
                    );
                    let caret_x = line.x_for_index(cursor_idx);
                    let caret_bounds = Bounds::new(
                        point(bounds.origin.x + caret_x, box_y),
                        size(px(2.0), line_height),
                    );
                    window.paint_quad(fill(
                        caret_bounds,
                        Hsla::from(rgba(0x93_c5_fd_ff)).opacity(alpha),
                    ));
                    if !reduce_motion {
                        window.request_animation_frame();
                    }
                }
                if is_placeholder {
                    *address_line.borrow_mut() = None;
                } else {
                    *address_line.borrow_mut() = Some(line);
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
    ) -> AnyElement {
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
        blocked_reveal.into_any_element()
    }

    fn build_page_zoom_badge_reveal(
        &self,
        palette: &UiPalette,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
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
        zoom_reveal.into_any_element()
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
            this.address_suggestions.inline_target_url = None;
            this.address.handle_mouse_down(
                f32::from(event.position.x),
                event.click_count,
                event.modifiers.shift,
                Instant::now(),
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
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> gpui::Div {
        let is_anonymous_window = self.window_ref.is_anonymous;
        let (show_site_info_indicator, site_info_reveal) =
            self.build_site_info_indicator_reveal(palette, window, cx);
        let text_canvas = self.render_address_text_canvas(palette.text_secondary);
        let blocked_reveal = self.build_blocked_popups_badge_reveal(palette, window, cx);
        let zoom_reveal = self.build_page_zoom_badge_reveal(palette, window, cx);
        let anon_icon_color = palette.accent_border;
        let show_left_pad_spacer =
            extra_left_pad_px > 0.0 && !show_site_info_indicator && !is_anonymous_window;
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
    }

    pub(super) fn render_address_bar_item(
        &self,
        item_state: &ToolbarItemRenderState,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let focused = !self.customizing && self.window_ref.address.focused;
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let mut st = self.input_style.clone();
        let css_left_pad = st.base.padding.map_or(10.0, |p| p.left);
        let pill_left_inset = st
            .base
            .padding
            .map_or(4.0, |p| p.top.min(p.bottom).clamp(0.0, css_left_pad));
        let extra_left_pad_px = (css_left_pad - pill_left_inset).max(0.0);
        if extra_left_pad_px > 0.0
            && let Some(ref mut pad) = st.base.padding
        {
            pad.left = pill_left_inset;
        }
        let focus_border_target: Hsla = rgba(0x60_a5_fa_ff).into();
        let on_addr_down = Self::build_address_mouse_down_listener(cx);
        let palette = self.window_ref.ui_palette();
        let inner_row = self.build_address_inner_row(&palette, extra_left_pad_px, window, cx);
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
        self.wrap_toolbar_item(
            item_state,
            addr_box.into_any_element(),
            super::ToolbarSlotFlex::Grow {
                weight: super::ADDRESS_BAR_FLEX_WEIGHT,
                min_width_px: super::ADDRESS_BAR_MIN_WIDTH_PX + item_state.leading_gap,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_text_runs_highlight_according_to_url_display_settings() {
        let font = gpui::font("Segoe UI");
        let primary: Hsla = rgba(0xf0_f3_fa_ff).into();
        let muted: Hsla = rgba(0x9c_a6_ba_ff).into();
        let url = "https://www.example.com:8080/docs?a=1#top";

        let highlighted = build_address_text_runs(
            url,
            &font,
            primary,
            muted,
            Some(vetra_core::UrlDisplaySettings::default()),
        );
        assert_eq!(highlighted.len(), 3);
        assert_eq!(highlighted[0].len, "https://www.".len());
        assert_eq!(highlighted[0].color, muted);
        assert_eq!(highlighted[1].len, "example.com:8080".len());
        assert_eq!(highlighted[1].color, primary);
        assert_eq!(highlighted[2].len, "/docs?a=1#top".len());
        assert_eq!(highlighted[2].color, muted);

        let plain = build_address_text_runs(url, &font, primary, muted, None);
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].len, url.len());
        assert_eq!(plain[0].color, primary);

        let empty = build_address_text_runs(
            "",
            &font,
            primary,
            muted,
            Some(vetra_core::UrlDisplaySettings::default()),
        );
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].len, 0);
        assert_eq!(empty[0].color, primary);
    }
}
