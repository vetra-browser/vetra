use gpui::{AppContext, Bounds, Context, Pixels, Window, bounds, point, px, size};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::Instant;
use vetra_core::{Language, PanelEdge};

use super::CustomizeParentViewport;
use crate::dialogs::{EmptyEdgeHintSnapshot, EmptyEdgeHintsOverlayView};
use crate::fullscreen_anim;
use crate::platform::{
    DimmingScrimInput, ModalScrimGeometry, client_point_to_screen_px,
    compute_customize_scrim_geometry_4_edges, configure_edge_hints_overlay_hwnd,
    destroy_dimming_scrim_hwnd, ensure_dimming_scrim_hwnd, flush_staged_customize_overlay_syncs,
    hide_drag_ghost_hwnd, is_background_test_mode, query_hwnd_client_logical_size,
    query_modal_scrim_geometry, raw_window_hwnd_usize, remove_gpui_window_cleanly,
    set_dimming_scrim_opacity_factor,
};
use crate::widgets::UiPalette;
use crate::window::{VetraWindow, popup_overlay_window_options};

#[derive(Clone, Copy)]
pub(in crate::window) struct CustomizeViewportScrimInput {
    pub(in crate::window) owner_hwnd_raw: usize,
    pub(in crate::window) window_bounds: Bounds<Pixels>,
    pub(in crate::window) viewport_size: gpui::Size<Pixels>,
    pub(in crate::window) scale: f32,
    pub(in crate::window) viewport_bounds: Bounds<Pixels>,
    pub(in crate::window) startup_system_window_frame: bool,
    pub(in crate::window) is_fullscreen: bool,
}

pub(in crate::window) struct CustomizeScrimPrepaintSync {
    pub(in crate::window) owner_hwnd_raw: usize,
    pub(in crate::window) bar_hwnd_raw: usize,
    pub(in crate::window) scrim_hwnd_raw: usize,
    pub(in crate::window) scrim_factor: u8,
    pub(in crate::window) startup_system_window_frame: bool,
    pub(in crate::window) is_fullscreen: bool,
    pub(in crate::window) background_test: bool,
    pub(in crate::window) scrim_last_rect: Rc<Cell<Option<ModalScrimGeometry>>>,
    pub(in crate::window) overlay_sync_scheduled: Rc<Cell<bool>>,
}

impl VetraWindow {
    pub(in crate::window) fn current_customize_scrim_factor(&self) -> u8 {
        self.toolbar.scrim_motion.as_ref().map_or(255, |m| {
            vetra_core::num::f32_to_u8((m.opacity() * 255.0).round().clamp(0.0, 255.0))
        })
    }

    fn current_closing_customize_scrim_factor(&self) -> u8 {
        self.toolbar.closing_scrim_motion.as_ref().map_or(0, |m| {
            vetra_core::num::f32_to_u8((m.opacity() * 255.0).round().clamp(0.0, 255.0))
        })
    }

    pub(in crate::window) fn prepare_and_step_customize_scrim(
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

    pub(super) fn close_empty_edge_hints_overlay(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn sync_empty_edge_hints_overlay(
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

    pub(super) fn sample_customize_parent_viewport(
        &self,
        window: &Window,
    ) -> CustomizeParentViewport {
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

    pub(in crate::window) fn compute_customize_scrim_geometry_for_viewport_bounds(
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

    pub(in crate::window) fn build_customize_scrim_prepaint_sync(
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

    pub(super) fn compute_customize_toolbar_scrim_geometry(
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

    pub(super) fn schedule_customize_overlay_flush(&self, cx: &Context<Self>) {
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
}
