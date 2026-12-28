use super::super::*;

impl VetraWindow {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::window) fn render_tab_strip_widget(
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
            let on_close_hover = Self::chrome_tooltip_hover_listener(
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
                let on_audio_hover = Self::chrome_tooltip_hover_listener(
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
                    && super::tabs::is_alt_only_modifier(event.modifiers)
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
            let on_left_hover = Self::chrome_tooltip_hover_listener(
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
            let on_right_hover = Self::chrome_tooltip_hover_listener(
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
        let on_nt_hover = Self::chrome_tooltip_hover_listener(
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
}
