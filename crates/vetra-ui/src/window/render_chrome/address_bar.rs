use super::super::*;
use super::window_controls::{
    ADDRESS_INLINE_PILL_LEADING_GAP_PX, measure_address_inline_pill_width,
    render_address_inline_pill, resolve_frozen_badge_snapshot,
};
use super::{ChromePanelRenderCtx, ToolbarItemRenderState};

impl ChromePanelRenderCtx<'_> {
    fn render_address_text_canvas(&self) -> impl IntoElement {
        let strings = self.window_ref.settings.language.strings();
        let focused = !self.customizing && self.window_ref.address.focused;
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
                let run = TextRun {
                    len: display_text.len(),
                    font: text_style.font(),
                    color: text_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line =
                    window
                        .text_system()
                        .shape_line(display_text.clone(), font_size, &[run], None);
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

    fn build_address_inner_row(
        is_anonymous_window: bool,
        anon_icon_color: Hsla,
        text_canvas: impl IntoElement,
        blocked_reveal: AnyElement,
        zoom_reveal: AnyElement,
    ) -> gpui::Div {
        div()
            .w_full()
            .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
            .flex()
            .flex_row()
            .items_center()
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
        let st = self.input_style.clone();
        let focus_border_target: Hsla = rgba(0x60_a5_fa_ff).into();
        let on_addr_down = Self::build_address_mouse_down_listener(cx);
        let palette = self.window_ref.ui_palette();
        let inner_row = Self::build_address_inner_row(
            self.window_ref.is_anonymous,
            palette.accent_border,
            self.render_address_text_canvas(),
            self.build_blocked_popups_badge_reveal(&palette, window, cx),
            self.build_page_zoom_badge_reveal(&palette, window, cx),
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
