use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CustomizeParentGeometryKey {
    origin_x_bits: u32,
    origin_y_bits: u32,
    size_w_bits: u32,
    size_h_bits: u32,
    vp_w_bits: u32,
    vp_h_bits: u32,
    scale_bits: u32,
    chrome_bottom_bits: u32,
    bar_height_bits: u32,
    is_fullscreen: bool,
}

impl CustomizeParentGeometryKey {
    pub(super) fn new(
        parent_bounds: Bounds<Pixels>,
        parent_vp: gpui::Size<Pixels>,
        scale_factor: f32,
        chrome_bottom: f32,
        bar_height: f32,
        is_fullscreen: bool,
    ) -> Self {
        Self {
            origin_x_bits: f32::from(parent_bounds.origin.x).to_bits(),
            origin_y_bits: f32::from(parent_bounds.origin.y).to_bits(),
            size_w_bits: f32::from(parent_bounds.size.width).to_bits(),
            size_h_bits: f32::from(parent_bounds.size.height).to_bits(),
            vp_w_bits: f32::from(parent_vp.width).to_bits(),
            vp_h_bits: f32::from(parent_vp.height).to_bits(),
            scale_bits: scale_factor.to_bits(),
            chrome_bottom_bits: chrome_bottom.to_bits(),
            bar_height_bits: bar_height.to_bits(),
            is_fullscreen,
        }
    }
}

impl VetraWindow {
    pub(super) fn set_customize_toolbar_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.customize_toolbar_active == active {
            return;
        }
        self.customize_toolbar_active = active;
        self.toolbar_drag = None;
        self.toolbar_drag_generation = self.toolbar_drag_generation.wrapping_add(1);
        self.tab_drag = None;
        self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
        self.tab_slide_offsets.clear();
        self.tab_slide_last_step = None;
        self.palette_drag = None;
        self.palette_drag_generation = self.palette_drag_generation.wrapping_add(1);
        self.window_controls_drag = None;
        self.chrome_bar_drag = None;
        self.hide_drag_ghost(cx);
        if active {
            self.customize_toolbar_started_at = Some(Instant::now());
            self.bump_animation_pacing();
            self.address.blur();
            self.nav_press_state = None;
            *self.nav_hold_task.borrow_mut() = None;
            let _ = self.engine.focus_host();
        } else {
            self.customize_toolbar_started_at = None;
            self.close_customize_toolbar_bar(cx);
        }
        if let Some(menu) = self.menu_window {
            let _ = menu.update(cx, |view, _win, cx| {
                view.set_customizing_toolbar(active, cx);
            });
        }
        if let Some(tb_menu) = self.toolbar_context_menu_window {
            let _ = tb_menu.update(cx, |view, _win, cx| {
                view.set_customizing_toolbar(active, cx);
            });
        }
        cx.notify();
    }

    pub(super) fn panel_items(&self, panel: ChromePanel) -> &[ToolbarItem] {
        match panel {
            ChromePanel::TabBar => &self.settings.tab_bar_items,
            ChromePanel::UrlBar => &self.settings.url_bar_items,
        }
    }

    pub(super) fn panel_items_mut(&mut self, panel: ChromePanel) -> &mut Vec<ToolbarItem> {
        match panel {
            ChromePanel::TabBar => &mut self.settings.tab_bar_items,
            ChromePanel::UrlBar => &mut self.settings.url_bar_items,
        }
    }

    pub(super) fn global_panel_keys(&self, panel: ChromePanel) -> Vec<ToolbarItemKey> {
        global_panel_keys_for(&self.settings, panel)
    }

    pub(super) fn key_for_panel_index(
        &self,
        panel: ChromePanel,
        index: usize,
    ) -> Option<ToolbarItemKey> {
        self.global_panel_keys(panel).get(index).copied()
    }

    pub(super) fn set_customize_palette_drop_hover(&self, hover: bool, cx: &mut Context<Self>) {
        if let Some(bar) = self.customize_toolbar_bar_window {
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_drop_hover(hover, cx);
            });
        }
    }

    pub(super) fn sync_customize_palette_state(&self, cx: &mut Context<Self>) {
        if let Some(bar) = self.customize_toolbar_bar_window {
            let available =
                available_palette_items(&self.settings.tab_bar_items, &self.settings.url_bar_items);
            let is_default = is_toolbar_layout_default(&self.settings);
            let menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_available_items(available, cx);
                view.set_is_default_order(is_default, cx);
                view.set_menu_icon(menu_icon, cx);
                view.set_drop_hover(false, cx);
            });
        }
    }

    pub(super) fn set_menu_button_icon(
        &mut self,
        icon: vetra_core::MenuButtonIcon,
        cx: &mut Context<Self>,
    ) {
        if self.settings.menu_button_icon == icon {
            return;
        }
        self.settings.menu_button_icon = icon;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    pub(super) fn set_menu_button_logo_color(&mut self, color: bool, cx: &mut Context<Self>) {
        if self.settings.menu_button_logo_color == color {
            return;
        }
        self.settings.menu_button_logo_color = color;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    pub(super) fn set_menu_button_logo_chevron(&mut self, chevron: bool, cx: &mut Context<Self>) {
        if self.settings.menu_button_logo_chevron == chevron {
            return;
        }
        self.settings.menu_button_logo_chevron = chevron;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    pub(super) fn remove_toolbar_item_at(
        &mut self,
        panel: ChromePanel,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let items = self.panel_items_mut(panel);
        if index >= items.len() {
            return;
        }
        items.remove(index);
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    pub(super) fn begin_tab_drag(&mut self, tab_id: TabId, pointer_x: f32, cx: &mut Context<Self>) {
        if self.customize_toolbar_active || self.state.tabs.len() <= 1 {
            return;
        }
        let residual_slide_x = self
            .tab_slide_offsets
            .get(&tab_id)
            .map(|s| s.x)
            .unwrap_or(0.0);
        let item_visual_left = self
            .tab_bounds
            .borrow()
            .get(&tab_id)
            .map(|b| f32::from(b.origin.x) + residual_slide_x)
            .unwrap_or(pointer_x);
        let generation = self.tab_drag_generation.wrapping_add(1);
        self.tab_drag_generation = generation;
        self.tab_drag = Some(TabDragState {
            tab_id,
            start_x: pointer_x,
            grab_offset_x: pointer_x - item_visual_left,
            current_x: pointer_x,
            turn_anchor_left: item_visual_left,
            move_dir: 0,
            dragging: false,
            dirty: false,
        });
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        if this.tab_drag_generation != generation
                            || this.tab_drag.is_none()
                            || this.customize_toolbar_active
                        {
                            return false;
                        }
                        if !left_mouse_button_down() {
                            this.finish_tab_drag(cx);
                            return false;
                        }
                        if let Some((sx, sy)) = capture_cursor_screen_pos() {
                            this.update_tab_drag_at_screen_pos(sx, sy, cx);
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
    }

    pub(super) fn update_tab_drag_at_screen_pos(
        &mut self,
        sx: i32,
        sy: i32,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = self.tab_drag else {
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
        let Some((cur_x, _cur_y)) = screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
        else {
            return;
        };
        let pointer_moved = (cur_x - drag.current_x).abs() > 0.25;
        drag.current_x = cur_x;

        let mut became_dragging = false;
        if !drag.dragging {
            if (cur_x - drag.start_x).abs() < TAB_DRAG_THRESHOLD_PX {
                self.tab_drag = Some(drag);
                return;
            }
            drag.dragging = true;
            became_dragging = true;
            self.tab_slide_offsets.remove(&drag.tab_id);
            self.close_all_popup_menus(cx);
            tracing::debug!(tab_id = drag.tab_id.0, cur_x, "begin_tab_drag");
        }

        let mut layout_changed = false;
        let vp_opt = *self.tab_strip_viewport_bounds.borrow();
        let (vp_left, vp_right) = vp_opt
            .map(|vp| {
                let l = f32::from(vp.origin.x);
                (l, l + f32::from(vp.size.width))
            })
            .unwrap_or((f32::NEG_INFINITY, f32::INFINITY));
        let max_scroll_px = f32::from(self.tab_bar_scroll.max_offset().x).abs();
        if max_scroll_px > 0.5 && vp_opt.is_some() {
            let delta = compute_tab_drag_autoscroll_delta(cur_x, vp_left, vp_right);
            if delta.abs() > 0.01 {
                let cur_scroll =
                    (-f32::from(self.tab_bar_scroll.offset().x)).clamp(0.0, max_scroll_px);
                let next_scroll = (cur_scroll + delta).clamp(0.0, max_scroll_px);
                let applied = next_scroll - cur_scroll;
                if applied.abs() > 0.01 {
                    self.tab_bar_scroll
                        .set_offset(point(px(-next_scroll), px(0.0)));
                    for b in self.tab_bounds.borrow_mut().values_mut() {
                        b.origin.x -= px(applied);
                    }
                    drag.turn_anchor_left -= applied;
                    layout_changed = true;
                }
            }
        }

        let tab_ids: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        let bounds_list: Vec<(TabId, f32, f32)> = {
            let map = self.tab_bounds.borrow();
            tab_ids
                .iter()
                .copied()
                .filter_map(|id| {
                    map.get(&id)
                        .map(|b| (id, f32::from(b.origin.x), f32::from(b.size.width)))
                })
                .collect()
        };
        if let Some(new_idx) =
            step_tab_drag_reorder(&mut drag, &tab_ids, &bounds_list, vp_left, vp_right)
            && let Some((prev_idx, final_idx)) = self.state.move_tab(drag.tab_id, new_idx)
        {
            let next_order: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
            let raw_gap = self
                .stylesheet
                .resolve(Some("tab-bar"), &[])
                .gap
                .unwrap_or(6.0)
                .max(0.0);
            let gap_px = snap_to_device_px(raw_gap, scale);
            let predicted = predict_tab_slot_lefts(&next_order, &bounds_list, gap_px);
            if !predicted.is_empty() {
                let mut map = self.tab_bounds.borrow_mut();
                for (id, new_left, new_w) in predicted {
                    if id != drag.tab_id
                        && let Some(&(_, old_left, _)) =
                            bounds_list.iter().find(|(b_id, _, _)| *b_id == id)
                    {
                        let slide_delta = old_left - new_left;
                        if slide_delta.abs() > 0.1 {
                            self.tab_slide_offsets
                                .entry(id)
                                .or_default()
                                .add_delta(slide_delta);
                        }
                    }
                    if let Some(b) = map.get_mut(&id) {
                        b.origin.x = px(new_left);
                        b.size.width = px(new_w);
                    }
                }
                self.tab_slide_last_step = None;
            }
            tracing::debug!(
                tab_id = drag.tab_id.0,
                prev_idx,
                final_idx,
                cur_x,
                "tab_drag reorder"
            );
            drag.dirty = true;
            layout_changed = true;
        }

        self.tab_drag = Some(drag);
        if became_dragging || pointer_moved || layout_changed {
            cx.notify();
        }
    }

    pub(super) fn finish_tab_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
        let Some(drag) = self.tab_drag.take() else {
            return;
        };
        if !drag.dragging {
            return;
        }
        tracing::debug!(
            tab_id = drag.tab_id.0,
            dirty = drag.dirty,
            "finish_tab_drag"
        );
        if let Some(b) = self.tab_bounds.borrow().get(&drag.tab_id) {
            let slot_left = f32::from(b.origin.x);
            let dragged_w = f32::from(b.size.width);
            let (vp_left, vp_right) = (*self.tab_strip_viewport_bounds.borrow())
                .map(|vp| {
                    let l = f32::from(vp.origin.x);
                    (l, l + f32::from(vp.size.width))
                })
                .unwrap_or((f32::NEG_INFINITY, f32::INFINITY));
            let remaining_dx =
                compute_tab_drag_visual_dx(drag, slot_left, dragged_w, vp_left, vp_right);
            if remaining_dx.abs() > 0.1 {
                self.tab_slide_offsets
                    .entry(drag.tab_id)
                    .or_default()
                    .set_exact(remaining_dx);
                self.tab_slide_last_step = None;
            }
        }
        if drag.dirty {
            self.sync_session_persistence(Instant::now(), false);
        }
        cx.notify();
    }

    pub(super) fn finish_toolbar_drag(&mut self, cx: &mut Context<Self>) {
        self.toolbar_drag_generation = self.toolbar_drag_generation.wrapping_add(1);
        let Some(drag) = self.toolbar_drag.take() else {
            return;
        };
        tracing::debug!(
            panel = ?drag.panel,
            index = drag.index,
            dirty = drag.dirty,
            over_palette = drag.over_palette,
            "finish_toolbar_drag"
        );
        self.hide_drag_ghost(cx);
        if drag.over_palette {
            self.remove_toolbar_item_at(drag.panel, drag.index, cx);
        } else {
            if drag.dirty {
                self.persist_and_sync_settings(cx);
                self.sync_customize_palette_state(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn update_toolbar_drag_at_screen_pos(
        &mut self,
        sx: i32,
        sy: i32,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = self.toolbar_drag else {
            return;
        };
        let palette_hwnd = self.customize_toolbar_bar_hwnd;
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scale = self
            .customize_toolbar_bar_last_anchor
            .map(|(_, _, _, _, sf)| sf)
            .unwrap_or(1.0);
        self.move_drag_ghost(sx, sy, scale, cx);
        let Some((cur_x, cur_y)) = screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
        else {
            return;
        };
        drag.current_x = cur_x;

        let over_palette = palette_hwnd != 0 && is_point_inside_hwnd_rect(palette_hwnd, sx, sy);
        let over_palette_changed = over_palette != drag.over_palette;
        if over_palette_changed {
            drag.over_palette = over_palette;
            self.set_customize_palette_drop_hover(over_palette, cx);
        }

        let mut layout_changed = false;
        if !over_palette {
            let tab_h = self.measured_tab_bar_height.get();
            let url_h = self.measured_url_bar_height.get();
            let (top_panel, bottom_panel, split_y) = if self.settings.tab_bar_above_url_bar {
                (ChromePanel::TabBar, ChromePanel::UrlBar, tab_h.max(24.0))
            } else {
                (ChromePanel::UrlBar, ChromePanel::TabBar, url_h.max(24.0))
            };
            // Hysteresis around the seam between bars prevents jittering transfers.
            let hysteresis = 4.0;
            let target_panel = if drag.panel == top_panel {
                if cur_y > split_y + hysteresis {
                    bottom_panel
                } else {
                    top_panel
                }
            } else if cur_y < split_y - hysteresis {
                top_panel
            } else {
                bottom_panel
            };

            if target_panel != drag.panel {
                let source_panel = drag.panel;
                let target_keys = self.global_panel_keys(target_panel);
                let target_bounds: Vec<(ToolbarItemKey, f32, f32)> = target_keys
                    .iter()
                    .copied()
                    .filter_map(|k| {
                        self.toolbar_item_bounds
                            .get(&k)
                            .and_then(|slot| *slot.borrow())
                            .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
                    })
                    .collect();
                let insert_idx =
                    compute_toolbar_insert_index_by_key(&target_keys, cur_x, &target_bounds);
                let controls_on_target_left = self.settings.window_controls_side
                    == WindowControlsSide::Left
                    && target_panel == top_panel;
                let prev_idx = drag.index;
                let new_idx = self.apply_toolbar_panel_transfer(
                    source_panel,
                    prev_idx,
                    target_panel,
                    insert_idx,
                    controls_on_target_left,
                );
                tracing::debug!(
                    ?source_panel,
                    prev_idx,
                    ?target_panel,
                    insert_idx,
                    new_idx,
                    cur_x,
                    cur_y,
                    split_y,
                    ?target_bounds,
                    "toolbar_drag transfer"
                );
                drag.panel = target_panel;
                drag.index = new_idx;
                drag.dirty = true;
                layout_changed = true;
            } else {
                let keys = self.global_panel_keys(drag.panel);
                let bounds_list: Vec<(ToolbarItemKey, f32, f32)> = keys
                    .iter()
                    .copied()
                    .filter_map(|k| {
                        self.toolbar_item_bounds
                            .get(&k)
                            .and_then(|slot| *slot.borrow())
                            .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
                    })
                    .collect();
                if let Some((next_keys, new_idx)) =
                    compute_toolbar_reorder_by_key(&keys, drag.index, cur_x, &bounds_list)
                {
                    tracing::debug!(
                        panel = ?drag.panel,
                        prev_idx = drag.index,
                        new_idx,
                        cur_x,
                        cur_y,
                        ?next_keys,
                        ?bounds_list,
                        "toolbar_drag reorder"
                    );
                    self.apply_toolbar_reorder_in_panel(drag.panel, next_keys, Some(new_idx));
                    drag.index = new_idx;
                    drag.dirty = true;
                    layout_changed = true;
                }
            }
        }
        self.toolbar_drag = Some(drag);
        if layout_changed {
            self.broadcast_settings_to_sibling_windows(cx);
        }
        if over_palette_changed || layout_changed {
            cx.notify();
        }
    }

    pub(super) fn begin_toolbar_drag(
        &mut self,
        panel: ChromePanel,
        index: usize,
        pointer_x: f32,
        cx: &mut Context<Self>,
    ) {
        self.close_all_popup_menus(cx);
        let _ = self.engine.focus_host();
        let Some(&dragged_item) = self.panel_items(panel).get(index) else {
            return;
        };
        let key = self.key_for_panel_index(panel, index);
        let item_left = key
            .and_then(|k| self.toolbar_item_bounds.get(&k))
            .and_then(|slot| *slot.borrow())
            .map(|b| f32::from(b.origin.x))
            .unwrap_or(pointer_x);
        tracing::debug!(
            ?panel,
            index,
            ?dragged_item,
            pointer_x,
            item_left,
            "begin_toolbar_drag"
        );
        let generation = self.toolbar_drag_generation.wrapping_add(1);
        self.toolbar_drag_generation = generation;
        self.toolbar_drag = Some(ToolbarDragState {
            panel,
            index,
            current_x: pointer_x,
            dirty: false,
            over_palette: false,
        });
        let scale = self
            .customize_toolbar_bar_last_anchor
            .map(|(_, _, _, _, sf)| sf)
            .unwrap_or(1.0);
        if let Some((sx, sy)) = capture_cursor_screen_pos() {
            self.show_drag_ghost(dragged_item, sx, sy, scale, cx);
        }
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        if this.toolbar_drag_generation != generation
                            || this.toolbar_drag.is_none()
                            || !this.customize_toolbar_active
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

    pub(super) fn begin_palette_item_drag(&mut self, item: ToolbarItem, cx: &mut Context<Self>) {
        self.close_all_popup_menus(cx);
        self.toolbar_drag = None;
        self.toolbar_drag_generation = self.toolbar_drag_generation.wrapping_add(1);
        let generation = self.palette_drag_generation.wrapping_add(1);
        self.palette_drag_generation = generation;
        self.palette_drag = Some(PaletteDragState {
            generation,
            placed: None,
        });
        let initial_scale = self
            .customize_toolbar_bar_last_anchor
            .map(|(_, _, _, _, sf)| sf)
            .unwrap_or(1.0);
        if let Some((sx, sy)) = capture_cursor_screen_pos() {
            self.show_drag_ghost(item, sx, sy, initial_scale, cx);
        }
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        let Some(mut drag) = this.palette_drag else {
                            this.hide_drag_ghost(cx);
                            return false;
                        };
                        if drag.generation != generation || !this.customize_toolbar_active {
                            this.hide_drag_ghost(cx);
                            return false;
                        }
                        if !left_mouse_button_down() {
                            this.palette_drag = None;
                            this.hide_drag_ghost(cx);
                            if drag.placed.is_some() {
                                this.persist_and_sync_settings(cx);
                            }
                            this.sync_customize_palette_state(cx);
                            cx.notify();
                            return false;
                        }
                        let Some((sx, sy)) = capture_cursor_screen_pos() else {
                            return true;
                        };
                        let palette_hwnd = this.customize_toolbar_bar_hwnd;
                        let over_palette = is_point_inside_hwnd_rect(palette_hwnd, sx, sy);
                        let scale = this
                            .customize_toolbar_bar_last_anchor
                            .map(|(_, _, _, _, sf)| sf)
                            .unwrap_or(1.0);
                        this.move_drag_ghost(sx, sy, scale, cx);
                        let Some((lx, ly)) =
                            screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
                        else {
                            return true;
                        };
                        let tab_h = this.measured_tab_bar_height.get();
                        let url_h = this.measured_url_bar_height.get();
                        let chrome_bottom = {
                            let measured = *this.expanded_chrome_bottom_y.borrow();
                            if measured > 1.0 {
                                measured
                            } else {
                                tab_h + url_h
                            }
                        };
                        let (top_panel, bottom_panel, split_y) =
                            if this.settings.tab_bar_above_url_bar {
                                (ChromePanel::TabBar, ChromePanel::UrlBar, tab_h.max(24.0))
                            } else {
                                (ChromePanel::UrlBar, ChromePanel::TabBar, url_h.max(24.0))
                            };
                        if !over_palette && ly >= 0.0 && ly <= chrome_bottom + 8.0 {
                            let target_panel = if ly < split_y {
                                top_panel
                            } else {
                                bottom_panel
                            };
                            let target_keys = this.global_panel_keys(target_panel);
                            let target_bounds: Vec<(ToolbarItemKey, f32, f32)> = target_keys
                                .iter()
                                .copied()
                                .filter_map(|k| {
                                    this.toolbar_item_bounds
                                        .get(&k)
                                        .and_then(|slot| *slot.borrow())
                                        .map(|b| {
                                            (k, f32::from(b.origin.x), f32::from(b.size.width))
                                        })
                                })
                                .collect();
                            let prev_placed = drag.placed;
                            match drag.placed {
                                None => {
                                    let insert_idx = compute_toolbar_insert_index_by_key(
                                        &target_keys,
                                        lx,
                                        &target_bounds,
                                    );
                                    let items = this.panel_items_mut(target_panel);
                                    let clamped = insert_idx.min(items.len());
                                    items.insert(clamped, item);
                                    drag.placed = Some((target_panel, clamped));
                                    this.sync_customize_palette_state(cx);
                                }
                                Some((prev_panel, prev_idx)) => {
                                    if prev_panel != target_panel {
                                        let insert_idx = compute_toolbar_insert_index_by_key(
                                            &target_keys,
                                            lx,
                                            &target_bounds,
                                        );
                                        let controls_on_target_left =
                                            this.settings.window_controls_side
                                                == WindowControlsSide::Left
                                                && target_panel == top_panel;
                                        let new_idx = this.apply_toolbar_panel_transfer(
                                            prev_panel,
                                            prev_idx,
                                            target_panel,
                                            insert_idx,
                                            controls_on_target_left,
                                        );
                                        drag.placed = Some((target_panel, new_idx));
                                    } else if let Some((next_keys, new_idx)) =
                                        compute_toolbar_reorder_by_key(
                                            &target_keys,
                                            prev_idx,
                                            lx,
                                            &target_bounds,
                                        )
                                    {
                                        this.apply_toolbar_reorder_in_panel(
                                            target_panel,
                                            next_keys,
                                            Some(new_idx),
                                        );
                                        drag.placed = Some((target_panel, new_idx));
                                    }
                                }
                            }
                            let changed_slot = drag.placed != prev_placed;
                            this.palette_drag = Some(drag);
                            if changed_slot {
                                this.broadcast_settings_to_sibling_windows(cx);
                            }
                            cx.notify();
                        } else if let Some((prev_panel, prev_idx)) = drag.placed {
                            let items = this.panel_items_mut(prev_panel);
                            if prev_idx < items.len() {
                                items.remove(prev_idx);
                            }
                            drag.placed = None;
                            this.palette_drag = Some(drag);
                            this.broadcast_settings_to_sibling_windows(cx);
                            this.sync_customize_palette_state(cx);
                            cx.notify();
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
    }

    pub(super) fn apply_toolbar_reorder_in_panel(
        &mut self,
        panel: ChromePanel,
        next_keys: Vec<ToolbarItemKey>,
        dragged_new_index: Option<usize>,
    ) {
        let selector = match panel {
            ChromePanel::TabBar => "tab-bar",
            ChromePanel::UrlBar => "url-bar",
        };
        let gap_px = self
            .stylesheet
            .resolve(Some(selector), &[])
            .gap
            .unwrap_or(6.0)
            .max(0.0);
        let old_keys = self.global_panel_keys(panel);
        let old_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_keys
            .iter()
            .copied()
            .filter_map(|key| {
                self.toolbar_item_bounds
                    .get(&key)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| (key, f32::from(b.origin.x), f32::from(b.size.width)))
            })
            .collect();
        let dragged_key = dragged_new_index.and_then(|idx| next_keys.get(idx).copied());
        let predicted = predict_toolbar_slot_lefts_by_key(&next_keys, &old_bounds, gap_px);
        if !predicted.is_empty() {
            for (key, new_left, new_width) in predicted {
                if let Some(&(_, old_left, _)) =
                    old_bounds.iter().find(|(b_key, _, _)| *b_key == key)
                    && dragged_key != Some(key)
                {
                    let delta = old_left - new_left;
                    if delta.abs() > 0.1 {
                        self.toolbar_slide_offsets
                            .entry(key)
                            .or_default()
                            .add_delta(delta);
                    }
                }
                if let Some(slot) = self.toolbar_item_bounds.get(&key) {
                    let prev_y = slot.borrow().map(|b| b.origin.y).unwrap_or_else(|| px(0.0));
                    let prev_h = slot
                        .borrow()
                        .map(|b| b.size.height)
                        .unwrap_or_else(|| px(0.0));
                    *slot.borrow_mut() = Some(Bounds::new(
                        point(px(new_left), prev_y),
                        size(px(new_width), prev_h),
                    ));
                }
            }
            self.toolbar_slide_last_step = None;
        }
        *self.panel_items_mut(panel) = next_keys.into_iter().map(|k| k.item).collect();
    }

    pub(super) fn apply_toolbar_panel_transfer(
        &mut self,
        source_panel: ChromePanel,
        source_index: usize,
        target_panel: ChromePanel,
        insert_idx: usize,
        controls_on_target_left: bool,
    ) -> usize {
        let panel_selector = |panel: ChromePanel| match panel {
            ChromePanel::TabBar => "tab-bar",
            ChromePanel::UrlBar => "url-bar",
        };
        let panel_gap_and_pl = |panel: ChromePanel| {
            let st = self.stylesheet.resolve(Some(panel_selector(panel)), &[]);
            let gap = st.gap.unwrap_or(6.0).max(0.0);
            let pl = st.padding.map(|p| p.left.max(0.0)).unwrap_or(8.0);
            (gap, pl)
        };
        let (source_gap, _) = panel_gap_and_pl(source_panel);
        let (target_gap, target_pl) = panel_gap_and_pl(target_panel);

        let old_source_keys = self.global_panel_keys(source_panel);
        let old_target_keys = self.global_panel_keys(target_panel);
        let Some(&dragged_key) = old_source_keys.get(source_index) else {
            return insert_idx;
        };

        let old_source_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_source_keys
            .iter()
            .copied()
            .filter_map(|k| {
                self.toolbar_item_bounds
                    .get(&k)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
            })
            .collect();
        let old_target_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_target_keys
            .iter()
            .copied()
            .filter_map(|k| {
                self.toolbar_item_bounds
                    .get(&k)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| (k, f32::from(b.origin.x), f32::from(b.size.width)))
            })
            .collect();
        let dragged_width = self
            .toolbar_item_bounds
            .get(&dragged_key)
            .and_then(|slot| *slot.borrow())
            .map(|b| f32::from(b.size.width))
            .unwrap_or(32.0);

        let mut next_source_keys = old_source_keys;
        let removed = next_source_keys.remove(source_index);
        let mut next_target_keys = old_target_keys;
        let clamped_idx = insert_idx.min(next_target_keys.len());
        next_target_keys.insert(clamped_idx, removed);

        let update_panel_bounds_and_slides =
            |this: &mut Self,
             order: &[ToolbarItemKey],
             old_bounds: &[(ToolbarItemKey, f32, f32)],
             lookup_bounds: &[(ToolbarItemKey, f32, f32)],
             gap_px: f32,
             skip_slide: Option<ToolbarItemKey>| {
                let predicted = predict_toolbar_slot_lefts_by_key(order, lookup_bounds, gap_px);
                for (key, new_left, new_width) in predicted {
                    if let Some(&(_, old_left, _)) =
                        old_bounds.iter().find(|(b_key, _, _)| *b_key == key)
                        && skip_slide != Some(key)
                    {
                        let delta = old_left - new_left;
                        if delta.abs() > 0.1 {
                            this.toolbar_slide_offsets
                                .entry(key)
                                .or_default()
                                .add_delta(delta);
                        }
                    }
                    if let Some(slot) = this.toolbar_item_bounds.get(&key) {
                        let prev_y = slot.borrow().map(|b| b.origin.y).unwrap_or_else(|| px(0.0));
                        let prev_h = slot
                            .borrow()
                            .map(|b| b.size.height)
                            .unwrap_or_else(|| px(0.0));
                        *slot.borrow_mut() = Some(Bounds::new(
                            point(px(new_left), prev_y),
                            size(px(new_width), prev_h),
                        ));
                    }
                }
            };

        update_panel_bounds_and_slides(
            self,
            &next_source_keys,
            &old_source_bounds,
            &old_source_bounds,
            source_gap,
            Some(dragged_key),
        );

        let fallback_start_x = if controls_on_target_left {
            WINDOW_CONTROLS_TOTAL_WIDTH_PX + target_pl
        } else {
            target_pl
        };
        let mut target_lookup_bounds = old_target_bounds.clone();
        if !target_lookup_bounds
            .iter()
            .any(|(k, _, _)| *k == dragged_key)
        {
            let seed_left = old_target_bounds
                .iter()
                .map(|(_, left, _)| *left)
                .fold(f32::INFINITY, f32::min);
            let seed_x = if seed_left.is_finite() {
                seed_left
            } else {
                fallback_start_x
            };
            target_lookup_bounds.push((dragged_key, seed_x, dragged_width));
        }
        update_panel_bounds_and_slides(
            self,
            &next_target_keys,
            &old_target_bounds,
            &target_lookup_bounds,
            target_gap,
            Some(dragged_key),
        );

        self.toolbar_slide_last_step = None;
        *self.panel_items_mut(source_panel) =
            next_source_keys.into_iter().map(|k| k.item).collect();
        *self.panel_items_mut(target_panel) =
            next_target_keys.into_iter().map(|k| k.item).collect();
        clamped_idx
    }

    pub(super) fn hide_drag_ghost(&mut self, cx: &mut Context<Self>) {
        self.drag_ghost_item = None;
        self.drag_ghost_last_screen_pos = None;
        let hwnd = self.drag_ghost_hwnd;
        if hwnd != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    hide_drag_ghost_hwnd(hwnd);
                })
                .detach();
        }
    }

    pub(super) fn close_drag_ghost(&mut self, cx: &mut Context<Self>) {
        self.drag_ghost_opening = false;
        self.drag_ghost_hwnd = 0;
        self.drag_ghost_item = None;
        self.drag_ghost_last_screen_pos = None;
        if let Some(existing) = self.drag_ghost_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn move_drag_ghost(
        &mut self,
        screen_x_px: i32,
        screen_y_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        let pos = (screen_x_px, screen_y_px, scale_factor);
        if self.drag_ghost_last_screen_pos == Some(pos) {
            return;
        }
        self.drag_ghost_last_screen_pos = Some(pos);
        let hwnd = self.drag_ghost_hwnd;
        let Some(item) = self.drag_ghost_item else {
            return;
        };
        if hwnd == 0 {
            return;
        }
        let (ghost_w, ghost_h) =
            toolbar_drag_ghost_size_for(item, MenuButtonIconConfig::from_settings(&self.settings));
        let bg_test = is_background_test_mode();
        cx.foreground_executor()
            .spawn(async move {
                move_drag_ghost_hwnd(
                    hwnd,
                    screen_x_px,
                    screen_y_px,
                    ghost_w,
                    ghost_h,
                    scale_factor,
                    bg_test,
                );
            })
            .detach();
    }

    pub(super) fn show_drag_ghost(
        &mut self,
        item: ToolbarItem,
        screen_x_px: i32,
        screen_y_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.drag_ghost_item = Some(item);
        self.drag_ghost_last_screen_pos = Some((screen_x_px, screen_y_px, scale_factor));
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let palette = self.ui_palette();
        let language = self.settings.language;
        let bg_test = is_background_test_mode();

        let menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
        let (ghost_w, ghost_h) = toolbar_drag_ghost_size_for(item, menu_icon);
        if let Some(existing) = self.drag_ghost_window {
            let _ = existing.update(cx, |view, win, cx| {
                view.set_state(palette, language, item, menu_icon, cx);
                win.refresh();
                cx.notify();
            });
            let hwnd = self.drag_ghost_hwnd;
            cx.foreground_executor()
                .spawn(async move {
                    configure_drag_ghost_hwnd(
                        hwnd,
                        owner_hwnd_raw,
                        screen_x_px,
                        screen_y_px,
                        ghost_w,
                        ghost_h,
                        scale_factor,
                        bg_test,
                    );
                })
                .detach();
            return;
        }
        if self.drag_ghost_opening {
            return;
        }
        self.drag_ghost_opening = true;
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let ghost_bounds = bounds(
            point(
                px((screen_x_px as f32) / s - ghost_w * 0.5),
                px((screen_y_px as f32) / s - ghost_h * 0.5),
            ),
            size(px(ghost_w), px(ghost_h)),
        );
        let weak_this = cx.entity().downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = open_task_cx.update(|app| {
                app.open_window(
                    popup_overlay_window_options(
                        ghost_bounds,
                        "vetra-toolbar-drag-ghost",
                        false,
                        None,
                    ),
                    move |_win, cx| {
                        cx.new(|_| ToolbarDragGhostView::new(palette, language, item, menu_icon))
                    },
                )
            });
            match opened.await {
                Ok(handle) => {
                    let (ghost_hwnd, sf) = open_task_cx.update(|app| {
                        handle
                            .update(app, |_, win, _| {
                                (raw_window_hwnd_usize(win), win.scale_factor())
                            })
                            .unwrap_or((0, scale_factor))
                    });
                    let show_target = weak_this
                        .update(&mut open_task_cx.clone(), |view, cx| {
                            view.drag_ghost_opening = false;
                            view.drag_ghost_hwnd = ghost_hwnd;
                            view.drag_ghost_window = Some(handle);
                            if let Some(active_item) = view.drag_ghost_item {
                                let (cx_px, cy_px, cur_sf) = view
                                    .drag_ghost_last_screen_pos
                                    .unwrap_or((screen_x_px, screen_y_px, sf));
                                let _ = handle.update(cx, |ghost, win, cx| {
                                    let active_menu_icon =
                                        MenuButtonIconConfig::from_settings(&view.settings);
                                    ghost.set_state(
                                        view.ui_palette(),
                                        view.settings.language,
                                        active_item,
                                        active_menu_icon,
                                        cx,
                                    );
                                    win.refresh();
                                });
                                Some((
                                    cx_px,
                                    cy_px,
                                    cur_sf,
                                    active_item,
                                    MenuButtonIconConfig::from_settings(&view.settings),
                                ))
                            } else {
                                None
                            }
                        })
                        .ok()
                        .flatten();
                    if let Some((cx_px, cy_px, cur_sf, active_item, active_menu_icon)) = show_target
                    {
                        let (gw, gh) = toolbar_drag_ghost_size_for(active_item, active_menu_icon);
                        configure_drag_ghost_hwnd(
                            ghost_hwnd,
                            owner_hwnd_raw,
                            cx_px,
                            cy_px,
                            gw,
                            gh,
                            cur_sf,
                            bg_test,
                        );
                        open_task_cx.update(|app| {
                            let _ = handle.update(app, |_, win, cx| {
                                win.refresh();
                                cx.notify();
                            });
                        });
                    } else {
                        hide_drag_ghost_hwnd(ghost_hwnd);
                    }
                }
                Err(err) => {
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                        view.drag_ghost_opening = false;
                        view.drag_ghost_hwnd = 0;
                    });
                    warn!(%err, "Failed to open toolbar drag ghost window");
                }
            }
        })
        .detach();
    }

    pub(super) fn close_customize_toolbar_bar(&mut self, cx: &mut Context<Self>) {
        self.customize_toolbar_bar_opening = false;
        self.customize_toolbar_bar_hwnd = 0;
        self.customize_toolbar_bar_last_anchor = None;
        self.customize_toolbar_last_parent_geom = None;
        self.customize_toolbar_scrim_last_rect = None;
        self.close_drag_ghost(cx);
        let scrim = std::mem::take(&mut self.customize_toolbar_scrim_hwnd);
        destroy_dimming_scrim_hwnd(scrim);
        if let Some(existing) = self.customize_toolbar_bar_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn sync_customize_toolbar_bar_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.customize_toolbar_active {
            if self.customize_toolbar_bar_window.is_some()
                || self.customize_toolbar_bar_opening
                || self.customize_toolbar_scrim_hwnd != 0
            {
                self.close_customize_toolbar_bar(cx);
            }
            return;
        }

        let parent_bounds = window.bounds();
        let parent_scale = window.scale_factor();
        let parent_hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                raw_window_hwnd_usize(window)
            }
        };
        let chrome_bottom = {
            let measured = *self.expanded_chrome_bottom_y.borrow();
            if measured > 1.0 {
                measured
            } else {
                self.measured_tab_bar_height.get() + self.measured_url_bar_height.get()
            }
        };
        let available_items =
            available_palette_items(&self.settings.tab_bar_items, &self.settings.url_bar_items);
        let menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
        let bar_width = CUSTOMIZE_TOOLBAR_PALETTE_WIDTH;
        let bar_height = compute_customize_palette_height(available_items.len(), menu_icon);
        let parent_vp = window.viewport_size();
        let vp_w = f32::from(parent_vp.width);
        let vp_h = f32::from(parent_vp.height);
        let is_fs = self.is_fullscreen() || window.is_fullscreen();
        let geom_key = CustomizeParentGeometryKey::new(
            parent_bounds,
            parent_vp,
            parent_scale,
            chrome_bottom,
            bar_height,
            is_fs,
        );
        if self.customize_toolbar_bar_window.is_some()
            && self.customize_toolbar_scrim_hwnd != 0
            && self.customize_toolbar_last_parent_geom == Some(geom_key)
        {
            return;
        }
        self.customize_toolbar_last_parent_geom = Some(geom_key);
        let bg_test = is_background_test_mode();

        let (client_x_px, client_y_px) =
            client_point_to_screen_px(parent_hwnd_raw, 0.0, 0.0, parent_scale).unwrap_or_else(
                || {
                    (
                        (f32::from(parent_bounds.origin.x) * parent_scale).round() as i32,
                        (f32::from(parent_bounds.origin.y) * parent_scale).round() as i32,
                    )
                },
            );
        let (_, scrim_y_px) =
            client_point_to_screen_px(parent_hwnd_raw, 0.0, chrome_bottom, parent_scale)
                .unwrap_or_else(|| {
                    (
                        client_x_px,
                        (f32::from(parent_bounds.origin.y + px(chrome_bottom)) * parent_scale)
                            .round() as i32,
                    )
                });
        let fallback_full_rect = fullscreen_anim::PhysicalRect {
            left: client_x_px,
            top: client_y_px,
            width: (vp_w * parent_scale).round().max(1.0) as i32,
            height: (vp_h * parent_scale).round().max(1.0) as i32,
        };
        let full_scrim_geom = query_modal_scrim_geometry(
            parent_hwnd_raw,
            fallback_full_rect,
            parent_scale,
            self.startup_system_window_frame,
            is_fs,
        );
        let scrim_geom = compute_customize_scrim_geometry(full_scrim_geom, scrim_y_px);
        let scrim_created = self.customize_toolbar_scrim_hwnd == 0;
        let scrim_hwnd = ensure_dimming_scrim_hwnd(
            self.customize_toolbar_scrim_hwnd,
            parent_hwnd_raw,
            DimmingScrimInput::PassThrough,
        );
        self.customize_toolbar_scrim_hwnd = scrim_hwnd;
        let scrim_moved =
            scrim_created || self.customize_toolbar_scrim_last_rect != Some(scrim_geom);
        if scrim_moved {
            self.customize_toolbar_scrim_last_rect = Some(scrim_geom);
            present_dimming_scrim_hwnd(scrim_hwnd, scrim_geom, CUSTOMIZE_SCRIM_ALPHA, bg_test);
        }

        let local_x = ((vp_w - bar_width) * 0.5).max(8.0);
        let avail_h = (vp_h - chrome_bottom).max(bar_height);
        let local_y = (chrome_bottom + (avail_h - bar_height) * 0.5).max(chrome_bottom + 8.0);
        let (target_x_px, target_y_px) =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale)
                .unwrap_or_else(|| {
                    (
                        (f32::from(parent_bounds.origin.x + px(local_x)) * parent_scale).round()
                            as i32,
                        (f32::from(parent_bounds.origin.y + px(local_y)) * parent_scale).round()
                            as i32,
                    )
                });
        let anchor = (
            target_x_px,
            target_y_px,
            bar_width.round() as i32,
            bar_height.round() as i32,
            parent_scale,
        );

        if let Some(existing) = self.customize_toolbar_bar_window {
            if scrim_moved || self.customize_toolbar_bar_last_anchor != Some(anchor) {
                self.customize_toolbar_bar_last_anchor = Some(anchor);
                let handle = existing;
                cx.spawn(async move |_this, cx| {
                    let (popup_hwnd, sf) = handle
                        .update(cx, |_, win, _| {
                            (raw_window_hwnd_usize(win), win.scale_factor())
                        })
                        .unwrap_or((0, parent_scale));
                    configure_owned_floating_panel_hwnd(
                        popup_hwnd,
                        parent_hwnd_raw,
                        target_x_px,
                        target_y_px,
                        bar_width,
                        bar_height,
                        sf,
                        bg_test,
                    );
                })
                .detach();
            }
            return;
        }

        if self.customize_toolbar_bar_opening {
            return;
        }
        self.focus_handle.focus(window, cx);
        self.customize_toolbar_bar_opening = true;
        self.customize_toolbar_bar_last_anchor = Some(anchor);

        let popup_x = parent_bounds.origin.x + px(local_x);
        let popup_y = parent_bounds.origin.y + px(local_y);
        let popup_bounds = bounds(point(popup_x, popup_y), size(px(bar_width), px(bar_height)));
        let palette = self.ui_palette();
        let language = self.settings.language;
        let is_default_order = is_toolbar_layout_default(&self.settings);

        let weak_drag = cx.entity().downgrade();
        let on_start_drag = Rc::new(move |item: ToolbarItem, app: &mut App| {
            let weak = weak_drag.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.begin_palette_item_drag(item, cx);
                });
            })
            .detach();
        });
        let weak_menu_icon = cx.entity().downgrade();
        let on_set_menu_icon = Rc::new(move |icon: vetra_core::MenuButtonIcon, app: &mut App| {
            let weak = weak_menu_icon.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.set_menu_button_icon(icon, cx);
                });
            })
            .detach();
        });
        let weak_menu_color = cx.entity().downgrade();
        let on_set_menu_logo_color = Rc::new(move |color: bool, app: &mut App| {
            let weak = weak_menu_color.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.set_menu_button_logo_color(color, cx);
                });
            })
            .detach();
        });
        let weak_menu_chevron = cx.entity().downgrade();
        let on_set_menu_logo_chevron = Rc::new(move |chevron: bool, app: &mut App| {
            let weak = weak_menu_chevron.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.set_menu_button_logo_chevron(chevron, cx);
                });
            })
            .detach();
        });
        let weak_reset = cx.entity().downgrade();
        let on_reset = Rc::new(move |app: &mut App| {
            let weak = weak_reset.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.reset_toolbar_items(cx);
                });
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

        let weak_this = cx.entity().downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = open_task_cx.update(|app| {
                app.open_window(
                    popup_overlay_window_options(
                        popup_bounds,
                        "vetra-customize-toolbar-bar",
                        false,
                        None,
                    ),
                    move |win, cx| {
                        cx.new(|cx| {
                            CustomizeToolbarBarView::new(
                                palette,
                                language,
                                is_default_order,
                                available_items,
                                menu_icon,
                                on_start_drag,
                                on_set_menu_icon,
                                on_set_menu_logo_color,
                                on_set_menu_logo_chevron,
                                on_reset,
                                on_done,
                                win,
                                cx,
                            )
                        })
                    },
                )
            });
            match opened.await {
                Ok(handle) => {
                    let (popup_hwnd, sf) = open_task_cx.update(|app| {
                        handle
                            .update(app, |_, win, _| {
                                (raw_window_hwnd_usize(win), win.scale_factor())
                            })
                            .unwrap_or((0, parent_scale))
                    });
                    configure_owned_floating_panel_hwnd(
                        popup_hwnd,
                        parent_hwnd_raw,
                        target_x_px,
                        target_y_px,
                        bar_width,
                        bar_height,
                        sf,
                        bg_test,
                    );
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, cx| {
                        view.customize_toolbar_bar_opening = false;
                        if view.customize_toolbar_active {
                            view.customize_toolbar_bar_hwnd = popup_hwnd;
                            view.customize_toolbar_bar_window = Some(handle);
                            let _ = handle.update(cx, |_, win, cx| {
                                win.refresh();
                                cx.notify();
                            });
                        } else {
                            let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                        }
                    });
                }
                Err(err) => {
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                        view.customize_toolbar_bar_opening = false;
                        view.customize_toolbar_bar_hwnd = 0;
                        view.customize_toolbar_bar_last_anchor = None;
                        view.customize_toolbar_last_parent_geom = None;
                    });
                    warn!(%err, "Failed to open customize toolbar palette");
                }
            }
        })
        .detach();
    }

    pub(super) fn reset_toolbar_items(&mut self, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.tab_bar_items = ToolbarItem::default_tab_bar_order();
        next.url_bar_items = ToolbarItem::default_order();
        next.tab_bar_above_url_bar = true;
        next.window_controls_side = WindowControlsSide::Right;
        next.menu_button_icon = vetra_core::MenuButtonIcon::default();
        next.menu_button_logo_color = false;
        next.menu_button_logo_chevron = true;
        self.apply_loaded_settings(next, cx);
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    pub(super) fn open_toolbar_context_menu(
        &mut self,
        cursor_local: Point<Pixels>,
        target_item: Option<(ChromePanel, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_popup_window {
            return;
        }
        self.close_all_popup_menus(cx);

        let customizing = self.customize_toolbar_active;
        let clicked_item =
            target_item.and_then(|(panel, index)| self.panel_items(panel).get(index).copied());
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
        let remove_target = if customizing { target_item } else { None };
        let hide_when_empty_dir = remove_target.and_then(|(panel, index)| {
            let item = self.panel_items(panel).get(index).copied()?;
            match item {
                ToolbarItem::Back => Some((
                    NavHistoryDirection::Back,
                    self.settings.hide_back_when_empty,
                )),
                ToolbarItem::Forward => Some((
                    NavHistoryDirection::Forward,
                    self.settings.hide_forward_when_empty,
                )),
                _ => None,
            }
        });
        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let popup_w = measure_toolbar_context_menu_width(
            self.settings.language,
            self.customize_toolbar_active,
            is_reload_button,
            reload_no_cache_hint.as_deref(),
            remove_target.is_some(),
            hide_when_empty_dir.is_some(),
            window,
        );
        let popup_h = toolbar_context_menu_height(
            is_reload_button,
            remove_target.is_some(),
            hide_when_empty_dir.is_some(),
        );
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
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale);
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        let weak_toggle = cx.entity().downgrade();
        let on_toggle = Rc::new(move |app: &mut App| {
            let weak = weak_toggle.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.toolbar_context_menu_window = None;
                    this.set_customize_toolbar_active(!this.customize_toolbar_active, cx);
                });
            })
            .detach();
        });

        let on_remove_item = remove_target.map(|(panel, index)| {
            let weak_remove = cx.entity().downgrade();
            Rc::new(move |app: &mut App| {
                let weak = weak_remove.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.popup_dismiss_watcher_gen =
                            this.popup_dismiss_watcher_gen.wrapping_add(1);
                        this.toolbar_context_menu_window = None;
                        this.remove_toolbar_item_at(panel, index, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>
        });

        let hide_when_empty = hide_when_empty_dir.map(|(dir, checked)| {
            let weak_hide = cx.entity().downgrade();
            let cb = Rc::new(move |app: &mut App| {
                let weak = weak_hide.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.popup_dismiss_watcher_gen =
                            this.popup_dismiss_watcher_gen.wrapping_add(1);
                        this.toolbar_context_menu_window = None;
                        this.toggle_hide_nav_when_empty(dir, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>;
            (checked, cb)
        });

        let reload_ignore_cache = is_reload_button.then(|| {
            let weak_reload = cx.entity().downgrade();
            let on_trigger = Rc::new(move |app: &mut App| {
                let weak = weak_reload.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.popup_dismiss_watcher_gen =
                            this.popup_dismiss_watcher_gen.wrapping_add(1);
                        this.toolbar_context_menu_window = None;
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

        self.toolbar_context_menu_opening = true;
        cx.notify();
        let palette = self.ui_palette();
        let language = self.settings.language;
        let bg_test = is_background_test_mode();

        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-toolbar-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    ToolbarContextMenuView::new(
                        palette,
                        language,
                        customizing,
                        reload_ignore_cache,
                        on_toggle,
                        on_remove_item,
                        hide_when_empty,
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let w_px = (popup_w * sf).round().max(1.0) as i32;
                let h_px = (popup_h * sf).round().max(1.0) as i32;
                let (target_x_px, target_y_px) = if let Some((ax_px, ay_px)) = anchor_screen_px {
                    align_popup_hwnd_origin_for_anchor(
                        ax_px,
                        ay_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    )
                } else {
                    (
                        (f32::from(popup_x) * sf).round() as i32,
                        (f32::from(popup_y) * sf).round() as i32,
                    )
                };
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                let _ = this.update(cx, |view, cx| {
                    view.toolbar_context_menu_opening = false;
                    view.toolbar_context_menu_window = Some(handle);
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.toolbar_context_menu_opening = false;
                    cx.notify();
                });
                warn!(%err, "Failed to open toolbar context menu");
            }
        })
        .detach();
    }
}
