use super::*;

impl VetraWindow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_tab_strip_widget(
        &self,
        viewport_width_px: f32,
        scale_factor: f32,
        now: Instant,
        reduce_motion: bool,
        controls_side: Option<WindowControlsSide>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bar_style = self.resolve_chrome_style(Some("tab-bar"), &[]);
        let chrome_style = self.resolve_chrome_style(Some("chrome"), &[]);
        let root_style = self.resolve_chrome_style(Some("root"), &[]);
        let gap_px = bar_style.gap.unwrap_or(6.0);
        let reserve_window_controls = controls_side.is_some();
        let controls_reserve_px = if reserve_window_controls {
            WINDOW_CONTROLS_TOTAL_WIDTH_PX
        } else {
            0.0
        };
        let drag_reserve_px = 0.0;
        let bar_pad_border_x = style_horizontal_pad_and_border(&bar_style) + controls_reserve_px;
        let bar_pad = bar_style.padding;

        let (sampled_vp_w, sampled_inner_w) = self.tab_bar_width_sample.get();
        let bar_inner_width_px = if sampled_vp_w > 4.0 && sampled_inner_w > 4.0 {
            (sampled_inner_w + (viewport_width_px - sampled_vp_w) - drag_reserve_px).max(0.0)
        } else {
            let outer_insets = style_horizontal_outer_insets(&root_style)
                + style_horizontal_outer_insets(&chrome_style)
                + style_horizontal_margin(&bar_style)
                + bar_pad_border_x;
            (viewport_width_px - outer_insets - drag_reserve_px).max(0.0)
        };

        let width_sample_slot = self.tab_bar_width_sample.clone();
        let bar_bounds_slot = self.tab_strip_bar_bounds.clone();
        let strip_width_probe = canvas(
            move |bounds, window, _cx| {
                let measured_w = f32::from(bounds.size.width);
                if measured_w > 4.0 {
                    width_sample_slot.set((f32::from(window.viewport_size().width), measured_w));
                    bar_bounds_slot.set(Some(bounds));
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();

        let new_tab_style = resolve_new_tab_btn_style(&self.stylesheet, self.is_anonymous);
        let new_tab_margin_x = new_tab_style
            .base
            .margin
            .map(|m| {
                snap_to_device_px(m.left, scale_factor) + snap_to_device_px(m.right, scale_factor)
            })
            .unwrap_or(0.0);
        let measured_nt_w = self.measured_new_tab_btn_width.get();
        let new_tab_btn_width_px = if measured_nt_w > 4.0 {
            (measured_nt_w + new_tab_margin_x).max(0.0)
        } else {
            estimate_snapped_control_outer_width(
                &new_tab_style.base,
                TAB_CONTROL_INNER_HEIGHT_PX,
                scale_factor,
            )
        };

        let live_tab_factors: Vec<f32> = self
            .state
            .tabs
            .iter()
            .map(|tab| {
                if reduce_motion {
                    1.0
                } else if let Some(&opened_at) = self.opening_tabs.get(&tab.id) {
                    let elapsed = opened_at
                        .map(|t| now.saturating_duration_since(t).as_secs_f32())
                        .unwrap_or(0.0);
                    let raw = (elapsed / TAB_OPEN_ANIM_DURATION.as_secs_f32()).clamp(0.0, 1.0);
                    if raw >= 0.999 {
                        1.0
                    } else {
                        m3_standard(raw).clamp(0.02, 1.0)
                    }
                } else {
                    1.0
                }
            })
            .collect();

        let snapped_gap_dp = gpui_round_to_device_px(gap_px.max(0.0), scale_factor).max(0.0);
        let mut active_ghosts: Vec<(&ClosingTabVisual, f32, f32, f32)> = Vec::new();
        let mut closing_ghosts_dp = 0.0_f32;
        for ghost_vis in &self.closing_tabs {
            let (raw_width_px, raw_margin_right_px, opacity) =
                ghost_vis.ghost.metrics(now, reduce_motion);
            if raw_width_px <= 0.5 && opacity <= 0.01 {
                continue;
            }
            let width_dp = gpui_round_half_toward_zero(raw_width_px.max(0.0) * scale_factor);
            let mr_dp = gpui_round_half_toward_zero(raw_margin_right_px * scale_factor)
                .clamp(-snapped_gap_dp, 0.0);
            closing_ghosts_dp += (width_dp + snapped_gap_dp + mr_dp).max(0.0);
            active_ghosts.push((
                ghost_vis,
                width_dp / scale_factor,
                mr_dp / scale_factor,
                opacity,
            ));
        }
        let closing_ghosts_width_px = closing_ghosts_dp / scale_factor;

        let theme_min_u16 = resolve_theme_min_tab_width_px(&self.stylesheet);
        let theme_min_tab_width_px = theme_min_u16 as f32;
        let base_tab_decl = self.stylesheet.resolve(None, &["tab"]);
        let explicit_css_tab_w = base_tab_decl.width.and_then(|len| match len {
            vetra_core::style::Length::Px(v) if v > 0.0 => Some(v.max(theme_min_tab_width_px)),
            _ => None,
        });
        let css_max_tab_w = base_tab_decl.max_width.and_then(|len| match len {
            vetra_core::style::Length::Px(v) if v > 0.0 => Some(v),
            _ => None,
        });
        let min_tab_width_px = explicit_css_tab_w.unwrap_or(
            self.settings
                .tab_min_width
                .resolve_px(theme_min_u16, self.settings.tab_max_width_px) as f32,
        );
        let mut max_tab_width_px = explicit_css_tab_w
            .unwrap_or(self.settings.tab_max_width_px as f32)
            .max(min_tab_width_px);
        if let Some(css_max) = css_max_tab_w
            && explicit_css_tab_w.is_none()
        {
            max_tab_width_px = max_tab_width_px.min(css_max.max(min_tab_width_px));
        }

        let base_tab_pad_border_x = {
            let inactive = resolve_interactive_style(&self.stylesheet, None, &["tab"]);
            let active = resolve_interactive_style(&self.stylesheet, None, &["tab", "active"]);
            style_horizontal_pad_and_max_border(&inactive)
                .max(style_horizontal_pad_and_max_border(&active))
        };
        let base_tab_gap_px = base_tab_decl
            .gap
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);

        let mut any_audio_animating = false;
        let mut tab_audio_states: Vec<(f32, f32, bool)> = Vec::with_capacity(self.state.tabs.len());
        let mut per_tab_floors_px: Vec<f32> = Vec::with_capacity(self.state.tabs.len());
        {
            let mut audio_map = self.tab_audio_reveal.borrow_mut();
            for tab in &self.state.tabs {
                let want_audio = tab.shows_audio_indicator();
                let (phase, opacity, show) = if want_audio || audio_map.contains_key(&tab.id) {
                    let entry = audio_map
                        .entry(tab.id)
                        .or_insert_with(|| CollapseMotionState::new_inline(false, now));
                    let cframe = entry.step(
                        want_audio,
                        Some(TAB_CONTROL_INNER_HEIGHT_PX),
                        now,
                        reduce_motion,
                    );
                    if !cframe.settled {
                        any_audio_animating = true;
                    }
                    if !want_audio && !cframe.should_render {
                        audio_map.remove(&tab.id);
                        (0.0, 0.0, false)
                    } else {
                        (
                            cframe.phase.clamp(0.0, 1.0),
                            cframe.content_opacity.clamp(0.0, 1.0),
                            cframe.should_render,
                        )
                    }
                } else {
                    (0.0, 0.0, false)
                };
                tab_audio_states.push((phase, opacity, show));
                let floor_px = if show && phase > 1e-3 {
                    let audio_extra = (TAB_CONTROL_INNER_HEIGHT_PX + base_tab_gap_px) * phase;
                    let three_icons_floor = base_tab_pad_border_x
                        + TAB_FAVICON_SIZE_PX
                        + base_tab_gap_px
                        + TAB_CONTROL_INNER_HEIGHT_PX
                        + audio_extra;
                    min_tab_width_px.max(three_icons_floor)
                } else {
                    min_tab_width_px
                };
                per_tab_floors_px.push(floor_px);
            }
        }

        // Probe settled overflow demand first (independent of arrow animation phase -> no feedback),
        // advance the scroll-button entrance/exit spring, then resolve exact device-pixel layout.
        let probe_layout = compute_tab_bar_layout_with_floors(
            TabBarLayoutInput {
                bar_inner_width_px,
                scale_factor,
                live_tab_factors: &live_tab_factors,
                closing_ghosts_width_px,
                min_tab_width_px,
                max_tab_width_px,
                gap_px,
                new_tab_btn_width_px,
                scroll_btn_width_px: TAB_SCROLL_BTN_WIDTH_PX,
                arrows_phase: None,
            },
            &per_tab_floors_px,
        );
        let arrows_phase = self.tab_scroll_buttons.borrow_mut().step_reveal(
            probe_layout.wants_scroll_buttons,
            now,
            reduce_motion,
        );
        let layout = compute_tab_bar_layout_with_floors(
            TabBarLayoutInput {
                bar_inner_width_px,
                scale_factor,
                live_tab_factors: &live_tab_factors,
                closing_ghosts_width_px,
                min_tab_width_px,
                max_tab_width_px,
                gap_px,
                new_tab_btn_width_px,
                scroll_btn_width_px: TAB_SCROLL_BTN_WIDTH_PX,
                arrows_phase: Some(arrows_phase),
            },
            &per_tab_floors_px,
        );
        let gap_px = layout.snapped_gap_px;

        if !layout.is_overflowing {
            *self.tab_scroll_hold_task.borrow_mut() = None;
            self.pending_reveal_tab.set(None);
            if !layout.is_scrollable {
                if f32::from(self.tab_bar_scroll.offset().x).abs() > 0.25
                    || self.tab_bar_smooth_scroll.borrow().active
                {
                    self.tab_bar_smooth_scroll.borrow_mut().sync_direct(0.0);
                    self.tab_bar_scroll.set_offset(point(px(0.0), px(0.0)));
                }
            } else {
                let actual_left =
                    (-f32::from(self.tab_bar_scroll.offset().x)).clamp(0.0, layout.max_scroll_px);
                if actual_left > 0.25 {
                    let out = self.tab_bar_smooth_scroll.borrow_mut().animate_to_target(
                        0.0,
                        actual_left,
                        layout.max_scroll_px,
                        reduce_motion,
                    );
                    if reduce_motion {
                        self.tab_bar_scroll.set_offset(point(px(-out), px(0.0)));
                    }
                }
            }
        } else if let Some(reveal_id) = self.pending_reveal_tab.take()
            && let Some(tab_idx) = self.state.tabs.iter().position(|t| t.id == reveal_id)
        {
            let actual_left = (-f32::from(self.tab_bar_scroll.offset().x))
                .clamp(0.0, layout.settled_max_scroll_px);
            let base_left = {
                let s = self.tab_bar_smooth_scroll.borrow();
                if s.active {
                    s.target_top_px
                } else {
                    actual_left
                }
            };
            let settled_widths: Vec<f32> = (0..self.state.tabs.len())
                .map(|i| layout.resolve_tab_width_with_floor_px(i, per_tab_floors_px[i]))
                .collect();
            let next_target = compute_reveal_tab_scroll_target_for_widths(
                tab_idx,
                &settled_widths,
                gap_px,
                layout.settled_strip_viewport_width_px,
                base_left,
            );
            let out = self.tab_bar_smooth_scroll.borrow_mut().animate_to_target(
                next_target,
                actual_left,
                layout.settled_max_scroll_px,
                reduce_motion,
            );
            if reduce_motion {
                self.tab_bar_scroll
                    .set_offset(point(px(-out.min(layout.max_scroll_px)), px(0.0)));
            }
        }

        let mut bar = div()
            .id("tab-strip")
            .relative()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(gap_px))
            .overflow_hidden()
            .items_center()
            .child(strip_width_probe);

        let total_tab_count = self.state.tabs.len();
        let mut tab_items: Vec<AnyElement> =
            Vec::with_capacity(total_tab_count + active_ghosts.len());

        let mut any_favicon_animating = false;
        let audio_icon_pos = self.settings.tab_audio_icon_position;
        let active_tab_drag = self.tab_drag.filter(|d| d.dragging);
        let strip_vp_bounds = *self.tab_strip_viewport_bounds.borrow();
        let tab_bounds_snapshot = self.tab_bounds.borrow().clone();

        for (idx, tab) in self.state.tabs.iter().enumerate() {
            let is_active = self.state.active_tab == Some(tab.id);
            let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
            let inactive_classes = tab_css_classes(tab, false, self.is_anonymous);
            let active_classes = tab_css_classes(tab, true, self.is_anonymous);

            let inactive_style =
                resolve_interactive_style(&self.stylesheet, None, &inactive_classes);
            let active_style = resolve_interactive_style(&self.stylesheet, None, &active_classes);
            let (hover_spring, active_spring) = resolve_css_motion_springs(&inactive_style.base);

            let tab_id = tab.id;
            let open_factor = live_tab_factors[idx];
            let (audio_phase, audio_opacity, show_audio) = tab_audio_states[idx];
            let is_audio_muted = tab.is_audio_muted;
            let settled_tab_w = layout.resolve_tab_width_with_floor_px(idx, per_tab_floors_px[idx]);
            let rendered_tab_w = if open_factor >= 0.999 {
                settled_tab_w
            } else {
                snap_to_device_px((settled_tab_w * open_factor).max(0.0), scale_factor)
            };
            let tab_pad_border_x = style_horizontal_pad_and_max_border(&inactive_style)
                .max(style_horizontal_pad_and_max_border(&active_style));
            let tab_gap_px = if is_active {
                active_style.base.gap.or(inactive_style.base.gap)
            } else {
                inactive_style.base.gap
            }
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);
            let tab_font_size_px = if is_active {
                active_style
                    .base
                    .font_size
                    .or(inactive_style.base.font_size)
            } else {
                inactive_style.base.font_size
            }
            .unwrap_or(DEFAULT_TAB_FONT_SIZE_PX);
            let audio_extra_px = if show_audio {
                (TAB_CONTROL_INNER_HEIGHT_PX + tab_gap_px) * audio_phase
            } else {
                0.0
            };
            let compact = resolve_tab_compact_chrome_with_extra(
                settled_tab_w,
                tab_pad_border_x,
                tab_gap_px,
                tab_font_size_px,
                audio_extra_px,
            );
            let full_title = SharedString::from(tab.title.clone());
            let (favicon_opacity, fav_animating) = if self.tab_favicons.contains_key(&tab_id) {
                let mut map = self.tab_favicon_opacity.borrow_mut();
                let entry = map
                    .entry(tab_id)
                    .or_insert_with(|| TabFaviconOpacityState::new_settled(is_unloaded, now));
                let (op, settled) = entry.step(is_unloaded, active_spring, now, reduce_motion);
                (op, !settled)
            } else {
                (1.0, false)
            };
            if fav_animating {
                any_favicon_animating = true;
            }
            let leading_el = self.render_tab_favicon(tab, favicon_opacity);
            let widths_slot = self.tab_widths.clone();
            let bounds_slot = self.tab_bounds.clone();
            let is_dragged = active_tab_drag.is_some_and(|d| d.tab_id == tab_id);
            let visual_dx = if let Some(drag) = active_tab_drag.filter(|d| d.tab_id == tab_id) {
                let slot_left = tab_bounds_snapshot
                    .get(&tab_id)
                    .map(|b| f32::from(b.origin.x))
                    .unwrap_or(drag.current_x - drag.grab_offset_x);
                let (vp_left, vp_right) = strip_vp_bounds
                    .map(|vp| {
                        let l = f32::from(vp.origin.x);
                        (l, l + f32::from(vp.size.width))
                    })
                    .unwrap_or((f32::NEG_INFINITY, f32::INFINITY));
                compute_tab_drag_visual_dx(drag, slot_left, rendered_tab_w, vp_left, vp_right)
            } else {
                self.tab_slide_offsets
                    .get(&tab_id)
                    .map(|s| s.x)
                    .unwrap_or(0.0)
            };

            let tab_strings = self.settings.language.strings();
            let close_bounds = Rc::new(RefCell::new(None));
            let close_bounds_probe = close_bounds.clone();
            let on_close_hover = self.chrome_tooltip_hover_listener(
                SharedString::from(format!("tab-close-{}", tab_id.0)),
                tab_strings.shortcut_close_tab,
                self.chrome_tooltip_shortcut_hint(ShortcutAction::CloseTab),
                close_bounds,
                cx,
            );
            let on_close = cx.listener(move |this, _, _, cx| {
                this.close_tab(tab_id, cx);
            });
            let close_btn = InteractiveMotion::new(("tab-close", tab_id.0), move |cframe| {
                let close_bg =
                    lerp_optional_hsla(None, Some(rgba(0xffffff24).into()), cframe.hover)
                        .map(|c| apply_press_tint(c, cframe.press));

                let mut btn = div()
                    .id(("tab-close", tab_id.0))
                    .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .on_hover(on_close_hover)
                    .on_click(on_close)
                    .child(VectorIcon::new(IconGlyph::Close).size(12.0));
                if let Some(bg_c) = close_bg {
                    btn = btn.bg(bg_c);
                }
                btn
            })
            .on_bounds(move |b| {
                *close_bounds_probe.borrow_mut() = Some(b);
            });
            let close_wrapper = div()
                .flex_shrink_0()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(close_btn);

            let audio_wrapper = show_audio.then(|| {
                let audio_bounds = Rc::new(RefCell::new(None));
                let audio_bounds_probe = audio_bounds.clone();
                let audio_tip = if is_audio_muted {
                    tab_strings.page_menu_media_unmute
                } else {
                    tab_strings.page_menu_media_mute
                };
                let on_audio_hover = self.chrome_tooltip_hover_listener(
                    SharedString::from(format!("tab-audio-{}", tab_id.0)),
                    audio_tip,
                    self.chrome_tooltip_shortcut_hint(ShortcutAction::MuteTab),
                    audio_bounds,
                    cx,
                );
                let on_toggle_mute = cx.listener(move |this, _, _, cx| {
                    this.toggle_tab_mute(tab_id, cx);
                });
                let audio_glyph = if is_audio_muted {
                    IconGlyph::VolumeOff
                } else {
                    IconGlyph::Volume2
                };
                let audio_btn = InteractiveMotion::new(("tab-audio", tab_id.0), move |aframe| {
                    let audio_bg =
                        lerp_optional_hsla(None, Some(rgba(0xffffff24).into()), aframe.hover)
                            .map(|c| apply_press_tint(c, aframe.press));
                    let icon_opacity = if is_audio_muted {
                        0.76 + 0.24 * aframe.hover
                    } else {
                        1.0
                    };
                    let mut btn = div()
                        .id(("tab-audio", tab_id.0))
                        .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                        .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .opacity(icon_opacity)
                        .on_hover(on_audio_hover)
                        .on_click(on_toggle_mute)
                        .child(VectorIcon::new(audio_glyph).size(13.5));
                    if let Some(bg_c) = audio_bg {
                        btn = btn.bg(bg_c);
                    }
                    btn
                })
                .on_bounds(move |b| {
                    *audio_bounds_probe.borrow_mut() = Some(b);
                });
                let mut wrap = div()
                    .flex_shrink_0()
                    .opacity(audio_opacity)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(gpui::MouseButton::Middle, |_, _, cx| {
                        cx.stop_propagation();
                    });
                if audio_phase < 0.999 {
                    let clip_w = snap_to_device_px(
                        (TAB_CONTROL_INNER_HEIGHT_PX * audio_phase).max(0.0),
                        scale_factor,
                    );
                    let neg_gap =
                        snap_to_device_px(-tab_gap_px * (1.0 - audio_phase), scale_factor);
                    wrap = wrap.w(px(clip_w)).overflow_hidden();
                    wrap = match audio_icon_pos {
                        TabAudioIconPosition::LeftOfCloseButton => wrap.ml(px(neg_gap)),
                        TabAudioIconPosition::RightOfSiteIcon => wrap.mr(px(neg_gap)),
                    };
                }
                wrap.child(audio_btn)
            });

            let on_activate = cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                if this.settings.alt_click_toggle_tab_load
                    && super::tabs::is_alt_only_modifier(&event.modifiers)
                {
                    this.toggle_tab_loaded(tab_id, cx);
                    cx.stop_propagation();
                    return;
                }
                this.activate_tab(tab_id, cx);
                if !this.customize_toolbar_active && this.settings.tab_drag_reorder {
                    this.begin_tab_drag(
                        tab_id,
                        f32::from(event.position.x),
                        f32::from(event.position.y),
                        cx,
                    );
                }
                cx.stop_propagation();
            });
            let on_middle_down = cx.listener(move |this, _, _, _| {
                if this.settings.middle_click_close_tab {
                    this.middle_pressed_tab = Some(tab_id);
                }
            });
            let on_middle_up = cx.listener(move |this, _, _, cx| {
                if this.middle_pressed_tab.take() == Some(tab_id)
                    && this.settings.middle_click_close_tab
                {
                    this.close_tab(tab_id, cx);
                }
            });
            let on_right_down = cx.listener(move |this, _, _, cx| {
                this.right_pressed_tab = Some(tab_id);
                cx.stop_propagation();
            });
            let on_right_up = cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                if this.right_pressed_tab.take() == Some(tab_id) {
                    this.open_tab_context_menu(tab_id, event.position, window, cx);
                    cx.stop_propagation();
                }
            });
            let tab_motion = configure_tab_motion(
                InteractiveMotion::new(("tab", tab_id.0), move |frame| {
                    let mut tab_el = apply_animated_interactive_style(
                        div().id(("tab", tab_id.0)).flex().flex_row(),
                        &inactive_style,
                        Some(&active_style),
                        frame,
                    )
                    .w(px(rendered_tab_w))
                    .min_w(px(0.0))
                    .max_w(px(rendered_tab_w))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .items_center()
                    .gap(px(tab_gap_px))
                    .line_height(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .on_mouse_down(gpui::MouseButton::Left, on_activate)
                    .on_mouse_down(gpui::MouseButton::Middle, on_middle_down)
                    .on_mouse_up(gpui::MouseButton::Middle, on_middle_up)
                    .on_mouse_down(gpui::MouseButton::Right, on_right_down)
                    .on_mouse_up(gpui::MouseButton::Right, on_right_up);

                    if !compact.show_title {
                        tab_el = tab_el.justify_between();
                    }

                    tab_el = tab_el.child(leading_el);

                    let mut pending_audio = audio_wrapper;
                    if audio_icon_pos == TabAudioIconPosition::RightOfSiteIcon
                        && let Some(audio_el) = pending_audio.take()
                    {
                        tab_el = tab_el.child(audio_el);
                    }

                    if compact.show_title {
                        tab_el = tab_el.child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .child(UiLabel::new(full_title)),
                        );
                    }

                    if let Some(audio_el) = pending_audio.take() {
                        tab_el = tab_el.child(audio_el);
                    }

                    tab_el.child(close_wrapper)
                }),
                is_active,
                hover_spring,
                active_spring,
            )
            .on_bounds(move |bounds| {
                let w = f32::from(bounds.size.width);
                if w > 12.0 {
                    widths_slot.borrow_mut().insert(tab_id, w);
                    let resting_x =
                        resolve_toolbar_item_resting_x(f32::from(bounds.origin.x), visual_dx);
                    bounds_slot.borrow_mut().insert(
                        tab_id,
                        Bounds::new(point(px(resting_x), bounds.origin.y), bounds.size),
                    );
                }
            });

            let fade_in_alpha = self
                .tab_item_fade_in
                .get(&tab_id)
                .map(|&started| toolbar_crossfade_progress(started, now, reduce_motion))
                .unwrap_or(1.0);
            let item: AnyElement = if open_factor < 0.999 {
                let mr_comp = if total_tab_count > 1 {
                    -gap_px * (1.0 - open_factor)
                } else {
                    0.0
                };
                div()
                    .flex_shrink_0()
                    .mr(px(mr_comp))
                    .opacity(open_factor * fade_in_alpha)
                    .overflow_hidden()
                    .child(tab_motion)
                    .into_any_element()
            } else if is_dragged {
                let dragged_wrap = div()
                    .flex_shrink_0()
                    .relative()
                    .left(px(visual_dx))
                    .cursor_grabbing()
                    .child(tab_motion);
                deferred(dragged_wrap).with_priority(10).into_any_element()
            } else if visual_dx.abs() > 0.05 || fade_in_alpha < 0.999 {
                let mut wrap = div().flex_shrink_0();
                if visual_dx.abs() > 0.05 {
                    wrap = wrap.relative().left(px(visual_dx));
                }
                if fade_in_alpha < 0.999 {
                    wrap = wrap.opacity(fade_in_alpha);
                }
                wrap.child(tab_motion).into_any_element()
            } else {
                tab_motion.into_any_element()
            };

            tab_items.push(item);
        }

        if any_favicon_animating || any_audio_animating {
            window.request_animation_frame();
        }

        // Splice collapsing ghost chips for tabs currently animating closed.
        for (ghost_vis, width_px, margin_right_px, opacity) in active_ghosts {
            let ghost_el = self
                .render_static_tab_visual(
                    &ghost_vis.snapshot,
                    ghost_vis.ghost.initial_width_px,
                    width_px,
                )
                .mr(px(margin_right_px))
                .opacity(opacity);

            let insert_ix = ghost_vis.ghost.visual_index.min(tab_items.len());
            tab_items.insert(insert_ix, ghost_el.into_any_element());
        }

        let (nt_hover_spring, _) = resolve_css_motion_springs(&new_tab_style.base);
        let scroll_step_px = (layout.base_tab_width_px * 2.5)
            .max(layout.settled_strip_viewport_width_px * 0.4)
            .clamp(120.0, 360.0);

        let scroll_max_bound = layout.settled_max_scroll_px.max(layout.max_scroll_px);
        let live_left = (-f32::from(self.tab_bar_scroll.offset().x)).clamp(0.0, scroll_max_bound);
        let effective_left = {
            let s = self.tab_bar_smooth_scroll.borrow();
            if s.active { s.target_top_px } else { live_left }
        };
        let can_scroll_left = layout.wants_scroll_buttons && effective_left > 0.5;
        let can_scroll_right =
            layout.wants_scroll_buttons && effective_left + 0.5 < layout.settled_max_scroll_px;
        let (left_enabled_opacity, right_enabled_opacity) = if layout.show_scroll_buttons {
            self.tab_scroll_buttons.borrow_mut().step_enabled(
                can_scroll_left,
                can_scroll_right,
                now,
                reduce_motion,
            )
        } else {
            (0.38, 0.38)
        };
        let arrow_btn_w = snap_to_device_px(TAB_SCROLL_BTN_WIDTH_PX, scale_factor);

        if layout.show_scroll_buttons {
            let left_style = new_tab_style.clone();
            let max_s = layout.settled_max_scroll_px;
            let left_bounds = Rc::new(RefCell::new(None));
            let left_bounds_probe = left_bounds.clone();
            let on_left_hover = self.chrome_tooltip_hover_listener(
                "tab-scroll-left",
                self.settings.language.strings().tooltip_scroll_tabs_left,
                None,
                left_bounds,
                cx,
            );
            let on_left_down = cx.listener(move |this, _, _, cx| {
                this.start_tab_bar_scroll_hold(-1.0, scroll_step_px, max_s, cx);
                cx.stop_propagation();
            });
            let scroll_left_btn = InteractiveMotion::new("tab-scroll-left", move |frame| {
                let mut btn = apply_animated_interactive_style(
                    div()
                        .id("tab-scroll-left")
                        .w(px(arrow_btn_w))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center(),
                    &left_style,
                    None,
                    frame,
                )
                .opacity(left_enabled_opacity)
                .on_hover(on_left_hover)
                .child(
                    div()
                        .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(VectorIcon::new(IconGlyph::ChevronLeft).size(14.0)),
                );
                if can_scroll_left {
                    btn = btn.on_mouse_down(gpui::MouseButton::Left, on_left_down);
                }
                btn
            })
            .disabled(!can_scroll_left)
            .hover_spring(nt_hover_spring)
            .on_bounds(move |b| {
                *left_bounds_probe.borrow_mut() = Some(b);
            });
            let left_slot = div()
                .w(px(layout.arrow_button_clip_width_px))
                .mr(px(layout.arrow_button_neg_margin_px))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .justify_end()
                .opacity(arrows_phase)
                .child(scroll_left_btn);
            bar = bar.child(left_slot);
        }

        for ghost in &self.tab_fade_ghosts {
            let opacity = ghost.opacity(now, reduce_motion);
            if opacity <= 0.005 {
                continue;
            }
            let chip = self
                .render_static_tab_visual(&ghost.payload, ghost.w, ghost.w)
                .h(px(ghost.h))
                .opacity(opacity);
            let ghost_node = if let Some((clip_l, clip_r)) = ghost.clip_x {
                let clip_w = (clip_r - clip_l).max(0.0);
                if clip_w <= 0.5 {
                    continue;
                }
                div()
                    .absolute()
                    .left(px(clip_l))
                    .top_0()
                    .w(px(clip_w))
                    .h_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left(px(ghost.x - clip_l))
                            .top(px(ghost.y))
                            .child(chip),
                    )
            } else {
                div()
                    .absolute()
                    .left(px(ghost.x))
                    .top(px(ghost.y))
                    .child(chip)
            };
            bar = bar.child(ghost_node);
        }

        let fade_color = resolve_tab_bar_fade_color(&bar_style, &chrome_style, &self.stylesheet);
        let strip_scroll = div()
            .id("tab-strip-scroll")
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(gap_px))
            .overflow_x_scroll()
            .track_scroll(&self.tab_bar_scroll)
            .children(tab_items);

        let strip_vp_slot = self.tab_strip_viewport_bounds.clone();
        let strip_viewport_probe = canvas(
            move |bounds, _window, _cx| {
                if f32::from(bounds.size.width) > 4.0 {
                    *strip_vp_slot.borrow_mut() = Some(bounds);
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();
        let extra_strip_w = if reduce_motion {
            0.0
        } else {
            snap_to_device_px(self.tab_strip_extra_width.x, scale_factor)
        };
        let non_strip_siblings_w = new_tab_btn_width_px
            + gap_px
            + if layout.show_scroll_buttons {
                2.0 * (layout.arrow_button_clip_width_px
                    + layout.arrow_button_neg_margin_px
                    + gap_px)
            } else {
                0.0
            };
        let max_strip_host_w =
            (bar_inner_width_px - non_strip_siblings_w).max(layout.strip_viewport_width_px);
        let strip_host_w = if extra_strip_w > 0.05 {
            (layout.strip_viewport_width_px + extra_strip_w).min(max_strip_host_w)
        } else {
            layout.strip_viewport_width_px
        };
        let mut strip_host = div()
            .relative()
            .w(px(strip_host_w))
            .flex_shrink_0()
            .overflow_hidden();
        if extra_strip_w < -0.05 {
            strip_host = strip_host.mr(px(extra_strip_w.max(-layout.strip_viewport_width_px)));
        }
        let strip_host = strip_host
            .child(strip_viewport_probe)
            .child(strip_scroll)
            .child(
                TabStripScrollOverlay::new(
                    "tab-strip-scroll-overlay",
                    self.tab_bar_scroll.clone(),
                    self.tab_bar_smooth_scroll.clone(),
                )
                .scrollable(layout.is_scrollable)
                .wheel_enabled(self.settings.tab_bar_wheel_scroll)
                .max_scroll(layout.max_scroll_px, layout.settled_max_scroll_px)
                .fade_color(fade_color),
            );
        bar = bar.child(strip_host);

        if layout.show_scroll_buttons {
            let right_style = new_tab_style.clone();
            let max_s = layout.settled_max_scroll_px;
            let right_bounds = Rc::new(RefCell::new(None));
            let right_bounds_probe = right_bounds.clone();
            let on_right_hover = self.chrome_tooltip_hover_listener(
                "tab-scroll-right",
                self.settings.language.strings().tooltip_scroll_tabs_right,
                None,
                right_bounds,
                cx,
            );
            let on_right_down = cx.listener(move |this, _, _, cx| {
                this.start_tab_bar_scroll_hold(1.0, scroll_step_px, max_s, cx);
                cx.stop_propagation();
            });
            let scroll_right_btn = InteractiveMotion::new("tab-scroll-right", move |frame| {
                let mut btn = apply_animated_interactive_style(
                    div()
                        .id("tab-scroll-right")
                        .w(px(arrow_btn_w))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center(),
                    &right_style,
                    None,
                    frame,
                )
                .opacity(right_enabled_opacity)
                .on_hover(on_right_hover)
                .child(
                    div()
                        .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(VectorIcon::new(IconGlyph::ChevronRight).size(14.0)),
                );
                if can_scroll_right {
                    btn = btn.on_mouse_down(gpui::MouseButton::Left, on_right_down);
                }
                btn
            })
            .disabled(!can_scroll_right)
            .hover_spring(nt_hover_spring)
            .on_bounds(move |b| {
                *right_bounds_probe.borrow_mut() = Some(b);
            });
            let right_slot = div()
                .w(px(layout.arrow_button_clip_width_px))
                .ml(px(layout.arrow_button_neg_margin_px))
                .flex_shrink_0()
                .overflow_hidden()
                .flex()
                .justify_start()
                .opacity(arrows_phase)
                .child(scroll_right_btn);
            bar = bar.child(right_slot);
        }

        let on_new_tab = cx.listener(|this, _, window, cx| {
            this.open_new_tab(InternalPage::NewTab.url().to_string(), cx);
            this.focus_address_bar(window, cx);
        });
        let nt_bounds = Rc::new(RefCell::new(None));
        let nt_bounds_probe = nt_bounds.clone();
        let on_nt_hover = self.chrome_tooltip_hover_listener(
            "new-tab-btn",
            self.settings.language.strings().shortcut_new_tab,
            self.chrome_tooltip_shortcut_hint(ShortcutAction::NewTab),
            nt_bounds,
            cx,
        );
        let nt_width_slot = self.measured_new_tab_btn_width.clone();
        let new_tab_btn = InteractiveMotion::new("new-tab-btn", move |frame| {
            apply_animated_interactive_style(
                div()
                    .id("new-tab-btn")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center(),
                &new_tab_style,
                None,
                frame,
            )
            .on_hover(on_nt_hover)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(on_new_tab)
            .child(tab_icon_slot(IconGlyph::Plus))
        })
        .hover_spring(nt_hover_spring)
        .on_bounds(move |bounds| {
            *nt_bounds_probe.borrow_mut() = Some(bounds);
            let w = f32::from(bounds.size.width);
            if w > 4.0 {
                nt_width_slot.set(w);
            }
        });

        let _ = bar_pad;
        bar.child(new_tab_btn).into_any_element()
    }

    pub(super) fn render_static_tab_visual(
        &self,
        snap: &TabVisualSnapshot,
        compact_ref_width_px: f32,
        width_px: f32,
    ) -> gpui::Div {
        let ghost_style = resolve_interactive_style(&self.stylesheet, None, &snap.classes);
        let ghost_pad_border_x = style_horizontal_pad_and_max_border(&ghost_style);
        let ghost_gap_px = ghost_style
            .base
            .gap
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);
        let ghost_font_size_px = ghost_style
            .base
            .font_size
            .unwrap_or(DEFAULT_TAB_FONT_SIZE_PX);
        let ghost_audio_extra = if snap.audio_glyph.is_some() {
            TAB_CONTROL_INNER_HEIGHT_PX + ghost_gap_px
        } else {
            0.0
        };
        let compact = resolve_tab_compact_chrome_with_extra(
            compact_ref_width_px,
            ghost_pad_border_x,
            ghost_gap_px,
            ghost_font_size_px,
            ghost_audio_extra,
        );
        let leading = render_static_tab_leading_visual(
            snap.id,
            snap.leading,
            snap.favicon.clone(),
            snap.favicon_opacity,
            false,
        );
        let mut ghost_el = apply_style(div().flex().flex_row(), &ghost_style.base)
            .w(px(width_px))
            .min_w(px(0.0))
            .max_w(px(width_px))
            .flex_shrink_0()
            .overflow_hidden()
            .items_center()
            .gap(px(ghost_gap_px))
            .line_height(px(TAB_CONTROL_INNER_HEIGHT_PX));
        if !compact.show_title {
            ghost_el = ghost_el.justify_between();
        }
        ghost_el = ghost_el.child(leading);
        let mut ghost_audio_el = snap.audio_glyph.map(|glyph| {
            div()
                .flex_shrink_0()
                .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .flex()
                .items_center()
                .justify_center()
                .child(VectorIcon::new(glyph).size(13.5))
        });
        if snap.audio_position == TabAudioIconPosition::RightOfSiteIcon
            && let Some(audio_el) = ghost_audio_el.take()
        {
            ghost_el = ghost_el.child(audio_el);
        }
        if compact.show_title {
            ghost_el = ghost_el.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(UiLabel::new(SharedString::from(snap.title.clone()))),
            );
        }
        if let Some(audio_el) = ghost_audio_el.take() {
            ghost_el = ghost_el.child(audio_el);
        }
        ghost_el.child(
            div()
                .flex_shrink_0()
                .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .flex()
                .items_center()
                .justify_center()
                .child(VectorIcon::new(IconGlyph::Close).size(12.0)),
        )
    }

    pub(super) fn render_tab_favicon(
        &self,
        tab: &vetra_core::Tab,
        favicon_opacity: f32,
    ) -> gpui::Div {
        let leading = resolve_tab_leading_visual(tab, self.tab_favicons.contains_key(&tab.id));
        render_static_tab_leading_visual(
            tab.id,
            leading,
            self.tab_favicons.get(&tab.id).cloned(),
            favicon_opacity,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_chrome_panel(
        &self,
        panel: ChromePanel,
        mut tab_strip_el: Option<AnyElement>,
        controls_side: Option<WindowControlsSide>,
        controls_reserve: Option<(WindowControlsSide, f32)>,
        tab_bar_settled: bool,
        scale_factor: f32,
        now: Instant,
        reduce_motion: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let is_tab_bar = panel == ChromePanel::TabBar;
        let selector = if is_tab_bar { "tab-bar" } else { "url-bar" };
        let bar_style = self.resolve_chrome_style(Some(selector), &[]);
        let panel_items = self.panel_items(panel);
        let nav_btn_style = self.resolve_chrome_interactive(None, &["nav-btn"]);
        let (btn_hover_spring, btn_active_spring) = resolve_css_motion_springs(&nav_btn_style.base);
        let input_style = self.resolve_chrome_interactive(Some("address-input"), &[]);
        let (input_hover_spring, input_active_spring) =
            resolve_css_motion_springs(&input_style.base);

        let customizing = self.customize_toolbar_active;
        let elapsed_secs = self
            .customize_toolbar_started_at
            .map(|start| now.saturating_duration_since(start).as_secs_f32())
            .unwrap_or(0.0);
        let active_drag = self.toolbar_drag;
        let customize_border: Hsla = rgba(0x60a5faff).into();
        let customize_drag_border: Hsla = rgba(0x93c5fdff).into();

        let active_tab = self.state.active_tab();
        let active_tab_id = active_tab.map(|t| t.id);
        let active_web_tab_id = active_tab
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .map(|t| t.id);
        let can_go_back = active_tab.is_some_and(|t| t.can_go_back);
        let can_go_forward = active_tab.is_some_and(|t| t.can_go_forward);
        let show_back =
            customizing || should_show_nav_button(can_go_back, self.settings.hide_back_when_empty);
        let show_forward = customizing
            || should_show_nav_button(can_go_forward, self.settings.hide_forward_when_empty);
        let bar_gap_px = bar_style.gap.unwrap_or(6.0).max(0.0);

        let is_stop = active_tab_shows_stop_button(self.state.active_tab());
        if self.reload_btn_was_stop.replace(is_stop) != is_stop {
            let next_nonce = self.reload_btn_swap_nonce.get().wrapping_add(1);
            self.reload_btn_swap_nonce.set(next_nonce);
            self.reload_last_anim.set(if self.settings.animations {
                ReloadIconAnim::Swap {
                    nonce: next_nonce,
                    to_stop: is_stop,
                }
            } else {
                ReloadIconAnim::None
            });
        }
        let reload_anim = if self.settings.animations {
            self.reload_last_anim.get()
        } else {
            ReloadIconAnim::None
        };
        let reload_glyph = if is_stop {
            IconGlyph::Close
        } else {
            IconGlyph::RotateCw
        };
        let strings = self.settings.language.strings();
        let menu_open = !customizing && self.is_menu_popup_open(cx);
        let menu_inactive_style = self.resolve_chrome_interactive(Some("nav-menu"), &["nav-btn"]);
        let menu_active_style =
            self.resolve_chrome_interactive(Some("nav-menu"), &["nav-btn", "active"]);

        let mut bar_items: Vec<AnyElement> = Vec::with_capacity(panel_items.len());
        let mut any_visible_before = false;

        let current_panel = if is_tab_bar {
            ChromePanel::TabBar
        } else {
            ChromePanel::UrlBar
        };
        let panel_keys = self.global_panel_keys(current_panel);
        let toolbar_item_bounds = &self.toolbar_item_bounds;
        let make_bounds_probe =
            |key: ToolbarItemKey,
             applied_offset_x: f32,
             extra_slot: Option<Rc<RefCell<Option<Bounds<Pixels>>>>>| {
                let item_slot = toolbar_item_bounds.get(&key).cloned();
                canvas(
                    move |bounds, _window, _cx| {
                        // Bounds of an element inside the visually-shifted wrapper include the
                        // temporary drag/slide offset. Subtract the exact offset applied on this
                        // frame so `toolbar_item_bounds` always stores the element's true resting
                        // layout slot coordinate — even after transferring across panels or when
                        // flex siblings resize.
                        let resting_x = px(resolve_toolbar_item_resting_x(
                            f32::from(bounds.origin.x),
                            applied_offset_x,
                        ));
                        let resting = Bounds::new(point(resting_x, bounds.origin.y), bounds.size);
                        if let Some(ref slot) = item_slot {
                            *slot.borrow_mut() = Some(resting);
                        }
                        if let Some(ref extra) = extra_slot {
                            *extra.borrow_mut() = Some(bounds);
                        }
                    },
                    |_bounds, (), _window, _cx| {},
                )
                .absolute()
                .inset_0()
            };

        for (item_idx, &key) in panel_keys.iter().enumerate() {
            let item = key.item;
            if self.is_popup_window && item == ToolbarItem::Menu {
                continue;
            }
            let is_dragged = active_drag
                .is_some_and(|d| d.dragging && d.panel == current_panel && d.index == item_idx)
                || self
                    .palette_drag
                    .and_then(|d| d.placed)
                    .is_some_and(|(p, idx)| p == current_panel && idx == item_idx);
            let visual_dx = if is_dragged {
                0.0
            } else {
                self.toolbar_slide_offsets
                    .get(&key)
                    .map(|s| s.x)
                    .unwrap_or(0.0)
            };
            let visual_opacity = if is_dragged {
                1.0
            } else {
                self.toolbar_item_fade_in
                    .get(&key)
                    .map(|&started| toolbar_crossfade_progress(started, now, reduce_motion))
                    .unwrap_or(1.0)
            };
            let customize_pulse = if customizing && !is_dragged {
                toolbar_customize_pulse(elapsed_secs, reduce_motion)
            } else {
                1.0
            };
            let item_customize_border = if is_dragged {
                customize_drag_border.opacity(0.65)
            } else {
                customize_border.opacity(0.42 + 0.44 * customize_pulse)
            };

            let show_downloads = self.should_show_downloads_button(cx);
            let item_visible = match item {
                ToolbarItem::Back => show_back,
                ToolbarItem::Forward => show_forward,
                ToolbarItem::Downloads => show_downloads,
                ToolbarItem::TabStrip
                | ToolbarItem::Reload
                | ToolbarItem::AddressBar
                | ToolbarItem::History
                | ToolbarItem::Menu
                | ToolbarItem::Spacer => true,
            };
            let leading_gap = if any_visible_before { bar_gap_px } else { 0.0 };

            let wrap_item = |el: AnyElement, is_flex_grow: bool| -> AnyElement {
                let mut inner = div().relative().left(px(visual_dx));
                if is_flex_grow {
                    inner = inner.w_full();
                }
                if is_dragged {
                    inner = inner.opacity(0.22).cursor_grabbing();
                } else {
                    if visual_opacity < 0.999 {
                        inner = inner.opacity(visual_opacity);
                    }
                    if customizing {
                        inner = inner.cursor_grab();
                    }
                }
                let mut slot = div();
                if is_flex_grow {
                    slot = slot.flex_1().min_w_0();
                } else {
                    slot = slot.flex_shrink_0();
                }
                slot.child(inner.child(el)).into_any_element()
            };

            match item {
                ToolbarItem::TabStrip => {
                    let Some(strip) = tab_strip_el.take() else {
                        continue;
                    };
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let badge_bg = self.ui_palette().popup_bg.opacity(0.85);
                    let strip_wrap = div()
                        .id("chrome-tab-strip-slot")
                        .relative()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .rounded(px(6.0))
                        .child(bounds_probe)
                        .child(strip)
                        .when(customizing, |el| {
                            el.child(customize_outline_overlay(
                                (0.0, 0.0, 0.0, 0.0),
                                6.0,
                                item_customize_border,
                                !is_dragged,
                                None,
                            ))
                            .child(customize_settings_badge_overlay(
                                (0.0, 0.0, 0.0, 0.0),
                                item_customize_border,
                                badge_bg,
                            ))
                            .child(
                                div()
                                    .id("chrome-tab-strip-drag-shield")
                                    .absolute()
                                    .inset_0()
                                    .occlude()
                                    .cursor_grab()
                                    .when(is_dragged, |s| s.cursor_grabbing())
                                    .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                    .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                    .on_mouse_up(gpui::MouseButton::Right, tb_right_up),
                            )
                        });
                    let strip_slot = div()
                        .w_full()
                        .min_w_0()
                        .pl(px(leading_gap))
                        .child(strip_wrap);
                    bar_items.push(wrap_item(strip_slot.into_any_element(), true));
                }
                ToolbarItem::Back | ToolbarItem::Forward => {
                    let (id, glyph, direction, can_nav, extra_slot) = if item == ToolbarItem::Back {
                        (
                            "nav-back",
                            IconGlyph::ArrowLeft,
                            NavHistoryDirection::Back,
                            can_go_back,
                            self.nav_back_btn_bounds.clone(),
                        )
                    } else {
                        (
                            "nav-forward",
                            IconGlyph::ArrowRight,
                            NavHistoryDirection::Forward,
                            can_go_forward,
                            self.nav_fwd_btn_bounds.clone(),
                        )
                    };
                    let reveal_id = if item == ToolbarItem::Back {
                        "nav-back-reveal"
                    } else {
                        "nav-forward-reveal"
                    };
                    let st = nav_btn_style.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, Some(extra_slot));
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_left_down =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if this.dismiss_open_nav_history_menu(direction, cx) {
                                this.nav_press_state = None;
                                *this.nav_hold_task.borrow_mut() = None;
                                return;
                            }
                            let generation = this.nav_press_generation.wrapping_add(1);
                            this.nav_press_generation = generation;
                            this.nav_press_state = Some(NavButtonPressState {
                                direction,
                                start_pos: event.position,
                                tab_id: active_tab_id,
                                can_nav,
                                menu_opened: false,
                                generation,
                            });
                            if can_nav && let Some(tid) = active_web_tab_id {
                                let _ = this.engine.request_history(tid);
                            }
                            let task = cx.spawn_in(window, async move |this, cx| {
                                cx.background_executor().timer(NAV_HISTORY_HOLD_DELAY).await;
                                let _ = this.update_in(cx, |this, win, cx| {
                                    if let Some(mut press) = this.nav_press_state
                                        && press.generation == generation
                                        && !press.menu_opened
                                    {
                                        press.menu_opened = true;
                                        this.nav_press_state = Some(press);
                                        this.open_nav_history_menu(direction, None, win, cx);
                                    }
                                });
                            });
                            *this.nav_hold_task.borrow_mut() = Some(task);
                        });
                    let on_left_up =
                        cx.listener(move |this, _event: &gpui::MouseUpEvent, _window, cx| {
                            *this.nav_hold_task.borrow_mut() = None;
                            if let Some(press) = this.nav_press_state.take()
                                && press.direction == direction
                                && !press.menu_opened
                                && press.can_nav
                                && let Some(tid) = press.tab_id
                            {
                                let delta = match direction {
                                    NavHistoryDirection::Back => -1,
                                    NavHistoryDirection::Forward => 1,
                                };
                                this.step_tab_history(tid, delta, cx);
                            }
                        });
                    let on_right_down =
                        cx.listener(move |this, _event: &gpui::MouseDownEvent, _window, cx| {
                            if this.dismiss_open_nav_history_menu(direction, cx) {
                                this.right_pressed_nav = None;
                                cx.stop_propagation();
                                return;
                            }
                            this.right_pressed_nav = Some(direction);
                            cx.stop_propagation();
                        });
                    let on_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_nav.take() == Some(direction) {
                                this.open_nav_history_menu(
                                    direction,
                                    Some(event.position),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });

                    let btn_border_insets = style_border_widths(&st.base);
                    let btn_radius = st.base.border_radius.unwrap_or(6.0);
                    let badge_bg = self.ui_palette().popup_bg.opacity(0.85);
                    let nav_tip_bounds = Rc::new(RefCell::new(None));
                    let nav_tip_bounds_probe = nav_tip_bounds.clone();
                    let (nav_tip_label, nav_tip_action) = if item == ToolbarItem::Back {
                        (strings.toolbar_item_back, ShortcutAction::GoBack)
                    } else {
                        (strings.toolbar_item_forward, ShortcutAction::GoForward)
                    };
                    let on_nav_hover = self.chrome_tooltip_hover_listener(
                        id,
                        nav_tip_label,
                        self.chrome_tooltip_shortcut_hint(nav_tip_action),
                        nav_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new(id, move |frame| {
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id(id)
                                .relative()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &st,
                            None,
                            frame,
                        );
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_nav_hover)
                                .on_mouse_down(gpui::MouseButton::Left, on_left_down)
                                .on_mouse_up(gpui::MouseButton::Left, on_left_up)
                                .on_mouse_down(gpui::MouseButton::Right, on_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, on_right_up);
                            if !can_nav {
                                el = el.opacity(0.38);
                            }
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(glyph))
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    btn_border_insets,
                                    btn_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                                .child(
                                    customize_settings_badge_overlay(
                                        btn_border_insets,
                                        item_customize_border,
                                        badge_bg,
                                    ),
                                )
                            })
                    })
                    .disabled(!customizing && !can_nav)
                    .hover_spring(btn_hover_spring)
                    .on_bounds(move |b| {
                        *nav_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let revealed =
                        AnimatedHorizontalReveal::new(reveal_id, item_visible, move || btn)
                            .leading_gap_px(leading_gap);
                    bar_items.push(wrap_item(revealed.into_any_element(), false));
                }
                ToolbarItem::Reload => {
                    let st = nav_btn_style.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_click =
                        Box::new(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                            if let Some(active_id) = this.state.active_tab {
                                if active_tab_shows_stop_button(this.state.active_tab()) {
                                    this.stop_tab_loading(active_id, cx);
                                } else {
                                    let ignore_cache =
                                        should_reload_button_click_ignore_cache(event);
                                    this.reload_or_load_tab_with_cache_mode(
                                        active_id,
                                        ignore_cache,
                                        cx,
                                    );
                                }
                            }
                        }));
                    let reload_tip_bounds = Rc::new(RefCell::new(None));
                    let reload_tip_bounds_probe = reload_tip_bounds.clone();
                    let (reload_tip_label, reload_tip_sc) = if is_stop {
                        (strings.tooltip_stop_loading, None)
                    } else {
                        (
                            strings.toolbar_item_reload,
                            self.chrome_tooltip_shortcut_hint(ShortcutAction::ReloadTab),
                        )
                    };
                    let on_reload_hover = self.chrome_tooltip_hover_listener(
                        "nav-reload",
                        reload_tip_label,
                        reload_tip_sc,
                        reload_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new("nav-reload", move |frame| {
                        let icon_slot = if customizing {
                            nav_icon_slot(IconGlyph::RotateCw)
                        } else {
                            match reload_anim {
                                ReloadIconAnim::Spin(nonce) if !is_stop => div()
                                    .w(px(14.0))
                                    .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        VectorIcon::new(reload_glyph).size(14.0).with_animation(
                                            ("nav-reload", nonce),
                                            Animation::new(ICON_SPIN_DURATION)
                                                .with_easing(m3_emphasized_decelerate),
                                            |icon, t| icon.rotate(t * std::f32::consts::TAU),
                                        ),
                                    ),
                                ReloadIconAnim::Swap { nonce, to_stop } => {
                                    let (out_glyph, in_glyph) = if to_stop {
                                        (IconGlyph::RotateCw, IconGlyph::Close)
                                    } else {
                                        (IconGlyph::Close, IconGlyph::RotateCw)
                                    };
                                    div()
                                        .w(px(14.0))
                                        .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                        .flex_shrink_0()
                                        .relative()
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    VectorIcon::new(out_glyph)
                                                        .size(14.0)
                                                        .with_animation(
                                                            ("nav-reload-out", nonce),
                                                            Animation::new(ICON_SWAP_DURATION),
                                                            move |icon, t| {
                                                                let s =
                                                                    sample_icon_swap(t, to_stop);
                                                                icon.opacity(s.out_opacity)
                                                                    .scale(s.out_scale)
                                                                    .rotate(s.out_rotation_rad)
                                                            },
                                                        ),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    VectorIcon::new(in_glyph)
                                                        .size(14.0)
                                                        .with_animation(
                                                            ("nav-reload-in", nonce),
                                                            Animation::new(ICON_SWAP_DURATION),
                                                            move |icon, t| {
                                                                let s =
                                                                    sample_icon_swap(t, to_stop);
                                                                icon.opacity(s.in_opacity)
                                                                    .scale(s.in_scale)
                                                                    .rotate(s.in_rotation_rad)
                                                            },
                                                        ),
                                                ),
                                        )
                                }
                                _ => nav_icon_slot(reload_glyph),
                            }
                        };

                        let btn_border_insets = style_border_widths(&st.base);
                        let btn_radius = st.base.border_radius.unwrap_or(6.0);
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-reload")
                                .relative()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &st,
                            None,
                            frame,
                        );
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_reload_hover)
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(on_click)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        }
                        el.child(bounds_probe)
                            .child(icon_slot)
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    btn_border_insets,
                                    btn_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                            })
                    })
                    .hover_spring(btn_hover_spring)
                    .on_bounds(move |b| {
                        *reload_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::History => {
                    let inactive_st = menu_inactive_style.clone();
                    let active_st = menu_active_style.clone();
                    let is_history_active = !customizing
                        && self.state.active_tab().and_then(|t| t.internal_page())
                            == Some(InternalPage::History);
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_click = Rc::new(cx.listener(|this, _, _, cx| {
                        this.open_internal_tab(InternalPage::History, cx);
                    }));
                    let hist_border_insets = style_border_widths(&inactive_st.base);
                    let hist_radius = inactive_st.base.border_radius.unwrap_or(6.0);
                    let hist_tip_bounds = Rc::new(RefCell::new(None));
                    let hist_tip_bounds_probe = hist_tip_bounds.clone();
                    let on_hist_hover = self.chrome_tooltip_hover_listener(
                        "nav-history",
                        strings.toolbar_item_history,
                        self.chrome_tooltip_shortcut_hint(ShortcutAction::OpenHistory),
                        hist_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new("nav-history", move |frame| {
                        let on_click_cb = on_click.clone();
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-history")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &inactive_st,
                            Some(&active_st),
                            frame,
                        )
                        .relative();
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_hist_hover)
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation()
                                })
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up)
                                .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(IconGlyph::History))
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    hist_border_insets,
                                    hist_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                            })
                    })
                    .active(is_history_active)
                    .hover_spring(btn_hover_spring)
                    .active_spring(btn_active_spring)
                    .on_bounds(move |b| {
                        *hist_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::Downloads => {
                    let inactive_st = menu_inactive_style.clone();
                    let active_st = menu_active_style.clone();
                    let is_downloads_active = !customizing
                        && (self.is_downloads_popup_open(cx)
                            || self.state.active_tab().and_then(|t| t.internal_page())
                                == Some(InternalPage::Downloads));
                    let (dl_progress, dl_has_active, dl_has_unack) = self.downloads_button_state();
                    let dl_palette = self.ui_palette();
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_click = Rc::new(cx.listener(|this, _, window, cx| {
                        this.toggle_downloads_popup(window, cx);
                    }));
                    let dl_border_insets = style_border_widths(&inactive_st.base);
                    let dl_radius = inactive_st.base.border_radius.unwrap_or(6.0);
                    let badge_bg = dl_palette.window_bg;
                    let dl_tip_bounds = Rc::new(RefCell::new(None));
                    let dl_tip_bounds_probe = dl_tip_bounds.clone();
                    let on_dl_hover = self.chrome_tooltip_hover_listener(
                        "nav-downloads",
                        strings.toolbar_item_downloads,
                        self.chrome_tooltip_shortcut_hint(ShortcutAction::OpenDownloads),
                        dl_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new("nav-downloads", move |frame| {
                        let on_click_cb = on_click.clone();
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-downloads")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &inactive_st,
                            Some(&active_st),
                            frame,
                        )
                        .relative();
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_dl_hover)
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation()
                                })
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up)
                                .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(IconGlyph::Download))
                            .when(!customizing && dl_has_active, |el| {
                                let frac = dl_progress.unwrap_or(0.35).clamp(0.08, 1.0);
                                el.child(
                                    div()
                                        .absolute()
                                        .left(px(5.0))
                                        .right(px(5.0))
                                        .bottom(px(3.0))
                                        .h(px(2.0))
                                        .rounded(px(1.0))
                                        .bg(dl_palette.control_bg)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(frac))
                                                .rounded(px(1.0))
                                                .bg(dl_palette.accent_border),
                                        ),
                                )
                            })
                            .when(!customizing && !dl_has_active && dl_has_unack, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top(px(4.0))
                                        .right(px(4.0))
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded(px(3.0))
                                        .bg(dl_palette.accent_border),
                                )
                            })
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    dl_border_insets,
                                    dl_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                                .child(
                                    customize_settings_badge_overlay(
                                        dl_border_insets,
                                        item_customize_border,
                                        badge_bg,
                                    ),
                                )
                            })
                    })
                    .active(is_downloads_active)
                    .hover_spring(btn_hover_spring)
                    .active_spring(btn_active_spring)
                    .on_bounds(move |b| {
                        *dl_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let revealed = AnimatedHorizontalReveal::new(
                        "toolbar-reveal-downloads",
                        item_visible,
                        move || btn,
                    )
                    .leading_gap_px(leading_gap);
                    bar_items.push(wrap_item(revealed.into_any_element(), false));
                }
                ToolbarItem::Menu => {
                    let inactive_st = menu_inactive_style.clone();
                    let active_st = menu_active_style.clone();
                    let bounds_probe =
                        make_bounds_probe(key, visual_dx, Some(self.menu_btn_bounds.clone()));
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_menu_down =
                        cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                            this.toggle_menu_popup(event.position.y, window, cx);
                            cx.stop_propagation();
                        });
                    let menu_border_insets = style_border_widths(&inactive_st.base);
                    let menu_radius = inactive_st.base.border_radius.unwrap_or(6.0);
                    let menu_icon_cfg = MenuButtonIconConfig::from_settings(&self.settings);
                    let badge_bg = self.ui_palette().popup_bg.opacity(0.85);
                    let menu_tip_bounds = Rc::new(RefCell::new(None));
                    let menu_tip_bounds_probe = menu_tip_bounds.clone();
                    let on_menu_hover = self.chrome_tooltip_hover_listener(
                        "nav-menu",
                        strings.toolbar_item_menu,
                        None,
                        menu_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new("nav-menu", move |frame| {
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-menu")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &inactive_st,
                            Some(&active_st),
                            frame,
                        )
                        .relative();
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_menu_hover)
                                .on_mouse_down(gpui::MouseButton::Left, on_menu_down)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        }
                        el.child(bounds_probe)
                            .child(
                                render_menu_button_content("nav-menu-graphic", menu_icon_cfg, 14.0)
                                    .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                    .flex_shrink_0(),
                            )
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    menu_border_insets,
                                    menu_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                                .child(
                                    customize_settings_badge_overlay(
                                        menu_border_insets,
                                        item_customize_border,
                                        badge_bg,
                                    ),
                                )
                            })
                    })
                    .active(menu_open)
                    .hover_spring(btn_hover_spring)
                    .active_spring(btn_active_spring)
                    .on_bounds(move |b| {
                        *menu_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::AddressBar => {
                    let focused = !customizing && self.address.focused;
                    let caret_active_at = self.address.caret_active_at;
                    let text_value = self.address.input.text().to_string();
                    let is_placeholder = !focused && text_value.is_empty();
                    let display_text: SharedString = if is_placeholder {
                        SharedString::from(strings.address_placeholder)
                    } else {
                        SharedString::from(text_value)
                    };
                    let sel_range = self.address.input.selected_range();
                    let cursor_idx = self.address.input.cursor();
                    let address_line = self.address.shaped_line.clone();
                    let address_origin_x = self.address.text_origin_x.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let st = input_style.clone();

                    let text_canvas = canvas(
                        |_bounds, _window, _cx| {},
                        move |bounds, (), window, cx| {
                            let text_style = window.text_style();
                            let font_size = text_style.font_size.to_pixels(window.rem_size());
                            let line_height = (font_size * 1.35).max(px(18.0));
                            let text_color = if is_placeholder {
                                rgba(0x9ca3afaa).into()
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
                            let line = window.text_system().shape_line(
                                display_text.clone(),
                                font_size,
                                &[run],
                                None,
                            );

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
                                window.paint_quad(fill(sel_bounds, rgba(0x3b82f666)));
                            }

                            let _ = line.paint(
                                text_origin,
                                line_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );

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
                                let caret_color = Hsla::from(rgba(0x93c5fdff)).opacity(alpha);
                                window.paint_quad(fill(caret_bounds, caret_color));
                                if !reduce_motion {
                                    window.request_animation_frame();
                                }
                            }

                            if !is_placeholder {
                                *address_line.borrow_mut() = Some(line);
                            } else {
                                *address_line.borrow_mut() = None;
                            }
                        },
                    )
                    .w_full()
                    .h(px(NAV_CONTROL_INNER_HEIGHT_PX));

                    let focus_border_target: Hsla = rgba(0x60a5faff).into();
                    let on_addr_down =
                        cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.cancel_active_shortcut_recording();
                            this.select_state.dismiss();
                            this.blur_active_settings_inputs();
                            this.history_search.blur();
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
                        });

                    let is_anonymous_window = self.is_anonymous;
                    let palette = self.ui_palette();
                    let anon_icon_color = palette.accent_border;
                    let blocked_popups_count = if customizing {
                        0
                    } else {
                        self.active_tab_blocked_popups_count()
                    };
                    let blocked_popups_open = !customizing && self.is_blocked_popups_open(cx);
                    let show_blocked_popups_badge =
                        !customizing && (blocked_popups_count > 0 || blocked_popups_open);
                    let live_blocked_badge_text = if blocked_popups_count > 1 {
                        SharedString::from(format!(
                            "{} ({})",
                            strings.popup_blocked_badge, blocked_popups_count
                        ))
                    } else {
                        SharedString::from(strings.popup_blocked_badge)
                    };
                    let blocked_badge_text = resolve_frozen_badge_snapshot(
                        &self.blocked_popups.badge_snapshot,
                        show_blocked_popups_badge,
                        live_blocked_badge_text,
                    );
                    let blocked_badge_anim_w = if show_blocked_popups_badge
                        || self.blocked_popups.badge_snapshot.borrow().is_some()
                    {
                        let target_w = measure_address_inline_pill_width(
                            &blocked_badge_text,
                            scale_factor,
                            window,
                        );
                        let (w, settled) = self
                            .blocked_popups
                            .badge_width_spring
                            .borrow_mut()
                            .step(target_w, now, reduce_motion);
                        if !settled {
                            window.request_animation_frame();
                        }
                        Some(w)
                    } else {
                        None
                    };
                    let blocked_snapshot_slot = self.blocked_popups.badge_snapshot.clone();
                    let blocked_width_spring_slot = self.blocked_popups.badge_width_spring.clone();
                    let on_blocked_popups_down = Rc::new(cx.listener(
                        |this, _event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.toggle_blocked_popups_popup(window, cx);
                        },
                    ));
                    let (zoom_origin, effective_zoom_pct, default_zoom_pct, has_custom_site_zoom) =
                        self.active_tab_zoom_snapshot();
                    let page_zoom_open = !customizing && self.is_page_zoom_popup_open(cx);
                    let show_zoom_badge = !customizing
                        && zoom_origin.is_some()
                        && (effective_zoom_pct != default_zoom_pct
                            || has_custom_site_zoom
                            || page_zoom_open);
                    let live_zoom_glyph =
                        page_zoom_icon_glyph(effective_zoom_pct, default_zoom_pct);
                    let live_zoom_text =
                        SharedString::from(format_zoom_percent(effective_zoom_pct));
                    let (zoom_badge_glyph, zoom_badge_text) = resolve_frozen_badge_snapshot(
                        &self.page_zoom.badge_snapshot,
                        show_zoom_badge,
                        (live_zoom_glyph, live_zoom_text),
                    );
                    let zoom_badge_anim_w =
                        if show_zoom_badge || self.page_zoom.badge_snapshot.borrow().is_some() {
                            let target_w = measure_address_inline_pill_width(
                                &zoom_badge_text,
                                scale_factor,
                                window,
                            );
                            let (w, settled) = self.page_zoom.badge_width_spring.borrow_mut().step(
                                target_w,
                                now,
                                reduce_motion,
                            );
                            if !settled {
                                window.request_animation_frame();
                            }
                            Some(w)
                        } else {
                            None
                        };
                    let zoom_snapshot_slot = self.page_zoom.badge_snapshot.clone();
                    let zoom_width_spring_slot = self.page_zoom.badge_width_spring.clone();
                    let zoom_btn_bounds_slot = self.page_zoom.btn_bounds.clone();
                    let on_page_zoom_down = Rc::new(cx.listener(
                        |this, _event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.toggle_page_zoom_popup(window, cx);
                        },
                    ));
                    let input_border_insets = style_border_widths(&st.base);
                    let input_radius = st.base.border_radius.unwrap_or(7.0);
                    let addr_box = div().flex_1().min_w_0().pl(px(leading_gap)).child(
                        InteractiveMotion::new("address-input", move |frame| {
                            let mut box_el = apply_animated_interactive_style(
                                div().id("address-input").relative(),
                                &st,
                                None,
                                frame,
                            )
                            .w_full();

                            if customizing {
                                box_el = box_el.border_color(gpui::transparent_black());
                                if is_dragged {
                                    box_el = box_el.bg(customize_border.opacity(0.12));
                                }
                                box_el = box_el
                                    .cursor_grab()
                                    .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                    .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                    .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                            } else {
                                box_el = box_el
                                    .cursor_text()
                                    .on_mouse_down(gpui::MouseButton::Left, on_addr_down)
                                    .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                    .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                                if frame.active > 1e-3 {
                                    let rest_bc = st
                                        .base
                                        .border_color
                                        .or_else(|| st.base.border.map(|b| b.color))
                                        .map(crate::style_bridge::to_hsla)
                                        .unwrap_or(focus_border_target);
                                    let hov_bc = st
                                        .hover
                                        .border_color
                                        .or_else(|| st.hover.border.map(|b| b.color))
                                        .map(crate::style_bridge::to_hsla)
                                        .unwrap_or(rest_bc);
                                    let base_bc = lerp_hsla(rest_bc, hov_bc, frame.hover);
                                    box_el = box_el.border_color(lerp_hsla(
                                        base_bc,
                                        focus_border_target,
                                        frame.active,
                                    ));
                                }
                            }
                            let blocked_badge_text_inner = blocked_badge_text.clone();
                            let blocked_snapshot_inner = blocked_snapshot_slot.clone();
                            let blocked_width_spring_inner = blocked_width_spring_slot.clone();
                            let on_blocked_popups_down_inner = on_blocked_popups_down.clone();
                            let zoom_badge_text_inner = zoom_badge_text.clone();
                            let zoom_snapshot_inner = zoom_snapshot_slot.clone();
                            let zoom_width_spring_inner = zoom_width_spring_slot.clone();
                            let zoom_btn_bounds_inner = zoom_btn_bounds_slot.clone();
                            let on_page_zoom_down_inner = on_page_zoom_down.clone();

                            let mut blocked_reveal = AnimatedHorizontalReveal::new(
                                "address-blocked-popups-reveal",
                                show_blocked_popups_badge,
                                move || {
                                    render_address_inline_pill(
                                        "address-blocked-popups-btn",
                                        IconGlyph::PopupBlocked,
                                        blocked_badge_text_inner.clone(),
                                        blocked_badge_anim_w,
                                        blocked_popups_open,
                                        palette,
                                        on_blocked_popups_down_inner.clone(),
                                    )
                                },
                            )
                            .leading_gap_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX)
                            .on_settled_closed(move || {
                                *blocked_snapshot_inner.borrow_mut() = None;
                                blocked_width_spring_inner.borrow_mut().reset();
                            });
                            if let Some(w) = blocked_badge_anim_w {
                                blocked_reveal = blocked_reveal
                                    .known_width_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX + w);
                            }

                            let mut zoom_reveal = AnimatedHorizontalReveal::new(
                                "address-page-zoom-reveal",
                                show_zoom_badge,
                                move || {
                                    let pill = render_address_inline_pill(
                                        "address-page-zoom-btn",
                                        zoom_badge_glyph,
                                        zoom_badge_text_inner.clone(),
                                        zoom_badge_anim_w,
                                        page_zoom_open,
                                        palette,
                                        on_page_zoom_down_inner.clone(),
                                    );
                                    BoundsProbe::new(pill, move |b| {
                                        *zoom_btn_bounds_inner.borrow_mut() = Some(b);
                                    })
                                },
                            )
                            .leading_gap_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX)
                            .on_settled_closed(move || {
                                *zoom_snapshot_inner.borrow_mut() = None;
                                zoom_width_spring_inner.borrow_mut().reset();
                            });
                            if let Some(w) = zoom_badge_anim_w {
                                zoom_reveal = zoom_reveal
                                    .known_width_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX + w);
                            }

                            box_el
                                .child(bounds_probe)
                                .child(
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
                                                    .child(
                                                        VectorIcon::new(IconGlyph::HatGlasses)
                                                            .size(14.0),
                                                    ),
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
                                        .child(zoom_reveal),
                                )
                                .when(customizing, |el| {
                                    el.child(customize_outline_overlay(
                                        input_border_insets,
                                        input_radius,
                                        item_customize_border,
                                        !is_dragged,
                                        None,
                                    ))
                                })
                        })
                        .active(focused)
                        .hover_spring(input_hover_spring)
                        .active_spring(input_active_spring),
                    );
                    bar_items.push(wrap_item(addr_box.into_any_element(), true));
                }
                ToolbarItem::Spacer => {
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let spacer = div()
                        .id(("nav-spacer", key.occurrence))
                        .relative()
                        .w(px(WINDOW_DRAG_HANDLE_MIN_WIDTH_PX))
                        .h(px(NAV_CONTROL_INNER_HEIGHT_PX + 10.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                        .on_mouse_up(gpui::MouseButton::Right, tb_right_up)
                        .when(customizing, |el| {
                            el.on_mouse_down(gpui::MouseButton::Left, drag_start).child(
                                customize_outline_overlay(
                                    (0.0, 0.0, 0.0, 0.0),
                                    6.0,
                                    item_customize_border,
                                    !is_dragged,
                                    Some(customize_border.opacity(if is_dragged {
                                        0.14
                                    } else {
                                        0.06
                                    })),
                                ),
                            )
                        })
                        .child(bounds_probe);
                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(spacer);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
            }

            if item_visible {
                any_visible_before = true;
            }
        }

        let bar_height_slot = if is_tab_bar {
            self.measured_tab_bar_height.clone()
        } else {
            self.measured_url_bar_height.clone()
        };
        let should_measure_height = !is_tab_bar || tab_bar_settled;
        let bar_height_probe = canvas(
            move |bounds, _window, _cx| {
                if should_measure_height {
                    let h = f32::from(bounds.size.height);
                    if h > 4.0 {
                        bar_height_slot.set(h);
                    }
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();

        let bar_right_down = cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
            this.right_pressed_toolbar = true;
            cx.stop_propagation();
        });
        let bar_right_up = cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
            if this.right_pressed_toolbar {
                this.right_pressed_toolbar = false;
                this.open_toolbar_context_menu(event.position, None, window, cx);
                cx.stop_propagation();
            }
        });

        let bar_id = if is_tab_bar { "tab-bar" } else { "url-bar" };
        let mut chrome_bar = apply_style(div().id(bar_id), &bar_style)
            .relative()
            .w_full()
            .gap(px(0.0))
            .items_center()
            .when(is_tab_bar, |el| {
                let url_bar_style = self.resolve_chrome_style(Some("url-bar"), &[]);
                let (tab_pt, tab_pb) = resolve_tab_bar_vertical_padding(
                    bar_style.padding,
                    url_bar_style.padding,
                    self.settings.tab_bar_above_url_bar,
                );
                el.pt(px(tab_pt)).pb(px(tab_pb)).overflow_hidden()
            })
            .when(customizing && panel_items.is_empty(), |el| {
                el.min_h(px(36.0))
            })
            .on_mouse_down(gpui::MouseButton::Right, bar_right_down)
            .on_mouse_up(gpui::MouseButton::Right, bar_right_up)
            .child(bar_height_probe);
        let bar_border_insets = style_border_widths(&bar_style);
        let bar_radius = bar_style.border_radius.unwrap_or(0.0);
        let mut bar_customize_outline = None;
        if customizing {
            let pulse = toolbar_customize_pulse(elapsed_secs, reduce_motion);
            let is_dragging_bar = self
                .chrome_bar_drag
                .is_some_and(|d| d.bar_is_tab_bar == is_tab_bar);
            let bar_outline_color = if is_dragging_bar {
                customize_drag_border
            } else {
                customize_border.opacity(0.32 + 0.36 * pulse)
            };
            bar_customize_outline = Some(customize_outline_overlay(
                bar_border_insets,
                bar_radius,
                bar_outline_color,
                !is_dragging_bar,
                None,
            ));
            chrome_bar = chrome_bar
                .border_color(gpui::transparent_black())
                .when(is_dragging_bar, |el| {
                    el.bg(customize_border.opacity(0.08)).cursor_grabbing()
                })
                .when(!is_dragging_bar, |el| el.cursor_grab())
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                        let y = f32::from(event.position.y);
                        this.chrome_bar_drag = Some(ChromeBarDragState {
                            bar_is_tab_bar: is_tab_bar,
                            start_y: y,
                            current_y: y,
                            dirty: false,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
        } else if !self.startup_system_window_frame {
            let controls_side_for_drag = controls_side;
            let controls_h_slot = if is_tab_bar {
                self.measured_tab_bar_height.clone()
            } else {
                self.measured_url_bar_height.clone()
            };
            chrome_bar = chrome_bar.on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.visual_fullscreen() {
                        return;
                    }
                    if let Some(side) = controls_side_for_drag {
                        let vp_w = f32::from(window.viewport_size().width);
                        let ch = controls_h_slot.get().max(24.0);
                        if window_controls_rect_contains_point(
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                            vp_w,
                            ch,
                            side,
                        ) {
                            // Leave event propagating so gpui passes WM_NCLBUTTONDOWN to DefWindowProcW.
                            return;
                        }
                    }
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        request_system_window_move(
                            this.window_hwnd.load(Ordering::Relaxed),
                            window,
                        );
                    }
                    cx.stop_propagation();
                }),
            );
        }
        for el in bar_items {
            chrome_bar = chrome_bar.child(el);
        }
        if let Some((side, reserve_px)) = controls_reserve {
            match side {
                WindowControlsSide::Right => {
                    let orig_pr = bar_style.padding.map(|p| p.right.max(0.0)).unwrap_or(0.0);
                    chrome_bar = chrome_bar.pr(px(orig_pr + reserve_px));
                }
                WindowControlsSide::Left => {
                    let orig_pl = bar_style.padding.map(|p| p.left.max(0.0)).unwrap_or(0.0);
                    chrome_bar = chrome_bar.pl(px(orig_pl + reserve_px));
                }
            }
        }
        if controls_side.is_some() {
            let has_flex_grow_item = panel_items.contains(&ToolbarItem::AddressBar)
                || panel_items.contains(&ToolbarItem::TabStrip);
            if is_tab_bar && !has_flex_grow_item {
                chrome_bar = chrome_bar.child(
                    div()
                        .id("window-drag-area")
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full(),
                );
            }
        }
        if let Some(outline) = bar_customize_outline {
            chrome_bar = chrome_bar.child(outline);
        }
        chrome_bar
    }
}

pub(super) const WINDOW_CONTROL_PILL_WIDTH_PX: f32 = 38.0;
pub(super) const WINDOW_CONTROL_PILL_RADIUS_PX: f32 = 6.0;
const WINDOW_CONTROL_OUTER_MARGIN_PX: f32 = 8.0;
const WINDOW_CONTROL_PILL_GAP_PX: f32 = 4.0;

/// Returns `(margin_left, margin_right)` for the inset rounded pill inside a
/// full-width (`WINDOW_CONTROL_BTN_WIDTH_PX`) window-control hitbox slot.
///
/// The outer slot stays flush to the window edge so Fitts'-law corner hits and
/// hover highlights still work outside the visible pill, while the three pills
/// share identical width, `WINDOW_CONTROL_PILL_GAP_PX` spacing, and
/// `WINDOW_CONTROL_OUTER_MARGIN_PX` clearance from the window edge.
pub(super) fn window_control_pill_margins(slot_index: usize) -> (f32, f32) {
    match slot_index {
        0 => (WINDOW_CONTROL_OUTER_MARGIN_PX, 0.0),
        1 => (WINDOW_CONTROL_PILL_GAP_PX, WINDOW_CONTROL_PILL_GAP_PX),
        _ => (0.0, WINDOW_CONTROL_OUTER_MARGIN_PX),
    }
}

impl VetraWindow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_window_controls(
        &self,
        height_px: f32,
        pad_top: f32,
        pad_bottom: f32,
        side: WindowControlsSide,
        customizing: bool,
        pulse: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.ui_palette();
        let is_light = palette.window_bg.l > 0.5;
        let icon_rest = if is_light {
            rgba(0x1f2328e0).into()
        } else {
            rgba(0xe6e9f2d8).into()
        };
        let icon_hover = if is_light {
            rgba(0x111318ff).into()
        } else {
            rgba(0xffffffff).into()
        };
        let neutral_hover_bg: Hsla = if is_light {
            rgba(0x00000014).into()
        } else {
            rgba(0xffffff1a).into()
        };
        let neutral_press_bg: Hsla = if is_light {
            rgba(0x00000024).into()
        } else {
            rgba(0xffffff28).into()
        };
        let close_hover_bg: Hsla = rgba(0xc42b1cff).into();
        let close_press_bg: Hsla = rgba(0xb02719ff).into();
        let close_icon_hover: Hsla = rgba(0xffffffff).into();
        let transparent_bg: Hsla = rgba(0x00000000).into();
        let hover_spring = crate::motion::effects_fast_spring();
        let is_maximized = window.is_maximized();
        let is_dragging = self.window_controls_drag.is_some();
        let customize_border: Hsla = rgba(0x60a5faff).into();
        let customize_drag_border: Hsla = rgba(0x93c5fdff).into();

        let container_h = height_px.max(24.0);
        let raw_pt = pad_top.max(0.0);
        let raw_pb = pad_bottom.max(0.0);
        let pad_sum = raw_pt + raw_pb;
        let max_pad_sum = (container_h - 20.0).max(0.0);
        let (eff_pt, eff_pb) = if pad_sum > max_pad_sum && pad_sum > 0.0 {
            let scale = max_pad_sum / pad_sum;
            (raw_pt * scale, raw_pb * scale)
        } else {
            (raw_pt, raw_pb)
        };

        let strings = self.settings.language.strings();
        let make_btn = |id: &'static str,
                        glyph: IconGlyph,
                        area: WindowControlArea,
                        is_close: bool,
                        slot_index: usize,
                        tooltip_label: Option<&'static str>,
                        cx: &mut Context<Self>| {
            let (pill_ml, pill_mr) = window_control_pill_margins(slot_index);
            // On Windows, Minimize and Close are handled as regular client-area GPUI buttons
            // (paired with `HTCLIENT` in `hit_test_window_controls_from_client_rect`) so Windows
            // never shows its legacy yellow non-client tooltip. Maximize/Restore keeps
            // `WindowControlArea::Max` (`HTMAXBUTTON`) for Windows 11 Snap Layouts.
            let use_native_control_area = if cfg!(target_os = "windows") {
                matches!(area, WindowControlArea::Max)
            } else {
                true
            };
            let handle_click_in_gpui = !customizing
                && (!cfg!(target_os = "windows") || !matches!(area, WindowControlArea::Max));
            let bounds_slot = Rc::new(RefCell::new(None));
            let bounds_probe = bounds_slot.clone();
            let on_hover = tooltip_label
                .filter(|_| !customizing)
                .map(|label| self.chrome_tooltip_hover_listener(id, label, None, bounds_slot, cx));
            let on_click = handle_click_in_gpui.then(|| {
                cx.listener(move |this, _, window, cx| {
                    this.close_chrome_tooltip(true, cx);
                    match area {
                        WindowControlArea::Min => window.minimize_window(),
                        WindowControlArea::Max => window.zoom_window(),
                        WindowControlArea::Close => {
                            if this.handle_window_close_requested(window, cx) {
                                remove_gpui_window_cleanly(window);
                            }
                        }
                        WindowControlArea::Drag => {}
                    }
                })
            });

            InteractiveMotion::new(id, move |frame| {
                let target_hover_bg = if is_close {
                    close_hover_bg
                } else {
                    neutral_hover_bg
                };
                let target_press_bg = if is_close {
                    close_press_bg
                } else {
                    neutral_press_bg
                };
                let bg = if customizing {
                    transparent_bg
                } else {
                    lerp_hsla(
                        lerp_hsla(transparent_bg, target_hover_bg, frame.hover),
                        target_press_bg,
                        frame.press,
                    )
                };
                let fg = if customizing {
                    icon_rest
                } else {
                    lerp_hsla(
                        icon_rest,
                        if is_close {
                            close_icon_hover
                        } else {
                            icon_hover
                        },
                        frame.hover.max(frame.press),
                    )
                };
                let mut btn = div()
                    .id(id)
                    .w(px(WINDOW_CONTROL_BTN_WIDTH_PX))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .pt(px(eff_pt))
                    .pb(px(eff_pb))
                    .when(!customizing && use_native_control_area, |el| {
                        el.window_control_area(area)
                    })
                    .child(
                        div()
                            .w(px(WINDOW_CONTROL_PILL_WIDTH_PX))
                            .h_full()
                            .ml(px(pill_ml))
                            .mr(px(pill_mr))
                            .rounded(px(WINDOW_CONTROL_PILL_RADIUS_PX))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(bg)
                            .text_color(fg)
                            .child(VectorIcon::new(glyph).size(12.0)),
                    );
                if let Some(hover_cb) = on_hover {
                    btn = btn.on_hover(hover_cb);
                }
                if let Some(click_cb) = on_click {
                    btn = btn
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(click_cb);
                }
                btn
            })
            .hover_spring(Some(hover_spring))
            .on_bounds(move |bounds| {
                *bounds_probe.borrow_mut() = Some(bounds);
            })
        };

        let (min_slot, max_slot, close_slot) = match side {
            WindowControlsSide::Right => (0, 1, 2),
            WindowControlsSide::Left => (1, 2, 0),
        };
        let btn_min = make_btn(
            "window-btn-min",
            IconGlyph::WindowMinimize,
            WindowControlArea::Min,
            false,
            min_slot,
            Some(strings.tooltip_window_minimize),
            cx,
        );
        let max_tooltip = (!cfg!(target_os = "windows")).then_some(if is_maximized {
            strings.tooltip_window_restore
        } else {
            strings.tooltip_window_maximize
        });
        let btn_max = make_btn(
            "window-btn-max",
            if is_maximized {
                IconGlyph::WindowRestore
            } else {
                IconGlyph::WindowMaximize
            },
            WindowControlArea::Max,
            false,
            max_slot,
            max_tooltip,
            cx,
        );
        let btn_close = make_btn(
            "window-btn-close",
            IconGlyph::WindowClose,
            WindowControlArea::Close,
            true,
            close_slot,
            Some(strings.tooltip_close),
            cx,
        );

        let mut container = div()
            .id("window-controls")
            .relative()
            .h(px(container_h))
            .flex()
            .flex_row()
            .items_center();
        container = match side {
            WindowControlsSide::Right => container.child(btn_min).child(btn_max).child(btn_close),
            WindowControlsSide::Left => container.child(btn_close).child(btn_min).child(btn_max),
        };

        if customizing {
            let wc_border_color = if is_dragging {
                customize_drag_border
            } else {
                customize_border.opacity(0.42 + 0.44 * pulse)
            };
            let wc_fill = if is_dragging {
                Some(customize_border.opacity(0.12))
            } else {
                None
            };
            container = container
                .rounded(px(6.0))
                .when(is_dragging, |el| el.cursor_grabbing())
                .when(!is_dragging, |el| el.cursor_grab())
                .child(customize_outline_overlay(
                    (0.0, 0.0, 0.0, 0.0),
                    6.0,
                    wc_border_color,
                    !is_dragging,
                    wc_fill,
                ))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        let x = f32::from(event.position.x);
                        let vp_w = f32::from(window.viewport_size().width);
                        let side = this.settings.window_controls_side;
                        let anchor_x = match side {
                            WindowControlsSide::Left => 0.0,
                            WindowControlsSide::Right => {
                                (vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX).max(0.0)
                            }
                        };
                        let grab_offset_x =
                            (x - anchor_x).clamp(0.0, WINDOW_CONTROLS_TOTAL_WIDTH_PX);
                        this.window_controls_drag = Some(WindowControlsDragState {
                            grab_offset_x,
                            current_x: x,
                            initial_side: side,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            if let Some(drag) = self.window_controls_drag {
                let vp_w = f32::from(window.viewport_size().width);
                let dx =
                    compute_window_controls_drag_dx(side, vp_w, drag.current_x, drag.grab_offset_x);
                container = container.relative().left(px(dx));
                return deferred(container).with_priority(6).into_any_element();
            }
        }
        container.into_any_element()
    }
}

pub(super) const ADDRESS_INLINE_PILL_HEIGHT_PX: f32 = NAV_CONTROL_INNER_HEIGHT_PX;
const ADDRESS_INLINE_PILL_PAD_X_PX: f32 = 6.0;
const ADDRESS_INLINE_PILL_ICON_PX: f32 = 12.5;
const ADDRESS_INLINE_PILL_GAP_PX: f32 = 4.5;
const ADDRESS_INLINE_PILL_FONT_PX: f32 = 11.5;
const ADDRESS_INLINE_PILL_LEADING_GAP_PX: f32 = 6.0;

pub(super) fn resolve_frozen_badge_snapshot<T: Clone>(
    slot: &RefCell<Option<T>>,
    open: bool,
    live: T,
) -> T {
    if open {
        *slot.borrow_mut() = Some(live.clone());
        live
    } else {
        slot.borrow().clone().unwrap_or(live)
    }
}

fn measure_address_inline_pill_width(
    label: &SharedString,
    scale_factor: f32,
    window: &mut Window,
) -> f32 {
    let mut font = window.text_style().font();
    font.weight = gpui::FontWeight::MEDIUM;
    let run = TextRun {
        len: label.len(),
        font,
        color: gpui::white(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        label.clone(),
        px(ADDRESS_INLINE_PILL_FONT_PX),
        &[run],
        None,
    );
    let raw_w = ADDRESS_INLINE_PILL_PAD_X_PX * 2.0
        + ADDRESS_INLINE_PILL_ICON_PX
        + ADDRESS_INLINE_PILL_GAP_PX
        + f32::from(line.width);
    let sf = scale_factor.max(1.0);
    ((raw_w * sf).ceil() + 1.0) / sf
}

type AddressPillDownHandler = Rc<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App)>;

fn render_address_inline_pill(
    id: &'static str,
    icon: IconGlyph,
    label: SharedString,
    explicit_width_px: Option<f32>,
    is_active: bool,
    palette: UiPalette,
    on_mouse_down: AddressPillDownHandler,
) -> impl IntoElement {
    InteractiveMotion::new(id, move |frame| {
        let hover_bg = lerp_hsla(
            palette.control_bg,
            palette.popup_item_hover_bg,
            frame.hover.max(frame.active),
        );
        let badge_bg = apply_press_tint(hover_bg, frame.press);
        let down = on_mouse_down.clone();
        let mut pill = div()
            .id(id)
            .flex_shrink_0()
            .h(px(ADDRESS_INLINE_PILL_HEIGHT_PX))
            .px(px(ADDRESS_INLINE_PILL_PAD_X_PX))
            .rounded(px(4.5))
            .bg(badge_bg)
            .cursor_default()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(ADDRESS_INLINE_PILL_GAP_PX))
            .overflow_hidden()
            .on_mouse_down(gpui::MouseButton::Left, move |ev, win, cx| {
                down(ev, win, cx);
            })
            .child(
                VectorIcon::new(icon)
                    .size(ADDRESS_INLINE_PILL_ICON_PX)
                    .color(palette.accent_border),
            )
            .child(
                div()
                    .text_size(px(ADDRESS_INLINE_PILL_FONT_PX))
                    .line_height(px(14.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(palette.text_secondary)
                    .whitespace_nowrap()
                    .child(label.clone()),
            );
        if let Some(w_px) = explicit_width_px {
            pill = pill.w(px(w_px));
        }
        pill
    })
    .active(is_active)
}
