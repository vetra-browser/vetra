use super::super::render_chrome::{
    ChromePanelRenderOptions, SIDE_PANEL_COLLAPSED_WIDTH_PX, VerticalTabStripRenderOptions,
};
use super::super::*;
use super::ChromeFrameMetrics;
use crate::fullscreen_anim::PhysicalRect;
use crate::platform::configure_owned_floating_panel_hwnd;

pub(in crate::window) const SIDE_PANEL_OVERLAY_SHADOW_PAD_PX: f32 = 24.0;
const SIDE_PANEL_OVERLAY_SHADOW_CASTER_WIDTH_PX: f32 = 48.0;
pub(in crate::window) const SIDE_PANEL_HOVER_EXPAND_DELAY: Duration = Duration::from_millis(150);
pub(in crate::window) const SIDE_PANEL_HOVER_COLLAPSE_DELAY: Duration = Duration::from_millis(300);
const WINDOW_CORNER_RADIUS_LOGICAL_PX: f32 = 8.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(in crate::window) struct SidePanelOverlayFrameClip {
    pub(in crate::window) inset_top: f32,
    pub(in crate::window) inset_bottom: f32,
    pub(in crate::window) inset_left: f32,
    pub(in crate::window) inset_right: f32,
    pub(in crate::window) radius_tl: f32,
    pub(in crate::window) radius_tr: f32,
    pub(in crate::window) radius_bl: f32,
    pub(in crate::window) radius_br: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "models independent window-frame state flags for corner clipping"
)]
pub(in crate::window) struct SidePanelOverlayFrameClipInput {
    pub(in crate::window) edge: PanelEdge,
    pub(in crate::window) top_logical: f32,
    pub(in crate::window) bottom_logical: f32,
    pub(in crate::window) viewport_h: f32,
    pub(in crate::window) base_offset_px: f32,
    pub(in crate::window) scale: f32,
    pub(in crate::window) rounded_window_frame: bool,
    pub(in crate::window) system_window_frame: bool,
    pub(in crate::window) is_maximized: bool,
    pub(in crate::window) is_fullscreen: bool,
}

pub(in crate::window) fn compute_side_panel_overlay_frame_clip(
    input: SidePanelOverlayFrameClipInput,
) -> SidePanelOverlayFrameClip {
    if !input.rounded_window_frame || input.is_maximized || input.is_fullscreen {
        return SidePanelOverlayFrameClip::default();
    }
    let scale = sanitize_scale_factor(input.scale);
    let border_logical = scale.round().max(1.0) / scale;
    let inner_radius = (WINDOW_CORNER_RADIUS_LOGICAL_PX - border_logical).max(0.0);

    let touches_left = input.edge == PanelEdge::Left && input.base_offset_px <= 0.5;
    let touches_right = input.edge == PanelEdge::Right && input.base_offset_px <= 0.5;
    let touches_top = input.top_logical <= 0.5;
    let touches_bottom = (input.viewport_h - input.bottom_logical) <= 0.5;
    let top_rounded_edge = touches_top && !input.system_window_frame;

    SidePanelOverlayFrameClip {
        inset_top: if top_rounded_edge {
            border_logical
        } else {
            0.0
        },
        inset_bottom: if touches_bottom { border_logical } else { 0.0 },
        inset_left: if touches_left { border_logical } else { 0.0 },
        inset_right: if touches_right { border_logical } else { 0.0 },
        radius_tl: if top_rounded_edge && touches_left {
            inner_radius
        } else {
            0.0
        },
        radius_tr: if top_rounded_edge && touches_right {
            inner_radius
        } else {
            0.0
        },
        radius_bl: if touches_bottom && touches_left {
            inner_radius
        } else {
            0.0
        },
        radius_br: if touches_bottom && touches_right {
            inner_radius
        } else {
            0.0
        },
    }
}

pub(in crate::window) fn side_hover_dwell_ready(
    hovered: bool,
    current_phase: f32,
    entered_at: Option<Instant>,
    left_at: Option<Instant>,
    now: Instant,
    any_popup_open: bool,
) -> bool {
    if hovered {
        if current_phase > 0.005 {
            return true;
        }
        if any_popup_open {
            return false;
        }
        return entered_at
            .is_some_and(|t| now.saturating_duration_since(t) >= SIDE_PANEL_HOVER_EXPAND_DELAY);
    }
    if current_phase > 0.005 {
        return left_at
            .is_some_and(|t| now.saturating_duration_since(t) < SIDE_PANEL_HOVER_COLLAPSE_DELAY);
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::window) struct SidePanelOverlayLayoutInput {
    pub(in crate::window) edge: PanelEdge,
    pub(in crate::window) client_origin_px: (i32, i32),
    pub(in crate::window) viewport_w: f32,
    pub(in crate::window) viewport_h: f32,
    pub(in crate::window) scale: f32,
    pub(in crate::window) top_chrome_bottom_y: f32,
    pub(in crate::window) real_bottom_chrome_top_y: Option<f32>,
    pub(in crate::window) measured_y_bounds: Option<(f32, f32)>,
    pub(in crate::window) full_height: bool,
    pub(in crate::window) base_offset_px: f32,
    pub(in crate::window) expanded_width_px: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::window) struct SidePanelOverlayGeometry {
    pub(in crate::window) rect: PhysicalRect,
    pub(in crate::window) left_logical: f32,
    pub(in crate::window) top_logical: f32,
    pub(in crate::window) bottom_logical: f32,
    pub(in crate::window) width_logical: f32,
    pub(in crate::window) height_logical: f32,
}

pub(in crate::window) fn compute_side_panel_overlay_geometry(
    input: SidePanelOverlayLayoutInput,
) -> SidePanelOverlayGeometry {
    let scale = sanitize_scale_factor(input.scale);
    let (top_logical, bottom_logical) = if input.full_height {
        (0.0, input.viewport_h.max(0.0))
    } else if let Some((top, bottom)) = input.measured_y_bounds {
        let clamped_top = top.max(0.0);
        (clamped_top, bottom.max(clamped_top))
    } else {
        let top = input.top_chrome_bottom_y.max(0.0);
        let bottom = input
            .real_bottom_chrome_top_y
            .unwrap_or(input.viewport_h)
            .max(top);
        (top, bottom)
    };
    let height_logical = (bottom_logical - top_logical).max(1.0);
    let width_logical = (input.expanded_width_px + SIDE_PANEL_OVERLAY_SHADOW_PAD_PX).max(1.0);
    let left_logical = match input.edge {
        PanelEdge::Right => (input.viewport_w - input.base_offset_px - width_logical).max(0.0),
        _ => input.base_offset_px.max(0.0),
    };
    let left_px =
        input.client_origin_px.0 + vetra_core::num::f32_to_i32((left_logical * scale).round());
    let top_px =
        input.client_origin_px.1 + vetra_core::num::f32_to_i32((top_logical * scale).round());
    let width_px = vetra_core::num::f32_to_i32((width_logical * scale).round().max(1.0));
    let height_px = vetra_core::num::f32_to_i32((height_logical * scale).round().max(1.0));
    SidePanelOverlayGeometry {
        rect: PhysicalRect {
            left: left_px,
            top: top_px,
            width: width_px,
            height: height_px,
        },
        left_logical,
        top_logical,
        bottom_logical,
        width_logical,
        height_logical,
    }
}

pub(in crate::window) fn side_overlay_pointer_inside(
    edge: PanelEdge,
    mx: f32,
    overlay_w: f32,
    current_w: f32,
    expanded_w: f32,
    already_hovered: bool,
) -> bool {
    let hover_w = if already_hovered {
        expanded_w.max(current_w)
    } else {
        current_w
    };
    if edge == PanelEdge::Left {
        mx >= -2.0 && mx <= hover_w + 4.0
    } else {
        mx >= (overlay_w - hover_w - 4.0).max(-2.0) && mx <= overlay_w + 2.0
    }
}

pub(in crate::window) const fn should_use_side_panel_overlay(
    edge: PanelEdge,
    auto_hide: bool,
    customize_active: bool,
) -> bool {
    edge.is_vertical() && auto_hide && !customize_active
}

pub(in crate::window) struct SidePanelOverlayView {
    parent: gpui::Entity<VetraWindow>,
    edge: PanelEdge,
    _parent_sub: gpui::Subscription,
}

impl SidePanelOverlayView {
    pub(in crate::window) fn new(
        parent: gpui::Entity<VetraWindow>,
        edge: PanelEdge,
        cx: &mut Context<Self>,
    ) -> Self {
        let parent_sub = cx.observe(&parent, |_, _, cx| cx.notify());
        Self {
            parent,
            edge,
            _parent_sub: parent_sub,
        }
    }
}

impl Render for SidePanelOverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let edge = self.edge;
        self.parent
            .update(cx, |parent_view, parent_cx| {
                parent_view.render_side_panel_overlay_content(edge, window, parent_cx)
            })
            .into_any_element()
    }
}

struct SidePanelOverlayPlan {
    panel_indices: Vec<usize>,
    full_height: bool,
    base_offset_px: f32,
    expanded_width_px: f32,
    should_show: bool,
}

struct BuiltSidePanelOverlay {
    panels: Vec<AnyElement>,
    total_current_w: f32,
    max_phase: f32,
    outer_resize_spec: Option<(String, f32, bool)>,
}

struct SideOverlaySyncHost {
    any_popup_open: bool,
    owner_hwnd: usize,
    vp_w: f32,
    vp_h: f32,
    scale: f32,
    client_origin_px: (i32, i32),
    is_maximized: bool,
    visual_fullscreen: bool,
}

impl VetraWindow {
    fn side_panel_overlay_slot(&self, edge: PanelEdge) -> &state::SidePanelOverlaySlot {
        if edge == PanelEdge::Left {
            &self.chrome_metrics.left_overlay
        } else {
            &self.chrome_metrics.right_overlay
        }
    }

    pub(in crate::window) fn is_side_panel_overlay_visible(&self, edge: PanelEdge) -> bool {
        edge.is_vertical() && self.side_panel_overlay_slot(edge).visible
    }

    fn side_panel_overlay_slot_mut(&mut self, edge: PanelEdge) -> &mut state::SidePanelOverlaySlot {
        if edge == PanelEdge::Left {
            &mut self.chrome_metrics.left_overlay
        } else {
            &mut self.chrome_metrics.right_overlay
        }
    }

    fn compute_side_panel_overlay_plan(
        &self,
        edge: PanelEdge,
        any_popup_open: bool,
    ) -> Option<SidePanelOverlayPlan> {
        if !edge.is_vertical() || self.toolbar.customize_active {
            return None;
        }
        let mut panel_indices = Vec::new();
        let mut full_height = false;
        let mut base_offset_px = 0.0_f32;
        let mut expanded_width_px = 0.0_f32;
        let mut should_show = false;
        let mut seen_auto_hide = false;

        let panels: Vec<(usize, &vetra_core::ChromePanelConfig)> =
            self.settings.panels_on_edge(edge).collect();
        let ordered: Box<dyn Iterator<Item = &(usize, &vetra_core::ChromePanelConfig)>> =
            if edge == PanelEdge::Right {
                Box::new(panels.iter().rev())
            } else {
                Box::new(panels.iter())
            };

        for &(idx, panel) in ordered {
            let collapsing_inline = self
                .chrome_metrics
                .side_panels_collapsing_from_customize
                .contains(&panel.id);
            if panel.auto_hide && !collapsing_inline {
                let phase = self
                    .chrome_metrics
                    .panel_slides
                    .get(&panel.id)
                    .map_or(0.0, crate::motion::TabBarSlideState::phase);
                let target_visible =
                    self.is_panel_target_visible(panel, any_popup_open, Instant::now());
                let collapsed_by_bbar =
                    super::super::bookmarks_bar::should_collapse_panel_for_hidden_bookmarks_bar(
                        panel,
                        self.toolbar.customize_active,
                        self.is_bookmarks_bar_currently_visible(),
                    );
                if collapsed_by_bbar && phase <= 0.005 && !target_visible {
                    continue;
                }
                seen_auto_hide = true;
                panel_indices.push(idx);
                if panel.full_height {
                    full_height = true;
                }
                expanded_width_px += f32::from(panel.resolved_width_px());
                if phase > 0.005 || target_visible {
                    should_show = true;
                }
            } else if !seen_auto_hide {
                let phase = self
                    .chrome_metrics
                    .panel_slides
                    .get(&panel.id)
                    .map_or(1.0, crate::motion::TabBarSlideState::phase);
                let expanded_w = f32::from(panel.resolved_width_px());
                if collapsing_inline {
                    base_offset_px += SIDE_PANEL_COLLAPSED_WIDTH_PX
                        + (expanded_w - SIDE_PANEL_COLLAPSED_WIDTH_PX) * phase;
                } else {
                    base_offset_px += expanded_w * phase;
                }
            }
        }
        if edge == PanelEdge::Right {
            panel_indices.reverse();
        }
        if panel_indices.is_empty() {
            return None;
        }
        Some(SidePanelOverlayPlan {
            panel_indices,
            full_height,
            base_offset_px,
            expanded_width_px,
            should_show,
        })
    }

    pub(in crate::window) fn effective_side_hover_edge_x(
        &self,
        edge: PanelEdge,
        viewport_width: f32,
        base_edge_x: Option<f32>,
    ) -> Option<f32> {
        if !edge.is_vertical() || self.toolbar.customize_active {
            return base_edge_x;
        }
        let mut base_fixed_w = 0.0_f32;
        let mut active_overlay_w = 0.0_f32;
        let mut has_active_overlay = false;
        for (_, panel) in self.settings.panels_on_edge(edge) {
            if panel.auto_hide
                && !self
                    .chrome_metrics
                    .side_panels_collapsing_from_customize
                    .contains(&panel.id)
            {
                let phase = self
                    .chrome_metrics
                    .panel_slides
                    .get(&panel.id)
                    .map_or(0.0, crate::motion::TabBarSlideState::phase);
                let rail_phase = self
                    .chrome_metrics
                    .panel_rail_slides
                    .get(&panel.id)
                    .map_or(1.0, crate::motion::TabBarSlideState::phase);
                if phase > 0.005 {
                    has_active_overlay = true;
                    let expanded_w = f32::from(panel.resolved_width_px());
                    let cur_w = SIDE_PANEL_COLLAPSED_WIDTH_PX
                        + (expanded_w - SIDE_PANEL_COLLAPSED_WIDTH_PX) * phase;
                    // While expanding or hovered, keep the hover band wide enough to cover the
                    // full expanded width so moving the cursor onto the sliding panel never drops
                    // hover mid-animation.
                    let is_hovered = match edge {
                        PanelEdge::Left => self.chrome_metrics.pointer_near_left,
                        PanelEdge::Right => self.chrome_metrics.pointer_near_right,
                        _ => false,
                    };
                    active_overlay_w += if is_hovered { expanded_w } else { cur_w };
                } else if rail_phase > 0.005 {
                    active_overlay_w += SIDE_PANEL_COLLAPSED_WIDTH_PX * rail_phase;
                }
            } else {
                let phase = self
                    .chrome_metrics
                    .panel_slides
                    .get(&panel.id)
                    .map_or(1.0, crate::motion::TabBarSlideState::phase);
                base_fixed_w += f32::from(panel.resolved_width_px()) * phase;
            }
        }
        if !has_active_overlay {
            return base_edge_x;
        }
        let total_w = base_fixed_w + active_overlay_w;
        match edge {
            PanelEdge::Left => Some(base_edge_x.map_or(total_w, |b| b.max(total_w))),
            PanelEdge::Right => {
                let overlay_left = (viewport_width - total_w).max(0.0);
                Some(base_edge_x.map_or(overlay_left, |b| b.min(overlay_left)))
            }
            _ => base_edge_x,
        }
    }

    pub(in crate::window) fn build_side_and_bottom_edge_geometry(
        &self,
        viewport_width: f32,
        viewport_height: f32,
    ) -> SideAndBottomEdgeGeometry {
        let base_left = *self.chrome_metrics.left_chrome_right_x.borrow();
        let base_right = *self.chrome_metrics.right_chrome_left_x.borrow();
        SideAndBottomEdgeGeometry {
            viewport_width,
            viewport_height,
            top_chrome_bottom_y: *self.chrome_metrics.expanded_chrome_bottom_y.borrow(),
            bottom_chrome_top_y: *self.chrome_metrics.bottom_chrome_top_y.borrow(),
            real_bottom_chrome_top_y: *self.chrome_metrics.real_bottom_chrome_top_y.borrow(),
            left_chrome_right_x: self.effective_side_hover_edge_x(
                PanelEdge::Left,
                viewport_width,
                base_left,
            ),
            right_chrome_left_x: self.effective_side_hover_edge_x(
                PanelEdge::Right,
                viewport_width,
                base_right,
            ),
            left_full_height: self.settings.has_full_height_panel_on_edge(PanelEdge::Left),
            right_full_height: self
                .settings
                .has_full_height_panel_on_edge(PanelEdge::Right),
        }
    }

    pub(in crate::window) fn close_side_panel_overlay(
        &mut self,
        edge: PanelEdge,
        cx: &mut Context<Self>,
    ) {
        let slot = self.side_panel_overlay_slot_mut(edge);
        slot.opening = false;
        slot.hwnd = 0;
        slot.visible = false;
        slot.last_rect = None;
        if let Some(handle) = slot.window.take() {
            remove_gpui_window_handle_cleanly(handle, cx);
        }
    }

    pub(in crate::window) fn close_side_panel_overlays(&mut self, cx: &mut Context<Self>) {
        self.close_side_panel_overlay(PanelEdge::Left, cx);
        self.close_side_panel_overlay(PanelEdge::Right, cx);
    }

    fn sync_side_panel_overlay_edge(
        &mut self,
        edge: PanelEdge,
        host: &SideOverlaySyncHost,
        cx: &mut Context<Self>,
    ) {
        let Some(plan) = self.compute_side_panel_overlay_plan(edge, host.any_popup_open) else {
            self.close_side_panel_overlay(edge, cx);
            return;
        };
        if !plan.should_show {
            let slot = self.side_panel_overlay_slot_mut(edge);
            if slot.visible {
                slot.visible = false;
                let hwnd = slot.hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        hide_drag_ghost_hwnd(hwnd);
                    })
                    .detach();
            }
            return;
        }

        let measured_y_bounds = if edge == PanelEdge::Left {
            *self.chrome_metrics.left_chrome_y_bounds.borrow()
        } else {
            *self.chrome_metrics.right_chrome_y_bounds.borrow()
        };
        let geom = compute_side_panel_overlay_geometry(SidePanelOverlayLayoutInput {
            edge,
            client_origin_px: host.client_origin_px,
            viewport_w: host.vp_w,
            viewport_h: host.vp_h,
            scale: host.scale,
            top_chrome_bottom_y: *self.chrome_metrics.expanded_chrome_bottom_y.borrow(),
            real_bottom_chrome_top_y: *self.chrome_metrics.real_bottom_chrome_top_y.borrow(),
            measured_y_bounds,
            full_height: plan.full_height,
            base_offset_px: plan.base_offset_px,
            expanded_width_px: plan.expanded_width_px,
        });
        let frame_clip = compute_side_panel_overlay_frame_clip(SidePanelOverlayFrameClipInput {
            edge,
            top_logical: geom.top_logical,
            bottom_logical: geom.bottom_logical,
            viewport_h: host.vp_h,
            base_offset_px: plan.base_offset_px,
            scale: host.scale,
            rounded_window_frame: cfg!(target_os = "windows"),
            system_window_frame: self.startup_system_window_frame,
            is_maximized: host.is_maximized,
            is_fullscreen: host.visual_fullscreen,
        });
        let slot = self.side_panel_overlay_slot_mut(edge);
        slot.frame_clip = frame_clip;
        slot.last_origin_logical = (geom.left_logical, geom.top_logical);

        if let Some(existing) = slot.window {
            let _ = existing.update(cx, |_, win, _| win.refresh());
            let slot = self.side_panel_overlay_slot_mut(edge);
            let needs_reposition = !slot.visible || slot.last_rect != Some(geom.rect);
            if needs_reposition {
                slot.visible = true;
                slot.last_rect = Some(geom.rect);
                let hwnd = slot.hwnd;
                let owner_hwnd = host.owner_hwnd;
                let scale = host.scale;
                let w_log = geom.width_logical;
                let h_log = geom.height_logical;
                cx.foreground_executor()
                    .spawn(async move {
                        configure_owned_floating_panel_hwnd(
                            hwnd,
                            owner_hwnd,
                            geom.rect.left,
                            geom.rect.top,
                            w_log,
                            h_log,
                            scale,
                            false,
                        );
                    })
                    .detach();
            }
            return;
        }

        if self.side_panel_overlay_slot(edge).opening {
            return;
        }
        self.spawn_side_panel_overlay(edge, host.owner_hwnd, host.scale, geom, cx);
    }

    pub(super) fn sync_side_panel_overlays(
        &mut self,
        visual_fullscreen: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if visual_fullscreen || self.toolbar.customize_active || is_background_test_mode() {
            self.close_side_panel_overlays(cx);
            return;
        }
        let owner_hwnd = self.window_hwnd.load(Ordering::Relaxed);
        let vp_size = window.viewport_size();
        let scale = sanitize_scale_factor(window.scale_factor());
        let win_bounds = window.bounds();
        let client_origin_px = client_point_to_screen_px(owner_hwnd, 0.0, 0.0, scale)
            .unwrap_or_else(|| {
                (
                    vetra_core::num::f32_to_i32((f32::from(win_bounds.origin.x) * scale).round()),
                    vetra_core::num::f32_to_i32((f32::from(win_bounds.origin.y) * scale).round()),
                )
            });
        let host = SideOverlaySyncHost {
            any_popup_open: self.is_any_popup_menu_open(cx),
            owner_hwnd,
            vp_w: f32::from(vp_size.width),
            vp_h: f32::from(vp_size.height),
            scale,
            client_origin_px,
            is_maximized: window.is_maximized(),
            visual_fullscreen,
        };

        for edge in [PanelEdge::Left, PanelEdge::Right] {
            self.sync_side_panel_overlay_edge(edge, &host, cx);
        }
    }

    fn spawn_side_panel_overlay(
        &mut self,
        edge: PanelEdge,
        owner_hwnd: usize,
        scale: f32,
        geom: SidePanelOverlayGeometry,
        cx: &mut Context<Self>,
    ) {
        self.side_panel_overlay_slot_mut(edge).opening = true;
        let popup_bounds = bounds(
            point(
                px(vetra_core::num::i32_to_f32(geom.rect.left) / scale),
                px(vetra_core::num::i32_to_f32(geom.rect.top) / scale),
            ),
            size(px(geom.width_logical), px(geom.height_logical)),
        );
        let parent_entity = cx.entity();
        let weak_this = parent_entity.downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = open_task_cx.update(|app| {
                app.open_window(
                    popup_overlay_window_options(
                        popup_bounds,
                        "vetra-side-panel-overlay",
                        false,
                        None,
                    ),
                    move |_win, cx| cx.new(|cx| SidePanelOverlayView::new(parent_entity, edge, cx)),
                )
            });
            let Ok(handle) = opened.await else {
                let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                    view.side_panel_overlay_slot_mut(edge).opening = false;
                });
                return;
            };
            let popup_hwnd = open_task_cx.update(|app| {
                handle
                    .update(app, |_, win, _| raw_window_hwnd_usize(win))
                    .unwrap_or(0)
            });
            let present = weak_this
                .update(&mut open_task_cx.clone(), |view, cx| {
                    let any_popup_open = view.is_any_popup_menu_open(cx);
                    let plan = view.compute_side_panel_overlay_plan(edge, any_popup_open);
                    let discard =
                        plan.is_none() || view.visual_fullscreen() || view.toolbar.customize_active;
                    view.side_panel_overlay_slot_mut(edge).opening = false;
                    if discard {
                        remove_gpui_window_handle_cleanly(handle, cx);
                        return None;
                    }
                    let slot = view.side_panel_overlay_slot_mut(edge);
                    slot.window = Some(handle);
                    slot.hwnd = popup_hwnd;
                    let should_show = plan.is_some_and(|p| p.should_show);
                    slot.visible = should_show;
                    slot.last_rect = should_show.then_some(geom.rect);
                    slot.last_origin_logical = (geom.left_logical, geom.top_logical);
                    Some(should_show)
                })
                .ok()
                .flatten();

            match present {
                Some(true) => {
                    configure_owned_floating_panel_hwnd_hidden(
                        popup_hwnd,
                        owner_hwnd,
                        geom.rect.left,
                        geom.rect.top,
                        geom.width_logical,
                        geom.height_logical,
                        scale,
                        false,
                    );
                    open_task_cx.update(|app| {
                        let _ = handle.update(app, |_, win, _| win.refresh());
                    });
                    show_noactivate_popup_hwnd(popup_hwnd, false, false);
                }
                Some(false) => {
                    configure_owned_floating_panel_hwnd_hidden(
                        popup_hwnd,
                        owner_hwnd,
                        geom.rect.left,
                        geom.rect.top,
                        geom.width_logical,
                        geom.height_logical,
                        scale,
                        false,
                    );
                }
                None => {}
            }
        })
        .detach();
    }

    fn build_side_panel_overlay_panels(
        &self,
        edge: PanelEdge,
        panel_indices: &[usize],
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> BuiltSidePanelOverlay {
        let mut total_current_w = 0.0_f32;
        let mut max_phase = 0.0_f32;
        let mut rendered_panels: Vec<AnyElement> = Vec::with_capacity(panel_indices.len());
        let mut outer_resize_spec: Option<(String, f32, bool)> = None;

        for (i, &panel_idx) in panel_indices.iter().enumerate() {
            let Some(panel_cfg) = self.settings.panels.get(panel_idx).cloned() else {
                continue;
            };
            let (phase, settled) = self
                .chrome_metrics
                .panel_slides
                .get(&panel_cfg.id)
                .map_or((1.0, true), |s| (s.phase(), s.is_settled()));
            max_phase = max_phase.max(phase);
            let expanded_w = f32::from(panel_cfg.resolved_width_px());
            let current_w = SIDE_PANEL_COLLAPSED_WIDTH_PX
                + (expanded_w - SIDE_PANEL_COLLAPSED_WIDTH_PX) * phase;
            total_current_w += current_w;
            let side_collapsed = phase < 0.15;

            let is_outermost = if edge == PanelEdge::Left {
                i + 1 == panel_indices.len()
            } else {
                i == 0
            };
            if is_outermost {
                outer_resize_spec = Some((panel_cfg.id.clone(), expanded_w, side_collapsed));
            }

            let tab_strip_el = panel_cfg.items.contains(&ToolbarItem::TabStrip).then(|| {
                self.render_vertical_tab_strip_widget(
                    &VerticalTabStripRenderOptions {
                        panel_id: &panel_cfg.id,
                        collapsed: side_collapsed,
                        expand_phase: phase,
                        current_panel_width_px: current_w,
                        record_bounds: true,
                        scale_factor: metrics.scale_factor,
                        now: metrics.now,
                        reduce_motion: metrics.reduce_motion,
                    },
                    window,
                    cx,
                )
            });
            let options = ChromePanelRenderOptions {
                is_topmost_visible_panel: false,
                panel_settled: settled,
                side_panel_width_px: Some(current_w),
                side_collapsed,
                side_expand_phase: phase,
                scale_factor: metrics.scale_factor,
                now: metrics.now,
                reduce_motion: metrics.reduce_motion,
            };
            let mut panel_el =
                self.render_chrome_panel(panel_idx, tab_strip_el, &options, window, cx);
            let drag_active = self.is_any_chrome_drag_active();
            if !is_outermost
                && Self::should_render_side_panel_resize_handle(true, side_collapsed, drag_active)
            {
                panel_el = panel_el.child(self.render_side_panel_resize_handle(
                    panel_cfg.id.clone(),
                    edge,
                    expanded_w,
                    false,
                    cx,
                ));
            }
            rendered_panels.push(panel_el.into_any_element());
        }
        BuiltSidePanelOverlay {
            panels: rendered_panels,
            total_current_w,
            max_phase,
            outer_resize_spec,
        }
    }

    fn build_side_panel_overlay_box(
        &self,
        edge: PanelEdge,
        side_style: &vetra_core::style::StyleDeclaration,
        built: BuiltSidePanelOverlay,
        overlay_h: f32,
        frame_clip: SidePanelOverlayFrameClip,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let clipped_panel_w =
            (built.total_current_w - frame_clip.inset_left - frame_clip.inset_right).max(1.0);
        let mut content_wrap = div()
            .w(px(built.total_current_w))
            .h(px(overlay_h))
            .flex_shrink_0()
            .flex()
            .flex_row();
        if frame_clip.inset_top > 0.0 {
            content_wrap = content_wrap.mt(px(-frame_clip.inset_top));
        }
        if frame_clip.inset_left > 0.0 {
            content_wrap = content_wrap.ml(px(-frame_clip.inset_left));
        }
        for el in built.panels {
            content_wrap = content_wrap.child(el);
        }

        let mut panel_box = apply_style(div().id("side-panel-overlay-box"), side_style)
            .relative()
            .w(px(clipped_panel_w))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .child(content_wrap);
        if frame_clip.radius_tl > 0.0 {
            panel_box = panel_box.rounded_tl(px(frame_clip.radius_tl));
        }
        if frame_clip.radius_tr > 0.0 {
            panel_box = panel_box.rounded_tr(px(frame_clip.radius_tr));
        }
        if frame_clip.radius_bl > 0.0 {
            panel_box = panel_box.rounded_bl(px(frame_clip.radius_bl));
        }
        if frame_clip.radius_br > 0.0 {
            panel_box = panel_box.rounded_br(px(frame_clip.radius_br));
        }
        if let Some((panel_id, expanded_w, side_collapsed)) = built.outer_resize_spec
            && Self::should_render_side_panel_resize_handle(
                true,
                side_collapsed,
                self.is_any_chrome_drag_active(),
            )
        {
            panel_box = panel_box
                .child(self.render_side_panel_resize_handle(panel_id, edge, expanded_w, true, cx));
        }
        panel_box.into_any_element()
    }

    fn is_side_panel_overlay_animating(
        &self,
        panel_indices: &[usize],
        reduce_motion: bool,
    ) -> bool {
        !reduce_motion
            && (panel_indices.iter().any(|&idx| {
                self.settings.panels.get(idx).is_some_and(|p| {
                    self.chrome_metrics
                        .panel_slides
                        .get(&p.id)
                        .is_some_and(|s| !s.is_settled())
                })
            }) || !self.tab_strip.slide_offsets.is_empty()
                || self
                    .tab_strip
                    .vertical_layout_reflow
                    .borrow()
                    .is_animating()
                || self.tab_strip.drag.is_some_and(|d| d.dragging)
                || self.tab_strip.vertical_smooth_scroll.borrow().active
                || self.bookmarks_bar.vertical_smooth_scroll.borrow().active)
    }

    fn render_side_panel_overlay_content(
        &mut self,
        edge: PanelEdge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let any_popup_open = self.is_any_popup_menu_open(cx);
        let Some(plan) = self.compute_side_panel_overlay_plan(edge, any_popup_open) else {
            return div().size_full().into_any_element();
        };
        let overlay_size = window.viewport_size();
        let overlay_w = f32::from(overlay_size.width);
        let overlay_h = f32::from(overlay_size.height);
        let metrics = ChromeFrameMetrics {
            viewport_width_px: overlay_w,
            scale_factor: window.scale_factor(),
            now: Instant::now(),
            reduce_motion: cx.reduce_motion(),
        };
        let css_id = if edge == PanelEdge::Left {
            "chrome-left"
        } else {
            "chrome-right"
        };
        let side_style = self.resolve_chrome_style(Some(css_id), &[]);
        let built =
            self.build_side_panel_overlay_panels(edge, &plan.panel_indices, metrics, window, cx);
        if self.is_side_panel_overlay_animating(&plan.panel_indices, metrics.reduce_motion) {
            window.request_animation_frame();
        }
        let total_current_w = built.total_current_w;
        let max_phase = built.max_phase;
        let frame_clip = self.side_panel_overlay_slot(edge).frame_clip;
        let clipped_panel_w =
            (total_current_w - frame_clip.inset_left - frame_clip.inset_right).max(1.0);
        let panel_box =
            self.build_side_panel_overlay_box(edge, &side_style, built, overlay_h, frame_clip, cx);

        let expanded_w = plan.expanded_width_px;
        let on_move = cx.listener(move |this, ev: &gpui::MouseMoveEvent, _window, cx| {
            let mx = f32::from(ev.position.x);
            let prev = if edge == PanelEdge::Left {
                this.chrome_metrics.pointer_near_left
            } else {
                this.chrome_metrics.pointer_near_right
            };
            let inside = (prev && this.is_any_popup_menu_open(cx))
                || side_overlay_pointer_inside(
                    edge,
                    mx,
                    overlay_w,
                    total_current_w,
                    expanded_w,
                    prev,
                );
            let changed = prev != inside;
            if edge == PanelEdge::Left {
                this.chrome_metrics.pointer_near_left = inside;
            } else {
                this.chrome_metrics.pointer_near_right = inside;
            }
            if changed {
                cx.notify();
            }
        });

        let frame_clipped = wrap_side_panel_overlay_frame_clip(
            edge,
            overlay_w,
            overlay_h,
            clipped_panel_w,
            max_phase,
            frame_clip,
            panel_box,
        );
        div()
            .size_full()
            .relative()
            .flex()
            .flex_row()
            .on_mouse_move(on_move)
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.handle_root_left_mouse_up(cx)),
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
            )
            .child(frame_clipped)
            .when_some(
                self.render_tab_drag_shield("side-overlay-tab-drag-shield"),
                gpui::ParentElement::child,
            )
            .into_any_element()
    }
}

fn wrap_side_panel_overlay_frame_clip(
    edge: PanelEdge,
    overlay_w: f32,
    overlay_h: f32,
    clipped_panel_w: f32,
    shadow_phase: f32,
    clip: SidePanelOverlayFrameClip,
    panel_box: AnyElement,
) -> AnyElement {
    let clipped_w = (overlay_w - clip.inset_left - clip.inset_right).max(1.0);
    let clipped_h = (overlay_h - clip.inset_top - clip.inset_bottom).max(1.0);
    let mut container = div()
        .relative()
        .w(px(clipped_w))
        .h(px(clipped_h))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .overflow_hidden();
    if clip.inset_top > 0.0 {
        container = container.mt(px(clip.inset_top));
    }
    if clip.inset_bottom > 0.0 {
        container = container.mb(px(clip.inset_bottom));
    }
    if clip.inset_left > 0.0 {
        container = container.ml(px(clip.inset_left));
    }
    if clip.inset_right > 0.0 {
        container = container.mr(px(clip.inset_right));
    }
    if edge == PanelEdge::Right {
        container = container.justify_end();
    }
    if shadow_phase > 0.01 {
        let mut caster = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(SIDE_PANEL_OVERLAY_SHADOW_CASTER_WIDTH_PX))
            .shadow(build_side_panel_overlay_shadows(shadow_phase));
        caster = if edge == PanelEdge::Left {
            caster.left(px(-SIDE_PANEL_OVERLAY_SHADOW_CASTER_WIDTH_PX))
        } else {
            caster.right(px(-SIDE_PANEL_OVERLAY_SHADOW_CASTER_WIDTH_PX))
        };
        let mut strip = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(SIDE_PANEL_OVERLAY_SHADOW_PAD_PX))
            .overflow_hidden()
            .child(caster);
        strip = if edge == PanelEdge::Left {
            strip.left(px(clipped_panel_w))
        } else {
            strip.right(px(clipped_panel_w))
        };
        container = container.child(strip);
    }
    container.child(panel_box).into_any_element()
}

fn build_side_panel_overlay_shadows(shadow_phase: f32) -> Vec<gpui::BoxShadow> {
    // GPUI treats `blur_radius` as Gaussian sigma (tail extends to `3 * sigma`), so the
    // ambient layer uses `sigma = 8.0` to decay cleanly to ~0 within the 24px shadow gutter,
    // paired with a tight contact layer for crisp depth right next to the panel edge.
    let phase = shadow_phase.clamp(0.0, 1.0);
    vec![
        gpui::BoxShadow {
            color: rgba(0x00_00_00_52).opacity(phase).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(8.0),
            spread_radius: px(0.0),
            inset: false,
        },
        gpui::BoxShadow {
            color: rgba(0x00_00_00_47).opacity(phase).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_panel_overlay_geometry_respects_edge_and_full_height() {
        let normal_left = compute_side_panel_overlay_geometry(SidePanelOverlayLayoutInput {
            edge: PanelEdge::Left,
            client_origin_px: (100, 50),
            viewport_w: 1200.0,
            viewport_h: 800.0,
            scale: 1.0,
            top_chrome_bottom_y: 77.0,
            real_bottom_chrome_top_y: Some(760.0),
            measured_y_bounds: Some((78.0, 760.0)),
            full_height: false,
            base_offset_px: 0.0,
            expanded_width_px: 240.0,
        });
        assert_eq!(normal_left.rect.left, 100);
        // Uses exact measured side-chrome top (78.0) so the 1px top-chrome bottom border stays visible.
        assert_eq!(normal_left.rect.top, 128);
        assert_eq!(normal_left.rect.width, 264);
        assert_eq!(normal_left.rect.height, 682);

        let full_left = compute_side_panel_overlay_geometry(SidePanelOverlayLayoutInput {
            edge: PanelEdge::Left,
            client_origin_px: (100, 50),
            viewport_w: 1200.0,
            viewport_h: 800.0,
            scale: 1.5,
            top_chrome_bottom_y: 77.0,
            real_bottom_chrome_top_y: Some(760.0),
            measured_y_bounds: Some((78.0, 760.0)),
            full_height: true,
            base_offset_px: 0.0,
            expanded_width_px: 240.0,
        });
        assert_eq!(full_left.rect.left, 100);
        assert_eq!(full_left.rect.top, 50);
        assert_eq!(full_left.rect.width, 396);
        assert_eq!(full_left.rect.height, 1200);

        let full_right = compute_side_panel_overlay_geometry(SidePanelOverlayLayoutInput {
            edge: PanelEdge::Right,
            client_origin_px: (100, 50),
            viewport_w: 1200.0,
            viewport_h: 800.0,
            scale: 1.0,
            top_chrome_bottom_y: 77.0,
            real_bottom_chrome_top_y: None,
            measured_y_bounds: None,
            full_height: true,
            base_offset_px: 0.0,
            expanded_width_px: 240.0,
        });
        assert_eq!(full_right.rect.left, 100 + (1200 - 264));
        assert_eq!(full_right.rect.top, 50);
        assert_eq!(full_right.rect.width, 264);
        assert_eq!(full_right.rect.height, 800);
    }

    #[test]
    fn side_panel_overlay_shadow_fits_inside_gutter_without_clipping() {
        let shadows = build_side_panel_overlay_shadows(1.0);
        assert!(
            shadows.len() >= 2,
            "expected layered ambient + contact shadow for natural elevation"
        );
        for shadow in &shadows {
            let offset_x = f32::from(shadow.offset.x).abs();
            let sigma = f32::from(shadow.blur_radius);
            let tail = offset_x + 3.0 * sigma;
            assert!(
                tail <= SIDE_PANEL_OVERLAY_SHADOW_PAD_PX,
                "shadow tail ({tail}px) exceeds overlay shadow gutter ({SIDE_PANEL_OVERLAY_SHADOW_PAD_PX}px)"
            );
            assert!(
                SIDE_PANEL_OVERLAY_SHADOW_CASTER_WIDTH_PX >= 3.0 * sigma,
                "caster width ({SIDE_PANEL_OVERLAY_SHADOW_CASTER_WIDTH_PX}px) is narrower than shadow falloff ({}px)",
                3.0 * sigma
            );
        }
    }

    #[test]
    fn cef_tab_bar_reserve_only_applies_when_tab_strip_is_on_top() {
        let t0 = Instant::now();
        let mut slide = crate::motion::TabBarSlideState::new(false, t0);
        slide.set_target(true, t0, false);
        let _ = slide.step(t0 + Duration::from_millis(40), false);
        assert!(slide.cef_reserves_tab_bar());
        assert!(!slide.is_settled());
        assert_eq!(
            super::super::pages::compute_cef_tab_bar_reserve_logical(false, false, &slide, 36.0),
            0.0
        );
        assert!(
            super::super::pages::compute_cef_tab_bar_reserve_logical(false, true, &slide, 36.0)
                > 0.0
        );
        assert_eq!(
            super::super::pages::compute_cef_tab_bar_reserve_logical(true, true, &slide, 36.0),
            0.0
        );
    }

    #[test]
    fn side_panel_overlay_mode_only_active_for_vertical_auto_hide_outside_customize() {
        assert!(should_use_side_panel_overlay(PanelEdge::Left, true, false));
        assert!(should_use_side_panel_overlay(PanelEdge::Right, true, false));
        assert!(!should_use_side_panel_overlay(PanelEdge::Left, true, true));
        assert!(!should_use_side_panel_overlay(
            PanelEdge::Left,
            false,
            false
        ));
        assert!(!should_use_side_panel_overlay(PanelEdge::Top, true, false));
        assert!(!should_use_side_panel_overlay(
            PanelEdge::Bottom,
            true,
            false
        ));
    }

    #[test]
    fn unhovered_edge_cursor_sample_keeps_hover_when_window_is_unfocused_but_cursor_is_over_it() {
        let unfocused_over = ClientCursorPoll {
            x: 28.0,
            y: 220.0,
            client_width: 1200.0,
            client_height: 800.0,
            app_foreground: false,
            cursor_over_window: true,
        };
        let sample = super::super::super::lifecycle::resolve_unhovered_edge_cursor_sample(Some(
            unfocused_over,
        ));
        assert_eq!(sample, Some((28.0, 220.0)));

        let geom = SideAndBottomEdgeGeometry {
            viewport_width: 1200.0,
            viewport_height: 800.0,
            top_chrome_bottom_y: 44.0,
            bottom_chrome_top_y: None,
            real_bottom_chrome_top_y: None,
            left_chrome_right_x: Some(240.0),
            right_chrome_left_x: None,
            left_full_height: false,
            right_full_height: false,
        };
        let next = compute_side_and_bottom_edge_hover(
            EdgeHoverState {
                near_left: true,
                near_right: false,
                near_bottom: false,
            },
            sample,
            geom,
            false,
        );
        assert!(
            next.near_left,
            "hover must stay active on unfocused window while cursor is over the side panel"
        );

        let covered_by_other_app = ClientCursorPoll {
            app_foreground: true,
            cursor_over_window: false,
            ..unfocused_over
        };
        assert_eq!(
            super::super::super::lifecycle::resolve_unhovered_edge_cursor_sample(Some(
                covered_by_other_app
            )),
            None
        );

        let moved_onto_page = ClientCursorPoll {
            x: 320.0,
            ..unfocused_over
        };
        let next_after_leave = compute_side_and_bottom_edge_hover(
            EdgeHoverState {
                near_left: true,
                near_right: false,
                near_bottom: false,
            },
            super::super::super::lifecycle::resolve_unhovered_edge_cursor_sample(Some(
                moved_onto_page,
            )),
            geom,
            false,
        );
        assert!(
            !next_after_leave.near_left,
            "moving cursor off the expanded side panel onto the web page must collapse it"
        );
    }

    #[test]
    fn side_overlay_pointer_inside_keeps_hover_across_expanded_width_while_animating() {
        assert!(
            side_overlay_pointer_inside(PanelEdge::Left, 95.0, 256.0, 62.0, 240.0, true),
            "moving toward expanding left panel must not drop hover mid-animation"
        );
        assert!(
            !side_overlay_pointer_inside(PanelEdge::Left, 248.0, 256.0, 240.0, 240.0, true),
            "cursor past expanded left panel + tolerance must end hover"
        );
        assert!(
            !side_overlay_pointer_inside(PanelEdge::Left, 95.0, 256.0, 62.0, 240.0, false),
            "when already collapsing, cursor outside current width must stay outside"
        );

        assert!(
            side_overlay_pointer_inside(PanelEdge::Right, 160.0, 256.0, 62.0, 240.0, true),
            "moving toward expanding right panel must not drop hover mid-animation"
        );
        assert!(
            !side_overlay_pointer_inside(PanelEdge::Right, 8.0, 256.0, 240.0, 240.0, true),
            "cursor past expanded right panel + tolerance must end hover"
        );
    }

    #[test]
    fn side_panel_overlay_frame_clip_rounds_outer_corners_and_insets_dwm_border() {
        let left_full = compute_side_panel_overlay_frame_clip(SidePanelOverlayFrameClipInput {
            edge: PanelEdge::Left,
            top_logical: 0.0,
            bottom_logical: 800.0,
            viewport_h: 800.0,
            base_offset_px: 0.0,
            scale: 1.0,
            rounded_window_frame: true,
            system_window_frame: false,
            is_maximized: false,
            is_fullscreen: false,
        });
        assert_eq!(
            left_full,
            SidePanelOverlayFrameClip {
                inset_top: 1.0,
                inset_bottom: 1.0,
                inset_left: 1.0,
                inset_right: 0.0,
                radius_tl: 7.0,
                radius_tr: 0.0,
                radius_bl: 7.0,
                radius_br: 0.0,
            }
        );

        let right_full = compute_side_panel_overlay_frame_clip(SidePanelOverlayFrameClipInput {
            edge: PanelEdge::Right,
            top_logical: 0.0,
            bottom_logical: 800.0,
            viewport_h: 800.0,
            base_offset_px: 0.0,
            scale: 1.0,
            rounded_window_frame: true,
            system_window_frame: false,
            is_maximized: false,
            is_fullscreen: false,
        });
        assert_eq!(
            right_full,
            SidePanelOverlayFrameClip {
                inset_top: 1.0,
                inset_bottom: 1.0,
                inset_left: 0.0,
                inset_right: 1.0,
                radius_tl: 0.0,
                radius_tr: 7.0,
                radius_bl: 0.0,
                radius_br: 7.0,
            }
        );

        let below_top_chrome =
            compute_side_panel_overlay_frame_clip(SidePanelOverlayFrameClipInput {
                edge: PanelEdge::Left,
                top_logical: 78.0,
                bottom_logical: 800.0,
                viewport_h: 800.0,
                base_offset_px: 0.0,
                scale: 1.0,
                rounded_window_frame: true,
                system_window_frame: false,
                is_maximized: false,
                is_fullscreen: false,
            });
        assert_eq!(below_top_chrome.inset_top, 0.0);
        assert_eq!(below_top_chrome.radius_tl, 0.0);
        assert_eq!(below_top_chrome.inset_bottom, 1.0);
        assert_eq!(below_top_chrome.inset_left, 1.0);
        assert_eq!(below_top_chrome.radius_bl, 7.0);
    }

    #[test]
    fn side_panel_overlay_frame_clip_skips_rounding_for_system_frame_maximized_and_inner_panels() {
        let system_frame = compute_side_panel_overlay_frame_clip(SidePanelOverlayFrameClipInput {
            edge: PanelEdge::Left,
            top_logical: 0.0,
            bottom_logical: 800.0,
            viewport_h: 800.0,
            base_offset_px: 0.0,
            scale: 1.0,
            rounded_window_frame: true,
            system_window_frame: true,
            is_maximized: false,
            is_fullscreen: false,
        });
        assert_eq!(system_frame.inset_top, 0.0);
        assert_eq!(system_frame.radius_tl, 0.0);
        assert_eq!(system_frame.radius_bl, 7.0);

        let maximized = compute_side_panel_overlay_frame_clip(SidePanelOverlayFrameClipInput {
            edge: PanelEdge::Left,
            top_logical: 0.0,
            bottom_logical: 800.0,
            viewport_h: 800.0,
            base_offset_px: 0.0,
            scale: 1.0,
            rounded_window_frame: true,
            system_window_frame: false,
            is_maximized: true,
            is_fullscreen: false,
        });
        assert_eq!(maximized, SidePanelOverlayFrameClip::default());

        let inner_side_panel =
            compute_side_panel_overlay_frame_clip(SidePanelOverlayFrameClipInput {
                edge: PanelEdge::Left,
                top_logical: 0.0,
                bottom_logical: 800.0,
                viewport_h: 800.0,
                base_offset_px: 50.0,
                scale: 1.0,
                rounded_window_frame: true,
                system_window_frame: false,
                is_maximized: false,
                is_fullscreen: false,
            });
        assert_eq!(inner_side_panel.inset_left, 0.0);
        assert_eq!(inner_side_panel.radius_tl, 0.0);
        assert_eq!(inner_side_panel.radius_bl, 0.0);
        assert_eq!(inner_side_panel.inset_top, 1.0);
        assert_eq!(inner_side_panel.inset_bottom, 1.0);
    }

    #[test]
    fn side_hover_dwell_filters_brief_pass_through_and_keeps_mid_flight_reopen() {
        let t0 = Instant::now();
        // Brief pass over collapsed rail (< 150ms) must not start expanding.
        assert!(!side_hover_dwell_ready(
            true,
            0.0,
            Some(t0),
            None,
            t0,
            false
        ));
        assert!(!side_hover_dwell_ready(
            true,
            0.0,
            Some(t0),
            None,
            t0 + Duration::from_millis(100),
            false
        ));
        // Once cursor rests for >= 150ms, panel opens.
        assert!(side_hover_dwell_ready(
            true,
            0.0,
            Some(t0),
            None,
            t0 + SIDE_PANEL_HOVER_EXPAND_DELAY,
            false
        ));
        // Mid-flight re-entry (panel still closing, phase > 0.005) reverses immediately.
        assert!(side_hover_dwell_ready(
            true,
            0.25,
            Some(t0),
            None,
            t0,
            false
        ));
        // Leaving keeps the open panel up for the collapse dwell pause (< 300ms).
        assert!(side_hover_dwell_ready(
            false,
            1.0,
            None,
            Some(t0),
            t0 + Duration::from_millis(250),
            false
        ));
        // Once the collapse dwell pause elapses (>= 300ms), panel collapses.
        assert!(!side_hover_dwell_ready(
            false,
            1.0,
            None,
            Some(t0),
            t0 + SIDE_PANEL_HOVER_COLLAPSE_DELAY,
            false
        ));
        // Leaving a collapsed panel stays closed immediately.
        assert!(!side_hover_dwell_ready(
            false,
            0.0,
            None,
            Some(t0),
            t0,
            false
        ));
    }
}
