use super::super::*;
use super::{ChromeFrameAnimState, ChromeFrameMetrics, EMPTY_EDGE_HINT_HEIGHT_PX, side_overlay};
use crate::window::render_chrome::{
    ChromePanelRenderOptions, SIDE_PANEL_COLLAPSED_WIDTH_PX, VerticalTabStripRenderOptions,
};

impl VetraWindow {
    fn wrap_panel_slide(
        panel_el: gpui::Stateful<gpui::Div>,
        edge: PanelEdge,
        extent: f32,
        phase: f32,
        settled: bool,
    ) -> AnyElement {
        if settled {
            return panel_el.into_any_element();
        }
        match edge {
            PanelEdge::Left | PanelEdge::Right => {
                let inner = match edge {
                    PanelEdge::Right => div().h_full().flex_shrink_0().child(panel_el),
                    _ => div()
                        .h_full()
                        .flex_shrink_0()
                        .ml(px(-extent * (1.0 - phase)))
                        .child(panel_el),
                };
                div()
                    .w(px((extent * phase).max(0.0)))
                    .h_full()
                    .flex_shrink_0()
                    .overflow_hidden()
                    .opacity(phase)
                    .child(inner)
                    .into_any_element()
            }
            PanelEdge::Top | PanelEdge::Bottom => {
                let inner = match edge {
                    PanelEdge::Bottom => div().w_full().child(panel_el),
                    _ => div()
                        .w_full()
                        .mt(px(-extent * (1.0 - phase)))
                        .child(panel_el),
                };
                div()
                    .w_full()
                    .h(px((extent * phase).max(0.0)))
                    .overflow_hidden()
                    .opacity(phase)
                    .child(inner)
                    .into_any_element()
            }
        }
    }

    pub(super) fn build_new_panel_pill(
        label: &'static str,
        fill_col: Hsla,
        border_col: Hsla,
        text_col: Hsla,
        py_px: f32,
    ) -> gpui::Div {
        div()
            .relative()
            .px(px(10.0))
            .py(px(py_px))
            .rounded_full()
            .border_1()
            .border_color(border_col)
            .bg(fill_col)
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(5.0))
            .text_color(text_col)
            .child(VectorIcon::new(IconGlyph::Plus).size(12.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(16.0))
                    .child(crate::widgets::UiLabel::new(label)),
            )
    }

    fn render_empty_edge_hint(
        &mut self,
        edge: PanelEdge,
        reduce_motion: bool,
    ) -> Option<AnyElement> {
        let anim = *self.toolbar.empty_edge_hints.get(&edge)?;
        let vis_phase = if reduce_motion {
            anim.visibility
        } else {
            crate::motion::m3_emphasized_decelerate(anim.visibility)
        };
        if vis_phase <= 0.005 {
            return None;
        }
        let hover_phase = if reduce_motion {
            anim.hover
        } else {
            crate::motion::m3_emphasized_decelerate(anim.hover)
        };
        let bounds_slot = self
            .toolbar
            .drop_slot_bounds
            .entry((edge, 0))
            .or_insert_with(|| Rc::new(RefCell::new(None)))
            .clone();
        let palette = self.ui_palette();
        let label = self.settings.language.strings().toolbar_new_panel;
        let accent: Hsla = rgba(0x60_a5_fa_ff).into();
        let fill_col = crate::motion::lerp_hsla(
            palette.text_strong.opacity(0.055),
            rgba(0x1e_3a_5f_ee).into(),
            hover_phase,
        );
        let border_col = crate::motion::lerp_hsla(
            palette.text_strong.opacity(0.10),
            accent.opacity(0.85),
            hover_phase,
        );
        let text_col =
            crate::motion::lerp_hsla(palette.text_muted, rgba(0xdb_ea_fe_ff).into(), hover_phase);
        let probe = canvas(
            move |bounds, _window, _cx| {
                *bounds_slot.borrow_mut() = Some(bounds);
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();
        if self.toolbar.edge_hints_visible {
            return Some(
                div()
                    .relative()
                    .w_full()
                    .h(px(EMPTY_EDGE_HINT_HEIGHT_PX))
                    .child(probe)
                    .into_any_element(),
            );
        }
        let mut row = div()
            .relative()
            .w_full()
            .h(px(EMPTY_EDGE_HINT_HEIGHT_PX))
            .flex()
            .items_center()
            .justify_center()
            .child(probe);
        if hover_phase > 0.005 {
            row = row.child(
                div()
                    .absolute()
                    .left(px(8.0))
                    .right(px(8.0))
                    .h(px(3.0))
                    .rounded_full()
                    .bg(accent.opacity(hover_phase)),
            );
        }
        row = row.child(Self::build_new_panel_pill(
            label, fill_col, border_col, text_col, 2.0,
        ));
        let row_h = (EMPTY_EDGE_HINT_HEIGHT_PX * vis_phase).max(0.0);
        let shifted = match edge {
            PanelEdge::Bottom => div().w_full().child(row),
            _ => div()
                .w_full()
                .mt(px(-EMPTY_EDGE_HINT_HEIGHT_PX * (1.0 - vis_phase)))
                .child(row),
        };
        Some(
            div()
                .w_full()
                .h(px(row_h))
                .overflow_hidden()
                .opacity(vis_phase)
                .child(shifted)
                .into_any_element(),
        )
    }

    fn build_panel_seam_indicator(
        seam_y: f32,
        place_above: bool,
        alpha: f32,
        label: &'static str,
    ) -> AnyElement {
        let accent: Hsla = rgba(0x60_a5_fa_ff).into();
        let line_top = if place_above {
            (seam_y - 3.0).max(0.0)
        } else {
            (seam_y - 1.5).max(0.0)
        };
        let chip_top = if place_above {
            (seam_y - 28.0).max(0.0)
        } else if seam_y < 14.0 {
            seam_y + 4.0
        } else {
            seam_y - 12.0
        };
        div()
            .absolute()
            .inset_0()
            .opacity(alpha)
            .child(
                div()
                    .absolute()
                    .left(px(8.0))
                    .right(px(8.0))
                    .top(px(line_top))
                    .h(px(3.0))
                    .rounded_full()
                    .bg(accent),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(chip_top))
                    .flex()
                    .justify_center()
                    .child(Self::build_new_panel_pill(
                        label,
                        rgba(0x1e_3a_5f_ee).into(),
                        accent.opacity(0.85),
                        rgba(0xdb_ea_fe_ff).into(),
                        3.0,
                    )),
            )
            .into_any_element()
    }

    pub(super) fn render_panel_seam_overlay(
        &mut self,
        edge: PanelEdge,
        edge_origin: f32,
        metrics: ChromeFrameMetrics,
    ) -> Option<AnyElement> {
        let active_seam = self
            .active_hovered_new_panel_slot()
            .filter(|slot| slot.edge == edge)
            .and_then(|slot| {
                let panel_rects = self.collect_edge_panel_rects(edge);
                let place_above = slot.edge_slot_idx == panel_rects.len();
                collect_panel_seam_positions(edge, &panel_rects)
                    .into_iter()
                    .find(|&(idx, _)| idx == slot.edge_slot_idx)
                    .map(|(_, seam_pos_win)| {
                        (slot, (seam_pos_win - edge_origin).max(0.0), place_above)
                    })
            });

        if let Some((slot, seam_y, place_above)) = active_seam {
            let anim = match self.toolbar.seam_overlay {
                Some(mut prev) if prev.slot == slot => {
                    prev.seam_y = seam_y;
                    prev.place_above = place_above;
                    prev.target_visible = true;
                    prev
                }
                _ => state::PanelSeamOverlayAnim {
                    slot,
                    seam_y,
                    place_above,
                    phase: if metrics.reduce_motion { 1.0 } else { 0.0 },
                    target_visible: true,
                    last_step: metrics.now,
                },
            };
            self.toolbar.seam_overlay = Some(anim);
        } else if let Some(ref mut prev) = self.toolbar.seam_overlay
            && prev.slot.edge == edge
        {
            prev.target_visible = false;
        }

        let anim = self.toolbar.seam_overlay.as_mut()?;
        if anim.slot.edge != edge {
            return None;
        }
        let dt = metrics
            .now
            .saturating_duration_since(anim.last_step)
            .as_secs_f32()
            .min(0.1);
        anim.last_step = metrics.now;
        if metrics.reduce_motion {
            anim.phase = if anim.target_visible { 1.0 } else { 0.0 };
        } else if anim.target_visible {
            anim.phase = (anim.phase + dt / 0.12).clamp(0.0, 1.0);
        } else {
            anim.phase = (anim.phase - dt / 0.10).clamp(0.0, 1.0);
        }
        let phase = anim.phase;
        let seam_y = anim.seam_y;
        let place_above = anim.place_above;
        let done_hiding = !anim.target_visible && phase <= 0.005;
        if done_hiding {
            self.toolbar.seam_overlay = None;
            return None;
        }
        let alpha = if metrics.reduce_motion {
            phase
        } else {
            crate::motion::m3_emphasized_decelerate(phase)
        };
        if edge.is_vertical() {
            return Some(Self::build_vertical_panel_seam_indicator(
                seam_y,
                place_above,
                alpha,
            ));
        }
        let label = self.settings.language.strings().toolbar_new_panel;
        Some(Self::build_panel_seam_indicator(
            seam_y,
            place_above,
            alpha,
            label,
        ))
    }

    fn render_closing_panel_placeholder(&self, closing: &state::ClosingPanelAnim) -> AnyElement {
        let phase = closing.slide.phase();
        let extent = closing.height_px;
        let bar_style = self.resolve_chrome_style(Some(&closing.id), &["panel"]);
        if closing.edge.is_vertical() {
            let inner = apply_style(div(), &bar_style).w(px(extent)).h_full();
            let shifted = match closing.edge {
                PanelEdge::Right => div().h_full().child(inner),
                _ => div().h_full().ml(px(-extent * (1.0 - phase))).child(inner),
            };
            return div()
                .w(px((extent * phase).max(0.0)))
                .h_full()
                .overflow_hidden()
                .opacity(phase)
                .child(shifted)
                .into_any_element();
        }
        let bar_h = extent;
        let mut inner = apply_style(div(), &bar_style).w_full().h(px(bar_h));
        if self.toolbar.customize_active {
            let border_insets = style_border_widths(&bar_style);
            let radius = bar_style.border_radius.unwrap_or(0.0);
            let border_col: Hsla = rgba(0x60_a5_fa_ff).into();
            inner = inner.relative().child(customize_outline_overlay(
                border_insets,
                radius,
                border_col.opacity(0.45 * phase),
                true,
                None,
            ));
        }
        let shifted = match closing.edge {
            PanelEdge::Bottom => div().w_full().child(inner),
            _ => div().w_full().mt(px(-bar_h * (1.0 - phase))).child(inner),
        };
        div()
            .w_full()
            .h(px((bar_h * phase).max(0.0)))
            .overflow_hidden()
            .opacity(phase)
            .child(shifted)
            .into_any_element()
    }

    fn sync_top_edge_window_controls_hit_rect(
        &self,
        first_visible_top_idx: Option<usize>,
        window: &Window,
    ) {
        let mut corner_hit: Option<(f32, WindowControlsSide)> = None;
        if !self.startup_system_window_frame
            && !self.toolbar.customize_active
            && let Some(top_idx) = first_visible_top_idx
            && let Some(panel) = self.settings.panels.get(top_idx)
            && let Some(wc_pos) = panel
                .items
                .iter()
                .position(|&i| i == ToolbarItem::WindowControls)
        {
            let is_left =
                wc_pos == 0 && !self.settings.has_full_height_panel_on_edge(PanelEdge::Left);
            let is_right = wc_pos + 1 == panel.items.len()
                && !self
                    .settings
                    .has_full_height_panel_on_edge(PanelEdge::Right);
            if is_left || is_right {
                let h = self
                    .chrome_metrics
                    .panel_heights
                    .get(&panel.id)
                    .map_or(DEFAULT_TAB_BAR_HEIGHT_PX, |c| c.get());
                let side = if is_left {
                    WindowControlsSide::Left
                } else {
                    WindowControlsSide::Right
                };
                corner_hit = Some((h, side));
            }
        }
        let hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        if let Some((h, side)) = corner_hit {
            let sf = window.scale_factor().max(0.5);
            let controls_b = *self.chrome_metrics.window_controls_bounds.borrow();
            let max_b = *self.chrome_metrics.window_controls_max_bounds.borrow();
            let (eff_h_px, measured_bounds_px) = if let (Some(cb), Some(mb)) = (controls_b, max_b) {
                let ctrl_left = if side == WindowControlsSide::Left {
                    0
                } else {
                    vetra_core::num::f32_to_i32((f32::from(cb.origin.x) * sf).floor().max(0.0))
                };
                let ctrl_right = if side == WindowControlsSide::Right {
                    i32::MAX
                } else {
                    vetra_core::num::f32_to_i32(
                        (f32::from(cb.origin.x + cb.size.width) * sf)
                            .ceil()
                            .max(1.0),
                    )
                };
                let max_left =
                    vetra_core::num::f32_to_i32((f32::from(mb.origin.x) * sf).floor().max(0.0));
                let max_right = vetra_core::num::f32_to_i32(
                    (f32::from(mb.origin.x + mb.size.width) * sf)
                        .ceil()
                        .max(1.0),
                );
                let cb_bottom = f32::from(cb.origin.y + cb.size.height);
                (
                    cb_bottom.max(h).max(24.0) * sf,
                    Some((ctrl_left, ctrl_right, max_left, max_right)),
                )
            } else {
                (h.max(24.0) * sf, None)
            };
            update_window_controls_hit_rect(
                hwnd_raw,
                true,
                eff_h_px,
                WINDOW_CONTROL_BTN_WIDTH_PX * sf,
                side == WindowControlsSide::Left,
                measured_bounds_px,
            );
        } else {
            update_window_controls_hit_rect(hwnd_raw, false, 0.0, 0.0, false, None);
        }
    }

    fn resolve_side_panel_layout_width(
        &self,
        edge: PanelEdge,
        panel_cfg: &vetra_core::ChromePanelConfig,
        phase: f32,
        expanded_w: f32,
    ) -> (Option<f32>, bool, f32) {
        if !edge.is_vertical() {
            return (None, false, 1.0);
        }
        let inline_customize_collapse = self
            .chrome_metrics
            .side_panels_collapsing_from_customize
            .contains(&panel_cfg.id);
        if side_overlay::should_use_side_panel_overlay(
            edge,
            panel_cfg.auto_hide,
            self.toolbar.customize_active || inline_customize_collapse,
        ) {
            // Keep auto-hidden side panels at a fixed collapsed rail in the main window layout
            // while the expanded surface floats in `SidePanelOverlayView` above the web page,
            // so hovering never shifts or reflows the web viewport or top/bottom chrome.
            return (Some(SIDE_PANEL_COLLAPSED_WIDTH_PX), true, 0.0);
        }
        if panel_cfg.auto_hide {
            let w = SIDE_PANEL_COLLAPSED_WIDTH_PX
                + (expanded_w - SIDE_PANEL_COLLAPSED_WIDTH_PX) * phase;
            return (Some(w), phase < 0.15, phase);
        }
        (Some(expanded_w), false, 1.0)
    }

    fn is_outermost_rendered_side_panel(&self, edge: PanelEdge, panel_idx: usize) -> bool {
        if edge == PanelEdge::Left {
            self.settings
                .panels_on_edge(edge)
                .filter(|(_, p)| self.is_side_panel_currently_rendered(p))
                .last()
                .is_some_and(|(idx, _)| idx == panel_idx)
        } else if edge == PanelEdge::Right {
            self.settings
                .panels_on_edge(edge)
                .find(|(_, p)| self.is_side_panel_currently_rendered(p))
                .is_some_and(|(idx, _)| idx == panel_idx)
        } else {
            false
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "renders the tab strip widget for a panel with its layout and frame metrics"
    )]
    fn render_edge_panel_tab_strip(
        &self,
        panel_cfg: &vetra_core::ChromePanelConfig,
        is_vertical: bool,
        side_panel_width_px: Option<f32>,
        side_collapsed: bool,
        expand_phase: f32,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        panel_cfg.items.contains(&ToolbarItem::TabStrip).then(|| {
            if is_vertical {
                let record_bounds =
                    !(panel_cfg.auto_hide && self.is_side_panel_overlay_visible(panel_cfg.edge));
                let current_panel_width_px =
                    side_panel_width_px.unwrap_or_else(|| f32::from(panel_cfg.resolved_width_px()));
                self.render_vertical_tab_strip_widget(
                    &VerticalTabStripRenderOptions {
                        panel_id: &panel_cfg.id,
                        collapsed: side_collapsed,
                        expand_phase,
                        current_panel_width_px,
                        record_bounds,
                        scale_factor: metrics.scale_factor,
                        now: metrics.now,
                        reduce_motion: metrics.reduce_motion,
                    },
                    window,
                    cx,
                )
            } else {
                self.render_tab_strip_widget(
                    metrics.viewport_width_px,
                    metrics.scale_factor,
                    metrics.now,
                    metrics.reduce_motion,
                    None,
                    window,
                    cx,
                )
            }
        })
    }

    fn render_single_edge_panel(
        &self,
        edge: PanelEdge,
        panel_idx: usize,
        is_topmost: bool,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let panel_cfg = self.settings.panels.get(panel_idx)?.clone();
        let (phase, settled, should_render) = self
            .chrome_metrics
            .panel_slides
            .get(&panel_cfg.id)
            .map_or((1.0, true, true), |s| {
                (s.phase(), s.is_settled(), s.should_render_panel())
            });
        let is_vertical = edge.is_vertical();
        let (rail_phase, rail_settled, rail_should_render) = if is_vertical && panel_cfg.auto_hide {
            self.chrome_metrics
                .panel_rail_slides
                .get(&panel_cfg.id)
                .map_or((1.0, true, true), |s| {
                    (s.phase(), s.is_settled(), s.should_render_panel())
                })
        } else {
            (1.0, true, true)
        };
        if is_vertical && panel_cfg.auto_hide {
            if !rail_should_render {
                return None;
            }
        } else if !should_render {
            return None;
        }
        let expanded_w = f32::from(panel_cfg.resolved_width_px());
        let (side_panel_width_px, side_collapsed, expand_phase) =
            self.resolve_side_panel_layout_width(edge, &panel_cfg, phase, expanded_w);
        let tab_strip_el = self.render_edge_panel_tab_strip(
            &panel_cfg,
            is_vertical,
            side_panel_width_px,
            side_collapsed,
            expand_phase,
            metrics,
            window,
            cx,
        );
        let options = ChromePanelRenderOptions {
            is_topmost_visible_panel: is_topmost,
            panel_settled: settled,
            side_panel_width_px,
            side_collapsed,
            side_expand_phase: expand_phase,
            scale_factor: metrics.scale_factor,
            now: metrics.now,
            reduce_motion: metrics.reduce_motion,
        };
        let is_outermost_side_panel = self.is_outermost_rendered_side_panel(edge, panel_idx);
        let mut panel_el = self.render_chrome_panel(panel_idx, tab_strip_el, &options, window, cx);
        let allow_inner_resize = Self::should_render_side_panel_resize_handle(
            is_vertical,
            side_collapsed,
            self.is_any_chrome_drag_active(),
        ) && !is_outermost_side_panel
            && (panel_cfg.auto_hide || (settled && phase > 0.95));
        if allow_inner_resize {
            panel_el = panel_el.child(self.render_side_panel_resize_handle(
                panel_cfg.id.clone(),
                edge,
                expanded_w,
                false,
                cx,
            ));
        }
        let (extent, slide_phase, slide_settled) = if is_vertical && panel_cfg.auto_hide {
            (
                side_panel_width_px.unwrap_or(SIDE_PANEL_COLLAPSED_WIDTH_PX),
                rail_phase,
                rail_settled,
            )
        } else if is_vertical {
            (expanded_w, phase, settled)
        } else {
            let bar_h = self
                .chrome_metrics
                .panel_heights
                .get(&panel_cfg.id)
                .map_or(DEFAULT_URL_BAR_HEIGHT_PX, |c| c.get());
            (bar_h, phase, settled)
        };
        Some(Self::wrap_panel_slide(
            panel_el,
            edge,
            extent,
            slide_phase,
            slide_settled,
        ))
    }

    pub(super) fn build_edge_panels(
        &mut self,
        edge: PanelEdge,
        full_height_filter: Option<bool>,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let edge_indices: Vec<usize> = self
            .settings
            .panels_on_edge(edge)
            .filter(|(_, p)| full_height_filter.is_none_or(|fh| p.full_height == fh))
            .map(|(idx, _)| idx)
            .collect();

        for &panel_idx in &edge_indices {
            for key in self.global_panel_keys(panel_idx) {
                self.toolbar
                    .item_bounds
                    .entry(key)
                    .or_insert_with(|| Rc::new(RefCell::new(None)));
            }
        }

        let first_visible_top_idx = if edge == PanelEdge::Top {
            edge_indices.iter().copied().find(|&idx| {
                self.settings.panels.get(idx).is_some_and(|p| {
                    self.chrome_metrics
                        .panel_slides
                        .get(&p.id)
                        .is_none_or(crate::motion::TabBarSlideState::should_render_panel)
                })
            })
        } else {
            None
        };
        if edge == PanelEdge::Top {
            self.sync_top_edge_window_controls_hit_rect(first_visible_top_idx, window);
        }

        let mut elements: Vec<AnyElement> = Vec::new();
        let total_edge_count = self.settings.panel_count_on_edge(edge);
        if total_edge_count > 0 {
            self.toolbar.drop_slot_bounds.retain(|&(e, _), _| e != edge);
        } else if edge.is_vertical() {
            if full_height_filter != Some(true)
                && let Some(hint) =
                    self.render_vertical_empty_edge_hint(edge, metrics.reduce_motion)
            {
                elements.push(hint);
            }
        } else if let Some(hint) = self.render_empty_edge_hint(edge, metrics.reduce_motion) {
            elements.push(hint);
        }

        let include_closing = full_height_filter != Some(true);
        for (pos, &panel_idx) in edge_indices.iter().enumerate() {
            if include_closing {
                for closing in &self.chrome_metrics.closing_panels {
                    if closing.edge == edge && closing.edge_pos == pos {
                        elements.push(self.render_closing_panel_placeholder(closing));
                    }
                }
            }
            if let Some(el) = self.render_single_edge_panel(
                edge,
                panel_idx,
                first_visible_top_idx == Some(panel_idx),
                metrics,
                window,
                cx,
            ) {
                elements.push(el);
            }
        }
        if include_closing {
            for closing in &self.chrome_metrics.closing_panels {
                if closing.edge == edge && closing.edge_pos >= edge_indices.len() {
                    elements.push(self.render_closing_panel_placeholder(closing));
                }
            }
        }

        elements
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
        anim: ChromeFrameAnimState,
    ) -> AnyElement {
        if anim.chrome_reveal_settled {
            return chrome.into_any_element();
        }
        let est_chrome_h = (*self.chrome_metrics.expanded_chrome_bottom_y.borrow()).max(36.0);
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

    pub(super) fn render_top_chrome_area(
        &mut self,
        anim: ChromeFrameAnimState,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let has_top_panels = self.settings.panel_count_on_edge(PanelEdge::Top) > 0;
        let has_closing_top = self
            .chrome_metrics
            .closing_panels
            .iter()
            .any(|c| c.edge == PanelEdge::Top);
        let hint_only_top = !has_top_panels && !has_closing_top;
        let chrome_style = self.resolve_chrome_style(Some("chrome"), &[]);
        let chrome_panels = self.build_edge_panels(PanelEdge::Top, None, metrics, window, cx);

        let expanded_bottom_slot = self.chrome_metrics.expanded_chrome_bottom_y.clone();
        let chrome_bounds_probe = canvas(
            move |bounds, _window, _cx| {
                if anim.chrome_reveal_settled {
                    let bottom = if hint_only_top {
                        0.0
                    } else {
                        f32::from(bounds.origin.y + bounds.size.height)
                    };
                    *expanded_bottom_slot.borrow_mut() = bottom.max(0.0);
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();

        let mut chrome = apply_style(div(), &chrome_style).flex_shrink_0();
        if hint_only_top {
            // Keep transient empty-edge drag hints out of normal flex flow so the web/internal
            // viewport and live CEF child HWND stay 0px stationary on drag start and release.
            chrome = chrome.absolute().left_0().right_0().top_0();
        } else {
            chrome = chrome.relative();
        }
        chrome = chrome.child(chrome_bounds_probe);
        for panel in chrome_panels {
            chrome = chrome.child(panel);
        }
        chrome =
            chrome.children(self.render_toolbar_fade_ghosts(metrics.now, metrics.reduce_motion));
        if let Some(seam_overlay) = self.render_panel_seam_overlay(PanelEdge::Top, 0.0, metrics) {
            chrome = chrome.child(seam_overlay);
        }
        if let Some(shield) = self.render_tab_drag_shield("chrome-tab-drag-shield") {
            chrome = chrome.child(shield);
        }
        if !self.tab_strip.scroll_buttons.borrow().is_settled() {
            window.request_animation_frame();
        }
        self.wrap_chrome_reveal_transition(chrome, anim)
    }

    pub(super) fn render_bottom_chrome_area(
        &mut self,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let has_bottom_panels = self.settings.panel_count_on_edge(PanelEdge::Bottom) > 0;
        let has_closing_bottom = self
            .chrome_metrics
            .closing_panels
            .iter()
            .any(|c| c.edge == PanelEdge::Bottom);
        let has_real_bottom = has_bottom_panels || has_closing_bottom;
        let has_bottom_hint = self
            .toolbar
            .empty_edge_hints
            .contains_key(&PanelEdge::Bottom);
        if !has_real_bottom && !has_bottom_hint {
            *self.chrome_metrics.bottom_chrome_top_y.borrow_mut() = None;
            *self.chrome_metrics.real_bottom_chrome_top_y.borrow_mut() = None;
            return None;
        }
        if !has_real_bottom {
            *self.chrome_metrics.real_bottom_chrome_top_y.borrow_mut() = None;
        }
        let bottom_style = self.resolve_chrome_style(Some("chrome-bottom"), &[]);
        let bottom_panels = self.build_edge_panels(PanelEdge::Bottom, None, metrics, window, cx);
        let bottom_top_slot = self.chrome_metrics.bottom_chrome_top_y.clone();
        let real_bottom_top_slot = self.chrome_metrics.real_bottom_chrome_top_y.clone();
        let bottom_bounds_probe = canvas(
            move |bounds, _window, _cx| {
                let top = f32::from(bounds.origin.y);
                let h = f32::from(bounds.size.height);
                let measured = (h > 0.5).then_some(top);
                *bottom_top_slot.borrow_mut() = measured;
                if has_real_bottom {
                    *real_bottom_top_slot.borrow_mut() = measured;
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();
        let mut chrome_bottom = apply_style(div().id("chrome-bottom"), &bottom_style)
            .w_full()
            .flex_shrink_0()
            .child(bottom_bounds_probe);
        if has_real_bottom {
            chrome_bottom = chrome_bottom.relative();
        } else {
            // Render transient empty-edge drag hints as an absolute bottom overlay so starting or
            // ending a toolbar drag never shifts the viewport, live CEF HWND, or central palette.
            chrome_bottom = chrome_bottom.absolute().left_0().right_0().bottom_0();
        }
        for panel in bottom_panels {
            chrome_bottom = chrome_bottom.child(panel);
        }
        let bottom_origin_y = (*self.chrome_metrics.bottom_chrome_top_y.borrow()).unwrap_or(0.0);
        if let Some(seam_overlay) =
            self.render_panel_seam_overlay(PanelEdge::Bottom, bottom_origin_y, metrics)
        {
            chrome_bottom = chrome_bottom.child(seam_overlay);
        }
        if let Some(shield) = self.render_tab_drag_shield("chrome-bottom-tab-drag-shield") {
            chrome_bottom = chrome_bottom.child(shield);
        }
        Some(chrome_bottom.into_any_element())
    }

    pub(super) fn render_tab_drag_shield(
        &self,
        id: &'static str,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        (self.tab_strip.drag.is_some_and(|d| d.dragging) || self.tab_strip.detached_drag.is_some())
            .then(|| {
                div()
                    .id(id)
                    .debug_selector(move || id.to_string())
                    .absolute()
                    .inset_0()
                    .occlude()
                    .cursor_grabbing()
            })
    }
}
