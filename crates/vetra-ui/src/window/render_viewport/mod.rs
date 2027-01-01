mod bookmarks_page;
mod history_page;
mod pages;
mod settings_page;
mod side_chrome;
mod side_overlay;

#[cfg(test)]
pub(in crate::window) use side_overlay::side_hover_dwell_ready;
pub(in crate::window) use side_overlay::{
    SidePanelOverlayFrameClip, SidePanelOverlayView, should_use_side_panel_overlay,
};

use super::render_chrome::{
    ChromePanelRenderOptions, SIDE_PANEL_COLLAPSED_WIDTH_PX, VerticalTabStripRenderOptions,
};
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
    chrome_reveal_phase: f32,
    chrome_reveal_settled: bool,
}

const EMPTY_EDGE_HINT_HEIGHT_PX: f32 = 28.0;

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
    pub(super) fn schedule_external_file_drag_hover_raise(&self, cx: &mut Context<Self>) {
        let hwnd = self.window_hwnd.load(Ordering::Relaxed);
        let mut drop_state = self.tab_strip.external_file_drop.borrow_mut();
        if hwnd == 0 || is_window_top_normal_window(hwnd) || !is_cursor_over_window(hwnd) {
            drop_state.raise_task = None;
            return;
        }
        if drop_state.raise_task.is_some() {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(EXTERNAL_FILE_DRAG_HOVER_RAISE_DWELL)
                .await;
            let hwnd_to_raise = this
                .update(cx, |view, _cx| {
                    let mut state = view.tab_strip.external_file_drop.borrow_mut();
                    state.raise_task = None;
                    let hwnd = view.window_hwnd.load(Ordering::Relaxed);
                    (hwnd != 0).then_some(hwnd)
                })
                .ok()
                .flatten();
            if let Some(hwnd) = hwnd_to_raise
                && any_mouse_button_down()
                && is_cursor_over_window(hwnd)
                && !is_window_top_normal_window(hwnd)
            {
                let raised = raise_window_to_top_noactivate(hwnd);
                debug!(
                    hwnd,
                    raised, "Raised background Vetra window during external file drag hover"
                );
            }
        });
        drop_state.raise_task = Some(task);
    }

    pub(super) fn sync_external_file_drag_hover_raise(&self, cx: &mut Context<Self>) {
        if !cx.has_active_drag() {
            let hwnd = self.window_hwnd.load(Ordering::Relaxed);
            if !any_mouse_button_down() || !is_cursor_over_window(hwnd) {
                self.tab_strip.external_file_drop.borrow_mut().raise_task = None;
            }
            return;
        }
        self.schedule_external_file_drag_hover_raise(cx);
    }

    fn sync_pre_render_window_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        sync_window_hover_state(window, cx);
        self.sync_external_file_drag_hover_raise(cx);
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
        self.sync_find_bar_for_active_tab(window, cx);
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
        if self.stop_all_text_input_drags() {
            cx.notify();
        }
        self.nav_history.press_state = None;
        *self.nav_history.hold_task.borrow_mut() = None;
        *self.tab_strip.scroll_hold_task.borrow_mut() = None;
        self.bookmarks_bar.suppress_next_click_anchor = None;
        self.finish_bookmark_drag(cx);
        self.finish_bookmarks_bar_drag(cx);
        self.finish_toolbar_drag(cx);
    }

    fn build_root_container(&self, visual_fullscreen: bool, cx: &mut Context<Self>) -> gpui::Div {
        let root_style = self.resolve_chrome_style(Some("root"), &[]);
        let mut root = apply_style(div(), &root_style)
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.is_any_popup_menu_open(cx) {
                        this.dismiss_all_popup_menus(cx);
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if this.is_any_popup_menu_open(cx) {
                        this.dismiss_all_popup_menus(cx);
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Middle,
                cx.listener(|this, _, _, cx| {
                    if this.is_any_popup_menu_open(cx) {
                        this.dismiss_all_popup_menus(cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.handle_root_left_mouse_up(cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.stop_all_text_input_drags() {
                        cx.notify();
                    }
                    this.finish_bookmark_drag(cx);
                    this.finish_bookmarks_bar_drag(cx);
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Middle,
                cx.listener(|this, _, _, _| {
                    this.tab_context_menu.middle_pressed_tab = None;
                    this.bookmarks_bar.middle_pressed_bookmark = None;
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, _| {
                    this.tab_context_menu.right_pressed_tab = None;
                    this.nav_history.right_pressed_nav = None;
                    this.toolbar.right_pressed_toolbar = false;
                    this.bookmarks_bar.right_pressed_target = None;
                }),
            )
            .on_drop(
                cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    this.handle_external_paths_drop(paths.paths(), window, cx);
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

    fn is_panel_target_visible(
        &self,
        panel: &vetra_core::ChromePanelConfig,
        any_popup_open: bool,
        now: Instant,
    ) -> bool {
        let is_popup_window_tab_strip =
            self.is_popup_window && panel.items.contains(&ToolbarItem::TabStrip);
        if super::bookmarks_bar::should_collapse_panel_for_hidden_bookmarks_bar(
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
                let visible = !super::bookmarks_bar::should_collapse_panel_for_hidden_bookmarks_bar(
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

    pub(super) fn is_side_panel_currently_rendered(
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

    fn step_chrome_frame_animations(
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

    fn active_hovered_new_panel_slot(&self) -> Option<NewPanelDropSlot> {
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

    fn build_new_panel_pill(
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

    fn render_panel_seam_overlay(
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
        side_collapsed: bool,
        expand_phase: f32,
        metrics: ChromeFrameMetrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        panel_cfg.items.contains(&ToolbarItem::TabStrip).then(|| {
            if is_vertical {
                self.render_vertical_tab_strip_widget(
                    &VerticalTabStripRenderOptions {
                        panel_id: &panel_cfg.id,
                        collapsed: side_collapsed,
                        expand_phase,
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

    fn build_edge_panels(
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

    fn render_top_chrome_area(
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
        self.wrap_chrome_reveal_transition(chrome, anim)
    }

    fn render_bottom_chrome_area(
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
        Some(chrome_bottom.into_any_element())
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
                        } else if this.stop_all_text_input_drags() {
                            cx.notify();
                        }
                    });
                },
                move |_event, _window, cx| {
                    let _ = weak_up.update(cx, |this, cx| {
                        if this.stop_all_text_input_drags() {
                            cx.notify();
                        }
                    });
                },
            ))
            .into_any_element()
    }
    fn render_bookmark_drag_capture_overlay(cx: &mut Context<Self>) -> AnyElement {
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
                            this.update_bookmark_drag_move(event.position, cx);
                        } else {
                            this.finish_bookmark_drag(cx);
                        }
                    });
                },
                move |_event, _window, cx| {
                    let finished_active = weak_up
                        .update(cx, Self::finish_bookmark_drag)
                        .unwrap_or(false);
                    if finished_active {
                        cx.stop_propagation();
                    }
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
        let anim =
            self.step_chrome_frame_animations(metrics.now, metrics.reduce_motion, window, cx);
        let mut layout_shell = div().relative().size_full().flex().flex_row();
        if !visual_fullscreen
            && let Some(left_full) =
                self.render_side_chrome_area(PanelEdge::Left, true, metrics, window, cx)
        {
            layout_shell = layout_shell.child(left_full);
        }
        let mut center = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col();
        if !visual_fullscreen {
            center = center.child(self.render_top_chrome_area(anim, metrics, window, cx));
        }
        let mut middle = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_row();
        self.prepare_and_step_customize_scrim(visual_fullscreen, window, cx);
        if !visual_fullscreen
            && let Some(left_chrome) =
                self.render_side_chrome_area(PanelEdge::Left, false, metrics, window, cx)
        {
            middle = middle.child(left_chrome);
        }
        middle = middle.child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.render_viewport_slot(cx)),
        );
        if !visual_fullscreen
            && let Some(right_chrome) =
                self.render_side_chrome_area(PanelEdge::Right, false, metrics, window, cx)
        {
            middle = middle.child(right_chrome);
        }
        center = center.child(middle);
        if !visual_fullscreen
            && let Some(bottom_chrome) = self.render_bottom_chrome_area(metrics, window, cx)
        {
            center = center.child(bottom_chrome);
        }
        layout_shell = layout_shell.child(center);
        if !visual_fullscreen
            && let Some(right_full) =
                self.render_side_chrome_area(PanelEdge::Right, true, metrics, window, cx)
        {
            layout_shell = layout_shell.child(right_full);
        }
        root = root.child(layout_shell);
        if self.is_any_text_input_dragging() {
            root = root.child(Self::render_text_drag_capture_overlay(cx));
        }
        if self.internal_pages.bookmarks.drag.is_some() {
            root = root.child(Self::render_bookmark_drag_capture_overlay(cx));
        }
        if !visual_fullscreen {
            self.sync_customize_toolbar_bar_window(window, cx);
        } else if self.toolbar.bar_window.is_some()
            || self.toolbar.bar_opening
            || self.toolbar.scrim_hwnd != 0
            || self.toolbar.closing_scrim_cell.is_some()
        {
            self.close_customize_toolbar_bar(cx);
        }
        self.sync_side_panel_overlays(visual_fullscreen, window, cx);
        root
    }
}
