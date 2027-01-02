use super::*;

const TAB_DRAG_POLL_INTERVAL: Duration = Duration::from_millis(8);
const DETACHED_WINDOW_DRAG_POLL_INTERVAL: Duration = Duration::from_millis(4);

#[derive(Debug, Clone, Copy)]
pub(super) struct DetachedTabDragState {
    pub(super) tab_id: TabId,
    /// Cursor offset from the window's outer top-left in physical screen pixels.
    pub(super) anchor_offset_x_px: i32,
    pub(super) anchor_offset_y_px: i32,
    /// Logical grab offset inside the tab (preserved when docking into another window).
    pub(super) grab_offset_x: f32,
    pub(super) grab_offset_y: f32,
    /// Tab width in logical px when grabbed (for proportional mapping on dock).
    pub(super) tab_width_px: f32,
    /// Original window & tab index when torn off from a multi-tab window (for `Escape` rollback).
    pub(super) origin_host_id: Option<u64>,
    pub(super) origin_tab_index: usize,
    /// Original outer screen position when dragging an existing 1-tab window (for `Escape` rollback).
    pub(super) origin_window_pos_px: Option<(i32, i32)>,
}

#[derive(Clone, Copy)]
struct VerticalPinnedGridMetrics {
    origin_x: f32,
    origin_y: f32,
    avail_w: f32,
    gap_px: f32,
    pinned_cols: usize,
}

impl VetraWindow {
    fn resolve_single_tab_target_width(&self) -> f32 {
        let base_tab_style = self.stylesheet.resolve(None, &["tab"]);
        let explicit_css_tab_w = match base_tab_style.width {
            Some(vetra_core::style::Length::Px(v)) if v > 0.0 => Some(v),
            _ => None,
        };
        let theme_min_u16 = match base_tab_style.min_width {
            Some(vetra_core::style::Length::Px(v)) if v >= 24.0 => {
                vetra_core::num::f32_to_u16(v.round())
            }
            _ => 92,
        };
        let css_max_tab_w = base_tab_style.max_width.and_then(|l| match l {
            vetra_core::style::Length::Px(v) if v > 0.0 => Some(v),
            _ => None,
        });
        let min_tab_width_px = explicit_css_tab_w.unwrap_or(f32::from(
            self.settings
                .tab_min_width
                .resolve_px(theme_min_u16, self.settings.tab_max_width_px),
        ));
        let mut max_tab_width_px = explicit_css_tab_w
            .unwrap_or(f32::from(self.settings.tab_max_width_px))
            .max(min_tab_width_px);
        if let Some(css_max) = css_max_tab_w
            && explicit_css_tab_w.is_none()
        {
            max_tab_width_px = max_tab_width_px.min(css_max.max(min_tab_width_px));
        }
        max_tab_width_px
    }

    fn tab_strip_vertical_band(&self) -> Option<(f32, f32)> {
        if let Some(bar) = self.tab_strip.bar_bounds.get() {
            let top = f32::from(bar.origin.y);
            let h = f32::from(bar.size.height);
            if h > 1.0 {
                return Some((top, top + h));
            }
        }
        if let Some(vp) = *self.tab_strip.viewport_bounds.borrow() {
            let top = f32::from(vp.origin.y);
            let h = f32::from(vp.size.height);
            if h > 1.0 {
                return Some((top, top + h));
            }
        }
        let h = self.chrome_metrics.measured_tab_bar_height.get();
        (h > 1.0).then_some((0.0, h))
    }

    fn tab_strip_dock_rect_logical(
        &self,
        window_width_fallback: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        if let Some(bar) = self.tab_strip.bar_bounds.get() {
            let left = f32::from(bar.origin.x);
            let top = f32::from(bar.origin.y);
            let w = f32::from(bar.size.width);
            let h = f32::from(bar.size.height);
            if w > 8.0 && h > 1.0 {
                return Some((left, top, left + w, top + h));
            }
        }
        if self
            .settings
            .panels
            .iter()
            .any(|p| p.items.contains(&ToolbarItem::TabStrip) && p.auto_hide)
        {
            let h = self.chrome_metrics.measured_tab_bar_height.get().max(36.0);
            let w = window_width_fallback.max(200.0);
            return Some((0.0, 0.0, w, h));
        }
        None
    }

    pub(super) fn begin_tab_drag(
        &mut self,
        tab_id: TabId,
        pointer_x: f32,
        pointer_y: f32,
        cx: &mut Context<Self>,
    ) {
        if self.toolbar.customize_active || self.is_popup_window || self.is_fullscreen() {
            return;
        }
        if !self.state.tabs.iter().any(|t| t.id == tab_id) {
            return;
        }
        let vertical = self.is_tab_strip_vertical();
        let residual_slide = self
            .tab_strip
            .slide_offsets
            .get(&tab_id)
            .map_or(0.0, |s| s.x);
        let (item_visual_left, item_visual_top) = self
            .tab_strip
            .bounds
            .borrow()
            .get(&tab_id)
            .map_or((pointer_x, pointer_y), |b| {
                if vertical {
                    (
                        f32::from(b.origin.x),
                        f32::from(b.origin.y) + residual_slide,
                    )
                } else {
                    (
                        f32::from(b.origin.x) + residual_slide,
                        f32::from(b.origin.y),
                    )
                }
            });
        let origin_tab_index = self
            .state
            .tabs
            .iter()
            .position(|t| t.id == tab_id)
            .unwrap_or(0);
        let generation = self.tab_strip.drag_generation.wrapping_add(1);
        self.tab_strip.drag_generation = generation;
        let (axis_pos, axis_visual_start) = if vertical {
            (pointer_y, item_visual_top)
        } else {
            (pointer_x, item_visual_left)
        };
        self.tab_strip.drag = Some(TabDragState {
            tab_id,
            start_x: pointer_x,
            start_y: pointer_y,
            grab_offset_x: (axis_pos - axis_visual_start).max(0.0),
            grab_offset_y: (pointer_y - item_visual_top).max(0.0),
            current_x: axis_pos,
            pointer_x,
            pointer_y,
            grab_offset_2d_x: (pointer_x - item_visual_left).max(0.0),
            turn_anchor_left: axis_visual_start,
            move_dir: 0,
            dragging: false,
            dirty: false,
            origin_host_id: Some(self.host_id.0),
            origin_tab_index,
        });
        Self::spawn_tab_drag_poller(generation, cx);
    }

    fn spawn_tab_drag_poller(generation: u64, cx: &mut Context<Self>) {
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(TAB_DRAG_POLL_INTERVAL).await;
                let esc = escape_key_down();
                let lmb = left_mouse_button_down();
                let cursor = capture_cursor_screen_pos();
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        if this.tab_strip.drag_generation != generation
                            || this.tab_strip.drag.is_none()
                            || this.toolbar.customize_active
                        {
                            return false;
                        }
                        if esc && this.tab_strip.drag.is_some_and(|d| d.dragging) {
                            this.cancel_tab_drag(cx);
                            return false;
                        }
                        if !lmb {
                            this.finish_tab_drag(cx);
                            return false;
                        }
                        if let Some((sx, sy)) = cursor {
                            this.update_tab_drag_at_screen_pos(sx, sy, cx);
                        }
                        this.tab_strip.drag_generation == generation
                            && this.tab_strip.drag.is_some()
                    })
                    .unwrap_or(false);
                if !still_active {
                    break;
                }
            }
        })
        .detach();
    }

    fn predict_and_refine_vertical_pinned_bounds(
        &mut self,
        drag: &TabDragState,
        section_range: std::ops::Range<usize>,
        grid: VerticalPinnedGridMetrics,
        dragged_is_icon_only: bool,
    ) -> Option<usize> {
        let (mut predicted_rects, _) = super::render_chrome::compute_vertical_tab_resting_rects(
            &self.state.tabs[section_range.clone()],
            grid.pinned_cols,
            grid.avail_w,
            super::render_chrome::VERTICAL_TAB_ROW_HEIGHT_PX,
            grid.gap_px,
            None,
            0.0,
        );
        let mut refined_idx = None;
        // When an icon-only pinned tab crosses a full-width titled pinned row into an adjacent
        // icon-only row, refine its horizontal column in the same tick if the pointer already lies
        // over a sibling tile in that destination row (prevents a 2-step kick on the next tick).
        if dragged_is_icon_only
            && let Some(&(_, _, dragged_y, _, _)) = predicted_rects
                .iter()
                .find(|(id, _, _, _, _)| *id == drag.tab_id)
            && let Some((same_row_idx, _)) =
                predicted_rects
                    .iter()
                    .enumerate()
                    .find(|&(_, &(id, rx, ry, rw, rh))| {
                        id != drag.tab_id
                            && (ry - dragged_y).abs() < 1.0
                            && drag.pointer_x >= grid.origin_x + rx
                            && drag.pointer_x <= grid.origin_x + rx + rw
                            && drag.pointer_y >= grid.origin_y + ry
                            && drag.pointer_y <= grid.origin_y + ry + rh
                    })
            && let Some((_, next_idx)) = self
                .state
                .move_tab(drag.tab_id, section_range.start + same_row_idx)
        {
            refined_idx = Some(next_idx);
            let (refined_rects, _) = super::render_chrome::compute_vertical_tab_resting_rects(
                &self.state.tabs[section_range],
                grid.pinned_cols,
                grid.avail_w,
                super::render_chrome::VERTICAL_TAB_ROW_HEIGHT_PX,
                grid.gap_px,
                None,
                0.0,
            );
            predicted_rects = refined_rects;
        }
        let mut map = self.tab_strip.bounds.borrow_mut();
        for (id, x, y, w, h) in predicted_rects {
            map.insert(
                id,
                Bounds::new(
                    point(px(grid.origin_x + x), px(grid.origin_y + y)),
                    size(px(w), px(h)),
                ),
            );
        }
        refined_idx
    }

    fn apply_vertical_pinned_2d_drag_reorder(
        &mut self,
        drag: &mut TabDragState,
        scale: f32,
        section_range: std::ops::Range<usize>,
        tab_ids: &[TabId],
    ) -> bool {
        let section_offset = section_range.start;
        let rects: Vec<(TabId, f32, f32, f32, f32)> = {
            let map = self.tab_strip.bounds.borrow();
            tab_ids
                .iter()
                .copied()
                .filter_map(|id| {
                    map.get(&id).map(|b| {
                        (
                            id,
                            f32::from(b.origin.x),
                            f32::from(b.origin.y),
                            f32::from(b.size.width),
                            f32::from(b.size.height),
                        )
                    })
                })
                .collect()
        };
        if rects.is_empty() {
            return false;
        }
        let origin_x = rects
            .iter()
            .map(|(_, rx, _, _, _)| *rx)
            .fold(f32::INFINITY, f32::min);
        let origin_y = rects
            .iter()
            .map(|(_, _, ry, _, _)| *ry)
            .fold(f32::INFINITY, f32::min);
        let max_right = rects
            .iter()
            .map(|(_, rx, _, rw, _)| rx + rw)
            .fold(f32::NEG_INFINITY, f32::max);
        let avail_w = (max_right - origin_x).max(1.0);
        let gap_px = self.resolve_tab_drag_gap_px(scale, true);
        let pinned_cols = vertical_pinned_grid_columns(avail_w, gap_px);
        let dragged_is_icon_only = self.state.tabs[section_range.clone()]
            .iter()
            .find(|t| t.id == drag.tab_id)
            .is_some_and(vetra_core::Tab::is_pinned_icon_only);

        let local_new_idx = if dragged_is_icon_only {
            step_vertical_pinned_2d_drag_reorder(
                drag.tab_id,
                drag.pointer_x,
                drag.pointer_y,
                tab_ids,
                &rects,
            )
        } else {
            step_vertical_pinned_titled_drag_reorder(
                drag,
                &self.state.tabs[section_range.clone()],
                &rects,
                pinned_cols,
                origin_x,
                avail_w,
            )
        };
        let Some(local_new_idx) = local_new_idx else {
            return false;
        };
        let Some((prev_idx, mut final_idx)) = self
            .state
            .move_tab(drag.tab_id, section_offset + local_new_idx)
        else {
            return false;
        };
        let grid = VerticalPinnedGridMetrics {
            origin_x,
            origin_y,
            avail_w,
            gap_px,
            pinned_cols,
        };
        if let Some(refined) = self.predict_and_refine_vertical_pinned_bounds(
            drag,
            section_range,
            grid,
            dragged_is_icon_only,
        ) {
            final_idx = refined;
        }
        debug!(
            tab_id = drag.tab_id.0,
            prev_idx, final_idx, dragged_is_icon_only, "tab_drag 2d vertical pinned reorder"
        );
        drag.dirty = true;
        true
    }

    fn resolve_tab_drag_gap_px(&self, scale: f32, vertical: bool) -> f32 {
        let raw_gap = self
            .resolve_chrome_style(Some("tab-bar"), &[])
            .gap
            .unwrap_or(if vertical { 4.0 } else { 6.0 })
            .max(if vertical { 2.0 } else { 0.0 });
        if vertical {
            raw_gap
        } else {
            snap_to_device_px(raw_gap, scale)
        }
    }

    pub(super) fn apply_tab_drag_reorder(
        &mut self,
        drag: &mut TabDragState,
        scale: f32,
        cur_axis: f32,
        vp_start: f32,
        vp_end: f32,
        vertical: bool,
    ) -> bool {
        let Some(dragged_tab) = self.state.tabs.iter().find(|t| t.id == drag.tab_id) else {
            return false;
        };
        let is_pinned = dragged_tab.pinned;
        let pinned_count = self.state.pinned_tab_count();
        let section_range = if is_pinned {
            0..pinned_count
        } else {
            pinned_count..self.state.tabs.len()
        };
        if section_range.len() <= 1 {
            return false;
        }
        let section_offset = section_range.start;
        let tab_ids: Vec<TabId> = self.state.tabs[section_range.clone()]
            .iter()
            .map(|t| t.id)
            .collect();
        if vertical
            && is_pinned
            && self.state.tabs[section_range.clone()]
                .iter()
                .any(vetra_core::Tab::is_pinned_icon_only)
        {
            return self.apply_vertical_pinned_2d_drag_reorder(
                drag,
                scale,
                section_range,
                &tab_ids,
            );
        }
        let bounds_list: Vec<(TabId, f32, f32)> = {
            let map = self.tab_strip.bounds.borrow();
            tab_ids
                .iter()
                .copied()
                .filter_map(|id| {
                    map.get(&id).map(|b| {
                        if vertical {
                            (id, f32::from(b.origin.y), f32::from(b.size.height))
                        } else {
                            (id, f32::from(b.origin.x), f32::from(b.size.width))
                        }
                    })
                })
                .collect()
        };
        let Some(local_new_idx) =
            step_tab_drag_reorder(drag, &tab_ids, &bounds_list, vp_start, vp_end)
        else {
            return false;
        };
        let Some((prev_idx, final_idx)) = self
            .state
            .move_tab(drag.tab_id, section_offset + local_new_idx)
        else {
            return false;
        };
        let next_order: Vec<TabId> = self.state.tabs[section_range]
            .iter()
            .map(|t| t.id)
            .collect();
        let gap_px = self.resolve_tab_drag_gap_px(scale, vertical);
        let predicted = predict_tab_slot_lefts(&next_order, &bounds_list, gap_px);
        if !predicted.is_empty() {
            let mut map = self.tab_strip.bounds.borrow_mut();
            for (id, new_start, new_extent) in predicted {
                if id != drag.tab_id
                    && let Some(&(_, old_start, _)) =
                        bounds_list.iter().find(|(b_id, _, _)| *b_id == id)
                {
                    let slide_delta = old_start - new_start;
                    if slide_delta.abs() > 0.1 {
                        self.tab_strip
                            .slide_offsets
                            .entry(id)
                            .or_default()
                            .add_delta(slide_delta);
                    }
                }
                if let Some(b) = map.get_mut(&id) {
                    if vertical {
                        b.origin.y = px(new_start);
                        b.size.height = px(new_extent);
                    } else {
                        b.origin.x = px(new_start);
                        b.size.width = px(new_extent);
                    }
                }
            }
            self.tab_strip.slide_last_step = None;
        }
        debug!(
            tab_id = drag.tab_id.0,
            prev_idx, final_idx, cur_axis, vertical, "tab_drag reorder"
        );
        drag.dirty = true;
        true
    }

    fn step_tab_drag_autoscroll(
        &self,
        drag: &mut TabDragState,
        cur_axis: f32,
        vp_start: f32,
        vp_end: f32,
        vertical: bool,
    ) -> bool {
        let (max_scroll_px, cur_scroll) = if vertical {
            let max_s = f32::from(self.tab_strip.vertical_scroll.max_offset().y).abs();
            let cur_s = (-f32::from(self.tab_strip.vertical_scroll.offset().y)).clamp(0.0, max_s);
            (max_s, cur_s)
        } else {
            let max_s = f32::from(self.tab_strip.scroll.max_offset().x).abs();
            let cur_s = (-f32::from(self.tab_strip.scroll.offset().x)).clamp(0.0, max_s);
            (max_s, cur_s)
        };
        if max_scroll_px <= 0.5 {
            return false;
        }
        let delta = compute_tab_drag_autoscroll_delta(cur_axis, vp_start, vp_end);
        if delta.abs() <= 0.01 {
            return false;
        }
        let next_scroll = (cur_scroll + delta).clamp(0.0, max_scroll_px);
        let applied = next_scroll - cur_scroll;
        if applied.abs() <= 0.01 {
            return false;
        }
        if vertical {
            self.tab_strip
                .vertical_scroll
                .set_offset(point(px(0.0), px(-next_scroll)));
            for b in self.tab_strip.bounds.borrow_mut().values_mut() {
                b.origin.y -= px(applied);
            }
        } else {
            self.tab_strip
                .scroll
                .set_offset(point(px(-next_scroll), px(0.0)));
            for b in self.tab_strip.bounds.borrow_mut().values_mut() {
                b.origin.x -= px(applied);
            }
        }
        drag.turn_anchor_left -= applied;
        true
    }

    pub(super) fn update_tab_drag_at_screen_pos(
        &mut self,
        sx: i32,
        sy: i32,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = self.tab_strip.drag else {
            return;
        };
        if !self.state.tabs.iter().any(|t| t.id == drag.tab_id) {
            self.finish_tab_drag(cx);
            return;
        }
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let Some((cur_x, cur_y)) = screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
        else {
            return;
        };
        let vertical = self.is_tab_strip_vertical();
        let cur_axis = if vertical { cur_y } else { cur_x };
        let pointer_moved = (cur_axis - drag.current_x).abs() > 0.25
            || (cur_x - drag.pointer_x).abs() > 0.25
            || (cur_y - drag.pointer_y).abs() > 0.25;
        drag.current_x = cur_axis;
        drag.pointer_x = cur_x;
        drag.pointer_y = cur_y;

        let mut became_dragging = false;
        if !drag.dragging {
            if !exceeds_tab_drag_threshold(drag.start_x, drag.start_y, cur_x, cur_y) {
                self.tab_strip.drag = Some(drag);
                return;
            }
            drag.dragging = true;
            became_dragging = true;
            self.tab_strip.slide_offsets.remove(&drag.tab_id);
            self.dismiss_all_popup_menus(cx);
            debug!(
                tab_id = drag.tab_id.0,
                cur_x, cur_y, vertical, "begin_tab_drag"
            );
            if self.state.tabs.len() <= 1 {
                self.start_single_tab_window_drag(drag, sx, sy, cx);
                return;
            }
        }

        // Check cross-axis tear-off threshold out of a multi-tab strip.
        if self.state.tabs.len() > 1 {
            let should_detach = if vertical {
                self.tab_strip.bar_bounds.get().is_some_and(|b| {
                    let left = f32::from(b.origin.x);
                    let right = left + f32::from(b.size.width);
                    should_detach_tab_from_strip(cur_x, left, right)
                })
            } else {
                self.tab_strip_vertical_band()
                    .is_some_and(|(top, bottom)| should_detach_tab_from_strip(cur_y, top, bottom))
            };
            if should_detach {
                self.detach_dragged_tab_into_new_window(drag, sx, sy, cx);
                return;
            }
        }

        let mut layout_changed = false;
        let vp_opt = *self.tab_strip.viewport_bounds.borrow();
        let (vp_start, vp_end) = vp_opt.map_or((f32::NEG_INFINITY, f32::INFINITY), |vp| {
            if vertical {
                let t = f32::from(vp.origin.y);
                (t, t + f32::from(vp.size.height))
            } else {
                let l = f32::from(vp.origin.x);
                (l, l + f32::from(vp.size.width))
            }
        });
        if vp_opt.is_some()
            && self.step_tab_drag_autoscroll(&mut drag, cur_axis, vp_start, vp_end, vertical)
        {
            layout_changed = true;
        }

        if self.apply_tab_drag_reorder(&mut drag, scale, cur_axis, vp_start, vp_end, vertical) {
            layout_changed = true;
        }

        self.tab_strip.drag = Some(drag);
        if became_dragging || pointer_moved || layout_changed {
            self.bump_animation_pacing();
            cx.notify();
        }
    }

    pub(super) fn finish_tab_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
        let Some(drag) = self.tab_strip.drag.take() else {
            return;
        };
        if !drag.dragging {
            if !self.address.focused {
                self.focus_active_js_dialog_if_open(cx);
            }
            return;
        }
        debug!(
            tab_id = drag.tab_id.0,
            dirty = drag.dirty,
            "finish_tab_drag"
        );
        let vertical = self.is_tab_strip_vertical();
        let dragged_is_icon_only = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == drag.tab_id)
            .is_some_and(vetra_core::Tab::is_pinned_icon_only);
        if let Some(b) = self.tab_strip.bounds.borrow().get(&drag.tab_id).copied() {
            let vp = *self.tab_strip.viewport_bounds.borrow();
            if vertical {
                let slot_top = f32::from(b.origin.y);
                let dragged_h = f32::from(b.size.height);
                let (vp_top, vp_bottom) = vp.map_or((f32::NEG_INFINITY, f32::INFINITY), |vp| {
                    let t = f32::from(vp.origin.y);
                    (t, t + f32::from(vp.size.height))
                });
                let remaining_dy =
                    compute_tab_drag_visual_dx(drag, slot_top, dragged_h, vp_top, vp_bottom);
                if remaining_dy.abs() > 0.1 {
                    self.tab_strip
                        .slide_offsets
                        .entry(drag.tab_id)
                        .or_default()
                        .set_exact(remaining_dy);
                    self.tab_strip.slide_last_step = None;
                }
                if dragged_is_icon_only {
                    let slot_left = f32::from(b.origin.x);
                    let dragged_w = f32::from(b.size.width);
                    let desired_left = drag.pointer_x - drag.grab_offset_2d_x;
                    let visual_left = if let Some(vp) = vp {
                        let strip_left = f32::from(vp.origin.x);
                        let strip_right = strip_left + f32::from(vp.size.width);
                        if strip_right > strip_left + dragged_w {
                            desired_left.clamp(strip_left, strip_right - dragged_w)
                        } else {
                            strip_left
                        }
                    } else {
                        desired_left
                    };
                    let horiz_offset_px = visual_left - slot_left;
                    if horiz_offset_px.abs() > 0.1 {
                        self.tab_strip
                            .vertical_layout_reflow
                            .borrow_mut()
                            .set_offset_x(drag.tab_id, horiz_offset_px, Instant::now());
                    }
                }
            } else {
                let slot_left = f32::from(b.origin.x);
                let dragged_w = f32::from(b.size.width);
                let (vp_left, vp_right) = vp.map_or((f32::NEG_INFINITY, f32::INFINITY), |vp| {
                    let l = f32::from(vp.origin.x);
                    (l, l + f32::from(vp.size.width))
                });
                let remaining_dx =
                    compute_tab_drag_visual_dx(drag, slot_left, dragged_w, vp_left, vp_right);
                if remaining_dx.abs() > 0.1 {
                    self.tab_strip
                        .slide_offsets
                        .entry(drag.tab_id)
                        .or_default()
                        .set_exact(remaining_dx);
                    self.tab_strip.slide_last_step = None;
                }
            }
        }
        if drag.dirty {
            self.sync_session_persistence(Instant::now(), false);
        }
        if !self.address.focused {
            self.focus_active_js_dialog_if_open(cx);
        }
        self.bump_animation_pacing();
        cx.notify();
    }

    fn cancel_tab_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
        let Some(drag) = self.tab_strip.drag.take() else {
            return;
        };
        debug!(
            tab_id = drag.tab_id.0,
            origin_host = ?drag.origin_host_id,
            origin_idx = drag.origin_tab_index,
            "cancel_tab_drag"
        );
        if drag.origin_host_id == Some(self.host_id.0) {
            self.move_tab_within_window(drag.tab_id, drag.origin_tab_index, cx);
        } else if let Some(origin_raw) = drag.origin_host_id {
            let origin_host = EngineHostId(origin_raw);
            let target_entry = self
                .window_hub
                .borrow()
                .windows
                .iter()
                .find(|e| {
                    e.host_id == origin_host && !e.is_popup && e.is_anonymous == self.is_anonymous
                })
                .map(|e| (e.handle, e.hwnd_raw));
            if let Some((target_handle, target_hwnd)) = target_entry {
                self.transfer_tab_into_window_at(
                    drag.tab_id,
                    origin_host,
                    target_handle,
                    target_hwnd,
                    Some(drag.origin_tab_index),
                    None,
                    cx,
                );
                return;
            }
            self.bump_animation_pacing();
            cx.notify();
        } else {
            self.bump_animation_pacing();
            cx.notify();
        }
    }

    pub(super) fn resolve_detached_tab_grab_metrics(
        &self,
        drag: TabDragState,
    ) -> (f32, f32, f32, f32) {
        let vertical = self.is_tab_strip_vertical();
        let is_pinned_icon_only = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == drag.tab_id)
            .is_some_and(vetra_core::Tab::is_pinned_icon_only);
        let source_tab_w = self
            .tab_strip
            .bounds
            .borrow()
            .get(&drag.tab_id)
            .map_or_else(
                || self.resolve_single_tab_target_width(),
                |b| f32::from(b.size.width),
            );
        let target_tab_w = if vertical {
            let is_auto_hide = self
                .settings
                .panels
                .iter()
                .any(|p| p.items.contains(&ToolbarItem::TabStrip) && p.auto_hide);
            if is_auto_hide {
                super::render_chrome::VERTICAL_TAB_ROW_HEIGHT_PX
            } else {
                (*self.tab_strip.viewport_bounds.borrow())
                    .or_else(|| self.tab_strip.bar_bounds.get())
                    .map_or(source_tab_w, |b| f32::from(b.size.width))
                    .max(super::render_chrome::VERTICAL_TAB_ROW_HEIGHT_PX)
            }
        } else if is_pinned_icon_only {
            self.resolve_pinned_icon_only_tab_width_px()
        } else {
            self.resolve_single_tab_target_width()
        };
        let source_grab_x = if vertical {
            drag.grab_offset_2d_x
        } else {
            drag.grab_offset_x
        };
        let target_grab_x = compute_detached_tab_grab_x(source_grab_x, source_tab_w, target_tab_w);
        let target_grab_y = drag.grab_offset_y.clamp(4.0, 28.0);
        (source_tab_w, target_tab_w, target_grab_x, target_grab_y)
    }

    fn start_single_tab_window_drag(
        &mut self,
        drag: TabDragState,
        sx: i32,
        sy: i32,
        cx: &mut Context<Self>,
    ) {
        self.tab_strip.drag = None;
        self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);

        let hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let origin_window_pos_px = get_window_outer_rect_px(hwnd_raw).map(|(l, t, _, _)| (l, t));
        let vertical = self.is_tab_strip_vertical();
        let source_grab_x = if vertical {
            drag.grab_offset_2d_x
        } else {
            drag.grab_offset_x
        };
        let (source_tab_w, _, target_grab_x, target_grab_y) =
            self.resolve_detached_tab_grab_metrics(drag);
        let (strip_x, strip_y) = self.tab_strip.bar_bounds.get().map_or((8.0, 4.0), |b| {
            (f32::from(b.origin.x), f32::from(b.origin.y))
        });
        let restore_w = self
            .session
            .tracked_window_placement
            .as_ref()
            .map_or(DEFAULT_WINDOW_WIDTH, |p| p.width);
        let restore_h = self
            .session
            .tracked_window_placement
            .as_ref()
            .map_or(DEFAULT_WINDOW_HEIGHT, |p| p.height);
        let is_maximized = self
            .session
            .tracked_window_placement
            .as_ref()
            .is_some_and(|p| p.maximized);

        let (anchor_left_px, anchor_top_px, grab_x, grab_y) = if is_maximized {
            let (client_offset_left, client_offset_top) =
                get_window_client_origin_offset_px(hwnd_raw);
            let ax = client_offset_left
                + vetra_core::num::f32_to_i32(((strip_x + target_grab_x) * scale).round());
            let ay = client_offset_top
                + vetra_core::num::f32_to_i32(((strip_y + target_grab_y) * scale).round());
            let w_px = vetra_core::num::f32_to_i32((restore_w * scale).round());
            let h_px = vetra_core::num::f32_to_i32((restore_h * scale).round());
            let tx = sx - ax;
            let ty = sy - ay;
            cx.foreground_executor()
                .spawn(async move {
                    let _ = restore_maximized_window_for_drag(hwnd_raw, tx, ty, w_px, h_px);
                })
                .detach();
            (ax, ay, target_grab_x, target_grab_y)
        } else if let Some((outer_l, outer_t, _, _)) = get_window_outer_rect_px(hwnd_raw) {
            (
                sx - outer_l,
                sy - outer_t,
                source_grab_x,
                drag.grab_offset_y,
            )
        } else {
            (
                vetra_core::num::f32_to_i32(((strip_x + source_grab_x) * scale).round()),
                vetra_core::num::f32_to_i32(((strip_y + drag.grab_offset_y) * scale).round()),
                source_grab_x,
                drag.grab_offset_y,
            )
        };

        let detached = DetachedTabDragState {
            tab_id: drag.tab_id,
            anchor_offset_x_px: anchor_left_px,
            anchor_offset_y_px: anchor_top_px,
            grab_offset_x: grab_x,
            grab_offset_y: grab_y,
            tab_width_px: source_tab_w,
            origin_host_id: None,
            origin_tab_index: 0,
            origin_window_pos_px,
        };
        self.begin_detached_window_drag(detached, cx);
    }

    fn detach_dragged_tab_into_new_window(
        &mut self,
        drag: TabDragState,
        sx: i32,
        sy: i32,
        cx: &mut Context<Self>,
    ) {
        self.tab_strip.drag = None;
        self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);

        let source_hwnd = self.window_hwnd.load(Ordering::Relaxed);
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let (_, target_tab_w, target_grab_x, target_grab_y) =
            self.resolve_detached_tab_grab_metrics(drag);
        let (strip_x, strip_y) = self.tab_strip.bar_bounds.get().map_or((8.0, 4.0), |b| {
            (f32::from(b.origin.x), f32::from(b.origin.y))
        });
        let (client_offset_left, client_offset_top) =
            get_window_client_origin_offset_px(source_hwnd);
        let anchor_left_px = client_offset_left
            + vetra_core::num::f32_to_i32(((strip_x + target_grab_x) * scale).round());
        let anchor_top_px = client_offset_top
            + vetra_core::num::f32_to_i32(((strip_y + target_grab_y) * scale).round());

        let win_w = self
            .session
            .tracked_window_placement
            .as_ref()
            .map_or(DEFAULT_WINDOW_WIDTH, |p| p.width);
        let win_h = self
            .session
            .tracked_window_placement
            .as_ref()
            .map_or(DEFAULT_WINDOW_HEIGHT, |p| p.height);
        let init_x = vetra_core::num::i32_to_f32(sx - anchor_left_px) / scale;
        let init_y = vetra_core::num::i32_to_f32(sy - anchor_top_px) / scale;

        let Some((tab, favicon_img, _, live_in_engine)) =
            self.detach_tab_for_transfer_with_options(drag.tab_id, false, cx)
        else {
            return;
        };

        let background_test = is_background_test_mode();
        let persist_window_test = is_persist_window_test_mode();
        let resolved_initial_window = if background_test && !persist_window_test {
            ResolvedInitialWindow {
                window_bounds: WindowBounds::Windowed(bounds(
                    point(px(-10_000.0), px(-10_000.0)),
                    size(px(win_w), px(win_h)),
                )),
                display_id: None,
                minimized: false,
            }
        } else {
            let placement = SavedWindowPlacement::new(init_x, init_y, win_w, win_h, false, None);
            resolve_initial_window_for_app(placement.as_ref(), cx)
        };

        let hub = self.window_hub.clone();
        let is_anonymous = self.is_anonymous;
        let tab_id = drag.tab_id;
        let origin_host_id = drag.origin_host_id;
        let origin_tab_index = drag.origin_tab_index;
        debug!(
            tab_id = tab_id.0,
            sx, sy, anchor_left_px, anchor_top_px, "Detaching dragged tab into new window"
        );

        let open_task = open_browser_window(
            &hub,
            OpenBrowserWindowSpec {
                restored_window: None,
                adopted_tab: Some((tab, live_in_engine)),
                initial_urls: Vec::new(),
                resolved_initial_window,
                background_test,
                persist_window_test,
                focus_window: !background_test,
                paint_immediately: !background_test,
                focus_after_restart: false,
                focus_address_bar: false,
                is_popup_window: false,
                is_anonymous,
                defer_show: false,
            },
            cx,
        );

        Self::spawn_detached_tab_handoff(
            open_task,
            hub,
            tab_id,
            favicon_img,
            (strip_x, strip_y),
            (target_grab_x, target_grab_y, target_tab_w, scale),
            (origin_host_id, origin_tab_index),
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "handoff spawner transfers detached tab metadata into the newly opened window"
    )]
    fn spawn_detached_tab_handoff(
        open_task: gpui::Task<Option<usize>>,
        hub: Rc<RefCell<WindowHub>>,
        tab_id: TabId,
        favicon_img: Option<Arc<RenderImage>>,
        strip_origin: (f32, f32),
        grab_and_scale: (f32, f32, f32, f32),
        origin_meta: (Option<u64>, usize),
        cx: &mut Context<Self>,
    ) {
        let (strip_x, strip_y) = strip_origin;
        let (target_grab_x, target_grab_y, max_tab_w, scale) = grab_and_scale;
        let (origin_host_id, origin_tab_index) = origin_meta;
        cx.spawn(async move |_, cx| {
            let Some(new_hwnd) = open_task.await else {
                return;
            };
            let (new_client_left, new_client_top) = get_window_client_origin_offset_px(new_hwnd);
            let final_anchor_x = new_client_left
                + vetra_core::num::f32_to_i32(((strip_x + target_grab_x) * scale).round());
            let final_anchor_y = new_client_top
                + vetra_core::num::f32_to_i32(((strip_y + target_grab_y) * scale).round());
            if let Some((cur_sx, cur_sy)) = capture_cursor_screen_pos() {
                move_window_pos_no_resize(
                    new_hwnd,
                    cur_sx - final_anchor_x,
                    cur_sy - final_anchor_y,
                );
            }
            let new_handle = hub
                .borrow()
                .windows
                .iter()
                .find(|e| e.hwnd_raw == new_hwnd)
                .map(|e| e.handle);
            let Some(new_handle) = new_handle else {
                return;
            };
            let still_down = left_mouse_button_down();
            let _ = new_handle.update(cx, |view, win, cx| {
                if let Some(img) = favicon_img {
                    view.favicons.tab_favicons.entry(tab_id).or_insert(img);
                }
                if still_down {
                    view.begin_detached_window_drag(
                        DetachedTabDragState {
                            tab_id,
                            anchor_offset_x_px: final_anchor_x,
                            anchor_offset_y_px: final_anchor_y,
                            grab_offset_x: target_grab_x,
                            grab_offset_y: target_grab_y,
                            tab_width_px: max_tab_w,
                            origin_host_id,
                            origin_tab_index,
                            origin_window_pos_px: None,
                        },
                        cx,
                    );
                } else {
                    view.refresh_tracked_window_placement(win, cx);
                    view.stage_unsaved_session_snapshot(Instant::now());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn collect_dock_candidates(
        hub: &Rc<RefCell<WindowHub>>,
        my_host_id: EngineHostId,
        my_is_anonymous: bool,
        my_hwnd: usize,
    ) -> Vec<(EngineHostId, WindowHandle<VetraWindow>, usize)> {
        hub.borrow()
            .windows
            .iter()
            .filter(|e| {
                e.host_id != my_host_id
                    && !e.is_popup
                    && e.is_anonymous == my_is_anonymous
                    && e.hwnd_raw != 0
                    && e.hwnd_raw != my_hwnd
                    && !is_hwnd_minimized(e.hwnd_raw)
            })
            .map(|e| (e.host_id, e.handle, e.hwnd_raw))
            .collect()
    }

    fn probe_window_tab_strip_dock(
        target_handle: WindowHandle<VetraWindow>,
        hit_hwnd: usize,
        sx: i32,
        sy: i32,
        cx: &gpui::AsyncApp,
    ) -> (bool, bool) {
        target_handle
            .read_with(cx, |target, _cx| {
                if target.is_fullscreen() || target.toolbar.customize_active {
                    return (false, false);
                }
                let t_scale = sanitize_scale_factor(f32::from_bits(
                    target.window_scale_bits.load(Ordering::Relaxed),
                ));
                let Some((tx, ty)) = screen_point_to_client_logical(hit_hwnd, sx, sy, t_scale)
                else {
                    return (true, false);
                };
                let fallback_w = get_window_outer_rect_px(hit_hwnd)
                    .map_or(1000.0, |(_, _, w, _)| {
                        vetra_core::num::i32_to_f32(w) / t_scale
                    });
                let Some((bl, bt, br, bb)) = target.tab_strip_dock_rect_logical(fallback_w) else {
                    return (true, false);
                };
                (
                    true,
                    is_point_in_tab_strip_dock_zone(tx, ty, bl, bt, br, bb),
                )
            })
            .unwrap_or((false, false))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "evaluates dock/hover-raise target for a single detached-window drag tick"
    )]
    fn step_detached_drag_dock_probe(
        hub: &Rc<RefCell<WindowHub>>,
        my_host_id: EngineHostId,
        my_is_anonymous: bool,
        my_hwnd: usize,
        generation: u64,
        sx: i32,
        sy: i32,
        hover_raise: &mut DetachedDragHoverRaise,
        weak_this: &gpui::WeakEntity<Self>,
        cx: &mut gpui::AsyncApp,
    ) -> bool {
        let candidates = Self::collect_dock_candidates(hub, my_host_id, my_is_anonymous, my_hwnd);
        let hwnds: Vec<usize> = candidates.iter().map(|(_, _, h)| *h).collect();
        let now = Instant::now();
        if let Some(hit_hwnd) = find_visible_dock_target_hwnd(sx, sy, my_hwnd, &hwnds)
            && let Some(&(target_host, target_handle, _)) =
                candidates.iter().find(|(_, _, h)| *h == hit_hwnd)
        {
            let (can_interact, should_dock) =
                Self::probe_window_tab_strip_dock(target_handle, hit_hwnd, sx, sy, cx);
            if should_dock {
                let _ = weak_this.update(cx, |this, cx| {
                    if this.tab_strip.detached_drag_generation == generation {
                        this.dock_detached_window_into_target(
                            target_host,
                            target_handle,
                            hit_hwnd,
                            sx,
                            sy,
                            cx,
                        );
                    }
                });
                return true;
            }
            if can_interact {
                if let Some(raise_hwnd) = hover_raise.update(Some(hit_hwnd), now) {
                    let raised = raise_window_below(raise_hwnd, my_hwnd);
                    debug!(
                        target_hwnd = raise_hwnd,
                        my_hwnd, raised, "Raised hovered Vetra window below dragged tab"
                    );
                }
            } else {
                hover_raise.update(None, now);
            }
        } else {
            hover_raise.update(None, now);
        }
        false
    }

    pub(super) fn begin_detached_window_drag(
        &mut self,
        drag: DetachedTabDragState,
        cx: &mut Context<Self>,
    ) {
        self.tab_strip.detached_drag = Some(drag);
        let generation = self.tab_strip.detached_drag_generation.wrapping_add(1);
        self.tab_strip.detached_drag_generation = generation;
        self.bump_animation_pacing();
        cx.notify();

        let my_hwnd = self.window_hwnd.load(Ordering::Relaxed);
        let my_host_id = self.host_id;
        let my_is_anonymous = self.is_anonymous;
        let hub = self.window_hub.clone();
        let weak_this = cx.entity().downgrade();
        let anchor_x = drag.anchor_offset_x_px;
        let anchor_y = drag.anchor_offset_y_px;

        cx.spawn(async move |_, cx| {
            let _hires = HighResTimerGuard::acquire();
            let mut last_cursor: Option<(i32, i32)> = None;
            let mut hover_raise = DetachedDragHoverRaise::default();
            loop {
                cx.background_executor()
                    .timer(DETACHED_WINDOW_DRAG_POLL_INTERVAL)
                    .await;
                if escape_key_down() {
                    let _ = weak_this.update(cx, |this, cx| {
                        if this.tab_strip.detached_drag_generation == generation {
                            this.cancel_detached_window_drag(cx);
                        }
                    });
                    break;
                }
                if !left_mouse_button_down() {
                    let _ = weak_this.update(cx, |this, cx| {
                        if this.tab_strip.detached_drag_generation == generation {
                            this.finish_detached_window_drag(cx);
                        }
                    });
                    break;
                }
                let Some((sx, sy)) = capture_cursor_screen_pos() else {
                    continue;
                };
                if last_cursor == Some((sx, sy)) {
                    if hover_raise.is_pending()
                        && let Some(raise_hwnd) =
                            hover_raise.update(hover_raise.target_hwnd(), Instant::now())
                    {
                        let candidates = Self::collect_dock_candidates(
                            &hub,
                            my_host_id,
                            my_is_anonymous,
                            my_hwnd,
                        );
                        let hwnds: Vec<usize> = candidates.iter().map(|(_, _, h)| *h).collect();
                        if find_visible_dock_target_hwnd(sx, sy, my_hwnd, &hwnds)
                            == Some(raise_hwnd)
                        {
                            let raised = raise_window_below(raise_hwnd, my_hwnd);
                            debug!(
                                target_hwnd = raise_hwnd,
                                my_hwnd, raised, "Raised hovered Vetra window below dragged tab"
                            );
                        }
                    }
                    continue;
                }
                last_cursor = Some((sx, sy));

                // Move top-level HWND directly outside any GPUI borrow for lag-free DWM tracking.
                move_window_pos_no_resize(my_hwnd, sx - anchor_x, sy - anchor_y);

                if Self::step_detached_drag_dock_probe(
                    &hub,
                    my_host_id,
                    my_is_anonymous,
                    my_hwnd,
                    generation,
                    sx,
                    sy,
                    &mut hover_raise,
                    &weak_this,
                    cx,
                ) {
                    break;
                }
            }
        })
        .detach();
    }

    fn finish_detached_window_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_strip.detached_drag_generation =
            self.tab_strip.detached_drag_generation.wrapping_add(1);
        if self.tab_strip.detached_drag.take().is_none() {
            return;
        }
        debug!(host_id = ?self.host_id, "finish_detached_window_drag");
        let handle = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .find(|e| e.host_id == self.host_id)
            .map(|e| e.handle);
        if let Some(handle) = handle {
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |view, win, cx| {
                    view.refresh_tracked_window_placement(win, cx);
                    view.stage_unsaved_session_snapshot(Instant::now());
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn cancel_detached_window_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_strip.detached_drag_generation =
            self.tab_strip.detached_drag_generation.wrapping_add(1);
        let Some(drag) = self.tab_strip.detached_drag.take() else {
            return;
        };
        debug!(
            tab_id = drag.tab_id.0,
            origin_host = ?drag.origin_host_id,
            origin_pos = ?drag.origin_window_pos_px,
            "cancel_detached_window_drag"
        );
        if let Some(origin_raw) = drag.origin_host_id {
            let origin_host = EngineHostId(origin_raw);
            let target_entry = self
                .window_hub
                .borrow()
                .windows
                .iter()
                .find(|e| {
                    e.host_id == origin_host && !e.is_popup && e.is_anonymous == self.is_anonymous
                })
                .map(|e| (e.handle, e.hwnd_raw));
            if let Some((target_handle, target_hwnd)) = target_entry {
                self.transfer_tab_into_window_at(
                    drag.tab_id,
                    origin_host,
                    target_handle,
                    target_hwnd,
                    Some(drag.origin_tab_index),
                    None,
                    cx,
                );
                return;
            }
        }
        if let Some((ox, oy)) = drag.origin_window_pos_px {
            let hwnd = self.window_hwnd.load(Ordering::Relaxed);
            cx.foreground_executor()
                .spawn(async move {
                    move_window_pos_no_resize(hwnd, ox, oy);
                })
                .detach();
        }
        cx.notify();
    }

    fn dock_detached_window_into_target(
        &mut self,
        target_host: EngineHostId,
        target_handle: WindowHandle<VetraWindow>,
        target_hwnd: usize,
        sx: i32,
        sy: i32,
        cx: &mut Context<Self>,
    ) {
        self.tab_strip.detached_drag_generation =
            self.tab_strip.detached_drag_generation.wrapping_add(1);
        let Some(drag) = self.tab_strip.detached_drag.take() else {
            return;
        };
        debug!(
            tab_id = drag.tab_id.0,
            ?target_host,
            sx,
            sy,
            "Docking detached tab window into target window tab strip"
        );
        self.transfer_tab_into_window_at(
            drag.tab_id,
            target_host,
            target_handle,
            target_hwnd,
            None,
            Some((drag, sx, sy)),
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "tab transfer helper forwards tab state, target slot, and drag geometry"
    )]
    fn transfer_tab_into_window_at(
        &mut self,
        tab_id: TabId,
        target_host: EngineHostId,
        target_handle: WindowHandle<VetraWindow>,
        target_hwnd: usize,
        explicit_index: Option<usize>,
        resume_drag: Option<(DetachedTabDragState, i32, i32)>,
        cx: &mut Context<Self>,
    ) {
        let Some((mut tab, favicon_img, source_empty, live_in_engine)) =
            self.detach_tab_for_transfer_with_options(tab_id, false, cx)
        else {
            return;
        };
        let is_loaded_web = !tab.is_internal() && tab.lifecycle != TabLifecycle::Unloaded;
        if is_loaded_web {
            tab.lifecycle = TabLifecycle::Active;
            if live_in_engine {
                let _ = self.engine.transfer_tab(tab_id, target_host);
            } else {
                tab.begin_engine_session();
            }
        }

        let source_close_handle = if source_empty {
            self.close_confirm.confirmed_single_window_close = true;
            let mut hub = self.window_hub.borrow_mut();
            hub.windows
                .iter_mut()
                .find(|entry| entry.host_id == self.host_id)
                .map(|entry| {
                    entry.closed_via_last_tab = true;
                    entry.closed_via_tab_transfer = true;
                    entry.handle
                })
        } else {
            None
        };
        let engine_for_flush = self.engine.clone();

        cx.spawn(async move |_, cx| {
            if !is_background_test_mode() && target_hwnd != 0 {
                activate_browser_window(target_hwnd);
            }
            let live_cursor = capture_cursor_screen_pos();
            let lmb_still_down = left_mouse_button_down();
            let _ = target_handle.update(cx, |target, _win, cx| {
                target.accept_transferred_tab(
                    tab,
                    favicon_img,
                    target_hwnd,
                    explicit_index,
                    resume_drag,
                    live_cursor,
                    lmb_still_down,
                    cx,
                );
            });
            // Flush queued `EngineOp::TransferTab` (`SetParent`) off-borrow BEFORE destroying the
            // emptied source window so Windows never destroys the reparented child CEF HWND.
            if live_in_engine {
                engine_for_flush.tick();
            }
            if let Some(close_handle) = source_close_handle {
                let _ = close_handle.update(cx, |this, win, cx| {
                    this.close_close_confirm_dialog(cx);
                    this.prepare_for_window_close(win, cx);
                    remove_gpui_window_cleanly(win);
                });
            }
        })
        .detach();
    }

    pub(super) fn compute_transferred_tab_insert_index(
        &self,
        is_pinned: bool,
        explicit_index: Option<usize>,
        cursor_logical: Option<(f32, f32)>,
    ) -> usize {
        let pinned_count = self.state.pinned_tab_count();
        let (min_idx, max_idx) = if is_pinned {
            (0, pinned_count)
        } else {
            (pinned_count, self.state.tabs.len())
        };
        if let Some(idx) = explicit_index {
            return idx.clamp(min_idx, max_idx);
        }
        if let Some((tx, ty)) = cursor_logical {
            if self.is_tab_strip_vertical() {
                if is_pinned && pinned_count > 0 {
                    let pinned_rects: Vec<(TabId, f32, f32, f32, f32)> = {
                        let map = self.tab_strip.bounds.borrow();
                        self.state.tabs[..pinned_count]
                            .iter()
                            .filter_map(|t| {
                                map.get(&t.id).map(|b| {
                                    (
                                        t.id,
                                        f32::from(b.origin.x),
                                        f32::from(b.origin.y),
                                        f32::from(b.size.width),
                                        f32::from(b.size.height),
                                    )
                                })
                            })
                            .collect()
                    };
                    return compute_vertical_pinned_dock_insert_index(tx, ty, &pinned_rects)
                        .clamp(min_idx, max_idx);
                }
                let existing_y_bounds: Vec<(TabId, f32, f32)> = {
                    let map = self.tab_strip.bounds.borrow();
                    self.state
                        .tabs
                        .iter()
                        .filter_map(|t| {
                            map.get(&t.id)
                                .map(|b| (t.id, f32::from(b.origin.y), f32::from(b.size.height)))
                        })
                        .collect()
                };
                return compute_tab_dock_insert_index(ty, &existing_y_bounds)
                    .clamp(min_idx, max_idx);
            }
            let existing_bounds: Vec<(TabId, f32, f32)> = {
                let map = self.tab_strip.bounds.borrow();
                self.state
                    .tabs
                    .iter()
                    .filter_map(|t| {
                        map.get(&t.id)
                            .map(|b| (t.id, f32::from(b.origin.x), f32::from(b.size.width)))
                    })
                    .collect()
            };
            return compute_tab_dock_insert_index(tx, &existing_bounds).clamp(min_idx, max_idx);
        }
        max_idx
    }

    fn predict_vertical_tab_slot_bounds(
        &self,
        tab_id: TabId,
        fallback_x: f32,
        fallback_y: f32,
    ) -> (f32, f32, f32, f32) {
        let row_h = super::render_chrome::VERTICAL_TAB_ROW_HEIGHT_PX;
        let vp =
            (*self.tab_strip.viewport_bounds.borrow()).or_else(|| self.tab_strip.bar_bounds.get());
        let Some(vp) = vp else {
            return (fallback_x, fallback_y, row_h, row_h);
        };
        let scroll_y = f32::from(self.tab_strip.vertical_scroll.offset().y);
        let (min_x, max_r) = {
            let map = self.tab_strip.bounds.borrow();
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            for t in &self.state.tabs {
                if t.id != tab_id
                    && let Some(b) = map.get(&t.id)
                {
                    lo = lo.min(f32::from(b.origin.x));
                    hi = hi.max(f32::from(b.origin.x + b.size.width));
                }
            }
            (lo, hi)
        };
        let origin_x = if min_x.is_finite() {
            min_x
        } else {
            f32::from(vp.origin.x)
        };
        let avail_w = if min_x.is_finite() && max_r > min_x {
            max_r - min_x
        } else {
            f32::from(vp.size.width)
        }
        .max(1.0);
        let origin_y = f32::from(vp.origin.y) + scroll_y;
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let gap_px = self.resolve_tab_drag_gap_px(scale, true);
        let pinned_cols = vertical_pinned_grid_columns(avail_w, gap_px);
        let pinned_count = self.state.pinned_tab_count();
        let has_pinned_sep = pinned_count > 0 && pinned_count < self.state.tabs.len();
        let pinned_sep_index = has_pinned_sep.then_some(pinned_count);
        let sep_slot_h = if has_pinned_sep {
            1.0 + gap_px * 2.0
        } else {
            0.0
        };
        let (rects, _) = super::render_chrome::compute_vertical_tab_resting_rects(
            &self.state.tabs,
            pinned_cols,
            avail_w,
            row_h,
            gap_px,
            pinned_sep_index,
            sep_slot_h,
        );
        rects
            .into_iter()
            .find(|(id, _, _, _, _)| *id == tab_id)
            .map_or((origin_x, fallback_y, avail_w, row_h), |(_, x, y, w, h)| {
                (origin_x + x, origin_y + y, w, h)
            })
    }

    pub(super) fn seed_resumed_transferred_tab_drag(
        &mut self,
        tab_id: TabId,
        detached_drag: DetachedTabDragState,
        new_slot: Option<(TabId, f32, f32)>,
        tx: f32,
        ty: f32,
    ) -> u64 {
        let generation = self.tab_strip.drag_generation.wrapping_add(1);
        self.tab_strip.drag_generation = generation;
        if self.is_tab_strip_vertical() {
            let (slot_left, slot_top, slot_w, slot_h) = self.predict_vertical_tab_slot_bounds(
                tab_id,
                tx - detached_drag.grab_offset_x,
                ty - detached_drag.grab_offset_y,
            );
            self.tab_strip.bounds.borrow_mut().insert(
                tab_id,
                bounds(
                    point(px(slot_left), px(slot_top)),
                    size(px(slot_w), px(slot_h)),
                ),
            );
            let grab_x = compute_detached_tab_grab_x(
                detached_drag.grab_offset_x,
                detached_drag.tab_width_px,
                slot_w,
            );
            let grab_y = detached_drag
                .grab_offset_y
                .clamp(4.0, (slot_h - 4.0).max(4.0));
            self.tab_strip.drag = Some(TabDragState {
                tab_id,
                start_x: tx,
                start_y: ty,
                grab_offset_x: grab_y,
                grab_offset_y: grab_y,
                current_x: ty,
                pointer_x: tx,
                pointer_y: ty,
                grab_offset_2d_x: grab_x,
                turn_anchor_left: ty - grab_y,
                move_dir: 0,
                dragging: true,
                dirty: true,
                origin_host_id: detached_drag.origin_host_id,
                origin_tab_index: detached_drag.origin_tab_index,
            });
            return generation;
        }
        let (slot_left, slot_w) = new_slot.map_or(
            (tx - detached_drag.grab_offset_x, detached_drag.tab_width_px),
            |(_, x, w)| (x, w),
        );
        let strip_top = self
            .tab_strip
            .bar_bounds
            .get()
            .map_or(0.0, |b| f32::from(b.origin.y));
        let strip_h = self
            .tab_strip
            .bar_bounds
            .get()
            .map_or(32.0, |b| f32::from(b.size.height));
        self.tab_strip.bounds.borrow_mut().insert(
            tab_id,
            bounds(
                point(px(slot_left), px(strip_top)),
                size(px(slot_w), px(strip_h)),
            ),
        );
        let grab_x = compute_detached_tab_grab_x(
            detached_drag.grab_offset_x,
            detached_drag.tab_width_px,
            slot_w,
        );
        self.tab_strip.drag = Some(TabDragState {
            tab_id,
            start_x: tx,
            start_y: ty,
            grab_offset_x: grab_x,
            grab_offset_y: detached_drag.grab_offset_y,
            current_x: tx,
            pointer_x: tx,
            pointer_y: ty,
            grab_offset_2d_x: grab_x,
            turn_anchor_left: tx - grab_x,
            move_dir: 0,
            dragging: true,
            dirty: true,
            origin_host_id: detached_drag.origin_host_id,
            origin_tab_index: detached_drag.origin_tab_index,
        });
        generation
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "receives transferred tab payload and live drag cursor state from source window"
    )]
    fn accept_transferred_tab(
        &mut self,
        tab: Tab,
        favicon_img: Option<Arc<RenderImage>>,
        target_hwnd: usize,
        explicit_index: Option<usize>,
        resume_drag: Option<(DetachedTabDragState, i32, i32)>,
        live_cursor: Option<(i32, i32)>,
        lmb_still_down: bool,
        cx: &mut Context<Self>,
    ) {
        let tab_id = tab.id;
        let now = Instant::now();
        if self
            .settings
            .panels
            .iter()
            .any(|p| p.items.contains(&ToolbarItem::TabStrip) && p.auto_hide)
        {
            self.tab_strip
                .slide
                .set_target(true, now, !self.settings.animations);
        }
        let vertical = self.is_tab_strip_vertical();
        let old_strip = (!vertical && self.settings.animations)
            .then(|| self.compute_settled_tab_strip_slots())
            .flatten();

        let t_scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let cursor_logical = resume_drag.and_then(|(_, fallback_sx, fallback_sy)| {
            let (sx, sy) = live_cursor.unwrap_or((fallback_sx, fallback_sy));
            screen_point_to_client_logical(target_hwnd, sx, sy, t_scale)
        });
        let insert_idx =
            self.compute_transferred_tab_insert_index(tab.pinned, explicit_index, cursor_logical);

        if let Some(img) = favicon_img {
            self.favicons.tab_favicons.insert(tab_id, img);
        }
        let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
        self.favicons.tab_favicon_opacity.borrow_mut().insert(
            tab_id,
            TabFaviconOpacityState::new_settled(is_unloaded, now),
        );
        self.state.tabs.insert(insert_idx, tab);
        self.state.activate_tab(tab_id);
        self.tab_strip.pending_reveal_tab.set(Some(tab_id));
        self.sync_active_tab_with_engine();

        if !vertical
            && self.settings.animations
            && self.tab_strip.slide.should_render_panel()
            && let Some(ref old) = old_strip
        {
            self.apply_tab_strip_sync(old, Some(tab_id));
        }

        let new_slot = (!vertical)
            .then(|| self.compute_settled_tab_strip_slots())
            .flatten()
            .and_then(|s| s.slots.into_iter().find(|(id, _, _)| *id == tab_id));

        if let Some((detached_drag, _, _)) = resume_drag
            && lmb_still_down
            && let Some((tx, ty)) = cursor_logical
        {
            let generation =
                self.seed_resumed_transferred_tab_drag(tab_id, detached_drag, new_slot, tx, ty);
            Self::spawn_tab_drag_poller(generation, cx);
        } else {
            if self.settings.animations && self.tab_strip.slide.should_render_panel() {
                self.tab_strip.item_fade_in.insert(tab_id, now);
            }
            self.stage_unsaved_session_snapshot(now);
        }
        self.bump_animation_pacing();
        cx.notify();
    }
}
