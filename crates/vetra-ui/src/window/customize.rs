use super::*;

#[derive(Clone, Copy)]
struct CustomizeParentViewport {
    hwnd_raw: usize,
    bounds: Bounds<Pixels>,
    viewport: gpui::Size<Pixels>,
    scale: f32,
    client_origin_px: (i32, i32),
    chrome_bottom: f32,
    real_bottom_top: Option<f32>,
    real_left_right: Option<f32>,
    real_right_left: Option<f32>,
    is_fullscreen: bool,
}

#[derive(Clone, Copy)]
pub(super) struct CustomizeViewportScrimInput {
    pub(super) owner_hwnd_raw: usize,
    pub(super) window_bounds: Bounds<Pixels>,
    pub(super) viewport_size: gpui::Size<Pixels>,
    pub(super) scale: f32,
    pub(super) viewport_bounds: Bounds<Pixels>,
    pub(super) startup_system_window_frame: bool,
    pub(super) is_fullscreen: bool,
}

pub(super) struct CustomizeScrimPrepaintSync {
    pub(super) owner_hwnd_raw: usize,
    pub(super) bar_hwnd_raw: usize,
    pub(super) scrim_hwnd_raw: usize,
    pub(super) scrim_factor: u8,
    pub(super) startup_system_window_frame: bool,
    pub(super) is_fullscreen: bool,
    pub(super) background_test: bool,
    pub(super) scrim_last_rect: Rc<Cell<Option<ModalScrimGeometry>>>,
    pub(super) overlay_sync_scheduled: Rc<Cell<bool>>,
}

struct AttachedCustomizeBarPlacement {
    scrim_hwnd: usize,
    scrim_geom: ModalScrimGeometry,
    scrim_factor: u8,
    target_px: (i32, i32),
    bar_size: (f32, f32),
}

#[derive(Clone, Copy)]
struct SpawnedCustomizeBarAttachInput {
    open_gen: u64,
    handle: WindowHandle<CustomizeToolbarBarView>,
    popup_hwnd: usize,
    parent_hwnd_raw: usize,
    parent_bounds: Bounds<Pixels>,
    parent_viewport: gpui::Size<Pixels>,
    scale: f32,
    is_fullscreen: bool,
    fallback_target_px: (i32, i32),
    fallback_bar_size: (f32, f32),
    fallback_scrim_geom: ModalScrimGeometry,
}

struct CustomizeBarSpawnSpec {
    parent_hwnd_raw: usize,
    parent_bounds: Bounds<Pixels>,
    parent_viewport: gpui::Size<Pixels>,
    parent_scale: f32,
    is_fullscreen: bool,
    popup_bounds: Bounds<Pixels>,
    target_px: (i32, i32),
    bar_size: (f32, f32),
    scrim_geom: ModalScrimGeometry,
    needs_scroll: bool,
    available_items: Vec<ToolbarItem>,
    menu_icon: MenuButtonIconConfig,
}

struct SpawnedCustomizeBarActivation {
    handle: WindowHandle<CustomizeToolbarBarView>,
    popup_hwnd: usize,
    parent_hwnd_raw: usize,
    scale_factor: f32,
    target_px: (i32, i32),
    bar_size: (f32, f32),
    scrim_hwnd: usize,
    scrim_geom: ModalScrimGeometry,
    scrim_factor: u8,
    animations_enabled: bool,
    bg_test: bool,
}

struct CustomizeBarViewInit {
    palette: UiPalette,
    language: Language,
    is_default_order: bool,
    needs_scroll: bool,
    available_items: Vec<ToolbarItem>,
    menu_icon: MenuButtonIconConfig,
    callbacks: CustomizeToolbarBarCallbacks,
}

impl VetraWindow {
    fn take_closing_customize_bar_parts(
        &mut self,
    ) -> (Option<WindowHandle<CustomizeToolbarBarView>>, usize) {
        let win = self.toolbar.closing_bar_window.take();
        self.toolbar.closing_bar_hwnd = 0;
        self.toolbar.closing_scrim_motion = None;
        self.toolbar.closing_scrim_last_synced_factor = None;
        self.toolbar.closing_scrim_last_rect.set(None);
        let scrim = self
            .toolbar
            .closing_scrim_cell
            .take()
            .map_or(0, |c| c.replace(0));
        (win, scrim)
    }

    pub(super) fn current_customize_scrim_factor(&self) -> u8 {
        self.toolbar.scrim_motion.as_ref().map_or(255, |m| {
            vetra_core::num::f32_to_u8((m.opacity() * 255.0).round().clamp(0.0, 255.0))
        })
    }

    fn current_closing_customize_scrim_factor(&self) -> u8 {
        self.toolbar.closing_scrim_motion.as_ref().map_or(0, |m| {
            vetra_core::num::f32_to_u8((m.opacity() * 255.0).round().clamp(0.0, 255.0))
        })
    }

    pub(super) fn prepare_and_step_customize_scrim(
        &mut self,
        visual_fullscreen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if visual_fullscreen || self.close_confirm.window.is_some() || self.close_confirm.opening {
            return;
        }
        let bg_test = is_background_test_mode();
        if self.toolbar.customize_active {
            if self.toolbar.closing_bar_window.is_some()
                || self.toolbar.closing_scrim_cell.is_some()
            {
                self.finish_closing_customize_bar_immediately(cx);
            }
            if self.toolbar.scrim_hwnd == 0 {
                let owner_hwnd = {
                    let stored = self.window_hwnd.load(Ordering::Relaxed);
                    if stored != 0 {
                        stored
                    } else {
                        raw_window_hwnd_usize(window)
                    }
                };
                self.toolbar.scrim_hwnd =
                    ensure_dimming_scrim_hwnd(0, owner_hwnd, DimmingScrimInput::Block);
                self.toolbar.scrim_last_rect.set(None);
                self.toolbar.scrim_last_synced_factor = None;
                let animations_enabled = self.settings.animations && !bg_test;
                let mut motion = crate::motion::PopupMotionState::new(animations_enabled);
                motion.begin_enter(Instant::now());
                self.toolbar.scrim_motion = Some(motion);
                if animations_enabled {
                    self.bump_animation_pacing();
                }
            }
            self.step_active_customize_scrim_motion(bg_test, window, cx);
        } else {
            self.step_closing_customize_scrim_motion(bg_test, window, cx);
        }
    }

    fn step_active_customize_scrim_motion(
        &mut self,
        bg_test: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(motion) = self.toolbar.scrim_motion.as_mut() else {
            return;
        };
        let frame = motion.step(Instant::now());
        let factor = vetra_core::num::f32_to_u8((frame.phase * 255.0).round().clamp(0.0, 255.0));
        if self.toolbar.scrim_hwnd != 0
            && !bg_test
            && self.toolbar.scrim_last_synced_factor != Some(factor)
        {
            self.toolbar.scrim_last_synced_factor = Some(factor);
            if self.toolbar.scrim_last_rect.get().is_some() {
                let scrim = self.toolbar.scrim_hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        let _ = set_dimming_scrim_opacity_factor(scrim, factor, false);
                    })
                    .detach();
            }
        }
        if frame.animating {
            window.request_animation_frame();
        }
    }

    fn step_closing_customize_scrim_motion(
        &mut self,
        bg_test: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(motion) = self.toolbar.closing_scrim_motion.as_mut() else {
            return;
        };
        let frame = motion.step(Instant::now());
        let closing_scrim = self
            .toolbar
            .closing_scrim_cell
            .as_deref()
            .map_or(0, Cell::get);
        if frame.should_close || closing_scrim == 0 {
            let finished_scrim = self
                .toolbar
                .closing_scrim_cell
                .take()
                .map_or(0, |c| c.replace(0));
            self.toolbar.closing_scrim_motion = None;
            self.toolbar.closing_scrim_last_synced_factor = None;
            self.toolbar.closing_scrim_last_rect.set(None);
            if finished_scrim != 0 {
                cx.foreground_executor()
                    .spawn(async move {
                        destroy_dimming_scrim_hwnd(finished_scrim);
                    })
                    .detach();
            }
            return;
        }
        let factor = vetra_core::num::f32_to_u8((frame.phase * 255.0).round().clamp(0.0, 255.0));
        if !bg_test && self.toolbar.closing_scrim_last_synced_factor != Some(factor) {
            self.toolbar.closing_scrim_last_synced_factor = Some(factor);
            cx.foreground_executor()
                .spawn(async move {
                    let _ = set_dimming_scrim_opacity_factor(closing_scrim, factor, false);
                })
                .detach();
        }
        if frame.animating {
            window.request_animation_frame();
        }
    }

    fn finish_closing_customize_bar_immediately(&mut self, cx: &mut Context<Self>) {
        let (closing_win, closing_scrim) = self.take_closing_customize_bar_parts();
        if let Some(handle) = closing_win {
            let _ = handle.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
        if closing_scrim != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    destroy_dimming_scrim_hwnd(closing_scrim);
                })
                .detach();
        }
    }

    fn reset_active_customize_bar_tracking(&mut self) {
        self.toolbar.bar_opening = false;
        self.toolbar.bar_open_gen = self.toolbar.bar_open_gen.wrapping_add(1);
        self.toolbar.bar_hwnd = 0;
        self.toolbar.bar_last_anchor = None;
        self.toolbar.last_parent_geom = None;
        self.toolbar.scrim_last_rect.set(None);
        self.toolbar.scrim_last_synced_factor = None;
        self.toolbar.bar_height_spring = gpui::SpringState {
            position: 0.0,
            velocity: 0.0,
        };
        self.toolbar.bar_height_target = 0.0;
        self.toolbar.bar_height_animating = false;
        self.toolbar.bar_height_updated_at = None;
        self.toolbar.bar_last_vp_bits = None;
        clear_staged_customize_overlay_sync(self.window_hwnd.load(Ordering::Relaxed));
    }

    pub(super) fn close_customize_toolbar_bar(&mut self, cx: &mut Context<Self>) {
        self.reset_active_customize_bar_tracking();
        self.close_drag_ghost(cx);
        self.close_empty_edge_hints_overlay(cx);
        let active_scrim = std::mem::take(&mut self.toolbar.scrim_hwnd);
        self.toolbar.scrim_motion = None;
        let active_win = self.toolbar.bar_window.take();
        let (closing_win, closing_scrim) = self.take_closing_customize_bar_parts();
        destroy_dimming_scrim_hwnd(active_scrim);
        destroy_dimming_scrim_hwnd(closing_scrim);
        if let Some(existing) = active_win {
            let _ = existing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
        if let Some(closing) = closing_win {
            let _ = closing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn dismiss_customize_toolbar_bar(&mut self, cx: &mut Context<Self>) {
        let closing_hwnd = self.toolbar.bar_hwnd;
        let prev_scrim_rect = self.toolbar.scrim_last_rect.get();
        let scrim_motion = self.toolbar.scrim_motion.take();
        self.reset_active_customize_bar_tracking();
        self.close_drag_ghost(cx);
        self.close_empty_edge_hints_overlay(cx);
        let scrim = std::mem::take(&mut self.toolbar.scrim_hwnd);
        let bar_handle = self.toolbar.bar_window.take();

        let (prev_closing_win, prev_closing_scrim) = self.take_closing_customize_bar_parts();
        if let Some(prev) = prev_closing_win {
            let _ = prev.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }

        let should_animate = self.settings.animations && !is_background_test_mode();
        if !should_animate {
            cx.foreground_executor()
                .spawn(async move {
                    destroy_dimming_scrim_hwnd(prev_closing_scrim);
                    destroy_dimming_scrim_hwnd(scrim);
                })
                .detach();
            if let Some(handle) = bar_handle {
                let _ = handle.update(cx, |view, win, _| {
                    view.disarm_exit_callback();
                    remove_gpui_window_cleanly(win);
                });
            }
            return;
        }

        if prev_closing_scrim != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    destroy_dimming_scrim_hwnd(prev_closing_scrim);
                })
                .detach();
        }

        if scrim != 0 {
            let animated_scrim_exit = scrim_motion
                .and_then(|mut motion| motion.begin_exit(Instant::now()).then_some(motion));
            if let Some(motion) = animated_scrim_exit {
                self.toolbar.closing_scrim_cell = Some(Rc::new(Cell::new(scrim)));
                self.toolbar.closing_scrim_motion = Some(motion);
                self.toolbar.closing_scrim_last_synced_factor = None;
                self.toolbar.closing_scrim_last_rect.set(prev_scrim_rect);
                self.bump_animation_pacing();
                cx.foreground_executor()
                    .spawn(async move {
                        set_dimming_scrim_passthrough(scrim);
                    })
                    .detach();
                cx.notify();
            } else {
                cx.foreground_executor()
                    .spawn(async move {
                        destroy_dimming_scrim_hwnd(scrim);
                    })
                    .detach();
            }
        }

        let Some(bar_handle) = bar_handle else {
            return;
        };
        let weak_this = cx.entity().downgrade();
        let handle_for_done = bar_handle;
        let on_done: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
            let weak = weak_this.clone();
            app.spawn(async move |cx| {
                let _ = handle_for_done.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
                let _ = weak.update(cx, |this, _| {
                    if this.toolbar.closing_bar_window == Some(handle_for_done) {
                        this.toolbar.closing_bar_window = None;
                        this.toolbar.closing_bar_hwnd = 0;
                    }
                });
            })
            .detach();
        });

        self.toolbar.closing_bar_window = Some(bar_handle);
        self.toolbar.closing_bar_hwnd = closing_hwnd;
        self.bump_animation_pacing();

        cx.spawn(async move |_this, cx| {
            let _ = bar_handle.update(cx, |view, win, cx| {
                view.begin_exit(on_done, cx);
                win.refresh();
            });
        })
        .detach();
    }

    fn close_empty_edge_hints_overlay(&mut self, cx: &mut Context<Self>) {
        self.toolbar.edge_hints_opening = false;
        self.toolbar.edge_hints_hwnd = 0;
        self.toolbar.edge_hints_visible = false;
        self.toolbar.edge_hints_last_rect = None;
        if let Some(handle) = self.toolbar.edge_hints_window.take() {
            let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
        }
    }

    fn collect_empty_edge_hint_snapshots(&self) -> Vec<EmptyEdgeHintSnapshot> {
        PanelEdge::ALL
            .iter()
            .filter_map(|&edge| {
                let anim = self.toolbar.empty_edge_hints.get(&edge)?;
                (anim.visibility > 0.005).then_some(EmptyEdgeHintSnapshot {
                    edge,
                    visibility: anim.visibility,
                    hover: anim.hover,
                })
            })
            .collect()
    }

    fn sync_empty_edge_hints_overlay(
        &mut self,
        vp: &CustomizeParentViewport,
        scrim_geom: ModalScrimGeometry,
        reduce_motion: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        if bg_test || !self.toolbar.customize_active {
            return;
        }
        let hints = self.collect_empty_edge_hint_snapshots();
        if hints.is_empty() {
            if self.toolbar.edge_hints_visible {
                self.toolbar.edge_hints_visible = false;
                let hwnd = self.toolbar.edge_hints_hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        hide_drag_ghost_hwnd(hwnd);
                    })
                    .detach();
            }
            return;
        }

        let palette = self.ui_palette();
        let language = self.settings.language;
        let rect = scrim_geom.rect;
        let owner_hwnd = vp.hwnd_raw;
        let below_hwnd = self.toolbar.bar_hwnd;

        if let Some(existing) = self.toolbar.edge_hints_window {
            let _ = existing.update(cx, |view, win, cx| {
                view.set_state(&palette, language, hints, reduce_motion, cx);
                win.refresh();
            });
            let needs_reposition =
                !self.toolbar.edge_hints_visible || self.toolbar.edge_hints_last_rect != Some(rect);
            if needs_reposition {
                self.toolbar.edge_hints_visible = true;
                self.toolbar.edge_hints_last_rect = Some(rect);
                let hwnd = self.toolbar.edge_hints_hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        configure_edge_hints_overlay_hwnd(
                            hwnd, owner_hwnd, below_hwnd, rect, bg_test,
                        );
                    })
                    .detach();
            }
            return;
        }

        if self.toolbar.edge_hints_opening {
            return;
        }
        self.spawn_empty_edge_hints_overlay(
            vp.scale,
            owner_hwnd,
            rect,
            &palette,
            language,
            hints,
            reduce_motion,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "spawns click-through edge hints overlay with precomputed scrim rect and theme"
    )]
    fn spawn_empty_edge_hints_overlay(
        &mut self,
        vp_scale: f32,
        owner_hwnd: usize,
        rect: fullscreen_anim::PhysicalRect,
        palette: &UiPalette,
        language: Language,
        hints: Vec<EmptyEdgeHintSnapshot>,
        reduce_motion: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let palette = *palette;
        self.toolbar.edge_hints_opening = true;
        let scale = if vp_scale.is_finite() && vp_scale > 0.01 {
            vp_scale
        } else {
            1.0
        };
        let popup_bounds = bounds(
            point(
                px(vetra_core::num::i32_to_f32(rect.left) / scale),
                px(vetra_core::num::i32_to_f32(rect.top) / scale),
            ),
            size(
                px((vetra_core::num::i32_to_f32(rect.width) / scale).max(1.0)),
                px((vetra_core::num::i32_to_f32(rect.height) / scale).max(1.0)),
            ),
        );
        let weak_this = cx.entity().downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = open_task_cx.update(|app| {
                app.open_window(
                    popup_overlay_window_options(popup_bounds, "vetra-edge-hints", false, None),
                    move |_win, cx| {
                        cx.new(|_| {
                            EmptyEdgeHintsOverlayView::new(&palette, language, hints, reduce_motion)
                        })
                    },
                )
            });
            if let Ok(handle) = opened.await {
                let popup_hwnd = open_task_cx.update(|app| {
                    handle
                        .update(app, |_, win, _| raw_window_hwnd_usize(win))
                        .unwrap_or(0)
                });
                let present_spec = weak_this
                    .update(&mut open_task_cx.clone(), |view, cx| {
                        view.toolbar.edge_hints_opening = false;
                        if !view.toolbar.customize_active {
                            return None;
                        }
                        view.toolbar.edge_hints_window = Some(handle);
                        view.toolbar.edge_hints_hwnd = popup_hwnd;
                        let current_hints = view.collect_empty_edge_hint_snapshots();
                        if current_hints.is_empty() {
                            view.toolbar.edge_hints_visible = false;
                            return Some((false, view.toolbar.bar_hwnd, rect));
                        }
                        let cur_palette = view.ui_palette();
                        let cur_lang = view.settings.language;
                        let cur_rect = view
                            .toolbar
                            .scrim_last_rect
                            .get()
                            .map_or(rect, |geom| geom.rect);
                        let _ = handle.update(cx, |overlay, win, cx| {
                            overlay.set_state(
                                &cur_palette,
                                cur_lang,
                                current_hints,
                                reduce_motion,
                                cx,
                            );
                            win.refresh();
                        });
                        view.toolbar.edge_hints_visible = true;
                        view.toolbar.edge_hints_last_rect = Some(cur_rect);
                        Some((true, view.toolbar.bar_hwnd, cur_rect))
                    })
                    .ok()
                    .flatten();
                match present_spec {
                    Some((true, cur_below, cur_rect)) => {
                        configure_edge_hints_overlay_hwnd(
                            popup_hwnd, owner_hwnd, cur_below, cur_rect, bg_test,
                        );
                    }
                    Some((false, _, _)) => {
                        hide_drag_ghost_hwnd(popup_hwnd);
                    }
                    None => {
                        open_task_cx.update(|app| {
                            let _ = handle.update(app, |_, win, _| remove_gpui_window_cleanly(win));
                        });
                    }
                }
            } else {
                let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                    view.toolbar.edge_hints_opening = false;
                });
            }
        })
        .detach();
    }

    fn sample_customize_parent_viewport(&self, window: &Window) -> CustomizeParentViewport {
        let bounds = window.bounds();
        let scale = window.scale_factor();
        let hwnd_raw = self.cached_or_raw_window_hwnd(window);
        let viewport = query_hwnd_client_logical_size(hwnd_raw, scale)
            .unwrap_or_else(|| window.viewport_size());
        let client_origin_px =
            client_point_to_screen_px(hwnd_raw, 0.0, 0.0, scale).unwrap_or_else(|| {
                (
                    vetra_core::num::f32_to_i32((f32::from(bounds.origin.x) * scale).round()),
                    vetra_core::num::f32_to_i32((f32::from(bounds.origin.y) * scale).round()),
                )
            });
        CustomizeParentViewport {
            hwnd_raw,
            bounds,
            viewport,
            scale,
            client_origin_px,
            chrome_bottom: self.effective_chrome_bottom_y(),
            real_bottom_top: *self.chrome_metrics.real_bottom_chrome_top_y.borrow(),
            real_left_right: *self.chrome_metrics.real_left_chrome_right_x.borrow(),
            real_right_left: *self.chrome_metrics.real_right_chrome_left_x.borrow(),
            is_fullscreen: self.is_fullscreen() || window.is_fullscreen(),
        }
    }

    pub(super) fn compute_customize_scrim_geometry_for_viewport_bounds(
        input: CustomizeViewportScrimInput,
    ) -> ModalScrimGeometry {
        let vp_w = f32::from(input.viewport_size.width);
        let vp_h = f32::from(input.viewport_size.height);
        let left_x = f32::from(input.viewport_bounds.origin.x);
        let top_y = f32::from(input.viewport_bounds.origin.y).max(0.0);
        let right_x = f32::from(input.viewport_bounds.origin.x + input.viewport_bounds.size.width);
        let bottom_y =
            f32::from(input.viewport_bounds.origin.y + input.viewport_bounds.size.height);
        let client_origin_px =
            client_point_to_screen_px(input.owner_hwnd_raw, 0.0, 0.0, input.scale).unwrap_or_else(
                || {
                    (
                        vetra_core::num::f32_to_i32(
                            (f32::from(input.window_bounds.origin.x) * input.scale).round(),
                        ),
                        vetra_core::num::f32_to_i32(
                            (f32::from(input.window_bounds.origin.y) * input.scale).round(),
                        ),
                    )
                },
            );
        let vp = CustomizeParentViewport {
            hwnd_raw: input.owner_hwnd_raw,
            bounds: input.window_bounds,
            viewport: input.viewport_size,
            scale: input.scale,
            client_origin_px,
            chrome_bottom: top_y,
            real_bottom_top: (vp_h - bottom_y > 0.5).then_some(bottom_y),
            real_left_right: (left_x > 0.5).then_some(left_x),
            real_right_left: (vp_w - right_x > 0.5).then_some(right_x),
            is_fullscreen: input.is_fullscreen,
        };
        Self::compute_customize_scrim_geometry_for_parent(&vp, input.startup_system_window_frame)
    }

    pub(super) fn build_customize_scrim_prepaint_sync(
        &self,
        is_fullscreen: bool,
    ) -> Option<CustomizeScrimPrepaintSync> {
        if is_fullscreen || self.close_confirm.window.is_some() || self.close_confirm.opening {
            return None;
        }
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let background_test = is_background_test_mode();
        if self.toolbar.customize_active {
            if self.toolbar.scrim_hwnd == 0 {
                return None;
            }
            let scrim_factor = self.current_customize_scrim_factor();
            return Some(CustomizeScrimPrepaintSync {
                owner_hwnd_raw,
                bar_hwnd_raw: self.toolbar.bar_hwnd,
                scrim_hwnd_raw: self.toolbar.scrim_hwnd,
                scrim_factor,
                startup_system_window_frame: self.startup_system_window_frame,
                is_fullscreen,
                background_test,
                scrim_last_rect: self.toolbar.scrim_last_rect.clone(),
                overlay_sync_scheduled: self.toolbar.overlay_sync_scheduled.clone(),
            });
        }
        let closing_scrim = self
            .toolbar
            .closing_scrim_cell
            .as_deref()
            .map_or(0, Cell::get);
        if closing_scrim == 0 {
            return None;
        }
        let scrim_factor = self.current_closing_customize_scrim_factor();
        if scrim_factor == 0 {
            return None;
        }
        Some(CustomizeScrimPrepaintSync {
            owner_hwnd_raw,
            bar_hwnd_raw: self.toolbar.closing_bar_hwnd,
            scrim_hwnd_raw: closing_scrim,
            scrim_factor,
            startup_system_window_frame: self.startup_system_window_frame,
            is_fullscreen,
            background_test,
            scrim_last_rect: self.toolbar.closing_scrim_last_rect.clone(),
            overlay_sync_scheduled: self.toolbar.overlay_sync_scheduled.clone(),
        })
    }

    fn compute_customize_toolbar_scrim_geometry(
        &self,
        vp: &CustomizeParentViewport,
    ) -> ModalScrimGeometry {
        Self::compute_customize_scrim_geometry_for_parent(vp, self.startup_system_window_frame)
    }

    fn compute_customize_scrim_geometry_for_parent(
        vp: &CustomizeParentViewport,
        startup_system_window_frame: bool,
    ) -> ModalScrimGeometry {
        let vp_w = f32::from(vp.viewport.width);
        let vp_h = f32::from(vp.viewport.height);
        let (client_left_px, client_top_px) = vp.client_origin_px;
        let (_, scrim_top_y_px) =
            client_point_to_screen_px(vp.hwnd_raw, 0.0, vp.chrome_bottom, vp.scale).unwrap_or_else(
                || {
                    (
                        client_left_px,
                        vetra_core::num::f32_to_i32(
                            (f32::from(vp.bounds.origin.y + px(vp.chrome_bottom)) * vp.scale)
                                .round(),
                        ),
                    )
                },
            );
        let scrim_bottom_y_px = vp.real_bottom_top.map(|bottom_top| {
            client_point_to_screen_px(vp.hwnd_raw, 0.0, bottom_top, vp.scale).map_or_else(
                || {
                    vetra_core::num::f32_to_i32(
                        (f32::from(vp.bounds.origin.y + px(bottom_top)) * vp.scale).round(),
                    )
                },
                |(_, y)| y,
            )
        });
        let fallback_full_rect = fullscreen_anim::PhysicalRect {
            left: client_left_px,
            top: client_top_px,
            width: vetra_core::num::f32_to_i32((vp_w * vp.scale).round().max(1.0)),
            height: vetra_core::num::f32_to_i32((vp_h * vp.scale).round().max(1.0)),
        };
        let full_scrim_geom = query_modal_scrim_geometry(
            vp.hwnd_raw,
            fallback_full_rect,
            vp.scale,
            startup_system_window_frame,
            vp.is_fullscreen,
        );
        let scrim_left_x_px = vp.real_left_right.map(|left_right| {
            client_point_to_screen_px(vp.hwnd_raw, left_right, 0.0, vp.scale).map_or_else(
                || {
                    vetra_core::num::f32_to_i32(
                        (f32::from(vp.bounds.origin.x + px(left_right)) * vp.scale).round(),
                    )
                },
                |(x, _)| x,
            )
        });
        let scrim_right_x_px = vp.real_right_left.map(|right_left| {
            client_point_to_screen_px(vp.hwnd_raw, right_left, 0.0, vp.scale).map_or_else(
                || {
                    vetra_core::num::f32_to_i32(
                        (f32::from(vp.bounds.origin.x + px(right_left)) * vp.scale).round(),
                    )
                },
                |(x, _)| x,
            )
        });
        compute_customize_scrim_geometry_4_edges(
            full_scrim_geom,
            scrim_top_y_px,
            scrim_bottom_y_px,
            scrim_left_x_px,
            scrim_right_x_px,
        )
    }

    fn schedule_customize_overlay_flush(&self, cx: &Context<Self>) {
        if self.toolbar.overlay_sync_scheduled.replace(true) {
            return;
        }
        let flag = self.toolbar.overlay_sync_scheduled.clone();
        cx.foreground_executor()
            .spawn(async move {
                flag.set(false);
                flush_staged_customize_overlay_syncs();
            })
            .detach();
    }

    fn step_customize_bar_height(
        &mut self,
        target_height: f32,
        vp_bits: (u32, u32),
        reduce_motion: bool,
        bg_test: bool,
    ) -> f32 {
        let vp_changed = self.toolbar.bar_last_vp_bits != Some(vp_bits);
        self.toolbar.bar_last_vp_bits = Some(vp_bits);
        if self.toolbar.bar_height_target <= 0.0 || vp_changed || reduce_motion || bg_test {
            self.toolbar.bar_height_spring = gpui::SpringState {
                position: target_height,
                velocity: 0.0,
            };
            self.toolbar.bar_height_target = target_height;
            self.toolbar.bar_height_animating = false;
            self.toolbar.bar_height_updated_at = None;
            return target_height;
        }
        let now = Instant::now();
        let cfg = crate::motion::spatial_fast_spring();
        if (self.toolbar.bar_height_target - target_height).abs() > 0.25 {
            self.toolbar.bar_height_target = target_height;
            if !self.toolbar.bar_height_animating {
                self.toolbar.bar_height_updated_at = Some(now);
            }
            self.toolbar.bar_height_animating = true;
        }
        if !self.toolbar.bar_height_animating {
            self.toolbar.bar_height_spring.position = target_height;
            return target_height;
        }
        let dt = self
            .toolbar
            .bar_height_updated_at
            .map_or(1.0 / 60.0, |prev| {
                now.saturating_duration_since(prev).as_secs_f32().min(0.05)
            });
        self.toolbar.bar_height_updated_at = Some(now);
        if dt > 0.0 {
            self.toolbar.bar_height_spring =
                cfg.step(self.toolbar.bar_height_spring, target_height, dt);
        }
        if cfg.is_settled(self.toolbar.bar_height_spring, target_height, 0.35) {
            self.toolbar.bar_height_spring = gpui::SpringState {
                position: target_height,
                velocity: 0.0,
            };
            self.toolbar.bar_height_animating = false;
            self.toolbar.bar_height_updated_at = None;
        }
        self.toolbar.bar_height_spring.position
    }

    pub(super) fn effective_customize_palette_items(
        &self,
    ) -> (Vec<ToolbarItem>, Option<ToolbarItem>) {
        let active_drag_item = self
            .toolbar
            .palette_drag
            .filter(|d| d.dragging)
            .map(|d| d.item);
        let items = available_palette_items_with_active_drag(
            &self.settings.panels,
            !self.startup_system_window_frame,
            active_drag_item,
        );
        (items, active_drag_item)
    }

    fn cached_or_raw_window_hwnd(&self, window: &Window) -> usize {
        let cached = self.window_hwnd.load(Ordering::Relaxed);
        if cached != 0 {
            cached
        } else {
            raw_window_hwnd_usize(window)
        }
    }

    fn effective_chrome_bottom_y(&self) -> f32 {
        let measured = *self.chrome_metrics.expanded_chrome_bottom_y.borrow();
        if measured > 1.0 {
            measured
        } else {
            self.chrome_metrics.measured_tab_bar_height.get()
                + self.chrome_metrics.measured_url_bar_height.get()
        }
    }

    fn resolve_customize_bar_geometry_change(
        &mut self,
        vp: &CustomizeParentViewport,
        item_count: usize,
        reduce_motion: bool,
        bg_test: bool,
    ) -> Option<(CustomizePaletteLayout, f32, f32)> {
        let vp_w = f32::from(vp.viewport.width);
        let vp_h = f32::from(vp.viewport.height);
        let avail_band_h = (vp
            .real_bottom_top
            .unwrap_or(vp_h)
            .clamp(vp.chrome_bottom, vp_h)
            - vp.chrome_bottom)
            .max(120.0);
        let palette_layout = compute_customize_palette_layout(item_count, vp_w, avail_band_h);
        let bar_width = palette_layout.width_px;
        let bar_height = self.step_customize_bar_height(
            palette_layout.height_px,
            (vp_w.to_bits(), vp_h.to_bits()),
            reduce_motion,
            bg_test,
        );
        let geom_key = CustomizeParentGeometryKey::new(
            vp.client_origin_px,
            vp.viewport,
            vp.scale,
            vp.chrome_bottom,
            vp.real_bottom_top.unwrap_or(-1.0),
            vp.real_bottom_top.unwrap_or(-1.0),
            bar_width,
            bar_height,
            palette_layout.needs_scroll,
            vp.is_fullscreen,
        )
        .with_side_edges(
            vp.real_left_right.unwrap_or(-1.0),
            vp.real_right_left.unwrap_or(-1.0),
        );
        if self.toolbar.bar_window.is_some()
            && self.toolbar.scrim_hwnd != 0
            && !self.toolbar.bar_height_animating
            && self.toolbar.last_parent_geom == Some(geom_key)
        {
            return None;
        }
        self.toolbar.last_parent_geom = Some(geom_key);
        Some((palette_layout, bar_width, bar_height))
    }

    pub(super) fn sync_customize_toolbar_bar_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.toolbar.customize_active {
            if self.toolbar.bar_window.is_some()
                || self.toolbar.bar_opening
                || self.toolbar.scrim_hwnd != 0
            {
                self.dismiss_customize_toolbar_bar(cx);
            }
            return;
        }
        if self.toolbar.closing_bar_window.is_some() {
            self.finish_closing_customize_bar_immediately(cx);
        }
        if self.toolbar.bar_window.is_none() && self.toolbar.bar_opening {
            return;
        }

        let vp = self.sample_customize_parent_viewport(window);
        let area_bounds = window.display(cx).map_or(vp.bounds, |d| d.bounds());
        self.widget_popover.last_parent_context = Some((vp.bounds, area_bounds, vp.scale));
        if let Some((panel, index)) = self.widget_popover.pending_open_target.take() {
            self.open_toolbar_widget_popover(panel, index, Some(window), cx);
        }
        let (available_items, _) = self.effective_customize_palette_items();
        let bg_test = is_background_test_mode();
        let reduce_motion = cx.reduce_motion();
        let Some((palette_layout, bar_width, bar_height)) = self
            .resolve_customize_bar_geometry_change(
                &vp,
                available_items.len(),
                reduce_motion,
                bg_test,
            )
        else {
            let scrim_geom = self
                .toolbar
                .scrim_last_rect
                .get()
                .unwrap_or_else(|| self.compute_customize_toolbar_scrim_geometry(&vp));
            self.sync_empty_edge_hints_overlay(&vp, scrim_geom, reduce_motion, bg_test, cx);
            return;
        };

        let scrim_geom = self.compute_customize_toolbar_scrim_geometry(&vp);
        self.toolbar.edge_hints_last_rect = None;
        let bar_anchor = Self::compute_customize_bar_anchor_with_sides(
            vp.hwnd_raw,
            vp.bounds,
            vp.viewport,
            vp.scale,
            vp.chrome_bottom,
            vp.real_bottom_top,
            vp.real_left_right,
            vp.real_right_left,
            bar_width,
            bar_height,
        );

        if let Some(existing) = self.toolbar.bar_window {
            let _ = existing.update(cx, |view, _win, cx| {
                view.set_needs_scroll(palette_layout.needs_scroll, cx);
            });
            self.reposition_existing_customize_bar(
                existing,
                vp.hwnd_raw,
                vp.scale,
                bar_anchor.target_px,
                bar_anchor.clamped_size,
                bar_anchor.anchor,
                scrim_geom,
                bg_test,
                cx,
            );
            self.sync_empty_edge_hints_overlay(&vp, scrim_geom, reduce_motion, bg_test, cx);
            return;
        }
        if self.toolbar.bar_opening {
            return;
        }
        self.toolbar.bar_last_anchor = Some(bar_anchor.anchor);
        let spawn_spec = self.build_customize_bar_spawn_spec(
            &vp,
            &bar_anchor,
            scrim_geom,
            palette_layout.needs_scroll,
            available_items,
        );
        self.spawn_customize_toolbar_bar_window(spawn_spec, window, cx);
    }

    fn build_customize_bar_spawn_spec(
        &self,
        vp: &CustomizeParentViewport,
        bar_anchor: &CustomizeBarAnchor,
        scrim_geom: ModalScrimGeometry,
        needs_scroll: bool,
        available_items: Vec<ToolbarItem>,
    ) -> CustomizeBarSpawnSpec {
        let popup_bounds = bounds(
            point(
                vp.bounds.origin.x + px(bar_anchor.local_origin.0),
                vp.bounds.origin.y + px(bar_anchor.local_origin.1),
            ),
            size(px(bar_anchor.clamped_size.0), px(bar_anchor.clamped_size.1)),
        );
        CustomizeBarSpawnSpec {
            parent_hwnd_raw: vp.hwnd_raw,
            parent_bounds: vp.bounds,
            parent_viewport: vp.viewport,
            parent_scale: vp.scale,
            is_fullscreen: vp.is_fullscreen,
            popup_bounds,
            target_px: bar_anchor.target_px,
            bar_size: bar_anchor.clamped_size,
            scrim_geom,
            needs_scroll,
            available_items,
            menu_icon: MenuButtonIconConfig::from_settings(&self.settings),
        }
    }

    #[cfg(test)]
    #[expect(
        clippy::too_many_arguments,
        reason = "computes centered floating palette anchor between top and bottom chrome bands"
    )]
    pub(in crate::window) fn compute_customize_bar_anchor(
        parent_hwnd_raw: usize,
        parent_bounds: Bounds<Pixels>,
        parent_vp: gpui::Size<Pixels>,
        parent_scale: f32,
        chrome_bottom: f32,
        bottom_chrome_top: Option<f32>,
        bar_width: f32,
        bar_height: f32,
    ) -> CustomizeBarAnchor {
        Self::compute_customize_bar_anchor_with_sides(
            parent_hwnd_raw,
            parent_bounds,
            parent_vp,
            parent_scale,
            chrome_bottom,
            bottom_chrome_top,
            None,
            None,
            bar_width,
            bar_height,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "computes centered floating palette anchor between all four chrome edges"
    )]
    pub(in crate::window) fn compute_customize_bar_anchor_with_sides(
        parent_hwnd_raw: usize,
        parent_bounds: Bounds<Pixels>,
        parent_vp: gpui::Size<Pixels>,
        parent_scale: f32,
        chrome_bottom: f32,
        bottom_chrome_top: Option<f32>,
        left_chrome_right: Option<f32>,
        right_chrome_left: Option<f32>,
        bar_width: f32,
        bar_height: f32,
    ) -> CustomizeBarAnchor {
        let vp_w = f32::from(parent_vp.width);
        let vp_h = f32::from(parent_vp.height);
        let band_left = left_chrome_right.unwrap_or(0.0).clamp(0.0, vp_w);
        let band_right = right_chrome_left.unwrap_or(vp_w).clamp(band_left, vp_w);
        let band_w = (band_right - band_left).max(160.0);
        let max_w = (band_w - 16.0).max(160.0);
        let clamped_w = bar_width.min(max_w);
        let band_bottom = bottom_chrome_top.unwrap_or(vp_h).clamp(chrome_bottom, vp_h);
        let band_h = (band_bottom - chrome_bottom).max(16.0);
        let max_h = (band_h - 16.0).max(96.0).min(band_h);
        let clamped_h = bar_height.min(max_h);
        let local_x = (band_left + (band_w - clamped_w) * 0.5)
            .max(band_left + 8.0)
            .min((band_right - clamped_w - 8.0).max(band_left));
        let local_y = (chrome_bottom + (band_h - clamped_h) * 0.5)
            .max(chrome_bottom + 8.0)
            .min((band_bottom - clamped_h - 8.0).max(chrome_bottom));
        let (target_left_px, target_top_px) =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale)
                .unwrap_or_else(|| {
                    (
                        vetra_core::num::f32_to_i32(
                            (f32::from(parent_bounds.origin.x + px(local_x)) * parent_scale)
                                .round(),
                        ),
                        vetra_core::num::f32_to_i32(
                            (f32::from(parent_bounds.origin.y + px(local_y)) * parent_scale)
                                .round(),
                        ),
                    )
                });
        let anchor = (
            target_left_px,
            target_top_px,
            vetra_core::num::f32_to_i32(clamped_w.round()),
            vetra_core::num::f32_to_i32(clamped_h.round()),
            parent_scale,
        );
        CustomizeBarAnchor {
            local_origin: (local_x, local_y),
            clamped_size: (clamped_w, clamped_h),
            target_px: (target_left_px, target_top_px),
            anchor,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "stages coalesced off-borrow HWND move/resize and scrim update for floating palette"
    )]
    fn reposition_existing_customize_bar(
        &mut self,
        existing: WindowHandle<CustomizeToolbarBarView>,
        parent_hwnd_raw: usize,
        parent_scale: f32,
        target_px: (i32, i32),
        bar_size: (f32, f32),
        anchor: (i32, i32, i32, i32, f32),
        scrim_geom: ModalScrimGeometry,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm.window.is_some() || self.close_confirm.opening {
            return;
        }
        let scrim_moved =
            self.toolbar.scrim_hwnd == 0 || self.toolbar.scrim_last_rect.get() != Some(scrim_geom);
        let anchor_changed = self.toolbar.bar_last_anchor != Some(anchor);
        if !scrim_moved && !anchor_changed {
            return;
        }
        if self.toolbar.scrim_hwnd == 0 {
            self.toolbar.scrim_hwnd =
                ensure_dimming_scrim_hwnd(0, parent_hwnd_raw, DimmingScrimInput::Block);
        }
        let sf = if parent_scale.is_finite() && parent_scale > 0.01 {
            parent_scale
        } else {
            1.0
        };
        let size_changed = self.toolbar.bar_last_anchor.is_none_or(|prev| {
            prev.2 != anchor.2 || prev.3 != anchor.3 || (prev.4 - anchor.4).abs() > 0.001
        });
        self.toolbar.bar_last_anchor = Some(anchor);
        let bar_rect_px = anchor_changed.then(|| {
            let w_px = vetra_core::num::f32_to_i32((bar_size.0 * sf).round().max(1.0));
            let h_px = vetra_core::num::f32_to_i32((bar_size.1 * sf).round().max(1.0));
            (target_px.0, target_px.1, w_px, h_px)
        });
        let scrim_factor = self.current_customize_scrim_factor();
        let scrim_update = scrim_moved.then(|| {
            self.toolbar.scrim_last_rect.set(Some(scrim_geom));
            (scrim_geom, CUSTOMIZE_SCRIM_ALPHA, scrim_factor)
        });
        stage_customize_overlay_sync(StagedCustomizeOverlaySync {
            owner_hwnd_raw: parent_hwnd_raw,
            bar_hwnd_raw: self.toolbar.bar_hwnd,
            bar_rect_px,
            scrim_hwnd_raw: self.toolbar.scrim_hwnd,
            scrim_update,
            background_test: bg_test,
        });
        self.schedule_customize_overlay_flush(cx);
        if size_changed {
            let _ = existing.update(cx, |_, win, cx| {
                win.refresh();
                cx.notify();
            });
        }
    }

    fn build_customize_toolbar_bar_callbacks(
        window: &Window,
        cx: &Context<Self>,
    ) -> CustomizeToolbarBarCallbacks {
        let main_window_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let weak_drag = cx.entity().downgrade();
        let on_start_drag = Rc::new(move |item: ToolbarItem, app: &mut App| {
            let weak = weak_drag.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| this.begin_palette_item_drag(item, cx));
            })
            .detach();
        });
        let on_reset = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_window_handle else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, win, cx| {
                    this.request_reset_toolbar_items(win, cx);
                });
            })
            .detach();
        });
        let weak_cancel = cx.entity().downgrade();
        let on_cancel = Rc::new(move |app: &mut App| {
            let weak = weak_cancel.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, Self::cancel_customize_toolbar);
            })
            .detach();
        });
        let weak_undo = cx.entity().downgrade();
        let on_undo = Rc::new(move |app: &mut App| {
            let weak = weak_undo.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, Self::undo_customize_toolbar);
            })
            .detach();
        });
        let weak_redo = cx.entity().downgrade();
        let on_redo = Rc::new(move |app: &mut App| {
            let weak = weak_redo.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, Self::redo_customize_toolbar);
            })
            .detach();
        });
        let weak_done = cx.entity().downgrade();
        let on_done = Rc::new(move |app: &mut App| {
            let weak = weak_done.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.set_customize_toolbar_active(false, cx);
                });
            })
            .detach();
        });
        CustomizeToolbarBarCallbacks {
            start_drag: on_start_drag,
            undo: on_undo,
            redo: on_redo,
            reset: on_reset,
            cancel: on_cancel,
            done: on_done,
        }
    }

    fn activate_spawned_customize_bar_window(
        act: &SpawnedCustomizeBarActivation,
        open_task_cx: &gpui::AsyncApp,
    ) {
        configure_owned_floating_panel_hwnd_hidden(
            act.popup_hwnd,
            act.parent_hwnd_raw,
            act.target_px.0,
            act.target_px.1,
            act.bar_size.0,
            act.bar_size.1,
            act.scale_factor,
            act.bg_test,
        );
        present_dimming_scrim_hwnd_below(
            act.scrim_hwnd,
            act.popup_hwnd,
            act.scrim_geom,
            CUSTOMIZE_SCRIM_ALPHA,
            act.scrim_factor,
            act.bg_test,
        );
        let handle = act.handle;
        let animations_enabled = act.animations_enabled;
        let popup_hwnd = act.popup_hwnd;
        let bg_test = act.bg_test;
        open_task_cx.update(|app| {
            let _ = handle.update(app, |view, win, cx| {
                view.begin_enter(animations_enabled, popup_hwnd, bg_test, cx);
                win.refresh();
                cx.notify();
            });
        });
        show_noactivate_popup_hwnd(act.popup_hwnd, false, act.bg_test);
    }

    fn open_customize_bar_popup_window(
        open_task_cx: &gpui::AsyncApp,
        popup_bounds: Bounds<Pixels>,
        init: CustomizeBarViewInit,
    ) -> gpui::Task<gpui::Result<WindowHandle<CustomizeToolbarBarView>>> {
        let CustomizeBarViewInit {
            palette,
            language,
            is_default_order,
            needs_scroll,
            available_items,
            menu_icon,
            callbacks,
        } = init;
        open_task_cx.update(|app| {
            app.open_window(
                popup_overlay_window_options(
                    popup_bounds,
                    "vetra-customize-toolbar-bar",
                    false,
                    None,
                ),
                move |win, cx| {
                    cx.new(|cx| {
                        let mut view = CustomizeToolbarBarView::new(
                            &palette,
                            language,
                            is_default_order,
                            available_items,
                            menu_icon,
                            callbacks.start_drag,
                            callbacks.undo,
                            callbacks.redo,
                            callbacks.reset,
                            callbacks.cancel,
                            callbacks.done,
                            win,
                            cx,
                        );
                        view.set_needs_scroll(needs_scroll, cx);
                        view
                    })
                },
            )
        })
    }

    fn attach_spawned_customize_bar_handle(
        &mut self,
        input: SpawnedCustomizeBarAttachInput,
        cx: &mut Context<Self>,
    ) -> Option<AttachedCustomizeBarPlacement> {
        if self.toolbar.bar_open_gen != input.open_gen || !self.toolbar.customize_active {
            return None;
        }
        self.toolbar.bar_opening = false;
        self.toolbar.bar_hwnd = input.popup_hwnd;
        self.toolbar.bar_window = Some(input.handle);
        self.toolbar.last_parent_geom = None;
        let scrim = ensure_dimming_scrim_hwnd(
            self.toolbar.scrim_hwnd,
            input.parent_hwnd_raw,
            DimmingScrimInput::Block,
        );
        self.toolbar.scrim_hwnd = scrim;
        let (scrim_geom, target_px, bar_size) =
            if let Some(vb) = self.chrome_metrics.latest_viewport_bounds.get() {
                let vp_w = f32::from(input.parent_viewport.width);
                let vp_h = f32::from(input.parent_viewport.height);
                let left_x = f32::from(vb.origin.x);
                let top_y = f32::from(vb.origin.y).max(0.0);
                let right_x = f32::from(vb.origin.x + vb.size.width);
                let bottom_y = f32::from(vb.origin.y + vb.size.height);
                let fresh_scrim = Self::compute_customize_scrim_geometry_for_viewport_bounds(
                    CustomizeViewportScrimInput {
                        owner_hwnd_raw: input.parent_hwnd_raw,
                        window_bounds: input.parent_bounds,
                        viewport_size: input.parent_viewport,
                        scale: input.scale,
                        viewport_bounds: vb,
                        startup_system_window_frame: self.startup_system_window_frame,
                        is_fullscreen: input.is_fullscreen,
                    },
                );
                let fresh_anchor = Self::compute_customize_bar_anchor_with_sides(
                    input.parent_hwnd_raw,
                    input.parent_bounds,
                    input.parent_viewport,
                    input.scale,
                    top_y,
                    (vp_h - bottom_y > 0.5).then_some(bottom_y),
                    (left_x > 0.5).then_some(left_x),
                    (vp_w - right_x > 0.5).then_some(right_x),
                    input.fallback_bar_size.0,
                    input.fallback_bar_size.1,
                );
                self.toolbar.bar_last_anchor = Some(fresh_anchor.anchor);
                (
                    fresh_scrim,
                    fresh_anchor.target_px,
                    fresh_anchor.clamped_size,
                )
            } else {
                (
                    input.fallback_scrim_geom,
                    input.fallback_target_px,
                    input.fallback_bar_size,
                )
            };
        self.toolbar.scrim_last_rect.set(Some(scrim_geom));
        let scrim_factor = self.current_customize_scrim_factor();
        cx.notify();
        Some(AttachedCustomizeBarPlacement {
            scrim_hwnd: scrim,
            scrim_geom,
            scrim_factor,
            target_px,
            bar_size,
        })
    }

    fn spawn_customize_toolbar_bar_window(
        &mut self,
        spec: CustomizeBarSpawnSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bg_test = is_background_test_mode();
        let animations_enabled = self.settings.animations;
        self.focus_handle.focus(window, cx);
        self.toolbar.bar_opening = true;
        self.toolbar.bar_open_gen = self.toolbar.bar_open_gen.wrapping_add(1);
        let open_gen = self.toolbar.bar_open_gen;

        let init = CustomizeBarViewInit {
            palette: self.ui_palette(),
            language: self.settings.language,
            is_default_order: is_toolbar_layout_default(&self.settings),
            needs_scroll: spec.needs_scroll,
            available_items: spec.available_items,
            menu_icon: spec.menu_icon,
            callbacks: Self::build_customize_toolbar_bar_callbacks(window, cx),
        };
        let popup_bounds = spec.popup_bounds;
        let parent_hwnd_raw = spec.parent_hwnd_raw;
        let parent_bounds = spec.parent_bounds;
        let parent_viewport = spec.parent_viewport;
        let parent_scale = spec.parent_scale;
        let is_fullscreen = spec.is_fullscreen;
        let target_px = spec.target_px;
        let bar_size = spec.bar_size;
        let scrim_geom = spec.scrim_geom;

        let weak_this = cx.entity().downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = Self::open_customize_bar_popup_window(&open_task_cx, popup_bounds, init);
            match opened.await {
                Ok(handle) => {
                    let (popup_hwnd, sf) = open_task_cx.update(|app| {
                        handle
                            .update(app, |_, win, _| {
                                (raw_window_hwnd_usize(win), win.scale_factor())
                            })
                            .unwrap_or((0, parent_scale))
                    });
                    let placed = weak_this
                        .update(&mut open_task_cx.clone(), |view, cx| {
                            view.attach_spawned_customize_bar_handle(
                                SpawnedCustomizeBarAttachInput {
                                    open_gen,
                                    handle,
                                    popup_hwnd,
                                    parent_hwnd_raw,
                                    parent_bounds,
                                    parent_viewport,
                                    scale: sf,
                                    is_fullscreen,
                                    fallback_target_px: target_px,
                                    fallback_bar_size: bar_size,
                                    fallback_scrim_geom: scrim_geom,
                                },
                                cx,
                            )
                        })
                        .ok()
                        .flatten();
                    if let Some(placed) = placed {
                        Self::activate_spawned_customize_bar_window(
                            &SpawnedCustomizeBarActivation {
                                handle,
                                popup_hwnd,
                                parent_hwnd_raw,
                                scale_factor: sf,
                                target_px: placed.target_px,
                                bar_size: placed.bar_size,
                                scrim_hwnd: placed.scrim_hwnd,
                                scrim_geom: placed.scrim_geom,
                                scrim_factor: placed.scrim_factor,
                                animations_enabled,
                                bg_test,
                            },
                            &open_task_cx,
                        );
                    } else {
                        open_task_cx.update(|app| {
                            let _ = handle.update(app, |view, win, _| {
                                view.disarm_exit_callback();
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    }
                }
                Err(err) => {
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                        if view.toolbar.bar_open_gen == open_gen {
                            view.toolbar.bar_opening = false;
                            view.toolbar.bar_hwnd = 0;
                            view.toolbar.bar_last_anchor = None;
                            view.toolbar.last_parent_geom = None;
                        }
                    });
                    warn!(%err, "Failed to open customize toolbar palette");
                }
            }
        })
        .detach();
    }

    pub(super) fn cancel_customize_toolbar(&mut self, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.toolbar.customize_snapshot.take() {
            let mut next = self.settings.clone();
            if snapshot.apply_to(&mut next) {
                self.apply_loaded_settings(next, cx);
                self.broadcast_settings_to_sibling_windows(cx);
            }
        }
        self.set_customize_toolbar_active(false, cx);
    }

    pub(super) fn request_reset_toolbar_items(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_toolbar_layout_default(&self.settings) {
            return;
        }
        let s = self.settings.language.strings();
        self.open_single_danger_confirm_dialog(
            "reset-toolbar-confirm-dialog",
            s.toolbar_customize_reset_confirm_title,
            s.toolbar_customize_reset_confirm_message,
            "reset-toolbar-confirm-cancel",
            "reset-toolbar-confirm-ok",
            s.toolbar_customize_reset_confirm_action,
            super::VetraWindow::reset_toolbar_items,
            window,
            cx,
        );
    }

    pub(super) fn reset_toolbar_items(&mut self, cx: &mut Context<Self>) {
        self.push_customize_undo();
        let mut next = self.settings.clone();
        next.panels = vetra_core::ChromePanelConfig::default_panels();
        next.menu_button_icon = vetra_core::MenuButtonIcon::default();
        next.menu_button_logo_color = false;
        next.menu_button_logo_chevron = true;
        next.bookmarks_bar_visible = true;
        next.hide_bookmarks_bar_when_empty = true;
        next.bookmarks_bar_folder_id = vetra_core::BookmarkId::ROOT;
        next.bookmarks_bar_display = vetra_core::BookmarksBarDisplayMode::default();
        self.apply_loaded_settings(next, cx);
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    fn build_widget_popover_callbacks(
        panel: ChromePanel,
        index: usize,
        item: ToolbarItem,
        cx: &Context<Self>,
    ) -> ToolbarWidgetPopoverCallbacks {
        let weak = cx.entity().downgrade();
        let make_unit =
            |f: fn(&mut VetraWindow, &mut Context<VetraWindow>)| -> Rc<dyn Fn(&mut App)> {
                let w = weak.clone();
                Rc::new(move |app: &mut App| {
                    let w = w.clone();
                    app.spawn(async move |cx| {
                        let _ = w.update(cx, f);
                    })
                    .detach();
                })
            };
        let (on_set_menu_icon, on_set_menu_logo_color, on_set_menu_logo_chevron) =
            Self::build_menu_widget_callbacks(item, &weak);
        let on_toggle_hide_when_empty = match item {
            ToolbarItem::Back => Some(make_unit(|this, cx| {
                this.toggle_hide_nav_when_empty(NavHistoryDirection::Back, cx);
            })),
            ToolbarItem::Forward => Some(make_unit(|this, cx| {
                this.toggle_hide_nav_when_empty(NavHistoryDirection::Forward, cx);
            })),
            ToolbarItem::Downloads => {
                Some(make_unit(VetraWindow::toggle_hide_downloads_when_empty))
            }
            ToolbarItem::BookmarksBar => {
                Some(make_unit(VetraWindow::toggle_hide_bookmarks_bar_when_empty))
            }
            _ => None,
        };
        let set_bookmarks_bar_folder = (item == ToolbarItem::BookmarksBar).then(|| {
            let w = weak.clone();
            Rc::new(move |folder_id: vetra_core::BookmarkId, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.set_bookmarks_bar_folder(folder_id, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(vetra_core::BookmarkId, &mut App)>
        });
        let set_bookmarks_bar_display = (item == ToolbarItem::BookmarksBar).then(|| {
            let w = weak.clone();
            Rc::new(
                move |mode: vetra_core::BookmarksBarDisplayMode, app: &mut App| {
                    let w = w.clone();
                    app.spawn(async move |cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.set_bookmarks_bar_display(mode, cx);
                        });
                    })
                    .detach();
                },
            ) as Rc<dyn Fn(vetra_core::BookmarksBarDisplayMode, &mut App)>
        });
        let (
            on_change_tab_min_width,
            on_change_tab_max_width,
            on_set_tab_audio_icon_position,
            on_toggle_new_tab_show_label,
        ) = Self::build_tab_strip_widget_callbacks(item, &weak);
        let on_remove = {
            let w = weak.clone();
            Rc::new(move |app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.close_widget_popover(false, cx);
                        this.remove_toolbar_item_at(panel, index, cx);
                    });
                })
                .detach();
            })
        };
        let on_dismiss = make_unit(|this, cx| this.close_widget_popover(false, cx));
        ToolbarWidgetPopoverCallbacks {
            set_menu_icon: on_set_menu_icon,
            set_menu_logo_color: on_set_menu_logo_color,
            set_menu_logo_chevron: on_set_menu_logo_chevron,
            toggle_hide_when_empty: on_toggle_hide_when_empty,
            set_bookmarks_bar_folder,
            set_bookmarks_bar_display,
            change_tab_min_width: on_change_tab_min_width,
            change_tab_max_width: on_change_tab_max_width,
            set_tab_audio_icon_position: on_set_tab_audio_icon_position,
            toggle_new_tab_show_label: on_toggle_new_tab_show_label,
            remove: on_remove,
            dismiss: on_dismiss,
        }
    }

    fn build_menu_widget_callbacks(
        item: ToolbarItem,
        weak: &gpui::WeakEntity<Self>,
    ) -> MenuWidgetCallbacks {
        let on_set_menu_icon = (item == ToolbarItem::Menu).then(|| {
            let w = weak.clone();
            Rc::new(move |icon: vetra_core::MenuButtonIcon, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| this.set_menu_button_icon(icon, cx));
                })
                .detach();
            }) as Rc<dyn Fn(vetra_core::MenuButtonIcon, &mut App)>
        });
        let on_set_menu_logo_color = (item == ToolbarItem::Menu).then(|| {
            let w = weak.clone();
            Rc::new(move |color: bool, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| this.set_menu_button_logo_color(color, cx));
                })
                .detach();
            }) as Rc<dyn Fn(bool, &mut App)>
        });
        let on_set_menu_logo_chevron = (item == ToolbarItem::Menu).then(|| {
            let w = weak.clone();
            Rc::new(move |chevron: bool, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.set_menu_button_logo_chevron(chevron, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(bool, &mut App)>
        });
        (
            on_set_menu_icon,
            on_set_menu_logo_color,
            on_set_menu_logo_chevron,
        )
    }

    fn build_tab_strip_widget_callbacks(
        item: ToolbarItem,
        weak: &gpui::WeakEntity<Self>,
    ) -> TabStripWidgetCallbacks {
        let on_change_tab_min_width = (item == ToolbarItem::TabStrip).then(|| {
            let w = weak.clone();
            Rc::new(move |value: u16, is_dragging: bool, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.set_tab_min_width(value, is_dragging, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(u16, bool, &mut App)>
        });
        let on_change_tab_max_width = (item == ToolbarItem::TabStrip).then(|| {
            let w = weak.clone();
            Rc::new(move |value: u16, is_dragging: bool, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.set_tab_max_width(value, is_dragging, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(u16, bool, &mut App)>
        });
        let on_set_tab_audio_icon_position = (item == ToolbarItem::TabStrip).then(|| {
            let w = weak.clone();
            Rc::new(
                move |position: vetra_core::TabAudioIconPosition, app: &mut App| {
                    let w = w.clone();
                    app.spawn(async move |cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.set_tab_audio_icon_position(position, cx);
                        });
                    })
                    .detach();
                },
            ) as Rc<dyn Fn(vetra_core::TabAudioIconPosition, &mut App)>
        });
        let on_toggle_new_tab_show_label = (item == ToolbarItem::TabStrip).then(|| {
            let w = weak.clone();
            Rc::new(move |app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.toggle_vertical_new_tab_show_label(cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>
        });
        (
            on_change_tab_min_width,
            on_change_tab_max_width,
            on_set_tab_audio_icon_position,
            on_toggle_new_tab_show_label,
        )
    }

    pub(super) fn open_toolbar_widget_popover(
        &mut self,
        panel: ChromePanel,
        index: usize,
        window_opt: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        if self.is_popup_window || !self.toolbar.customize_active {
            return;
        }
        let Some(&item) = self.panel_items(panel).get(index) else {
            return;
        };
        let parent_context = window_opt
            .map(|w| {
                let pb = w.bounds();
                let ab = w.display(cx).map_or(pb, |d| d.bounds());
                (pb, ab, w.scale_factor())
            })
            .or(self.widget_popover.last_parent_context);
        let Some((parent_bounds, area_bounds, parent_scale)) = parent_context else {
            return;
        };

        self.dismiss_all_popup_menus(cx);

        let settings_state = self.widget_settings_state_for(item);
        let popup_w = toolbar_widget_popover_width(item);
        let popup_h = toolbar_widget_popover_height(item, &settings_state);
        let item_bounds = self
            .key_for_panel_index(panel, index)
            .and_then(|k| self.toolbar.item_bounds.get(&k))
            .and_then(|slot| *slot.borrow());
        let panel_edge = self
            .settings
            .panels
            .get(panel)
            .map_or(vetra_core::PanelEdge::Top, |p| p.edge);
        let (raw_x, raw_y) = if let Some(b) = item_bounds {
            compute_widget_popover_origin(panel_edge, b, popup_w, popup_h)
        } else {
            (
                (f32::from(parent_bounds.size.width) - popup_w) * 0.5,
                self.chrome_metrics.measured_tab_bar_height.get()
                    + self.chrome_metrics.measured_url_bar_height.get()
                    + WIDGET_POPOVER_GAP_BELOW_ITEM_PX,
            )
        };
        let (local_x, local_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
            popup_w,
            popup_h,
            8.0,
            8.0,
            f32::from(parent_bounds.size.width) - 8.0,
            f32::from(parent_bounds.size.height) - 8.0,
        );
        let popup_x = parent_bounds.origin.x + px(local_x);
        let popup_y = parent_bounds.origin.y + px(local_y);
        let popup_bounds = bounds(point(popup_x, popup_y), size(px(popup_w), px(popup_h)));
        let parent_hwnd_raw = window_opt.map_or_else(
            || self.window_hwnd.load(Ordering::Relaxed),
            raw_window_hwnd_usize,
        );
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale);
        let area_px = PopupAreaPx::from_logical_bounds(area_bounds, parent_scale);
        let callbacks = Self::build_widget_popover_callbacks(panel, index, item, cx);

        let animations_enabled = self.settings.animations;
        self.widget_popover.open_gen = self.widget_popover.open_gen.wrapping_add(1);
        let open_gen = self.widget_popover.open_gen;
        self.widget_popover.opening = true;
        self.widget_popover.target = Some((panel, index, item));
        self.bump_animation_pacing();
        cx.notify();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-widget-popover", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    ToolbarWidgetPopoverView::new(
                        &palette,
                        language,
                        item,
                        settings_state,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        callbacks,
                        win,
                        cx,
                    )
                })
            },
        );

        Self::spawn_widget_popover_present(
            open_task,
            open_gen,
            parent_scale,
            anchor_screen_px,
            (popup_x, popup_y),
            (popup_w, popup_h),
            area_px,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed popup geometry, anchor, and open task to async presenter"
    )]
    fn spawn_widget_popover_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<ToolbarWidgetPopoverView>>>,
        open_gen: u64,
        parent_scale: f32,
        anchor_screen_px: Option<(i32, i32)>,
        fallback_origin: (Pixels, Pixels),
        popup_size: (f32, f32),
        area_px: PopupAreaPx,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let (popup_x, popup_y) = fallback_origin;
        let (popup_w, popup_h) = popup_size;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.widget_popover.open_gen != open_gen {
                        view.widget_popover.opening = false;
                        should_close = true;
                        return;
                    }
                    view.widget_popover.opening = false;
                    view.widget_popover.window = Some(handle);
                    view.widget_popover.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                    return;
                }
                let w_px = vetra_core::num::f32_to_i32((popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((popup_h * sf).round().max(1.0));
                let (target_left_px, target_top_px) = if let Some((ax_px, ay_px)) = anchor_screen_px
                {
                    let min_x = area_px.left;
                    let max_x = (area_px.right - w_px).max(min_x);
                    let min_y = area_px.top;
                    let max_y = (area_px.bottom - h_px).max(min_y);
                    (ax_px.clamp(min_x, max_x), ay_px.clamp(min_y, max_y))
                } else {
                    (
                        vetra_core::num::f32_to_i32((f32::from(popup_x) * sf).round()),
                        vetra_core::num::f32_to_i32((f32::from(popup_y) * sf).round()),
                    )
                };
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_left_px,
                    target_top_px,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, bg_test);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.widget_popover.open_gen == open_gen {
                        view.widget_popover.opening = false;
                        view.widget_popover.target = None;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open toolbar widget popover");
            }
        })
        .detach();
    }

    fn build_toolbar_context_menu_callbacks(
        clicked_item: Option<ToolbarItem>,
        is_reload_button: bool,
        can_reload_active: bool,
        reload_no_cache_hint: Option<SharedString>,
        cx: &Context<Self>,
    ) -> ToolbarContextMenuCallbacks {
        let weak_toggle = cx.entity().downgrade();
        let on_toggle = Rc::new(move |app: &mut App| {
            let weak = weak_toggle.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_toolbar_context_menu(false, cx);
                    if let Some(item) = clicked_item {
                        this.enter_customize_toolbar_for_item(item, cx);
                    } else {
                        this.set_customize_toolbar_active(!this.toolbar.customize_active, cx);
                    }
                });
            })
            .detach();
        });
        let reload_ignore_cache = is_reload_button.then(|| {
            let weak_reload = cx.entity().downgrade();
            let on_trigger = Rc::new(move |app: &mut App| {
                let weak = weak_reload.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_toolbar_context_menu(false, cx);
                        if let Some(active_id) = this.state.active_tab {
                            this.reload_or_load_tab_with_cache_mode(active_id, true, cx);
                        }
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>;
            ToolbarReloadActionSpec {
                enabled: can_reload_active,
                hint: reload_no_cache_hint,
                on_trigger,
            }
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| this.close_toolbar_context_menu(false, cx));
            })
            .detach();
        });
        ToolbarContextMenuCallbacks {
            on_toggle,
            reload_ignore_cache,
            on_dismiss,
        }
    }

    fn build_toolbar_panel_menu_spec(
        &self,
        panel_idx: ChromePanel,
        cx: &Context<Self>,
    ) -> Option<ToolbarPanelMenuSpec> {
        let panel = self.settings.panels.get(panel_idx)?;
        let edge = panel.edge;
        let edge_indices: Vec<usize> = self
            .settings
            .panels_on_edge(edge)
            .map(|(idx, _)| idx)
            .collect();
        let pos_in_edge = edge_indices.iter().position(|&idx| idx == panel_idx)?;
        let can_move_up = pos_in_edge > 0;
        let can_move_down = pos_in_edge + 1 < edge_indices.len();
        let other_edge = match edge {
            PanelEdge::Top => Some(PanelEdge::Bottom),
            PanelEdge::Bottom => Some(PanelEdge::Top),
            PanelEdge::Left => Some(PanelEdge::Right),
            PanelEdge::Right => Some(PanelEdge::Left),
        };
        let s = self.settings.language.strings();
        let move_to_other_edge_label = other_edge
            .filter(|&e| self.settings.panel_count_on_edge(e) < vetra_core::MAX_PANELS_PER_EDGE)
            .map(|e| match e {
                PanelEdge::Bottom => s.toolbar_panel_move_to_bottom,
                PanelEdge::Top => s.toolbar_panel_move_to_top,
                PanelEdge::Left => s.toolbar_panel_move_to_left,
                PanelEdge::Right => s.toolbar_panel_move_to_right,
            });
        let target_other_edge = other_edge.unwrap_or(PanelEdge::Bottom);
        Some(ToolbarPanelMenuSpec {
            is_vertical: edge.is_vertical(),
            auto_hide: panel.auto_hide,
            full_height: panel.full_height,
            can_move_up,
            can_move_down,
            move_to_other_edge_label,
            on_toggle_auto_hide: Self::make_panel_menu_action(
                move |this, cx| this.toggle_panel_auto_hide(panel_idx, cx),
                cx,
            ),
            on_toggle_full_height: Self::make_panel_menu_action(
                move |this, cx| this.toggle_panel_full_height(panel_idx, cx),
                cx,
            ),
            on_move_up: Self::make_panel_menu_action(
                move |this, cx| this.move_panel_within_edge(panel_idx, -1, cx),
                cx,
            ),
            on_move_down: Self::make_panel_menu_action(
                move |this, cx| this.move_panel_within_edge(panel_idx, 1, cx),
                cx,
            ),
            on_move_to_other_edge: Self::make_panel_menu_action(
                move |this, cx| this.move_panel_to_edge(panel_idx, target_other_edge, cx),
                cx,
            ),
        })
    }

    fn make_panel_menu_action(
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Rc<dyn Fn(&mut App)> {
        let w = cx.entity().downgrade();
        let action = Rc::new(action);
        Rc::new(move |app: &mut App| {
            let w = w.clone();
            let action = action.clone();
            app.spawn(async move |cx| {
                let _ = w.update(cx, |this, cx| {
                    this.close_toolbar_context_menu(false, cx);
                    action(this, cx);
                });
            })
            .detach();
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "computes context menu bounds from cursor, reload state, and panel menu flags"
    )]
    fn compute_toolbar_context_menu_geometry(
        &self,
        cursor_local: Point<Pixels>,
        customizing: bool,
        is_reload_button: bool,
        reload_no_cache_hint: Option<&str>,
        panel_actions: Option<&ToolbarPanelMenuSpec>,
        window: &Window,
        cx: &App,
    ) -> (f32, f32, Bounds<Pixels>, Option<(i32, i32)>, PopupAreaPx) {
        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let parent_scale = window.scale_factor();
        let has_panel_actions = panel_actions.is_some();
        let panel_other_edge_label = panel_actions.and_then(|spec| spec.move_to_other_edge_label);
        let popup_w = measure_toolbar_context_menu_width(
            self.settings.language,
            customizing,
            is_reload_button,
            reload_no_cache_hint,
            panel_other_edge_label,
            has_panel_actions,
            window,
        );
        let menu_kind = if let Some(spec) = panel_actions {
            ToolbarContextMenuKind::Panel {
                has_move_to_other_edge: spec.move_to_other_edge_label.is_some(),
                is_vertical: spec.is_vertical,
            }
        } else if is_reload_button {
            ToolbarContextMenuKind::ReloadIgnoreCache
        } else {
            ToolbarContextMenuKind::Default
        };
        let popup_h = toolbar_context_menu_height(menu_kind);
        let (local_x, local_y) = clamp_context_menu_origin(
            f32::from(cursor_local.x),
            f32::from(cursor_local.y),
            popup_w,
            popup_h,
            0.0,
            0.0,
            f32::from(parent_bounds.size.width),
            f32::from(parent_bounds.size.height),
        );
        let popup_x = parent_bounds.origin.x + px(local_x);
        let popup_y = parent_bounds.origin.y + px(local_y);
        let popup_bounds = bounds(point(popup_x, popup_y), size(px(popup_w), px(popup_h)));
        let anchor_screen_px = client_point_to_screen_px(
            raw_window_hwnd_usize(window),
            local_x,
            local_y,
            parent_scale,
        );
        let area_px = PopupAreaPx::from_logical_bounds(area_bounds, parent_scale);
        (popup_w, popup_h, popup_bounds, anchor_screen_px, area_px)
    }

    pub(super) fn open_toolbar_context_menu(
        &mut self,
        cursor_local: Point<Pixels>,
        target: Option<(ChromePanel, Option<usize>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_popup_window {
            return;
        }
        if self.toolbar.customize_active
            && let Some((panel, Some(index))) = target
        {
            if self.consume_same_widget_popover_toggle(panel, index, cx) {
                self.dismiss_all_popup_menus(cx);
                return;
            }
            self.open_toolbar_widget_popover(panel, index, Some(window), cx);
            return;
        }
        self.dismiss_all_popup_menus(cx);

        let customizing = self.toolbar.customize_active;
        let clicked_item = target.and_then(|(panel, opt_idx)| {
            opt_idx.and_then(|index| self.panel_items(panel).get(index).copied())
        });
        let panel_actions = if customizing {
            target.and_then(|(panel, _)| self.build_toolbar_panel_menu_spec(panel, cx))
        } else {
            None
        };
        let is_reload_button = !customizing && clicked_item == Some(ToolbarItem::Reload);
        let reload_no_cache_hint = is_reload_button
            .then(|| {
                self.settings
                    .shortcuts
                    .primary_display(ShortcutAction::ReloadTabIgnoreCache)
                    .map(SharedString::from)
            })
            .flatten();
        let can_reload_active = self.state.active_tab().is_some_and(|t| !t.is_internal());
        let (popup_w, popup_h, popup_bounds, anchor_screen_px, area_px) = self
            .compute_toolbar_context_menu_geometry(
                cursor_local,
                customizing,
                is_reload_button,
                reload_no_cache_hint.as_deref(),
                panel_actions.as_ref(),
                window,
                cx,
            );
        let (popup_x, popup_y) = (popup_bounds.origin.x, popup_bounds.origin.y);
        let parent_scale = window.scale_factor();
        let callbacks = Self::build_toolbar_context_menu_callbacks(
            clicked_item,
            is_reload_button,
            can_reload_active,
            reload_no_cache_hint,
            cx,
        );

        let animations_enabled = self.settings.animations;
        self.toolbar.context_menu_open_gen = self.toolbar.context_menu_open_gen.wrapping_add(1);
        let open_gen = self.toolbar.context_menu_open_gen;
        self.toolbar.context_menu_opening = true;
        self.bump_animation_pacing();
        cx.notify();
        let (palette, language, bg_test) = (
            self.ui_palette(),
            self.settings.language,
            is_background_test_mode(),
        );
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-toolbar-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    ToolbarContextMenuView::new(
                        &palette,
                        language,
                        customizing,
                        callbacks.reload_ignore_cache,
                        panel_actions,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        callbacks.on_toggle,
                        callbacks.on_dismiss,
                        win,
                        cx,
                    )
                })
            },
        );

        Self::spawn_toolbar_context_menu_present(
            open_task,
            open_gen,
            parent_scale,
            anchor_screen_px,
            (f32::from(popup_x), f32::from(popup_y)),
            (popup_w, popup_h),
            area_px,
            animations_enabled,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed popup geometry, anchor, and open task to async presenter"
    )]
    fn spawn_toolbar_context_menu_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<ToolbarContextMenuView>>>,
        open_gen: u64,
        parent_scale: f32,
        anchor_screen_px: Option<(i32, i32)>,
        fallback_logical_origin: (f32, f32),
        popup_size: (f32, f32),
        area_px: PopupAreaPx,
        animations_enabled: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let (popup_w, popup_h) = popup_size;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.toolbar.context_menu_open_gen != open_gen {
                        view.toolbar.context_menu_opening = false;
                        should_close = true;
                        return;
                    }
                    view.toolbar.context_menu_opening = false;
                    view.toolbar.context_menu_window = Some(handle);
                    view.toolbar.context_menu_hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                    return;
                }
                let spec = PopupPresentSpec {
                    popup_hwnd,
                    style: PopupHwndStyle::FramelessMenu { topmost: true },
                    anchor_screen_px,
                    fallback_logical_origin,
                    width_logical: popup_w,
                    height_logical: popup_h,
                    area_px,
                    scale_factor: sf,
                    slide_offset_px: crate::dialogs::MENU_POPUP_SLIDE_OFFSET_PX,
                    animations_enabled,
                    background_test: bg_test,
                };
                let (target_left_px, target_top_px) = prepare_popup_hwnd_for_enter(&spec);
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                present_prepared_popup_hwnd(&spec);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.toolbar.context_menu_open_gen == open_gen {
                        view.toolbar.context_menu_opening = false;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open toolbar context menu");
            }
        })
        .detach();
    }
}

type MenuWidgetCallbacks = (
    Option<Rc<dyn Fn(vetra_core::MenuButtonIcon, &mut App)>>,
    Option<Rc<dyn Fn(bool, &mut App)>>,
    Option<Rc<dyn Fn(bool, &mut App)>>,
);

type TabStripWidgetCallbacks = (
    Option<Rc<dyn Fn(u16, bool, &mut App)>>,
    Option<Rc<dyn Fn(u16, bool, &mut App)>>,
    Option<Rc<dyn Fn(vetra_core::TabAudioIconPosition, &mut App)>>,
    Option<Rc<dyn Fn(&mut App)>>,
);

pub(in crate::window) fn compute_widget_popover_origin(
    edge: vetra_core::PanelEdge,
    item_bounds: Bounds<Pixels>,
    popup_w: f32,
    popup_h: f32,
) -> (f32, f32) {
    let left = f32::from(item_bounds.origin.x);
    let top = f32::from(item_bounds.origin.y);
    let width = f32::from(item_bounds.size.width);
    let height = f32::from(item_bounds.size.height);
    match edge {
        vetra_core::PanelEdge::Top => (
            left + width * 0.5 - popup_w * 0.5,
            top + height + WIDGET_POPOVER_GAP_BELOW_ITEM_PX,
        ),
        vetra_core::PanelEdge::Bottom => (
            left + width * 0.5 - popup_w * 0.5,
            top - popup_h - WIDGET_POPOVER_GAP_BELOW_ITEM_PX,
        ),
        vetra_core::PanelEdge::Left => (left + width + WIDGET_POPOVER_GAP_BELOW_ITEM_PX, top),
        vetra_core::PanelEdge::Right => (left - popup_w - WIDGET_POPOVER_GAP_BELOW_ITEM_PX, top),
    }
}

pub(in crate::window) struct CustomizeBarAnchor {
    pub(in crate::window) local_origin: (f32, f32),
    pub(in crate::window) clamped_size: (f32, f32),
    pub(in crate::window) target_px: (i32, i32),
    pub(in crate::window) anchor: (i32, i32, i32, i32, f32),
}

type PaletteStartDragCallback = Rc<dyn Fn(ToolbarItem, &mut App)>;

struct CustomizeToolbarBarCallbacks {
    start_drag: PaletteStartDragCallback,
    undo: Rc<dyn Fn(&mut App)>,
    redo: Rc<dyn Fn(&mut App)>,
    reset: Rc<dyn Fn(&mut App)>,
    cancel: Rc<dyn Fn(&mut App)>,
    done: Rc<dyn Fn(&mut App)>,
}

struct ToolbarContextMenuCallbacks {
    on_toggle: Rc<dyn Fn(&mut App)>,
    reload_ignore_cache: Option<ToolbarReloadActionSpec>,
    on_dismiss: Rc<dyn Fn(&mut App)>,
}
