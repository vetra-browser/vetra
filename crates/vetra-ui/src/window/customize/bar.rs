use gpui::{
    App, AppContext, Bounds, Context, Pixels, Window, WindowHandle, bounds, point, px, size,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::Instant;
use tracing::warn;
use vetra_core::{Language, ToolbarItem};

use super::{CustomizeParentViewport, CustomizeViewportScrimInput};
use crate::dialogs::{
    CustomizePaletteLayout, CustomizeToolbarBarView, MenuButtonIconConfig,
    compute_customize_palette_layout,
};
use crate::platform::{
    CUSTOMIZE_SCRIM_ALPHA, DimmingScrimInput, ModalScrimGeometry, StagedCustomizeOverlaySync,
    clear_staged_customize_overlay_sync, client_point_to_screen_px,
    configure_owned_floating_panel_hwnd_hidden, destroy_dimming_scrim_hwnd,
    ensure_dimming_scrim_hwnd, is_background_test_mode, present_dimming_scrim_hwnd_below,
    raw_window_hwnd_usize, remove_gpui_window_cleanly, set_dimming_scrim_passthrough,
    show_noactivate_popup_hwnd, stage_customize_overlay_sync,
};
use crate::toolbar_drag::available_palette_items_with_active_drag;
use crate::widgets::UiPalette;
use crate::window::{
    CustomizeParentGeometryKey, VetraWindow, is_toolbar_layout_default,
    popup_overlay_window_options,
};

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

    pub(super) fn finish_closing_customize_bar_immediately(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn close_customize_toolbar_bar(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn dismiss_customize_toolbar_bar(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn effective_customize_palette_items(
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

    pub(super) fn cached_or_raw_window_hwnd(&self, window: &Window) -> usize {
        let cached = self.window_hwnd.load(Ordering::Relaxed);
        if cached != 0 {
            cached
        } else {
            raw_window_hwnd_usize(window)
        }
    }

    pub(super) fn effective_chrome_bottom_y(&self) -> f32 {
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

    pub(in crate::window) fn sync_customize_toolbar_bar_window(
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
}
