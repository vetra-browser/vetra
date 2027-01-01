mod customize_mode;
mod ghost;
mod layout;

pub(super) use customize_mode::{CustomizeParentGeometryKey, CustomizeToolbarSnapshot};

use super::*;

impl VetraWindow {
    pub(super) fn finish_toolbar_drag(&mut self, cx: &mut Context<Self>) {
        self.toolbar.drag_generation = self.toolbar.drag_generation.wrapping_add(1);
        let Some(drag) = self.toolbar.drag.take() else {
            self.toolbar.drag_start_snapshot = None;
            return;
        };
        let pre_drag_snap = self.toolbar.drag_start_snapshot.take();
        tracing::debug!(
            panel = drag.panel,
            index = drag.index,
            dragging = drag.dragging,
            dirty = drag.dirty,
            over_palette = drag.over_palette,
            over_scrim = drag.over_scrim,
            hovered_slot = ?drag.hovered_new_panel_slot,
            "finish_toolbar_drag"
        );
        self.hide_drag_ghost(cx);
        if !drag.dragging {
            if !drag.suppress_click_popover && self.toolbar.customize_active {
                self.open_toolbar_widget_popover(drag.panel, drag.index, None, cx);
            }
            cx.notify();
            return;
        }
        if drag.is_over_remove_zone() {
            if let Some(snap) = pre_drag_snap {
                self.push_customize_undo_snapshot(snap);
            }
            self.remove_panel_item_with_slides(drag.panel, drag.index);
            self.prune_empty_panels();
            self.persist_and_sync_settings(cx);
            self.sync_customize_palette_state(cx);
            cx.notify();
        } else if let Some(slot) = drag.hovered_new_panel_slot {
            if let Some(snap) = pre_drag_snap {
                self.push_customize_undo_snapshot(snap);
            }
            self.remove_panel_item_with_slides(drag.panel, drag.index);
            let _ = self.insert_new_panel_at(slot.edge, slot.edge_slot_idx, vec![drag.item]);
            self.prune_empty_panels();
            self.persist_and_sync_settings(cx);
            self.sync_customize_palette_state(cx);
            cx.notify();
        } else {
            if drag.dirty {
                if let Some(snap) = pre_drag_snap {
                    self.push_customize_undo_snapshot(snap);
                }
                self.prune_empty_panels();
                self.persist_and_sync_settings(cx);
                self.sync_customize_palette_state(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn collect_edge_panel_rects(&self, edge: PanelEdge) -> Vec<(f32, f32)> {
        self.settings
            .panels_on_edge(edge)
            .filter_map(|(_, panel)| {
                let b = self
                    .toolbar
                    .panel_bounds
                    .get(&panel.id)
                    .and_then(|s| *s.borrow())?;
                let (start, end) = if edge.is_vertical() {
                    let left = f32::from(b.origin.x);
                    (left, left + f32::from(b.size.width))
                } else {
                    let top = f32::from(b.origin.y);
                    (top, top + f32::from(b.size.height))
                };
                (end > start + 2.0).then_some((start, end))
            })
            .collect()
    }

    fn redundant_new_panel_positions(
        &self,
        active_drag_panel: Option<ChromePanel>,
    ) -> Vec<(PanelEdge, usize)> {
        let mut out = Vec::new();
        for edge in PanelEdge::ALL {
            for (edge_pos, (panel_idx, panel)) in self.settings.panels_on_edge(edge).enumerate() {
                let is_empty = panel.items.is_empty();
                let is_sole_dragged =
                    active_drag_panel == Some(panel_idx) && panel.items.len() == 1;
                if is_empty || is_sole_dragged {
                    out.push((edge, edge_pos));
                }
            }
        }
        out
    }

    fn hit_test_new_panel_drop_slot(
        &self,
        cur_x: f32,
        cur_y: f32,
        allow_seams_x: bool,
        allow_seams_y: bool,
        redundant_panels: &[(PanelEdge, usize)],
    ) -> Option<NewPanelDropSlot> {
        for (&(edge, edge_slot_idx), bounds_slot) in &self.toolbar.drop_slot_bounds {
            if self.settings.panel_count_on_edge(edge) > 0 {
                continue;
            }
            let slot = NewPanelDropSlot {
                edge,
                edge_slot_idx,
            };
            if is_redundant_new_panel_slot(slot, redundant_panels) {
                continue;
            }
            if let Some(b) = *bounds_slot.borrow() {
                let left = f32::from(b.origin.x);
                let right = left + f32::from(b.size.width);
                let top = f32::from(b.origin.y);
                let bottom = top + f32::from(b.size.height);
                if right > left + 2.0
                    && bottom > top + 2.0
                    && cur_x >= left
                    && cur_x <= right
                    && cur_y >= top
                    && cur_y <= bottom
                {
                    return Some(slot);
                }
            }
        }
        for edge in PanelEdge::ALL {
            let allow_seams = if edge.is_vertical() {
                allow_seams_x
            } else {
                allow_seams_y
            };
            if !allow_seams
                || self.settings.panel_count_on_edge(edge) >= vetra_core::MAX_PANELS_PER_EDGE
            {
                continue;
            }
            let rects = self.collect_edge_panel_rects(edge);
            let perpendicular_rects = self.collect_perpendicular_panel_bounds(edge);
            if let Some(slot) = hit_test_panel_seam_slot_2d(
                edge,
                &rects,
                cur_x,
                cur_y,
                &perpendicular_rects,
                redundant_panels,
            ) {
                return Some(slot);
            }
        }
        None
    }

    fn collect_perpendicular_panel_bounds(&self, edge: PanelEdge) -> Vec<(f32, f32, f32, f32)> {
        self.settings
            .panels
            .iter()
            .filter(|p| p.edge.is_vertical() != edge.is_vertical())
            .filter_map(|p| {
                self.toolbar
                    .panel_bounds
                    .get(&p.id)
                    .and_then(|s| *s.borrow())
                    .map(|b| {
                        (
                            f32::from(b.origin.x),
                            f32::from(b.origin.y),
                            f32::from(b.origin.x + b.size.width),
                            f32::from(b.origin.y + b.size.height),
                        )
                    })
            })
            .collect()
    }

    fn hit_test_existing_panel(
        &self,
        cur_x: f32,
        cur_y: f32,
        current_panel: Option<ChromePanel>,
    ) -> Option<ChromePanel> {
        let hysteresis = 4.0;
        if let Some(cur) = current_panel
            && let Some(p) = self.settings.panels.get(cur)
            && let Some(b) = self
                .toolbar
                .panel_bounds
                .get(&p.id)
                .and_then(|s| *s.borrow())
        {
            let left = f32::from(b.origin.x);
            let right = left + f32::from(b.size.width);
            let top = f32::from(b.origin.y);
            let bottom = top + f32::from(b.size.height);
            if cur_x >= left - hysteresis
                && cur_x <= right + hysteresis
                && cur_y >= top - hysteresis
                && cur_y <= bottom + hysteresis
            {
                return Some(cur);
            }
        }
        for (idx, p) in self.settings.panels.iter().enumerate() {
            if let Some(b) = self
                .toolbar
                .panel_bounds
                .get(&p.id)
                .and_then(|s| *s.borrow())
            {
                let left = f32::from(b.origin.x);
                let right = left + f32::from(b.size.width);
                let top = f32::from(b.origin.y);
                let bottom = top + f32::from(b.size.height);
                if cur_x >= left && cur_x <= right && cur_y >= top && cur_y <= bottom {
                    return Some(idx);
                }
            }
        }
        None
    }

    fn collect_panel_item_bounds_2d(
        &self,
        keys: &[ToolbarItemKey],
    ) -> Vec<(ToolbarItemKey, f32, f32, f32, f32)> {
        keys.iter()
            .copied()
            .filter_map(|k| {
                self.toolbar
                    .item_bounds
                    .get(&k)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| {
                        (
                            k,
                            f32::from(b.origin.x),
                            f32::from(b.origin.y),
                            f32::from(b.size.width),
                            f32::from(b.size.height),
                        )
                    })
            })
            .collect()
    }

    pub(self) fn collect_panel_item_bounds(
        &self,
        keys: &[ToolbarItemKey],
    ) -> Vec<(ToolbarItemKey, f32, f32)> {
        keys.iter()
            .copied()
            .filter_map(|k| {
                self.toolbar
                    .item_bounds
                    .get(&k)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
            })
            .collect()
    }

    fn step_toolbar_drag_layout(
        &mut self,
        drag: &mut ToolbarDragState,
        cur_x: f32,
        cur_y: f32,
    ) -> bool {
        let Some(target_panel) = self.hit_test_existing_panel(cur_x, cur_y, Some(drag.panel))
        else {
            return false;
        };
        let target_is_vertical = self
            .settings
            .panels
            .get(target_panel)
            .is_some_and(|p| p.edge.is_vertical());
        if target_panel != drag.panel {
            let source_panel = drag.panel;
            let target_keys = self.global_panel_keys(target_panel);
            let insert_idx = if target_is_vertical {
                let bounds_2d = self.collect_panel_item_bounds_2d(&target_keys);
                crate::toolbar_drag::compute_vertical_toolbar_insert_index_by_key(
                    &target_keys,
                    cur_x,
                    cur_y,
                    &bounds_2d,
                )
            } else {
                let target_bounds = self.collect_panel_item_bounds(&target_keys);
                compute_toolbar_insert_index_by_key(&target_keys, cur_x, &target_bounds)
            };
            let prev_idx = drag.index;
            let new_idx =
                self.apply_toolbar_panel_transfer(source_panel, prev_idx, target_panel, insert_idx);
            drag.panel = target_panel;
            drag.index = new_idx;
            drag.dirty = true;
            return true;
        }
        let keys = self.global_panel_keys(drag.panel);
        let reorder = if target_is_vertical {
            let bounds_2d = self.collect_panel_item_bounds_2d(&keys);
            crate::toolbar_drag::compute_vertical_toolbar_reorder_by_key(
                &keys, drag.index, cur_x, cur_y, &bounds_2d,
            )
        } else {
            let bounds_list = self.collect_panel_item_bounds(&keys);
            compute_toolbar_reorder_by_key(&keys, drag.index, cur_x, &bounds_list)
        };
        if let Some((next_keys, new_idx)) = reorder {
            self.apply_toolbar_reorder_in_panel(drag.panel, next_keys, Some(new_idx));
            drag.index = new_idx;
            drag.dirty = true;
            return true;
        }
        false
    }

    pub(super) fn update_toolbar_drag_at_screen_pos(
        &mut self,
        sx: i32,
        sy: i32,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = self.toolbar.drag else {
            return;
        };
        let palette_hwnd = self.toolbar.bar_hwnd;
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scale = self
            .toolbar
            .bar_last_anchor
            .map_or(1.0, |(_, _, _, _, sf)| sf);
        if !drag.dragging {
            let dist_px = vetra_core::num::i32_to_f32(sx - drag.start_screen_x)
                .hypot(vetra_core::num::i32_to_f32(sy - drag.start_screen_y));
            if dist_px < TOOLBAR_DRAG_THRESHOLD_PX * scale {
                return;
            }
            drag.dragging = true;
            self.toolbar.drag = Some(drag);
            self.show_drag_ghost(drag.item, sx, sy, scale, cx);
            cx.notify();
        }
        self.move_drag_ghost(sx, sy, scale, cx);
        let Some((cur_x, cur_y)) = screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
        else {
            return;
        };
        drag.current_x = cur_x;

        let over_palette = palette_hwnd != 0 && is_point_inside_hwnd_rect(palette_hwnd, sx, sy);
        let allow_seams_x = vetra_core::num::i32_to_f32((sx - drag.start_screen_x).abs())
            >= PANEL_SEAM_DRAG_MIN_DY_PX * scale;
        let allow_seams_y = vetra_core::num::i32_to_f32((sy - drag.start_screen_y).abs())
            >= PANEL_SEAM_DRAG_MIN_DY_PX * scale;
        let redundant_panels = self.redundant_new_panel_positions(Some(drag.panel));
        let next_drop_slot = if over_palette {
            None
        } else {
            self.hit_test_new_panel_drop_slot(
                cur_x,
                cur_y,
                allow_seams_x,
                allow_seams_y,
                &redundant_panels,
            )
        };
        let inside_scrim = !over_palette
            && next_drop_slot.is_none()
            && self.toolbar.scrim_hwnd != 0
            && is_point_inside_hwnd_rect(self.toolbar.scrim_hwnd, sx, sy);
        let over_existing_panel = inside_scrim
            && self
                .hit_test_existing_panel(cur_x, cur_y, Some(drag.panel))
                .is_some();
        let drop_target = resolve_toolbar_drag_drop_target(
            over_palette,
            next_drop_slot,
            inside_scrim,
            over_existing_panel,
        );
        let over_scrim = drop_target == ToolbarDragDropTarget::Scrim;

        let prev_over_remove = drag.is_over_remove_zone();
        drag.over_palette = over_palette;
        drag.over_scrim = over_scrim;
        let remove_zone_changed = drag.is_over_remove_zone() != prev_over_remove;
        if remove_zone_changed {
            self.set_customize_palette_drop_hover(drag.is_over_remove_zone(), cx);
        }

        let drop_slot_changed = next_drop_slot != drag.hovered_new_panel_slot;
        drag.hovered_new_panel_slot = next_drop_slot;

        let layout_changed = if drop_target == ToolbarDragDropTarget::PanelsOrOutside {
            self.step_toolbar_drag_layout(&mut drag, cur_x, cur_y)
        } else {
            false
        };
        self.toolbar.drag = Some(drag);
        if layout_changed {
            self.broadcast_settings_to_sibling_windows(cx);
        }
        if remove_zone_changed || drop_slot_changed || layout_changed {
            cx.notify();
        }
    }

    pub(super) fn consume_same_widget_popover_toggle(
        &mut self,
        panel: ChromePanel,
        index: usize,
        cx: &App,
    ) -> bool {
        let was_same_popover = self.is_widget_popover_open(cx)
            && self
                .widget_popover
                .target
                .is_some_and(|(p, i, _)| p == panel && i == index);
        let recently_closed_same = self.widget_popover.closed_at.is_some_and(|(p, i, at)| {
            p == panel && i == index && was_menu_recently_closed(Some(at), Instant::now())
        });
        self.widget_popover.closed_at = None;
        was_same_popover || recently_closed_same
    }

    pub(super) fn begin_toolbar_drag(
        &mut self,
        panel: ChromePanel,
        index: usize,
        pointer_x: f32,
        cx: &mut Context<Self>,
    ) {
        self.widget_popover.pending_open_target = None;
        let suppress_click_popover = self.consume_same_widget_popover_toggle(panel, index, cx);
        self.dismiss_all_popup_menus(cx);
        let _ = self.engine.focus_host();
        let Some(&dragged_item) = self.panel_items(panel).get(index) else {
            return;
        };
        let key = self.key_for_panel_index(panel, index);
        let item_left = key
            .and_then(|k| self.toolbar.item_bounds.get(&k))
            .and_then(|slot| *slot.borrow())
            .map_or(pointer_x, |b| f32::from(b.origin.x));
        let (start_screen_x, start_screen_y) = capture_cursor_screen_pos().unwrap_or((0, 0));
        tracing::debug!(
            ?panel,
            index,
            ?dragged_item,
            pointer_x,
            item_left,
            "begin_toolbar_drag"
        );
        let generation = self.toolbar.drag_generation.wrapping_add(1);
        self.toolbar.drag_generation = generation;
        self.toolbar.drag_start_snapshot =
            Some(CustomizeToolbarSnapshot::from_settings(&self.settings));
        self.toolbar.drag = Some(ToolbarDragState {
            panel,
            index,
            item: dragged_item,
            start_screen_x,
            start_screen_y,
            dragging: false,
            suppress_click_popover,
            current_x: pointer_x,
            dirty: false,
            over_palette: false,
            over_scrim: false,
            hovered_new_panel_slot: None,
        });
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        if this.toolbar.drag_generation != generation
                            || this.toolbar.drag.is_none()
                            || !this.toolbar.customize_active
                        {
                            return false;
                        }
                        if !left_mouse_button_down() {
                            this.finish_toolbar_drag(cx);
                            return false;
                        }
                        if let Some((sx, sy)) = capture_cursor_screen_pos() {
                            this.update_toolbar_drag_at_screen_pos(sx, sy, cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !still_active {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn finish_palette_item_drag(
        &mut self,
        item: ToolbarItem,
        drag: PaletteDragState,
        cx: &mut Context<Self>,
    ) {
        self.toolbar.palette_drag = None;
        let pre_drag_snap = self.toolbar.drag_start_snapshot.take();
        self.hide_drag_ghost(cx);
        if drag.dragging {
            if let Some(slot) = drag.hovered_new_panel_slot {
                if let Some((prev_panel, prev_idx)) = drag.placed {
                    self.remove_panel_item_with_slides(prev_panel, prev_idx);
                }
                if let Some(snap) = pre_drag_snap {
                    self.push_customize_undo_snapshot(snap);
                }
                let _ = self.insert_new_panel_at(slot.edge, slot.edge_slot_idx, vec![item]);
                self.prune_empty_panels();
                self.persist_and_sync_settings(cx);
            } else if drag.placed.is_some() {
                if let Some(snap) = pre_drag_snap {
                    self.push_customize_undo_snapshot(snap);
                }
                self.prune_empty_panels();
                self.persist_and_sync_settings(cx);
            }
        }
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    fn step_palette_item_drag(
        &mut self,
        item: ToolbarItem,
        generation: u64,
        parent_hwnd_raw: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mut drag) = self.toolbar.palette_drag else {
            self.hide_drag_ghost(cx);
            return false;
        };
        if drag.generation != generation || !self.toolbar.customize_active {
            self.hide_drag_ghost(cx);
            return false;
        }
        if !left_mouse_button_down() {
            self.finish_palette_item_drag(item, drag, cx);
            return false;
        }
        let Some((sx, sy)) = capture_cursor_screen_pos() else {
            return true;
        };
        let scale = self
            .toolbar
            .bar_last_anchor
            .map_or(1.0, |(_, _, _, _, sf)| sf);
        if !drag.dragging {
            let dist_px = vetra_core::num::i32_to_f32(sx - drag.start_screen_x)
                .hypot(vetra_core::num::i32_to_f32(sy - drag.start_screen_y));
            if dist_px < TOOLBAR_DRAG_THRESHOLD_PX * scale {
                return true;
            }
            drag.dragging = true;
            self.toolbar.palette_drag = Some(drag);
            self.show_drag_ghost(item, sx, sy, scale, cx);
            self.sync_customize_palette_state(cx);
            cx.notify();
        }
        let over_palette = is_point_inside_hwnd_rect(self.toolbar.bar_hwnd, sx, sy);
        self.move_drag_ghost(sx, sy, scale, cx);
        let Some((lx, ly)) = screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale) else {
            return true;
        };
        let redundant_panels = self.redundant_new_panel_positions(drag.placed.map(|(p, _)| p));
        if !over_palette
            && let Some(slot) =
                self.hit_test_new_panel_drop_slot(lx, ly, true, true, &redundant_panels)
        {
            if let Some((prev_panel, prev_idx)) = drag.placed.take() {
                self.remove_panel_item_with_slides(prev_panel, prev_idx);
            }
            let changed = drag.hovered_new_panel_slot != Some(slot);
            drag.hovered_new_panel_slot = Some(slot);
            self.toolbar.palette_drag = Some(drag);
            if changed {
                cx.notify();
            }
            return true;
        }
        let prev_slot = drag.hovered_new_panel_slot.take();
        if !over_palette
            && let Some(target_panel) =
                self.hit_test_existing_panel(lx, ly, drag.placed.map(|(p, _)| p))
        {
            let changed_slot = self.update_palette_drag_placement(
                item,
                target_panel,
                lx,
                ly,
                &mut drag.placed,
                cx,
            );
            self.toolbar.palette_drag = Some(drag);
            if changed_slot {
                self.broadcast_settings_to_sibling_windows(cx);
            }
            if changed_slot || prev_slot.is_some() {
                cx.notify();
            }
        } else if let Some((prev_panel, prev_idx)) = drag.placed {
            self.remove_panel_item_with_slides(prev_panel, prev_idx);
            drag.placed = None;
            self.toolbar.palette_drag = Some(drag);
            self.broadcast_settings_to_sibling_windows(cx);
            self.sync_customize_palette_state(cx);
            cx.notify();
        } else if prev_slot.is_some() {
            self.toolbar.palette_drag = Some(drag);
            cx.notify();
        }
        true
    }

    fn update_palette_drag_placement(
        &mut self,
        item: ToolbarItem,
        target_panel: ChromePanel,
        lx: f32,
        ly: f32,
        placed: &mut Option<(ChromePanel, usize)>,
        cx: &mut Context<Self>,
    ) -> bool {
        let target_is_vertical = self
            .settings
            .panels
            .get(target_panel)
            .is_some_and(|p| p.edge.is_vertical());
        let target_keys = self.global_panel_keys(target_panel);
        let prev_placed = *placed;
        match *placed {
            None => {
                let insert_idx = if target_is_vertical {
                    let bounds_2d = self.collect_panel_item_bounds_2d(&target_keys);
                    crate::toolbar_drag::compute_vertical_toolbar_insert_index_by_key(
                        &target_keys,
                        lx,
                        ly,
                        &bounds_2d,
                    )
                } else {
                    let target_bounds = self.collect_panel_item_bounds(&target_keys);
                    compute_toolbar_insert_index_by_key(&target_keys, lx, &target_bounds)
                };
                let items = self.panel_items_mut(target_panel);
                let clamped = insert_idx.min(items.len());
                items.insert(clamped, item);
                *placed = Some((target_panel, clamped));
                self.sync_customize_palette_state(cx);
            }
            Some((prev_panel, prev_idx)) if prev_panel != target_panel => {
                let insert_idx = if target_is_vertical {
                    let bounds_2d = self.collect_panel_item_bounds_2d(&target_keys);
                    crate::toolbar_drag::compute_vertical_toolbar_insert_index_by_key(
                        &target_keys,
                        lx,
                        ly,
                        &bounds_2d,
                    )
                } else {
                    let target_bounds = self.collect_panel_item_bounds(&target_keys);
                    compute_toolbar_insert_index_by_key(&target_keys, lx, &target_bounds)
                };
                let new_idx = self.apply_toolbar_panel_transfer(
                    prev_panel,
                    prev_idx,
                    target_panel,
                    insert_idx,
                );
                *placed = Some((target_panel, new_idx));
            }
            Some((_, prev_idx)) => {
                let reorder = if target_is_vertical {
                    let bounds_2d = self.collect_panel_item_bounds_2d(&target_keys);
                    crate::toolbar_drag::compute_vertical_toolbar_reorder_by_key(
                        &target_keys,
                        prev_idx,
                        lx,
                        ly,
                        &bounds_2d,
                    )
                } else {
                    let target_bounds = self.collect_panel_item_bounds(&target_keys);
                    compute_toolbar_reorder_by_key(&target_keys, prev_idx, lx, &target_bounds)
                };
                if let Some((next_keys, new_idx)) = reorder {
                    self.apply_toolbar_reorder_in_panel(target_panel, next_keys, Some(new_idx));
                    *placed = Some((target_panel, new_idx));
                }
            }
        }
        *placed != prev_placed
    }

    pub(super) fn begin_palette_item_drag(&mut self, item: ToolbarItem, cx: &mut Context<Self>) {
        self.dismiss_all_popup_menus(cx);
        self.toolbar.drag = None;
        self.toolbar.drag_generation = self.toolbar.drag_generation.wrapping_add(1);
        let generation = self.toolbar.palette_drag_generation.wrapping_add(1);
        self.toolbar.palette_drag_generation = generation;
        let (start_screen_x, start_screen_y) = capture_cursor_screen_pos().unwrap_or((0, 0));
        self.toolbar.drag_start_snapshot =
            Some(CustomizeToolbarSnapshot::from_settings(&self.settings));
        self.toolbar.palette_drag = Some(PaletteDragState {
            generation,
            item,
            start_screen_x,
            start_screen_y,
            dragging: false,
            placed: None,
            hovered_new_panel_slot: None,
        });
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        this.step_palette_item_drag(item, generation, parent_hwnd_raw, cx)
                    })
                    .unwrap_or(false);
                if !still_active {
                    break;
                }
            }
        })
        .detach();
    }
}
