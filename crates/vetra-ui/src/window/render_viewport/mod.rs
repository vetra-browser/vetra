mod pages;

use super::*;

impl Render for VetraWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        if self.pending_close_window {
            self.pending_close_window = false;
            self.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
        }
        if self.pending_focus_address_bar {
            self.pending_focus_address_bar = false;
            self.focus_address_bar(window, cx);
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_window_fullscreen(window, cx);
        self.sync_permission_prompt_for_active_tab(window, cx);
        self.sync_js_dialog_for_active_tab(window, cx);
        if !self.address.focused && self.is_address_suggestions_open(cx) {
            self.close_address_suggestions(false, cx);
        }
        self.sync_engine_keyboard_focus_claim();
        self.sync_window_title(window);
        if self.window_hwnd.load(Ordering::Relaxed) == 0 {
            let hwnd = raw_window_hwnd_usize(window);
            if hwnd != 0 {
                self.window_hwnd.store(hwnd, Ordering::Relaxed);
            }
        }
        self.window_scale_bits
            .store(window.scale_factor().to_bits(), Ordering::Relaxed);

        let root_style = self.resolve_chrome_style(Some("root"), &[]);
        let mut root = apply_style(div(), &root_style)
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.stop_all_text_input_drags();
                    this.nav_press_state = None;
                    *this.nav_hold_task.borrow_mut() = None;
                    *this.tab_scroll_hold_task.borrow_mut() = None;
                    if let Some(drag) = this.window_controls_drag.take() {
                        if drag.initial_side != this.settings.window_controls_side {
                            this.persist_and_sync_settings(cx);
                            if let Some(bar) = this.customize_toolbar_bar_window {
                                let is_default = is_toolbar_layout_default(&this.settings);
                                let _ = bar.update(cx, |view, _win, cx| {
                                    view.set_is_default_order(is_default, cx);
                                });
                            }
                        }
                        cx.notify();
                    }
                    if let Some(drag) = this.chrome_bar_drag.take() {
                        if drag.dirty {
                            this.persist_and_sync_settings(cx);
                            if let Some(bar) = this.customize_toolbar_bar_window {
                                let is_default = is_toolbar_layout_default(&this.settings);
                                let _ = bar.update(cx, |view, _win, cx| {
                                    view.set_is_default_order(is_default, cx);
                                });
                            }
                        }
                        cx.notify();
                    }
                    this.finish_toolbar_drag(cx);
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.stop_all_text_input_drags();
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Middle,
                cx.listener(|this, _, _, _| {
                    this.middle_pressed_tab = None;
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, _| {
                    this.right_pressed_tab = None;
                    this.right_pressed_nav = None;
                    this.right_pressed_toolbar = false;
                }),
            );
        let visual_fullscreen = self.visual_fullscreen();
        if visual_fullscreen
            && self.active_web_tab_id().is_some()
            && self.engine.backend_name() != "stub"
        {
            root = root.bg(gpui::black());
        }

        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let scale_factor = window.scale_factor();
        let viewport_width_px = f32::from(window.viewport_size().width);
        self.opening_tabs.retain(|_, opened_at| {
            if reduce_motion {
                return false;
            }
            let started = *opened_at.get_or_insert(now);
            now.saturating_duration_since(started) < TAB_OPEN_ANIM_DURATION
        });
        self.closing_tabs
            .retain(|v| !v.ghost.is_finished(now, reduce_motion));
        self.tab_fade_ghosts
            .retain(|g| !g.is_finished(now, reduce_motion));
        self.tab_item_fade_in.retain(|_, &mut started| {
            !reduce_motion && now.saturating_duration_since(started) < TOOLBAR_CROSSFADE_DURATION
        });
        self.toolbar_fade_ghosts
            .retain(|g| !g.is_finished(now, reduce_motion));
        self.toolbar_item_fade_in.retain(|_, &mut started| {
            !reduce_motion && now.saturating_duration_since(started) < TOOLBAR_CROSSFADE_DURATION
        });
        self.tab_bar_slide
            .set_target(self.state.is_panel_visible("tab-bar"), now, reduce_motion);
        let (tab_bar_phase, tab_bar_settled) = self.tab_bar_slide.step(now, reduce_motion);
        let (chrome_reveal_phase, chrome_reveal_settled) =
            fullscreen_chrome_reveal_phase(self.chrome_reveal_started_at, now, reduce_motion);
        if chrome_reveal_settled {
            self.chrome_reveal_started_at = None;
        }
        let toolbar_dt = self
            .toolbar_slide_last_step
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0);
        let mut toolbar_slides_settled = true;
        for state in self.toolbar_slide_offsets.values_mut() {
            if !state.step(toolbar_dt, reduce_motion) {
                toolbar_slides_settled = false;
            }
        }
        self.toolbar_slide_last_step = if toolbar_slides_settled {
            None
        } else {
            Some(now)
        };
        let tab_slide_dt = self
            .tab_slide_last_step
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0);
        let mut tab_slides_settled = true;
        for state in self.tab_slide_offsets.values_mut() {
            if !state.step(tab_slide_dt, reduce_motion) {
                tab_slides_settled = false;
            }
        }
        if !self.tab_strip_extra_width.step(tab_slide_dt, reduce_motion) {
            tab_slides_settled = false;
        }
        self.tab_slide_last_step = if tab_slides_settled { None } else { Some(now) };
        if !self.opening_tabs.is_empty()
            || !self.closing_tabs.is_empty()
            || !self.tab_fade_ghosts.is_empty()
            || !self.tab_item_fade_in.is_empty()
            || !tab_bar_settled
            || !chrome_reveal_settled
            || !toolbar_slides_settled
            || !tab_slides_settled
            || !self.toolbar_fade_ghosts.is_empty()
            || !self.toolbar_item_fade_in.is_empty()
            || (self.customize_toolbar_active && !reduce_motion)
        {
            window.request_animation_frame();
        }

        if !visual_fullscreen {
            let chrome_style = self.resolve_chrome_style(Some("chrome"), &[]);
            let tab_bar_visible = !self.is_popup_window && self.state.is_panel_visible("tab-bar");

            // Respect user-chosen panel order (settings.tab_bar_above_url_bar) with CSS fallback.
            let tab_bar_rendered =
                !self.is_popup_window && self.tab_bar_slide.should_render_panel();
            let (default_tab_order, default_url_order) = if self.settings.tab_bar_above_url_bar {
                (1, 2)
            } else {
                (2, 1)
            };
            let tab_bar_order = default_tab_order;
            let url_bar_visible = self.state.is_panel_visible("url-bar");
            let url_bar_order = default_url_order;
            let frameless = !self.startup_system_window_frame;
            let tab_bar_is_top =
                tab_bar_rendered && (!url_bar_visible || tab_bar_order <= url_bar_order);
            let controls_on_tab_bar = frameless && tab_bar_is_top;
            let controls_on_url_bar = frameless && !tab_bar_is_top && url_bar_visible;
            let active_controls_side = if frameless {
                Some(self.settings.window_controls_side)
            } else {
                None
            };
            let tab_bar_controls_side = if controls_on_tab_bar {
                active_controls_side
            } else {
                None
            };
            let url_bar_controls_side = if controls_on_url_bar {
                active_controls_side
            } else {
                None
            };
            let tab_bar_controls_reserve =
                tab_bar_controls_side.map(|side| (side, WINDOW_CONTROLS_TOTAL_WIDTH_PX));
            let url_bar_controls_reserve = if let Some(side) = url_bar_controls_side {
                Some((side, WINDOW_CONTROLS_TOTAL_WIDTH_PX))
            } else if frameless && url_bar_visible && controls_on_tab_bar && !tab_bar_settled {
                let factor =
                    crate::motion::m3_emphasized_decelerate((1.0 - tab_bar_phase).clamp(0.0, 1.0));
                let reserve_px = WINDOW_CONTROLS_TOTAL_WIDTH_PX * factor;
                active_controls_side
                    .filter(|_| reserve_px > 0.5)
                    .map(|side| (side, reserve_px))
            } else {
                None
            };

            let tab_strip_in_tab_bar = self.settings.tab_bar_items.contains(&ToolbarItem::TabStrip);
            let tab_strip_in_url_bar = self.settings.url_bar_items.contains(&ToolbarItem::TabStrip);
            let tab_strip_controls_side = if tab_strip_in_tab_bar {
                tab_bar_controls_side
            } else if tab_strip_in_url_bar {
                url_bar_controls_side
            } else {
                None
            };
            let built_tab_strip = if (tab_bar_rendered && tab_strip_in_tab_bar)
                || (url_bar_visible && tab_strip_in_url_bar)
            {
                Some(self.render_tab_strip_widget(
                    viewport_width_px,
                    scale_factor,
                    now,
                    reduce_motion,
                    tab_strip_controls_side,
                    window,
                    cx,
                ))
            } else {
                None
            };
            let (tab_bar_strip, url_bar_strip) = if tab_strip_in_tab_bar {
                (built_tab_strip, None)
            } else {
                (None, built_tab_strip)
            };

            let mut chrome_panels: Vec<(i32, AnyElement)> = Vec::new();
            for key in self
                .global_panel_keys(ChromePanel::TabBar)
                .into_iter()
                .chain(self.global_panel_keys(ChromePanel::UrlBar))
            {
                self.toolbar_item_bounds
                    .entry(key)
                    .or_insert_with(|| Rc::new(RefCell::new(None)));
            }
            if tab_bar_rendered {
                let tab_bar_el = self.render_chrome_panel(
                    ChromePanel::TabBar,
                    tab_bar_strip,
                    tab_bar_controls_side,
                    tab_bar_controls_reserve,
                    tab_bar_settled,
                    scale_factor,
                    now,
                    reduce_motion,
                    window,
                    cx,
                );
                let panel_el: AnyElement = if tab_bar_settled {
                    tab_bar_el.into_any_element()
                } else {
                    let bar_h = self.measured_tab_bar_height.get();
                    div()
                        .w_full()
                        .h(px((bar_h * tab_bar_phase).max(0.0)))
                        .overflow_hidden()
                        .opacity(tab_bar_phase)
                        .child(
                            div()
                                .w_full()
                                .mt(px(-bar_h * (1.0 - tab_bar_phase)))
                                .child(tab_bar_el),
                        )
                        .into_any_element()
                };
                chrome_panels.push((tab_bar_order, panel_el));
            }
            if url_bar_visible {
                chrome_panels.push((
                    url_bar_order,
                    self.render_chrome_panel(
                        ChromePanel::UrlBar,
                        url_bar_strip,
                        url_bar_controls_side,
                        url_bar_controls_reserve,
                        tab_bar_settled,
                        scale_factor,
                        now,
                        reduce_motion,
                        window,
                        cx,
                    )
                    .into_any_element(),
                ));
            }
            chrome_panels.sort_by_key(|(order, _)| *order);

            let expanded_bottom_slot = self.expanded_chrome_bottom_y.clone();
            let chrome_bounds_probe = canvas(
                move |bounds, _window, _cx| {
                    if tab_bar_visible && tab_bar_settled && chrome_reveal_settled {
                        let bottom = f32::from(bounds.origin.y + bounds.size.height);
                        if bottom > 0.0 {
                            *expanded_bottom_slot.borrow_mut() = bottom;
                        }
                    }
                },
                |_bounds, (), _window, _cx| {},
            )
            .absolute()
            .inset_0();

            let chrome_controls_side = if frameless {
                Some(self.settings.window_controls_side)
            } else {
                None
            };
            let chrome_controls_h = if controls_on_tab_bar {
                if tab_bar_settled {
                    self.measured_tab_bar_height.get()
                } else {
                    self.measured_url_bar_height.get()
                        + (self.measured_tab_bar_height.get() - self.measured_url_bar_height.get())
                            * tab_bar_phase
                }
            } else {
                self.measured_url_bar_height.get()
            }
            .max(24.0);
            let mut chrome = apply_style(div(), &chrome_style)
                .relative()
                .when(
                    !self.customize_toolbar_active && frameless && !visual_fullscreen,
                    |el| {
                        el.on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                if let Some(side) = chrome_controls_side {
                                    let vp_w = f32::from(window.viewport_size().width);
                                    if window_controls_rect_contains_point(
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        vp_w,
                                        chrome_controls_h,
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
                        )
                    },
                )
                .child(chrome_bounds_probe);
            for (_, panel) in chrome_panels {
                chrome = chrome.child(panel);
            }
            if url_bar_visible {
                self.sync_customize_toolbar_bar_window(window, cx);
            } else if self.customize_toolbar_bar_window.is_some()
                || self.customize_toolbar_bar_opening
            {
                self.close_customize_toolbar_bar(cx);
            }
            if frameless {
                let tab_h = self.measured_tab_bar_height.get();
                let url_h = self.measured_url_bar_height.get();
                let controls_h = if controls_on_tab_bar {
                    if tab_bar_settled {
                        tab_h
                    } else {
                        url_h + (tab_h - url_h) * tab_bar_phase
                    }
                } else {
                    url_h
                };
                let side = self.settings.window_controls_side;
                let sf = window.scale_factor();
                update_window_controls_hit_rect(
                    !visual_fullscreen && !self.customize_toolbar_active,
                    controls_h.max(24.0) * sf,
                    WINDOW_CONTROL_BTN_WIDTH_PX * sf,
                    side == WindowControlsSide::Left,
                );
                let controls_pulse = if self.customize_toolbar_active {
                    let elapsed = self
                        .customize_toolbar_started_at
                        .map(|start| now.saturating_duration_since(start).as_secs_f32())
                        .unwrap_or(0.0);
                    toolbar_customize_pulse(elapsed, reduce_motion)
                } else {
                    0.5
                };
                let tab_bar_style = self.resolve_chrome_style(Some("tab-bar"), &[]);
                let url_bar_style = self.resolve_chrome_style(Some("url-bar"), &[]);
                let (tab_pt, tab_pb) = resolve_tab_bar_vertical_padding(
                    tab_bar_style.padding,
                    url_bar_style.padding,
                    self.settings.tab_bar_above_url_bar,
                );
                let url_pt = url_bar_style.padding.map(|p| p.top.max(0.0)).unwrap_or(0.0);
                let url_pb = url_bar_style
                    .padding
                    .map(|p| p.bottom.max(0.0))
                    .unwrap_or(0.0);
                let (controls_pt, controls_pb) = if controls_on_tab_bar {
                    if tab_bar_settled {
                        (tab_pt, tab_pb)
                    } else {
                        (
                            url_pt + (tab_pt - url_pt) * tab_bar_phase,
                            url_pb + (tab_pb - url_pb) * tab_bar_phase,
                        )
                    }
                } else {
                    (url_pt, url_pb)
                };
                let mut controls_anchor = div().absolute().top_0();
                controls_anchor = match side {
                    WindowControlsSide::Right => controls_anchor.right_0(),
                    WindowControlsSide::Left => controls_anchor.left_0(),
                };
                chrome = chrome.child(controls_anchor.child(self.render_window_controls(
                    controls_h,
                    controls_pt,
                    controls_pb,
                    side,
                    self.customize_toolbar_active,
                    controls_pulse,
                    window,
                    cx,
                )));
            } else {
                update_window_controls_hit_rect(false, 0.0, 0.0, false);
            }
            if !self.toolbar_fade_ghosts.is_empty() {
                let ghost_color = self.ui_palette().text_strong;
                let menu_icon_cfg = MenuButtonIconConfig::from_settings(&self.settings);
                for ghost in &self.toolbar_fade_ghosts {
                    let opacity = ghost.opacity(now, reduce_motion);
                    if opacity <= 0.005 {
                        continue;
                    }
                    chrome = chrome.child(
                        div()
                            .absolute()
                            .left(px(ghost.x))
                            .top(px(ghost.y))
                            .w(px(ghost.w))
                            .h(px(ghost.h))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(opacity)
                            .text_color(ghost_color)
                            .child(if ghost.payload == ToolbarItem::Menu {
                                render_static_menu_button_content(menu_icon_cfg, 14.0)
                                    .into_any_element()
                            } else {
                                VectorIcon::new(toolbar_item_icon(ghost.payload))
                                    .size(14.0)
                                    .into_any_element()
                            }),
                    );
                }
            }
            if self.tab_drag.is_some_and(|d| d.dragging) || self.detached_tab_drag.is_some() {
                chrome = chrome.child(
                    div()
                        .id("chrome-tab-drag-shield")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor_grabbing(),
                );
            }
            if chrome_reveal_settled {
                root = root.child(chrome);
            } else {
                let est_chrome_h = if tab_bar_visible {
                    *self.expanded_chrome_bottom_y.borrow()
                } else {
                    (*self.expanded_chrome_bottom_y.borrow() - self.measured_tab_bar_height.get())
                        .max(36.0)
                };
                let slide_offset = (est_chrome_h * (1.0 - chrome_reveal_phase)).max(0.0);
                root = root.child(
                    div().w_full().flex_shrink_0().overflow_hidden().child(
                        chrome
                            .mt(px(-slide_offset))
                            .mb(px(slide_offset))
                            .opacity(chrome_reveal_phase),
                    ),
                );
            }
            if !self.tab_scroll_buttons.borrow().is_settled() {
                window.request_animation_frame();
            }
        }

        if self.is_any_text_input_dragging() {
            let weak_move = cx.entity().downgrade();
            let weak_up = cx.entity().downgrade();
            root = root.child(div().absolute().left_0().top_0().size(px(0.0)).child(
                crate::text_input::text_drag_capture_canvas(
                    move |event, _window, cx| {
                        let ex = f32::from(event.position.x);
                        let ey = f32::from(event.position.y);
                        if event.pressed_button.is_none()
                            && ex == crate::widgets::OFF_WINDOW_CURSOR_COORD
                            && ey == crate::widgets::OFF_WINDOW_CURSOR_COORD
                        {
                            return;
                        }
                        let _ = weak_move.update(cx, |this, cx| {
                            if event.pressed_button == Some(gpui::MouseButton::Left) {
                                if this.update_text_input_drag(ex, Instant::now()) {
                                    cx.notify();
                                }
                            } else {
                                this.stop_all_text_input_drags();
                            }
                        });
                    },
                    move |_event, _window, cx| {
                        let _ = weak_up.update(cx, |this, _cx| {
                            this.stop_all_text_input_drags();
                        });
                    },
                ),
            ));
        }

        root.child(self.render_viewport_slot(cx))
    }
}
