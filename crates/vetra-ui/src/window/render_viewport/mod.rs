mod history_page;
mod pages;
mod settings_page;

use super::*;

#[derive(Clone, Copy)]
struct ChromeFrameMetrics {
    viewport_width_px: f32,
    scale_factor: f32,
    now: Instant,
    reduce_motion: bool,
}

#[derive(Clone, Copy)]
struct ChromeFrameAnimState {
    tab_bar_phase: f32,
    tab_bar_settled: bool,
    chrome_reveal_phase: f32,
    chrome_reveal_settled: bool,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "computed chrome panel visibility and window-frame layout flags"
)]
struct ChromePanelLayout {
    tab_bar_visible: bool,
    tab_bar_rendered: bool,
    url_bar_visible: bool,
    tab_bar_order: i32,
    url_bar_order: i32,
    frameless: bool,
    controls_on_tab_bar: bool,
    tab_bar_controls_side: Option<WindowControlsSide>,
    url_bar_controls_side: Option<WindowControlsSide>,
    tab_bar_controls_reserve: Option<(WindowControlsSide, f32)>,
    url_bar_controls_reserve: Option<(WindowControlsSide, f32)>,
}

impl VetraWindow {
    fn sync_pre_render_window_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        sync_window_hover_state(window, cx);
        if self.pending_close_window {
            self.pending_close_window = false;
            self.close_confirm.confirmed_single_window_close = true;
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
    }

    fn handle_root_left_mouse_up(&mut self, cx: &mut Context<Self>) {
        self.stop_all_text_input_drags();
        self.nav_history.press_state = None;
        *self.nav_history.hold_task.borrow_mut() = None;
        *self.tab_strip.scroll_hold_task.borrow_mut() = None;
        if let Some(drag) = self.toolbar.window_controls_drag.take() {
            if drag.initial_side != self.settings.window_controls_side {
                self.persist_and_sync_settings(cx);
                if let Some(bar) = self.toolbar.bar_window {
                    let is_default = is_toolbar_layout_default(&self.settings);
                    let _ = bar.update(cx, |view, _win, cx| {
                        view.set_is_default_order(is_default, cx);
                    });
                }
            }
            cx.notify();
        }
        if let Some(drag) = self.toolbar.chrome_bar_drag.take() {
            if drag.dirty {
                self.persist_and_sync_settings(cx);
                if let Some(bar) = self.toolbar.bar_window {
                    let is_default = is_toolbar_layout_default(&self.settings);
                    let _ = bar.update(cx, |view, _win, cx| {
                        view.set_is_default_order(is_default, cx);
                    });
                }
            }
            cx.notify();
        }
        self.finish_toolbar_drag(cx);
    }

    fn build_root_container(&self, visual_fullscreen: bool, cx: &mut Context<Self>) -> gpui::Div {
        let root_style = self.resolve_chrome_style(Some("root"), &[]);
        let mut root = apply_style(div(), &root_style)
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.handle_root_left_mouse_up(cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| this.stop_all_text_input_drags()),
            )
            .on_mouse_up(
                gpui::MouseButton::Middle,
                cx.listener(|this, _, _, _| this.tab_context_menu.middle_pressed_tab = None),
            )
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, _| {
                    this.tab_context_menu.right_pressed_tab = None;
                    this.nav_history.right_pressed_nav = None;
                    this.toolbar.right_pressed_toolbar = false;
                }),
            );
        if visual_fullscreen
            && self.active_web_tab_id().is_some()
            && self.engine.backend_name() != "stub"
        {
            root = root.bg(gpui::black());
        }
        root
    }

    fn step_chrome_frame_animations(
        &mut self,
        now: Instant,
        reduce_motion: bool,
        window: &mut Window,
    ) -> ChromeFrameAnimState {
        self.tab_strip.opening_tabs.retain(|_, opened_at| {
            if reduce_motion {
                return false;
            }
            let started = *opened_at.get_or_insert(now);
            now.saturating_duration_since(started) < TAB_OPEN_ANIM_DURATION
        });
        self.tab_strip
            .closing_tabs
            .retain(|v| !v.ghost.is_finished(now, reduce_motion));
        self.tab_strip
            .fade_ghosts
            .retain(|g| !g.is_finished(now, reduce_motion));
        self.tab_strip.item_fade_in.retain(|_, &mut started| {
            !reduce_motion && now.saturating_duration_since(started) < TOOLBAR_CROSSFADE_DURATION
        });
        self.toolbar
            .fade_ghosts
            .retain(|g| !g.is_finished(now, reduce_motion));
        self.toolbar.item_fade_in.retain(|_, &mut started| {
            !reduce_motion && now.saturating_duration_since(started) < TOOLBAR_CROSSFADE_DURATION
        });
        self.tab_strip
            .slide
            .set_target(self.state.is_panel_visible("tab-bar"), now, reduce_motion);
        let (tab_bar_phase, tab_bar_settled) = self.tab_strip.slide.step(now, reduce_motion);
        let (chrome_reveal_phase, chrome_reveal_settled) = fullscreen_chrome_reveal_phase(
            self.fullscreen_ui.chrome_reveal_started_at,
            now,
            reduce_motion,
        );
        if chrome_reveal_settled {
            self.fullscreen_ui.chrome_reveal_started_at = None;
        }
        let toolbar_dt = self.toolbar.slide_last_step.map_or(1.0 / 60.0, |prev| {
            now.saturating_duration_since(prev).as_secs_f32()
        });
        let mut toolbar_slides_settled = true;
        for state in self.toolbar.slide_offsets.values_mut() {
            if !state.step(toolbar_dt, reduce_motion) {
                toolbar_slides_settled = false;
            }
        }
        self.toolbar.slide_last_step = (!toolbar_slides_settled).then_some(now);
        let tab_slide_dt = self.tab_strip.slide_last_step.map_or(1.0 / 60.0, |prev| {
            now.saturating_duration_since(prev).as_secs_f32()
        });
        let mut tab_slides_settled = true;
        for state in self.tab_strip.slide_offsets.values_mut() {
            if !state.step(tab_slide_dt, reduce_motion) {
                tab_slides_settled = false;
            }
        }
        if !self.tab_strip.extra_width.step(tab_slide_dt, reduce_motion) {
            tab_slides_settled = false;
        }
        self.tab_strip.slide_last_step = (!tab_slides_settled).then_some(now);
        if !self.tab_strip.opening_tabs.is_empty()
            || !self.tab_strip.closing_tabs.is_empty()
            || !self.tab_strip.fade_ghosts.is_empty()
            || !self.tab_strip.item_fade_in.is_empty()
            || !tab_bar_settled
            || !chrome_reveal_settled
            || !toolbar_slides_settled
            || !tab_slides_settled
            || !self.toolbar.fade_ghosts.is_empty()
            || !self.toolbar.item_fade_in.is_empty()
            || (self.toolbar.customize_active && !reduce_motion)
        {
            window.request_animation_frame();
        }
        ChromeFrameAnimState {
            tab_bar_phase,
            tab_bar_settled,
            chrome_reveal_phase,
            chrome_reveal_settled,
        }
    }

    fn compute_chrome_panel_layout(&self, anim: ChromeFrameAnimState) -> ChromePanelLayout {
        let tab_bar_visible = !self.is_popup_window && self.state.is_panel_visible("tab-bar");
        let tab_bar_rendered = !self.is_popup_window && self.tab_strip.slide.should_render_panel();
        let (tab_bar_order, url_bar_order) = if self.settings.tab_bar_above_url_bar {
            (1, 2)
        } else {
            (2, 1)
        };
        let url_bar_visible = self.state.is_panel_visible("url-bar");
        let frameless = !self.startup_system_window_frame;
        let tab_bar_is_top =
            tab_bar_rendered && (!url_bar_visible || tab_bar_order <= url_bar_order);
        let controls_on_tab_bar = frameless && tab_bar_is_top;
        let controls_on_url_bar = frameless && !tab_bar_is_top && url_bar_visible;
        let active_controls_side = frameless.then_some(self.settings.window_controls_side);
        let tab_bar_controls_side = controls_on_tab_bar
            .then_some(active_controls_side)
            .flatten();
        let url_bar_controls_side = controls_on_url_bar
            .then_some(active_controls_side)
            .flatten();
        let tab_bar_controls_reserve =
            tab_bar_controls_side.map(|side| (side, WINDOW_CONTROLS_TOTAL_WIDTH_PX));
        let url_bar_controls_reserve = if let Some(side) = url_bar_controls_side {
            Some((side, WINDOW_CONTROLS_TOTAL_WIDTH_PX))
        } else if frameless && url_bar_visible && controls_on_tab_bar && !anim.tab_bar_settled {
            let factor =
                crate::motion::m3_emphasized_decelerate((1.0 - anim.tab_bar_phase).clamp(0.0, 1.0));
            let reserve_px = WINDOW_CONTROLS_TOTAL_WIDTH_PX * factor;
            active_controls_side
                .filter(|_| reserve_px > 0.5)
                .map(|side| (side, reserve_px))
        } else {
            None
        };
        ChromePanelLayout {
            tab_bar_visible,
            tab_bar_rendered,
            url_bar_visible,
            tab_bar_order,
            url_bar_order,
            frameless,
            controls_on_tab_bar,
            tab_bar_controls_side,
            url_bar_controls_side,
            tab_bar_controls_reserve,
            url_bar_controls_reserve,
        }
    }

    fn wrap_tab_bar_slide_panel(
        &self,
        tab_bar_el: gpui::Stateful<gpui::Div>,
        anim: ChromeFrameAnimState,
    ) -> AnyElement {
        if anim.tab_bar_settled {
            return tab_bar_el.into_any_element();
        }
        let bar_h = self.chrome_metrics.measured_tab_bar_height.get();
        div()
            .w_full()
            .h(px((bar_h * anim.tab_bar_phase).max(0.0)))
            .overflow_hidden()
            .opacity(anim.tab_bar_phase)
            .child(
                div()
                    .w_full()
                    .mt(px(-bar_h * (1.0 - anim.tab_bar_phase)))
                    .child(tab_bar_el),
            )
            .into_any_element()
    }

    fn build_chrome_panels(
        &mut self,
        layout: &ChromePanelLayout,
        anim: ChromeFrameAnimState,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(i32, AnyElement)> {
        let tab_strip_in_tab_bar = self.settings.tab_bar_items.contains(&ToolbarItem::TabStrip);
        let tab_strip_in_url_bar = self.settings.url_bar_items.contains(&ToolbarItem::TabStrip);
        let tab_strip_controls_side = if tab_strip_in_tab_bar {
            layout.tab_bar_controls_side
        } else if tab_strip_in_url_bar {
            layout.url_bar_controls_side
        } else {
            None
        };
        let built_tab_strip = ((layout.tab_bar_rendered && tab_strip_in_tab_bar)
            || (layout.url_bar_visible && tab_strip_in_url_bar))
            .then(|| {
                self.render_tab_strip_widget(
                    metrics.viewport_width_px,
                    metrics.scale_factor,
                    metrics.now,
                    metrics.reduce_motion,
                    tab_strip_controls_side,
                    window,
                    cx,
                )
            });
        let (tab_bar_strip, url_bar_strip) = if tab_strip_in_tab_bar {
            (built_tab_strip, None)
        } else {
            (None, built_tab_strip)
        };

        for key in self
            .global_panel_keys(ChromePanel::TabBar)
            .into_iter()
            .chain(self.global_panel_keys(ChromePanel::UrlBar))
        {
            self.toolbar
                .item_bounds
                .entry(key)
                .or_insert_with(|| Rc::new(RefCell::new(None)));
        }

        let mut chrome_panels: Vec<(i32, AnyElement)> = Vec::new();
        if layout.tab_bar_rendered {
            let tab_bar_el = self.render_chrome_panel(
                ChromePanel::TabBar,
                tab_bar_strip,
                layout.tab_bar_controls_side,
                layout.tab_bar_controls_reserve,
                anim.tab_bar_settled,
                metrics.scale_factor,
                metrics.now,
                metrics.reduce_motion,
                window,
                cx,
            );
            let panel_el = self.wrap_tab_bar_slide_panel(tab_bar_el, anim);
            chrome_panels.push((layout.tab_bar_order, panel_el));
        }
        if layout.url_bar_visible {
            chrome_panels.push((
                layout.url_bar_order,
                self.render_chrome_panel(
                    ChromePanel::UrlBar,
                    url_bar_strip,
                    layout.url_bar_controls_side,
                    layout.url_bar_controls_reserve,
                    anim.tab_bar_settled,
                    metrics.scale_factor,
                    metrics.now,
                    metrics.reduce_motion,
                    window,
                    cx,
                )
                .into_any_element(),
            ));
        }
        chrome_panels.sort_by_key(|(order, _)| *order);
        chrome_panels
    }

    fn resolve_controls_height_px(
        &self,
        controls_on_tab_bar: bool,
        anim: ChromeFrameAnimState,
    ) -> f32 {
        let tab_h = self.chrome_metrics.measured_tab_bar_height.get();
        let url_h = self.chrome_metrics.measured_url_bar_height.get();
        if controls_on_tab_bar {
            if anim.tab_bar_settled {
                tab_h
            } else {
                url_h + (tab_h - url_h) * anim.tab_bar_phase
            }
        } else {
            url_h
        }
    }

    fn render_frameless_window_controls_layer(
        &self,
        layout: &ChromePanelLayout,
        anim: ChromeFrameAnimState,
        metrics: ChromeFrameMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !layout.frameless {
            update_window_controls_hit_rect(false, 0.0, 0.0, false);
            return None;
        }
        let controls_h = self.resolve_controls_height_px(layout.controls_on_tab_bar, anim);
        let side = self.settings.window_controls_side;
        let sf = window.scale_factor();
        update_window_controls_hit_rect(
            !self.toolbar.customize_active,
            controls_h.max(24.0) * sf,
            WINDOW_CONTROL_BTN_WIDTH_PX * sf,
            side == WindowControlsSide::Left,
        );
        let controls_pulse = if self.toolbar.customize_active {
            let elapsed = self.toolbar.customize_started_at.map_or(0.0, |start| {
                metrics.now.saturating_duration_since(start).as_secs_f32()
            });
            toolbar_customize_pulse(elapsed, metrics.reduce_motion)
        } else {
            0.5
        };
        let tab_bar_style = self.resolve_chrome_style(Some("tab-bar"), &[]);
        let url_bar_style = self.resolve_chrome_style(Some("url-bar"), &[]);
        let (tab_pad_top, tab_pad_bottom) = resolve_tab_bar_vertical_padding(
            tab_bar_style.padding,
            url_bar_style.padding,
            self.settings.tab_bar_above_url_bar,
        );
        let url_pad_top = url_bar_style.padding.map_or(0.0, |p| p.top.max(0.0));
        let url_pad_bottom = url_bar_style.padding.map_or(0.0, |p| p.bottom.max(0.0));
        let (controls_pad_top, controls_pad_bottom) = if layout.controls_on_tab_bar {
            if anim.tab_bar_settled {
                (tab_pad_top, tab_pad_bottom)
            } else {
                (
                    url_pad_top + (tab_pad_top - url_pad_top) * anim.tab_bar_phase,
                    url_pad_bottom + (tab_pad_bottom - url_pad_bottom) * anim.tab_bar_phase,
                )
            }
        } else {
            (url_pad_top, url_pad_bottom)
        };
        let mut controls_anchor = div().absolute().top_0();
        controls_anchor = match side {
            WindowControlsSide::Right => controls_anchor.right_0(),
            WindowControlsSide::Left => controls_anchor.left_0(),
        };
        Some(
            controls_anchor
                .child(self.render_window_controls(
                    controls_h,
                    controls_pad_top,
                    controls_pad_bottom,
                    side,
                    self.toolbar.customize_active,
                    controls_pulse,
                    window,
                    cx,
                ))
                .into_any_element(),
        )
    }

    fn render_toolbar_fade_ghosts(&self, now: Instant, reduce_motion: bool) -> Vec<AnyElement> {
        if self.toolbar.fade_ghosts.is_empty() {
            return Vec::new();
        }
        let ghost_color = self.ui_palette().text_strong;
        let menu_icon_cfg = MenuButtonIconConfig::from_settings(&self.settings);
        self.toolbar
            .fade_ghosts
            .iter()
            .filter_map(|ghost| {
                let opacity = ghost.opacity(now, reduce_motion);
                if opacity <= 0.005 {
                    return None;
                }
                let content = if ghost.payload == ToolbarItem::Menu {
                    render_static_menu_button_content(menu_icon_cfg, 14.0).into_any_element()
                } else {
                    VectorIcon::new(toolbar_item_icon(ghost.payload))
                        .size(14.0)
                        .into_any_element()
                };
                Some(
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
                        .child(content)
                        .into_any_element(),
                )
            })
            .collect()
    }

    fn wrap_chrome_reveal_transition(
        &self,
        chrome: gpui::Div,
        tab_bar_visible: bool,
        anim: ChromeFrameAnimState,
    ) -> AnyElement {
        if anim.chrome_reveal_settled {
            return chrome.into_any_element();
        }
        let est_chrome_h = if tab_bar_visible {
            *self.chrome_metrics.expanded_chrome_bottom_y.borrow()
        } else {
            (*self.chrome_metrics.expanded_chrome_bottom_y.borrow()
                - self.chrome_metrics.measured_tab_bar_height.get())
            .max(36.0)
        };
        let slide_offset = (est_chrome_h * (1.0 - anim.chrome_reveal_phase)).max(0.0);
        div()
            .w_full()
            .flex_shrink_0()
            .overflow_hidden()
            .child(
                chrome
                    .mt(px(-slide_offset))
                    .mb(px(slide_offset))
                    .opacity(anim.chrome_reveal_phase),
            )
            .into_any_element()
    }

    fn attach_frameless_chrome_drag(
        chrome: gpui::Div,
        chrome_controls_side: Option<WindowControlsSide>,
        chrome_controls_h: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        chrome.on_mouse_down(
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
                    request_system_window_move(this.window_hwnd.load(Ordering::Relaxed), window);
                }
                cx.stop_propagation();
            }),
        )
    }

    fn render_chrome_area(
        &mut self,
        anim: ChromeFrameAnimState,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chrome_style = self.resolve_chrome_style(Some("chrome"), &[]);
        let layout = self.compute_chrome_panel_layout(anim);
        let chrome_panels = self.build_chrome_panels(&layout, anim, metrics, window, cx);

        let expanded_bottom_slot = self.chrome_metrics.expanded_chrome_bottom_y.clone();
        let tab_bar_visible = layout.tab_bar_visible;
        let chrome_bounds_probe = canvas(
            move |bounds, _window, _cx| {
                if tab_bar_visible && anim.tab_bar_settled && anim.chrome_reveal_settled {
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

        let chrome_controls_side = layout
            .frameless
            .then_some(self.settings.window_controls_side);
        let chrome_controls_h = self
            .resolve_controls_height_px(layout.controls_on_tab_bar, anim)
            .max(24.0);
        let mut chrome = apply_style(div(), &chrome_style).relative();
        if !self.toolbar.customize_active && layout.frameless {
            chrome = Self::attach_frameless_chrome_drag(
                chrome,
                chrome_controls_side,
                chrome_controls_h,
                cx,
            );
        }
        chrome = chrome.child(chrome_bounds_probe);
        for (_, panel) in chrome_panels {
            chrome = chrome.child(panel);
        }
        if layout.url_bar_visible {
            self.sync_customize_toolbar_bar_window(window, cx);
        } else if self.toolbar.bar_window.is_some() || self.toolbar.bar_opening {
            self.close_customize_toolbar_bar(cx);
        }
        if let Some(controls) =
            self.render_frameless_window_controls_layer(&layout, anim, metrics, window, cx)
        {
            chrome = chrome.child(controls);
        }
        chrome =
            chrome.children(self.render_toolbar_fade_ghosts(metrics.now, metrics.reduce_motion));
        if self.tab_strip.drag.is_some_and(|d| d.dragging) || self.tab_strip.detached_drag.is_some()
        {
            chrome = chrome.child(
                div()
                    .id("chrome-tab-drag-shield")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .cursor_grabbing(),
            );
        }
        if !self.tab_strip.scroll_buttons.borrow().is_settled() {
            window.request_animation_frame();
        }
        self.wrap_chrome_reveal_transition(chrome, layout.tab_bar_visible, anim)
    }

    fn render_text_drag_capture_overlay(cx: &mut Context<Self>) -> AnyElement {
        let weak_move = cx.entity().downgrade();
        let weak_up = cx.entity().downgrade();
        div()
            .absolute()
            .left_0()
            .top_0()
            .size(px(0.0))
            .child(crate::text_input::text_drag_capture_canvas(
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
            ))
            .into_any_element()
    }
}

impl Render for VetraWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_pre_render_window_state(window, cx);
        let visual_fullscreen = self.visual_fullscreen();
        let mut root = self.build_root_container(visual_fullscreen, cx);
        let metrics = ChromeFrameMetrics {
            viewport_width_px: f32::from(window.viewport_size().width),
            scale_factor: window.scale_factor(),
            now: Instant::now(),
            reduce_motion: cx.reduce_motion(),
        };
        let anim = self.step_chrome_frame_animations(metrics.now, metrics.reduce_motion, window);
        if !visual_fullscreen {
            root = root.child(self.render_chrome_area(anim, metrics, window, cx));
        }
        if self.is_any_text_input_dragging() {
            root = root.child(Self::render_text_drag_capture_overlay(cx));
        }
        root.child(self.render_viewport_slot(cx))
    }
}
