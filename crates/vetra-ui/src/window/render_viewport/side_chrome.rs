use super::super::render_chrome::SIDE_PANEL_RESIZE_HANDLE_WIDTH_PX;
use super::super::*;
use super::ChromeFrameMetrics;
use crate::window::render_viewport::EMPTY_EDGE_HINT_HEIGHT_PX;

struct SideChromeEdgeSlots {
    edge_slot: Rc<RefCell<Option<f32>>>,
    real_slot: Rc<RefCell<Option<f32>>>,
    y_bounds_slot: Rc<RefCell<Option<(f32, f32)>>>,
    css_id: &'static str,
    elem_id: &'static str,
}

impl VetraWindow {
    fn side_chrome_edge_slots(
        &self,
        edge: PanelEdge,
        full_height_only: bool,
    ) -> SideChromeEdgeSlots {
        if edge == PanelEdge::Left {
            SideChromeEdgeSlots {
                edge_slot: self.chrome_metrics.left_chrome_right_x.clone(),
                real_slot: self.chrome_metrics.real_left_chrome_right_x.clone(),
                y_bounds_slot: self.chrome_metrics.left_chrome_y_bounds.clone(),
                css_id: "chrome-left",
                elem_id: if full_height_only {
                    "chrome-left-full"
                } else {
                    "chrome-left"
                },
            }
        } else {
            SideChromeEdgeSlots {
                edge_slot: self.chrome_metrics.right_chrome_left_x.clone(),
                real_slot: self.chrome_metrics.real_right_chrome_left_x.clone(),
                y_bounds_slot: self.chrome_metrics.right_chrome_y_bounds.clone(),
                css_id: "chrome-right",
                elem_id: if full_height_only {
                    "chrome-right-full"
                } else {
                    "chrome-right"
                },
            }
        }
    }

    pub(in crate::window) fn is_any_chrome_drag_active(&self) -> bool {
        self.toolbar.drag.is_some_and(|d| d.dragging)
            || self.toolbar.palette_drag.is_some_and(|d| d.dragging)
            || self.tab_strip.drag.is_some_and(|d| d.dragging)
    }

    pub(in crate::window) const fn should_render_side_panel_resize_handle(
        is_vertical: bool,
        side_collapsed: bool,
        drag_active: bool,
    ) -> bool {
        is_vertical && !side_collapsed && !drag_active
    }

    pub(super) fn begin_side_panel_resize(
        &mut self,
        panel_id: String,
        edge: PanelEdge,
        start_width_px: f32,
        cx: &mut Context<Self>,
    ) {
        self.close_widget_popover(false, cx);
        let pre_resize_snapshot = self
            .toolbar
            .customize_active
            .then(|| drag::CustomizeToolbarSnapshot::from_settings(&self.settings));
        let (start_screen_x, _) = capture_cursor_screen_pos().unwrap_or((0, 0));
        let generation = self
            .chrome_metrics
            .side_panel_resize_generation
            .wrapping_add(1);
        self.chrome_metrics.side_panel_resize_generation = generation;
        self.chrome_metrics.side_panel_resize = Some(state::SidePanelResizeState {
            panel_id,
            edge,
            start_screen_x,
            start_width_px,
            pre_resize_snapshot,
        });
        crate::platform::set_side_panel_resizing(true);
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        if this.chrome_metrics.side_panel_resize_generation != generation
                            || this.chrome_metrics.side_panel_resize.is_none()
                        {
                            return false;
                        }
                        if !left_mouse_button_down() {
                            this.finish_side_panel_resize(cx);
                            return false;
                        }
                        if let Some((sx, _)) = capture_cursor_screen_pos() {
                            this.update_side_panel_resize_at_screen_x(sx, cx);
                        }
                        true
                    })
                    .unwrap_or_else(|_| {
                        crate::platform::set_side_panel_resizing(false);
                        false
                    });
                if !still_active {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn finish_side_panel_resize(&mut self, cx: &mut Context<Self>) {
        crate::platform::set_side_panel_resizing(false);
        let Some(resize) = self.chrome_metrics.side_panel_resize.take() else {
            return;
        };
        if let Some(snap) = resize.pre_resize_snapshot
            && self.toolbar.customize_active
            && drag::CustomizeToolbarSnapshot::from_settings(&self.settings) != snap
        {
            self.push_customize_undo_snapshot(snap);
            self.sync_customize_palette_state(cx);
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    fn update_side_panel_resize_at_screen_x(&mut self, sx: i32, cx: &mut Context<Self>) {
        let Some(resize) = self.chrome_metrics.side_panel_resize.clone() else {
            return;
        };
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let delta_px = vetra_core::num::i32_to_f32(sx - resize.start_screen_x) / scale;
        let raw_width = match resize.edge {
            PanelEdge::Left => resize.start_width_px + delta_px,
            PanelEdge::Right => resize.start_width_px - delta_px,
            PanelEdge::Top | PanelEdge::Bottom => return,
        };
        let clamped = vetra_core::num::f32_to_u16(raw_width.round()).clamp(
            vetra_core::SIDE_PANEL_MIN_WIDTH_PX,
            vetra_core::SIDE_PANEL_MAX_WIDTH_PX,
        );
        if let Some(panel) = self.settings.panel_by_id_mut(&resize.panel_id)
            && panel.resolved_width_px() != clamped
        {
            panel.set_width_px(clamped);
            cx.notify();
        }
    }

    pub(super) fn render_side_panel_resize_handle(
        &self,
        panel_id: String,
        edge: PanelEdge,
        current_width_px: f32,
        cover_outer_border: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_resizing = self
            .chrome_metrics
            .side_panel_resize
            .as_ref()
            .is_some_and(|r| r.panel_id == panel_id);
        let accent = self.ui_palette().accent_border;
        let handle_id = SharedString::from(format!("side-panel-resize-{panel_id}"));
        let pid = panel_id;
        let on_down = cx.listener(move |this, _ev: &gpui::MouseDownEvent, _window, cx| {
            this.begin_side_panel_resize(pid.clone(), edge, current_width_px, cx);
            cx.stop_propagation();
        });
        let motion = InteractiveMotion::new(handle_id.clone(), move |frame| {
            let active_alpha = if is_resizing {
                0.85
            } else {
                0.65 * frame.hover
            };
            let mut strip = div()
                .id(handle_id.clone())
                .w(px(SIDE_PANEL_RESIZE_HANDLE_WIDTH_PX))
                .h_full()
                .cursor_col_resize()
                .flex()
                .items_center()
                .on_mouse_down(gpui::MouseButton::Left, on_down);
            strip = match edge {
                PanelEdge::Left => strip.justify_end(),
                _ => strip.justify_start(),
            };
            if active_alpha > 0.01 {
                strip = strip.child(div().w(px(2.0)).h_full().bg(accent.opacity(active_alpha)));
            }
            strip
        });

        let outer_offset = if cover_outer_border { -1.0 } else { 0.0 };
        let mut wrapper = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(SIDE_PANEL_RESIZE_HANDLE_WIDTH_PX));
        wrapper = match edge {
            PanelEdge::Left => wrapper.right(px(outer_offset)),
            _ => wrapper.left(px(outer_offset)),
        };
        wrapper.child(motion).into_any_element()
    }

    pub(super) fn render_vertical_empty_edge_hint(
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
                    .w(px(EMPTY_EDGE_HINT_HEIGHT_PX))
                    .h_full()
                    .child(probe)
                    .into_any_element(),
            );
        }
        let badge = Self::build_vertical_edge_plus_badge(fill_col, border_col, text_col);
        let mut col = div()
            .relative()
            .w(px(EMPTY_EDGE_HINT_HEIGHT_PX))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(probe);
        if hover_phase > 0.005 {
            col = col.child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .bottom(px(8.0))
                    .w(px(3.0))
                    .rounded_full()
                    .bg(accent.opacity(hover_phase)),
            );
        }
        col = col.child(badge);
        let col_w = (EMPTY_EDGE_HINT_HEIGHT_PX * vis_phase).max(0.0);
        let shifted = match edge {
            PanelEdge::Right => div().h_full().child(col),
            _ => div()
                .h_full()
                .ml(px(-EMPTY_EDGE_HINT_HEIGHT_PX * (1.0 - vis_phase)))
                .child(col),
        };
        Some(
            div()
                .w(px(col_w))
                .h_full()
                .overflow_hidden()
                .opacity(vis_phase)
                .child(shifted)
                .into_any_element(),
        )
    }

    fn build_vertical_edge_plus_badge(
        fill_col: Hsla,
        border_col: Hsla,
        text_col: Hsla,
    ) -> gpui::Div {
        div()
            .w(px(22.0))
            .h(px(22.0))
            .rounded_full()
            .border_1()
            .border_color(border_col)
            .bg(fill_col)
            .flex()
            .items_center()
            .justify_center()
            .text_color(text_col)
            .child(VectorIcon::new(IconGlyph::Plus).size(12.0))
    }

    pub(super) fn build_vertical_panel_seam_indicator(
        seam_x: f32,
        place_left: bool,
        alpha: f32,
    ) -> AnyElement {
        let accent: Hsla = rgba(0x60_a5_fa_ff).into();
        let line_left = if place_left {
            (seam_x - 3.0).max(0.0)
        } else {
            (seam_x - 1.5).max(0.0)
        };
        let chip_left = if place_left {
            (seam_x - 26.0).max(0.0)
        } else if seam_x < 12.0 {
            seam_x + 4.0
        } else {
            seam_x - 11.0
        };
        let badge = div()
            .w(px(22.0))
            .h(px(22.0))
            .rounded_full()
            .border_1()
            .border_color(accent.opacity(0.85))
            .bg(rgba(0x1e_3a_5f_ee))
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgba(0xdb_ea_fe_ff))
            .child(VectorIcon::new(IconGlyph::Plus).size(12.0));
        div()
            .absolute()
            .inset_0()
            .opacity(alpha)
            .child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .bottom(px(8.0))
                    .left(px(line_left))
                    .w(px(3.0))
                    .rounded_full()
                    .bg(accent),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(chip_left))
                    .flex()
                    .items_center()
                    .child(badge),
            )
            .into_any_element()
    }

    pub(super) fn render_side_chrome_area(
        &mut self,
        edge: PanelEdge,
        full_height_only: bool,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let has_any_edge_panels = self.settings.panel_count_on_edge(edge) > 0;
        let has_matching_panels = self
            .settings
            .panels_on_edge(edge)
            .any(|(_, p)| p.full_height == full_height_only);
        let has_closing = !full_height_only
            && self
                .chrome_metrics
                .closing_panels
                .iter()
                .any(|c| c.edge == edge);
        let has_real = has_matching_panels || has_closing;
        let has_hint = !full_height_only
            && !has_any_edge_panels
            && self.toolbar.empty_edge_hints.contains_key(&edge);

        let SideChromeEdgeSlots {
            edge_slot,
            real_slot,
            y_bounds_slot,
            css_id,
            elem_id,
        } = self.side_chrome_edge_slots(edge, full_height_only);

        if !has_real && !has_hint {
            if !has_any_edge_panels && !has_closing && !has_hint {
                *edge_slot.borrow_mut() = None;
                *real_slot.borrow_mut() = None;
                *y_bounds_slot.borrow_mut() = None;
            }
            return None;
        }
        if !has_any_edge_panels && !has_closing {
            *real_slot.borrow_mut() = None;
            *y_bounds_slot.borrow_mut() = None;
        }

        let owns_viewport_edge = !full_height_only
            || !self
                .settings
                .panels_on_edge(edge)
                .any(|(_, p)| !p.full_height && self.is_side_panel_currently_rendered(p));

        let side_style = self.resolve_chrome_style(Some(css_id), &[]);
        let side_panels = self.build_edge_panels(edge, Some(full_height_only), metrics, window, cx);
        if side_panels.is_empty() {
            if owns_viewport_edge {
                *edge_slot.borrow_mut() = None;
                *real_slot.borrow_mut() = None;
                *y_bounds_slot.borrow_mut() = None;
            }
            return None;
        }
        let bounds_probe = Self::build_side_chrome_bounds_probe(
            edge,
            owns_viewport_edge,
            has_real,
            edge_slot,
            real_slot,
            y_bounds_slot,
        );

        let mut container = apply_style(div().id(elem_id), &side_style)
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .child(bounds_probe);
        if has_real {
            container = container.relative();
        } else {
            container = container.absolute().top_0().bottom_0();
            container = if edge == PanelEdge::Left {
                container.left_0()
            } else {
                container.right_0()
            };
        }
        for panel in side_panels {
            container = container.child(panel);
        }
        if owns_viewport_edge
            && let Some(handle) =
                self.render_outer_side_panel_resize_handle(edge, full_height_only, cx)
        {
            container = container.child(handle);
        }
        let origin_x = if edge == PanelEdge::Left {
            0.0
        } else {
            (*self.chrome_metrics.right_chrome_left_x.borrow()).unwrap_or(0.0)
        };
        if owns_viewport_edge
            && let Some(seam_overlay) = self.render_panel_seam_overlay(edge, origin_x, metrics)
        {
            container = container.child(seam_overlay);
        }
        if let Some(shield) = self.render_tab_drag_shield("chrome-side-tab-drag-shield") {
            container = container.child(shield);
        }
        Some(container.into_any_element())
    }

    fn build_side_chrome_bounds_probe(
        edge: PanelEdge,
        owns_viewport_edge: bool,
        has_real: bool,
        edge_slot: Rc<RefCell<Option<f32>>>,
        real_slot: Rc<RefCell<Option<f32>>>,
        y_bounds_slot: Rc<RefCell<Option<(f32, f32)>>>,
    ) -> AnyElement {
        canvas(
            move |bounds, _window, _cx| {
                if !owns_viewport_edge {
                    return;
                }
                let w = f32::from(bounds.size.width);
                let measured = (w > 0.5).then(|| {
                    if edge == PanelEdge::Left {
                        f32::from(bounds.origin.x + bounds.size.width)
                    } else {
                        f32::from(bounds.origin.x)
                    }
                });
                let y_bounds = (w > 0.5 && f32::from(bounds.size.height) > 0.5).then(|| {
                    (
                        f32::from(bounds.origin.y),
                        f32::from(bounds.origin.y + bounds.size.height),
                    )
                });
                *edge_slot.borrow_mut() = measured;
                if has_real {
                    *real_slot.borrow_mut() = measured;
                    *y_bounds_slot.borrow_mut() = y_bounds;
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    fn render_outer_side_panel_resize_handle(
        &self,
        edge: PanelEdge,
        full_height_only: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Attach the outermost side panel's resize handle to the container bordering
        // the web viewport, covering its outer 1px border so there is zero dead gap.
        let outer_panel = if edge == PanelEdge::Left {
            self.settings
                .panels_on_edge(edge)
                .filter(|(_, p)| {
                    p.full_height == full_height_only && self.is_side_panel_currently_rendered(p)
                })
                .last()
        } else {
            self.settings.panels_on_edge(edge).find(|(_, p)| {
                p.full_height == full_height_only && self.is_side_panel_currently_rendered(p)
            })
        };
        let (_, panel_cfg) = outer_panel?;
        let (phase, settled) = self
            .chrome_metrics
            .panel_slides
            .get(&panel_cfg.id)
            .map_or((1.0, true), |s| (s.phase(), s.is_settled()));
        if !panel_cfg.auto_hide && (!settled || phase <= 0.95) {
            return None;
        }
        let side_collapsed =
            panel_cfg.auto_hide && (!self.toolbar.customize_active || phase < 0.15);
        let drag_active = self.is_any_chrome_drag_active();
        Self::should_render_side_panel_resize_handle(true, side_collapsed, drag_active).then(|| {
            let panel_id = panel_cfg.id.clone();
            let expanded_w = f32::from(panel_cfg.resolved_width_px());
            self.render_side_panel_resize_handle(panel_id, edge, expanded_w, true, cx)
        })
    }
}
