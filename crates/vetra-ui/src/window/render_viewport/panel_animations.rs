use super::super::*;
use super::{ChromeFrameAnimState, side_overlay};

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat pure policy snapshot for panel auto-hide visibility"
)]
#[derive(Debug, Clone, Copy)]
pub(in crate::window) struct AutoHidePanelTargetInput {
    pub(in crate::window) auto_hide: bool,
    pub(in crate::window) is_popup_window_tab_strip: bool,
    pub(in crate::window) customize_active: bool,
    pub(in crate::window) edge_hovered: bool,
    pub(in crate::window) keep_side_open: bool,
    pub(in crate::window) script_visible: bool,
}

pub(in crate::window) const fn resolve_auto_hide_panel_target_visible(
    input: AutoHidePanelTargetInput,
) -> bool {
    if input.is_popup_window_tab_strip {
        return false;
    }
    if !input.auto_hide {
        return input.script_visible;
    }
    input.customize_active || input.edge_hovered || input.keep_side_open || input.script_visible
}

impl VetraWindow {
    fn spawn_closing_animations_for_removed_panels(
        &mut self,
        current_layout: &[(String, PanelEdge, usize)],
        now: Instant,
        reduce_motion: bool,
    ) {
        if !self.chrome_metrics.panel_slides_initialized {
            return;
        }
        for (old_id, old_edge, old_pos) in &self.chrome_metrics.prev_panel_layout {
            let still_on_same_edge = current_layout
                .iter()
                .any(|(id, edge, _)| id == old_id && *edge == *old_edge);
            if still_on_same_edge {
                continue;
            }
            let prev_slide = self.chrome_metrics.panel_slides.remove(old_id);
            let height_px = self
                .chrome_metrics
                .panel_heights
                .get(old_id)
                .map_or(DEFAULT_URL_BAR_HEIGHT_PX, |c| c.get());
            if !reduce_motion && height_px > 2.0 {
                let mut slide =
                    prev_slide.unwrap_or_else(|| crate::motion::TabBarSlideState::new(true, now));
                if slide.phase() > 0.01 {
                    slide.set_target(false, now, false);
                    self.chrome_metrics
                        .closing_panels
                        .push(state::ClosingPanelAnim {
                            id: old_id.clone(),
                            edge: *old_edge,
                            edge_pos: *old_pos,
                            height_px,
                            slide,
                        });
                }
            }
        }
    }

    pub(super) fn is_panel_target_visible(
        &self,
        panel: &vetra_core::ChromePanelConfig,
        any_popup_open: bool,
        now: Instant,
    ) -> bool {
        let is_popup_window_tab_strip =
            self.is_popup_window && panel.items.contains(&ToolbarItem::TabStrip);
        if crate::window::bookmarks_bar::should_collapse_panel_for_hidden_bookmarks_bar(
            panel,
            self.toolbar.customize_active,
            self.is_bookmarks_bar_currently_visible(),
        ) {
            return false;
        }
        if !self.toolbar.customize_active
            && self
                .chrome_metrics
                .side_panels_collapsing_from_customize
                .contains(&panel.id)
        {
            return false;
        }
        let script_visible = self.state.is_panel_visible(&panel.id);
        let edge_hovered = if panel.auto_hide {
            match panel.edge {
                PanelEdge::Top => self.chrome_metrics.pointer_near_top,
                PanelEdge::Bottom => self.chrome_metrics.pointer_near_bottom,
                PanelEdge::Left => {
                    let phase = self
                        .chrome_metrics
                        .panel_slides
                        .get(&panel.id)
                        .map_or(0.0, crate::motion::TabBarSlideState::phase);
                    side_overlay::side_hover_dwell_ready(
                        self.chrome_metrics.pointer_near_left,
                        phase,
                        self.chrome_metrics.left_hover_entered_at,
                        self.chrome_metrics.left_hover_left_at,
                        now,
                        any_popup_open,
                    )
                }
                PanelEdge::Right => {
                    let phase = self
                        .chrome_metrics
                        .panel_slides
                        .get(&panel.id)
                        .map_or(0.0, crate::motion::TabBarSlideState::phase);
                    side_overlay::side_hover_dwell_ready(
                        self.chrome_metrics.pointer_near_right,
                        phase,
                        self.chrome_metrics.right_hover_entered_at,
                        self.chrome_metrics.right_hover_left_at,
                        now,
                        any_popup_open,
                    )
                }
            }
        } else {
            false
        };
        let keep_side_open = panel.edge.is_vertical()
            && ((self.address.focused && panel.items.contains(&ToolbarItem::AddressBar))
                || self
                    .chrome_metrics
                    .side_panel_resize
                    .as_ref()
                    .is_some_and(|r| r.panel_id == panel.id));
        resolve_auto_hide_panel_target_visible(AutoHidePanelTargetInput {
            auto_hide: panel.auto_hide,
            is_popup_window_tab_strip,
            customize_active: self.toolbar.customize_active,
            edge_hovered,
            keep_side_open,
            script_visible,
        })
    }

    fn collect_panel_auto_hide_targets(
        &mut self,
        any_popup_open: bool,
        now: Instant,
    ) -> (Vec<(String, PanelEdge, bool)>, bool) {
        let has_expanded_auto_hide_on_edge = |edge: PanelEdge| {
            self.settings.panels.iter().any(|p| {
                p.auto_hide
                    && p.edge == edge
                    && !self
                        .chrome_metrics
                        .side_panels_collapsing_from_customize
                        .contains(&p.id)
                    && self
                        .chrome_metrics
                        .panel_slides
                        .get(&p.id)
                        .is_some_and(|s| s.phase() > 0.005)
            })
        };
        if self.chrome_metrics.pointer_near_left {
            self.chrome_metrics.left_hover_entered_at.get_or_insert(now);
            self.chrome_metrics.left_hover_left_at = None;
        } else {
            self.chrome_metrics.left_hover_entered_at = None;
            if has_expanded_auto_hide_on_edge(PanelEdge::Left) {
                self.chrome_metrics.left_hover_left_at.get_or_insert(now);
            } else {
                self.chrome_metrics.left_hover_left_at = None;
            }
        }
        if self.chrome_metrics.pointer_near_right {
            self.chrome_metrics
                .right_hover_entered_at
                .get_or_insert(now);
            self.chrome_metrics.right_hover_left_at = None;
        } else {
            self.chrome_metrics.right_hover_entered_at = None;
            if has_expanded_auto_hide_on_edge(PanelEdge::Right) {
                self.chrome_metrics.right_hover_left_at.get_or_insert(now);
            } else {
                self.chrome_metrics.right_hover_left_at = None;
            }
        }

        let mut waiting_side_hover_dwell = false;
        let panel_targets: Vec<(String, PanelEdge, bool)> = self
            .settings
            .panels
            .iter()
            .map(|p| {
                let target_visible = self.is_panel_target_visible(p, any_popup_open, now);
                if p.auto_hide
                    && p.edge.is_vertical()
                    && !self
                        .chrome_metrics
                        .side_panels_collapsing_from_customize
                        .contains(&p.id)
                {
                    let (hovered, left_at) = if p.edge == PanelEdge::Left {
                        (
                            self.chrome_metrics.pointer_near_left,
                            self.chrome_metrics.left_hover_left_at,
                        )
                    } else {
                        (
                            self.chrome_metrics.pointer_near_right,
                            self.chrome_metrics.right_hover_left_at,
                        )
                    };
                    if (!target_visible && !any_popup_open && hovered)
                        || (target_visible
                            && !hovered
                            && left_at.is_some_and(|t| {
                                now.saturating_duration_since(t)
                                    < side_overlay::SIDE_PANEL_HOVER_COLLAPSE_DELAY
                            }))
                    {
                        waiting_side_hover_dwell = true;
                    }
                }
                (p.id.clone(), p.edge, target_visible)
            })
            .collect();
        (panel_targets, waiting_side_hover_dwell)
    }

    fn step_panel_auto_hide_animations(
        &mut self,
        now: Instant,
        reduce_motion: bool,
        cx: &App,
    ) -> bool {
        let any_popup_open = self.is_any_popup_menu_open(cx);
        let mut current_layout: Vec<(String, PanelEdge, usize)> =
            Vec::with_capacity(self.settings.panels.len());
        for edge in PanelEdge::ALL {
            for (pos, (_, panel)) in self.settings.panels_on_edge(edge).enumerate() {
                current_layout.push((panel.id.clone(), edge, pos));
            }
        }
        self.spawn_closing_animations_for_removed_panels(&current_layout, now, reduce_motion);

        let active_panel_ids: HashSet<String> =
            self.settings.panels.iter().map(|p| p.id.clone()).collect();
        self.chrome_metrics
            .panel_slides
            .retain(|id, _| active_panel_ids.contains(id));
        self.chrome_metrics
            .panel_heights
            .retain(|id, _| active_panel_ids.contains(id));
        self.toolbar
            .panel_bounds
            .retain(|id, _| active_panel_ids.contains(id));

        let initialized = self.chrome_metrics.panel_slides_initialized;
        let (panel_targets, waiting_side_hover_dwell) =
            self.collect_panel_auto_hide_targets(any_popup_open, now);
        let mut all_panels_settled = !waiting_side_hover_dwell;
        for (panel_id, panel_edge, target_visible) in panel_targets {
            let dynamics = if panel_edge.is_vertical() {
                crate::motion::PanelSlideDynamics::SideOverlay
            } else {
                crate::motion::PanelSlideDynamics::HorizontalBar
            };
            let revived_slide = self
                .chrome_metrics
                .closing_panels
                .iter()
                .position(|c| c.id == panel_id && c.edge == panel_edge)
                .map(|idx| self.chrome_metrics.closing_panels.remove(idx).slide);
            let slide = self
                .chrome_metrics
                .panel_slides
                .entry(panel_id.clone())
                .or_insert_with(|| {
                    if let Some(prev) = revived_slide {
                        prev
                    } else if initialized && !reduce_motion && target_visible {
                        crate::motion::TabBarSlideState::new_with_dynamics(false, dynamics, now)
                    } else {
                        crate::motion::TabBarSlideState::new_with_dynamics(
                            target_visible,
                            dynamics,
                            now,
                        )
                    }
                });
            slide.set_dynamics(dynamics);
            slide.set_target(target_visible, now, reduce_motion);
            let (_, settled) = slide.step(now, reduce_motion);
            if !settled {
                all_panels_settled = false;
            }
            self.chrome_metrics
                .panel_heights
                .entry(panel_id.clone())
                .or_insert_with(|| Rc::new(Cell::new(DEFAULT_URL_BAR_HEIGHT_PX)));
            self.toolbar
                .panel_bounds
                .entry(panel_id)
                .or_insert_with(|| Rc::new(RefCell::new(None)));
        }

        for closing in &mut self.chrome_metrics.closing_panels {
            let (_, settled) = closing.slide.step(now, reduce_motion);
            if !settled {
                all_panels_settled = false;
            }
        }
        self.chrome_metrics
            .closing_panels
            .retain(|c| c.slide.should_render_panel());
        self.prune_side_panels_collapsing_from_customize();

        self.chrome_metrics.panel_slides_initialized = true;
        self.chrome_metrics.prev_panel_layout = current_layout;

        let all_rails_settled = self.step_side_panel_rail_slides(now, reduce_motion);

        let tab_panel_visible = self
            .settings
            .panels
            .iter()
            .find(|p| p.items.contains(&ToolbarItem::TabStrip))
            .is_some_and(|p| self.is_panel_target_visible(p, any_popup_open, now));
        self.tab_strip
            .slide
            .set_target(tab_panel_visible, now, reduce_motion);
        let (_, tab_bar_settled) = self.tab_strip.slide.step(now, reduce_motion);
        all_panels_settled && all_rails_settled && tab_bar_settled
    }

    fn prune_side_panels_collapsing_from_customize(&mut self) {
        self.chrome_metrics
            .side_panels_collapsing_from_customize
            .retain(|id| {
                !self.toolbar.customize_active
                    && self
                        .settings
                        .panels
                        .iter()
                        .any(|p| p.id == *id && p.edge.is_vertical() && p.auto_hide)
                    && self
                        .chrome_metrics
                        .panel_slides
                        .get(id)
                        .is_some_and(|s| s.phase() > 0.005)
            });
    }

    fn step_side_panel_rail_slides(&mut self, now: Instant, reduce_motion: bool) -> bool {
        let customizing = self.toolbar.customize_active;
        let bookmarks_bar_visible = self.is_bookmarks_bar_currently_visible();
        let rail_targets: Vec<(String, bool)> = self
            .settings
            .panels
            .iter()
            .filter(|p| p.edge.is_vertical() && p.auto_hide)
            .map(|p| {
                let visible =
                    !crate::window::bookmarks_bar::should_collapse_panel_for_hidden_bookmarks_bar(
                        p,
                        customizing,
                        bookmarks_bar_visible,
                    );
                (p.id.clone(), visible)
            })
            .collect();
        let active_ids: HashSet<&str> = rail_targets.iter().map(|(id, _)| id.as_str()).collect();
        self.chrome_metrics
            .panel_rail_slides
            .retain(|id, _| active_ids.contains(id.as_str()));

        let mut all_settled = true;
        for (panel_id, target_visible) in rail_targets {
            let slide = self
                .chrome_metrics
                .panel_rail_slides
                .entry(panel_id)
                .or_insert_with(|| {
                    crate::motion::TabBarSlideState::new_with_dynamics(
                        target_visible,
                        crate::motion::PanelSlideDynamics::HorizontalBar,
                        now,
                    )
                });
            slide.set_target(target_visible, now, reduce_motion);
            let (_, settled) = slide.step(now, reduce_motion);
            if !settled {
                all_settled = false;
            }
        }
        all_settled
    }

    pub(in crate::window) fn is_side_panel_currently_rendered(
        &self,
        panel: &vetra_core::ChromePanelConfig,
    ) -> bool {
        if panel.auto_hide {
            self.chrome_metrics
                .panel_rail_slides
                .get(&panel.id)
                .is_none_or(crate::motion::TabBarSlideState::should_render_panel)
        } else {
            self.chrome_metrics
                .panel_slides
                .get(&panel.id)
                .is_none_or(crate::motion::TabBarSlideState::should_render_panel)
        }
    }

    fn step_slide_offset_map<K: Eq + std::hash::Hash>(
        offsets: &mut HashMap<K, ToolbarSlideOffset>,
        last_step: &mut Option<Instant>,
        now: Instant,
        reduce_motion: bool,
        prune_settled: bool,
    ) -> bool {
        let dt = last_step.map_or(1.0 / 60.0, |prev| {
            now.saturating_duration_since(prev).as_secs_f32()
        });
        let mut settled = true;
        for state in offsets.values_mut() {
            if !state.step(dt, reduce_motion) {
                settled = false;
            }
        }
        if prune_settled {
            offsets.retain(|_, s| s.x.abs() >= 0.08 || s.vx.abs() >= 0.5);
        }
        *last_step = (!settled).then_some(now);
        settled
    }

    pub(super) fn step_chrome_frame_animations(
        &mut self,
        now: Instant,
        reduce_motion: bool,
        window: &mut Window,
        cx: &App,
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
        let all_panels_settled = self.step_panel_auto_hide_animations(now, reduce_motion, cx);
        let empty_hints_settled = self.step_empty_edge_hint_animations(now, reduce_motion);

        let (chrome_reveal_phase, chrome_reveal_settled) = fullscreen_chrome_reveal_phase(
            self.fullscreen_ui.chrome_reveal_started_at,
            now,
            reduce_motion,
        );
        if chrome_reveal_settled {
            self.fullscreen_ui.chrome_reveal_started_at = None;
        }
        let toolbar_slides_settled = Self::step_slide_offset_map(
            &mut self.toolbar.slide_offsets,
            &mut self.toolbar.slide_last_step,
            now,
            reduce_motion,
            false,
        );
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
        let bookmark_slides_settled = Self::step_slide_offset_map(
            &mut self.internal_pages.bookmarks.row_slide_offsets,
            &mut self.internal_pages.bookmarks.row_slide_last_step,
            now,
            reduce_motion,
            true,
        );
        let bbar_slides_settled = Self::step_slide_offset_map(
            &mut self.bookmarks_bar.slide_offsets,
            &mut self.bookmarks_bar.slide_last_step,
            now,
            reduce_motion,
            true,
        );
        if !self.tab_strip.opening_tabs.is_empty()
            || !self.tab_strip.closing_tabs.is_empty()
            || !self.tab_strip.fade_ghosts.is_empty()
            || !self.tab_strip.item_fade_in.is_empty()
            || !all_panels_settled
            || !empty_hints_settled
            || !chrome_reveal_settled
            || !toolbar_slides_settled
            || !tab_slides_settled
            || !bookmark_slides_settled
            || !bbar_slides_settled
            || !self.toolbar.fade_ghosts.is_empty()
            || !self.toolbar.item_fade_in.is_empty()
            || self.toolbar.bar_height_animating
            || (self.toolbar.customize_active && !reduce_motion)
        {
            window.request_animation_frame();
        }
        ChromeFrameAnimState {
            chrome_reveal_phase,
            chrome_reveal_settled,
        }
    }

    pub(super) fn active_hovered_new_panel_slot(&self) -> Option<NewPanelDropSlot> {
        self.toolbar
            .drag
            .filter(|d| d.dragging && !d.is_over_remove_zone())
            .and_then(|d| d.hovered_new_panel_slot)
            .or_else(|| {
                self.toolbar
                    .palette_drag
                    .and_then(|d| d.hovered_new_panel_slot)
            })
    }

    fn is_actively_dragging_toolbar_item(&self) -> bool {
        self.toolbar.drag.is_some_and(|d| d.dragging)
            || self.toolbar.palette_drag.is_some_and(|d| d.dragging)
    }

    fn step_empty_edge_hint_animations(&mut self, now: Instant, reduce_motion: bool) -> bool {
        let dragging = self.toolbar.customize_active && self.is_actively_dragging_toolbar_item();
        let hovered_slot = self.active_hovered_new_panel_slot();
        let mut all_settled = true;

        for edge in PanelEdge::ALL {
            if self.settings.panel_count_on_edge(edge) > 0 {
                self.toolbar.empty_edge_hints.remove(&edge);
                self.toolbar.drop_slot_bounds.remove(&(edge, 0));
                continue;
            }
            let target_vis = dragging;
            if !target_vis && !self.toolbar.empty_edge_hints.contains_key(&edge) {
                continue;
            }
            let target_hover = target_vis
                && hovered_slot
                    == Some(NewPanelDropSlot {
                        edge,
                        edge_slot_idx: 0,
                    });
            let entry =
                self.toolbar
                    .empty_edge_hints
                    .entry(edge)
                    .or_insert(state::EmptyEdgeHintAnim {
                        visibility: if reduce_motion && target_vis {
                            1.0
                        } else {
                            0.0
                        },
                        hover: 0.0,
                        last_step: now,
                    });
            let dt = now
                .saturating_duration_since(entry.last_step)
                .as_secs_f32()
                .min(0.1);
            entry.last_step = now;
            if reduce_motion {
                entry.visibility = if target_vis { 1.0 } else { 0.0 };
                entry.hover = if target_hover { 1.0 } else { 0.0 };
            } else {
                entry.visibility = if target_vis {
                    (entry.visibility + dt / 0.16).clamp(0.0, 1.0)
                } else {
                    (entry.visibility - dt / 0.12).clamp(0.0, 1.0)
                };
                entry.hover = if target_hover {
                    (entry.hover + dt / 0.12).clamp(0.0, 1.0)
                } else {
                    (entry.hover - dt / 0.10).clamp(0.0, 1.0)
                };
            }
            let vis = entry.visibility;
            let hov = entry.hover;
            if !target_vis && vis <= 0.005 {
                self.toolbar.empty_edge_hints.remove(&edge);
                self.toolbar.drop_slot_bounds.remove(&(edge, 0));
            } else {
                let target_vis_f = if target_vis { 1.0 } else { 0.0 };
                let target_hov_f = if target_hover { 1.0 } else { 0.0 };
                if (vis - target_vis_f).abs() > 0.005 || (hov - target_hov_f).abs() > 0.005 {
                    all_settled = false;
                }
            }
        }
        all_settled
    }
}
