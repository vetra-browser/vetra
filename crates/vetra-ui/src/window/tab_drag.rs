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

impl VetraWindow {
    fn resolve_single_tab_target_width(&self) -> f32 {
        let base_tab_style = self.stylesheet.resolve(None, &["tab"]);
        let explicit_css_tab_w = match base_tab_style.width {
            Some(vetra_core::style::Length::Px(v)) if v > 0.0 => Some(v),
            _ => None,
        };
        let theme_min_u16 = match base_tab_style.min_width {
            Some(vetra_core::style::Length::Px(v)) if v >= 24.0 => v.round() as u16,
            _ => 92,
        };
        let css_max_tab_w = base_tab_style.max_width.and_then(|l| match l {
            vetra_core::style::Length::Px(v) if v > 0.0 => Some(v),
            _ => None,
        });
        let min_tab_width_px = explicit_css_tab_w.unwrap_or(
            self.settings
                .tab_min_width
                .resolve_px(theme_min_u16, self.settings.tab_max_width_px) as f32,
        );
        let mut max_tab_width_px = explicit_css_tab_w
            .unwrap_or(self.settings.tab_max_width_px as f32)
            .max(min_tab_width_px);
        if let Some(css_max) = css_max_tab_w
            && explicit_css_tab_w.is_none()
        {
            max_tab_width_px = max_tab_width_px.min(css_max.max(min_tab_width_px));
        }
        max_tab_width_px
    }

    fn tab_strip_vertical_band(&self) -> Option<(f32, f32)> {
        if let Some(bar) = self.tab_strip_bar_bounds.get() {
            let top = f32::from(bar.origin.y);
            let h = f32::from(bar.size.height);
            if h > 1.0 {
                return Some((top, top + h));
            }
        }
        if let Some(vp) = *self.tab_strip_viewport_bounds.borrow() {
            let top = f32::from(vp.origin.y);
            let h = f32::from(vp.size.height);
            if h > 1.0 {
                return Some((top, top + h));
            }
        }
        let h = self.measured_tab_bar_height.get();
        (h > 1.0).then_some((0.0, h))
    }

    fn tab_strip_dock_rect_logical(
        &self,
        window_width_fallback: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        if let Some(bar) = self.tab_strip_bar_bounds.get() {
            let left = f32::from(bar.origin.x);
            let top = f32::from(bar.origin.y);
            let w = f32::from(bar.size.width);
            let h = f32::from(bar.size.height);
            if w > 8.0 && h > 1.0 {
                return Some((left, top, left + w, top + h));
            }
        }
        if self.settings.auto_hide_tabs {
            let h = self.measured_tab_bar_height.get().max(36.0);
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
        if self.customize_toolbar_active || self.is_popup_window || self.is_fullscreen() {
            return;
        }
        if !self.state.tabs.iter().any(|t| t.id == tab_id) {
            return;
        }
        let residual_slide_x = self
            .tab_slide_offsets
            .get(&tab_id)
            .map(|s| s.x)
            .unwrap_or(0.0);
        let (item_visual_left, item_visual_top) = self
            .tab_bounds
            .borrow()
            .get(&tab_id)
            .map(|b| {
                (
                    f32::from(b.origin.x) + residual_slide_x,
                    f32::from(b.origin.y),
                )
            })
            .unwrap_or((pointer_x, pointer_y));
        let origin_tab_index = self
            .state
            .tabs
            .iter()
            .position(|t| t.id == tab_id)
            .unwrap_or(0);
        let generation = self.tab_drag_generation.wrapping_add(1);
        self.tab_drag_generation = generation;
        self.tab_drag = Some(TabDragState {
            tab_id,
            start_x: pointer_x,
            start_y: pointer_y,
            grab_offset_x: (pointer_x - item_visual_left).max(0.0),
            grab_offset_y: (pointer_y - item_visual_top).max(0.0),
            current_x: pointer_x,
            turn_anchor_left: item_visual_left,
            move_dir: 0,
            dragging: false,
            dirty: false,
            origin_host_id: Some(self.host_id.0),
            origin_tab_index,
        });
        self.spawn_tab_drag_poller(generation, cx);
    }

    fn spawn_tab_drag_poller(&self, generation: u64, cx: &mut Context<Self>) {
        let weak_this = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(TAB_DRAG_POLL_INTERVAL).await;
                let esc = escape_key_down();
                let lmb = left_mouse_button_down();
                let cursor = capture_cursor_screen_pos();
                let still_active = weak_this
                    .update(cx, |this, cx| {
                        if this.tab_drag_generation != generation
                            || this.tab_drag.is_none()
                            || this.customize_toolbar_active
                        {
                            return false;
                        }
                        if esc && this.tab_drag.is_some_and(|d| d.dragging) {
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
                        this.tab_drag_generation == generation && this.tab_drag.is_some()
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
        let Some((cur_x, cur_y)) = screen_point_to_client_logical(parent_hwnd_raw, sx, sy, scale)
        else {
            return;
        };
        let pointer_moved = (cur_x - drag.current_x).abs() > 0.25;
        drag.current_x = cur_x;

        let mut became_dragging = false;
        if !drag.dragging {
            if !exceeds_tab_drag_threshold(drag.start_x, drag.start_y, cur_x, cur_y) {
                self.tab_drag = Some(drag);
                return;
            }
            drag.dragging = true;
            became_dragging = true;
            self.tab_slide_offsets.remove(&drag.tab_id);
            self.dismiss_all_popup_menus(cx);
            debug!(tab_id = drag.tab_id.0, cur_x, cur_y, "begin_tab_drag");
            if self.state.tabs.len() <= 1 {
                self.start_single_tab_window_drag(drag, sx, sy, cx);
                return;
            }
        }

        // Check vertical tear-off threshold out of a multi-tab strip.
        if self.state.tabs.len() > 1
            && let Some((strip_top, strip_bottom)) = self.tab_strip_vertical_band()
            && should_detach_tab_from_strip(cur_y, strip_top, strip_bottom)
        {
            self.detach_dragged_tab_into_new_window(drag, sx, sy, cx);
            return;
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
            debug!(
                tab_id = drag.tab_id.0,
                prev_idx, final_idx, cur_x, "tab_drag reorder"
            );
            drag.dirty = true;
            layout_changed = true;
        }

        self.tab_drag = Some(drag);
        if became_dragging || pointer_moved || layout_changed {
            self.bump_animation_pacing();
            cx.notify();
        }
    }

    pub(super) fn finish_tab_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
        let Some(drag) = self.tab_drag.take() else {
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
        if !self.address.focused {
            self.focus_active_js_dialog_if_open(cx);
        }
        self.bump_animation_pacing();
        cx.notify();
    }

    fn cancel_tab_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
        let Some(drag) = self.tab_drag.take() else {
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

    fn start_single_tab_window_drag(
        &mut self,
        drag: TabDragState,
        sx: i32,
        sy: i32,
        cx: &mut Context<Self>,
    ) {
        self.tab_drag = None;
        self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);

        let hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let origin_window_pos_px = get_window_outer_rect_px(hwnd_raw).map(|(l, t, _, _)| (l, t));
        let source_tab_w = self
            .tab_bounds
            .borrow()
            .get(&drag.tab_id)
            .map(|b| f32::from(b.size.width))
            .unwrap_or_else(|| self.resolve_single_tab_target_width());
        let max_tab_w = self.resolve_single_tab_target_width();
        let (strip_x, strip_y) = self
            .tab_strip_bar_bounds
            .get()
            .map(|b| (f32::from(b.origin.x), f32::from(b.origin.y)))
            .unwrap_or((8.0, 4.0));
        let restore_w = self
            .tracked_window_placement
            .as_ref()
            .map(|p| p.width)
            .unwrap_or(DEFAULT_WINDOW_WIDTH);
        let restore_h = self
            .tracked_window_placement
            .as_ref()
            .map(|p| p.height)
            .unwrap_or(DEFAULT_WINDOW_HEIGHT);
        let is_maximized = self
            .tracked_window_placement
            .as_ref()
            .is_some_and(|p| p.maximized);

        let (anchor_offset_x_px, anchor_offset_y_px, grab_x, grab_y) = if is_maximized {
            let target_grab_x =
                compute_detached_tab_grab_x(drag.grab_offset_x, source_tab_w, max_tab_w);
            let target_grab_y = drag.grab_offset_y.clamp(4.0, 28.0);
            let (client_dx, client_dy) = get_window_client_origin_offset_px(hwnd_raw);
            let ax = client_dx + ((strip_x + target_grab_x) * scale).round() as i32;
            let ay = client_dy + ((strip_y + target_grab_y) * scale).round() as i32;
            let w_px = (restore_w * scale).round() as i32;
            let h_px = (restore_h * scale).round() as i32;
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
                drag.grab_offset_x,
                drag.grab_offset_y,
            )
        } else {
            (
                ((strip_x + drag.grab_offset_x) * scale).round() as i32,
                ((strip_y + drag.grab_offset_y) * scale).round() as i32,
                drag.grab_offset_x,
                drag.grab_offset_y,
            )
        };

        let detached = DetachedTabDragState {
            tab_id: drag.tab_id,
            anchor_offset_x_px,
            anchor_offset_y_px,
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
        self.tab_drag = None;
        self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);

        let source_hwnd = self.window_hwnd.load(Ordering::Relaxed);
        let scale = sanitize_scale_factor(f32::from_bits(
            self.window_scale_bits.load(Ordering::Relaxed),
        ));
        let source_tab_w = self
            .tab_bounds
            .borrow()
            .get(&drag.tab_id)
            .map(|b| f32::from(b.size.width))
            .unwrap_or_else(|| self.resolve_single_tab_target_width());
        let max_tab_w = self.resolve_single_tab_target_width();
        let (strip_x, strip_y) = self
            .tab_strip_bar_bounds
            .get()
            .map(|b| (f32::from(b.origin.x), f32::from(b.origin.y)))
            .unwrap_or((8.0, 4.0));
        let target_grab_x =
            compute_detached_tab_grab_x(drag.grab_offset_x, source_tab_w, max_tab_w);
        let target_grab_y = drag.grab_offset_y.clamp(4.0, 28.0);
        let (client_dx, client_dy) = get_window_client_origin_offset_px(source_hwnd);
        let anchor_x_px = client_dx + ((strip_x + target_grab_x) * scale).round() as i32;
        let anchor_y_px = client_dy + ((strip_y + target_grab_y) * scale).round() as i32;

        let win_w = self
            .tracked_window_placement
            .as_ref()
            .map(|p| p.width)
            .unwrap_or(DEFAULT_WINDOW_WIDTH);
        let win_h = self
            .tracked_window_placement
            .as_ref()
            .map(|p| p.height)
            .unwrap_or(DEFAULT_WINDOW_HEIGHT);
        let init_x = ((sx - anchor_x_px) as f32) / scale;
        let init_y = ((sy - anchor_y_px) as f32) / scale;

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
            sx, sy, anchor_x_px, anchor_y_px, "Detaching dragged tab into new window"
        );

        let open_task = open_browser_window(
            hub.clone(),
            None,
            Some((tab, live_in_engine)),
            Vec::new(),
            resolved_initial_window,
            background_test,
            persist_window_test,
            !background_test,
            !background_test,
            false,
            false,
            false,
            is_anonymous,
            false,
            cx,
        );

        cx.spawn(async move |_, cx| {
            let Some(new_hwnd) = open_task.await else {
                return;
            };
            let (new_client_dx, new_client_dy) = get_window_client_origin_offset_px(new_hwnd);
            let final_anchor_x = new_client_dx + ((strip_x + target_grab_x) * scale).round() as i32;
            let final_anchor_y = new_client_dy + ((strip_y + target_grab_y) * scale).round() as i32;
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
                    view.tab_favicons.entry(tab_id).or_insert(img);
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

    pub(super) fn begin_detached_window_drag(
        &mut self,
        drag: DetachedTabDragState,
        cx: &mut Context<Self>,
    ) {
        self.detached_tab_drag = Some(drag);
        let generation = self.detached_tab_drag_generation.wrapping_add(1);
        self.detached_tab_drag_generation = generation;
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
                        if this.detached_tab_drag_generation == generation {
                            this.cancel_detached_window_drag(cx);
                        }
                    });
                    break;
                }
                if !left_mouse_button_down() {
                    let _ = weak_this.update(cx, |this, cx| {
                        if this.detached_tab_drag_generation == generation {
                            this.finish_detached_window_drag(cx);
                        }
                    });
                    break;
                }
                let Some((sx, sy)) = capture_cursor_screen_pos() else {
                    continue;
                };
                let collect_candidates =
                    || -> Vec<(EngineHostId, WindowHandle<VetraWindow>, usize)> {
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
                    };

                if last_cursor == Some((sx, sy)) {
                    if hover_raise.is_pending()
                        && let Some(raise_hwnd) =
                            hover_raise.update(hover_raise.target_hwnd(), Instant::now())
                    {
                        let candidates = collect_candidates();
                        let candidate_hwnds: Vec<usize> =
                            candidates.iter().map(|(_, _, h)| *h).collect();
                        if find_visible_dock_target_hwnd(sx, sy, my_hwnd, &candidate_hwnds)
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

                // Hit-test compatible visible Vetra windows in exact OS Z-order.
                let candidates = collect_candidates();
                let candidate_hwnds: Vec<usize> = candidates.iter().map(|(_, _, h)| *h).collect();
                let now = Instant::now();
                if let Some(hit_hwnd) =
                    find_visible_dock_target_hwnd(sx, sy, my_hwnd, &candidate_hwnds)
                    && let Some(&(target_host, target_handle, _)) =
                        candidates.iter().find(|(_, _, h)| *h == hit_hwnd)
                {
                    let (can_interact, should_dock) = target_handle
                        .read_with(cx, |target, _cx| {
                            if target.is_fullscreen() || target.customize_toolbar_active {
                                return (false, false);
                            }
                            let t_scale = sanitize_scale_factor(f32::from_bits(
                                target.window_scale_bits.load(Ordering::Relaxed),
                            ));
                            let Some((tx, ty)) =
                                screen_point_to_client_logical(hit_hwnd, sx, sy, t_scale)
                            else {
                                return (true, false);
                            };
                            let fallback_w = get_window_outer_rect_px(hit_hwnd)
                                .map(|(_, _, w, _)| w as f32 / t_scale)
                                .unwrap_or(1000.0);
                            let Some((bl, bt, br, bb)) =
                                target.tab_strip_dock_rect_logical(fallback_w)
                            else {
                                return (true, false);
                            };
                            (
                                true,
                                is_point_in_tab_strip_dock_zone(tx, ty, bl, bt, br, bb),
                            )
                        })
                        .unwrap_or((false, false));
                    if should_dock {
                        let _ = weak_this.update(cx, |this, cx| {
                            if this.detached_tab_drag_generation == generation {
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
                        break;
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
            }
        })
        .detach();
    }

    fn finish_detached_window_drag(&mut self, cx: &mut Context<Self>) {
        self.detached_tab_drag_generation = self.detached_tab_drag_generation.wrapping_add(1);
        if self.detached_tab_drag.take().is_none() {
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
        self.detached_tab_drag_generation = self.detached_tab_drag_generation.wrapping_add(1);
        let Some(drag) = self.detached_tab_drag.take() else {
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
        self.detached_tab_drag_generation = self.detached_tab_drag_generation.wrapping_add(1);
        let Some(drag) = self.detached_tab_drag.take() else {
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

    #[allow(clippy::too_many_arguments)]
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
            self.confirmed_single_window_close = true;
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
                let now = Instant::now();
                if target.settings.auto_hide_tabs {
                    target
                        .tab_bar_slide
                        .set_target(true, now, !target.settings.animations);
                }
                let old_strip = target
                    .settings
                    .animations
                    .then(|| target.compute_settled_tab_strip_slots())
                    .flatten();

                let t_scale = sanitize_scale_factor(f32::from_bits(
                    target.window_scale_bits.load(Ordering::Relaxed),
                ));
                let cursor_logical = resume_drag.and_then(|(_, fallback_sx, fallback_sy)| {
                    let (sx, sy) = live_cursor.unwrap_or((fallback_sx, fallback_sy));
                    screen_point_to_client_logical(target_hwnd, sx, sy, t_scale)
                });

                let insert_idx = if let Some(idx) = explicit_index {
                    idx.min(target.state.tabs.len())
                } else if let Some((tx, _)) = cursor_logical {
                    let existing_bounds: Vec<(TabId, f32, f32)> = {
                        let map = target.tab_bounds.borrow();
                        target
                            .state
                            .tabs
                            .iter()
                            .filter_map(|t| {
                                map.get(&t.id)
                                    .map(|b| (t.id, f32::from(b.origin.x), f32::from(b.size.width)))
                            })
                            .collect()
                    };
                    compute_tab_dock_insert_index(tx, &existing_bounds)
                } else {
                    target.state.tabs.len()
                };

                if let Some(img) = favicon_img {
                    target.tab_favicons.insert(tab_id, img);
                }
                let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
                target.tab_favicon_opacity.borrow_mut().insert(
                    tab_id,
                    TabFaviconOpacityState::new_settled(is_unloaded, now),
                );
                target.state.tabs.insert(insert_idx, tab);
                target.state.activate_tab(tab_id);
                target.pending_reveal_tab.set(Some(tab_id));
                target.sync_active_tab_with_engine();

                if target.settings.animations
                    && target.tab_bar_slide.should_render_panel()
                    && let Some(ref old) = old_strip
                {
                    target.apply_tab_strip_sync(old, Some(tab_id));
                }

                // Seed predicted bounds for the newly docked tab so frame 0 has zero jump.
                let new_slot = target
                    .compute_settled_tab_strip_slots()
                    .and_then(|s| s.slots.into_iter().find(|(id, _, _)| *id == tab_id));

                if let Some((detached_drag, _, _)) = resume_drag
                    && lmb_still_down
                    && let Some((tx, ty)) = cursor_logical
                {
                    let (slot_left, slot_w) = new_slot
                        .map(|(_, x, w)| (x, w))
                        .unwrap_or((tx - detached_drag.grab_offset_x, detached_drag.tab_width_px));
                    let strip_top = target
                        .tab_strip_bar_bounds
                        .get()
                        .map(|b| f32::from(b.origin.y))
                        .unwrap_or(0.0);
                    let strip_h = target
                        .tab_strip_bar_bounds
                        .get()
                        .map(|b| f32::from(b.size.height))
                        .unwrap_or(32.0);
                    target.tab_bounds.borrow_mut().insert(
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
                    let generation = target.tab_drag_generation.wrapping_add(1);
                    target.tab_drag_generation = generation;
                    target.tab_drag = Some(TabDragState {
                        tab_id,
                        start_x: tx,
                        start_y: ty,
                        grab_offset_x: grab_x,
                        grab_offset_y: detached_drag.grab_offset_y,
                        current_x: tx,
                        turn_anchor_left: tx - grab_x,
                        move_dir: 0,
                        dragging: true,
                        dirty: true,
                        origin_host_id: detached_drag.origin_host_id,
                        origin_tab_index: detached_drag.origin_tab_index,
                    });
                    target.spawn_tab_drag_poller(generation, cx);
                } else {
                    if target.settings.animations && target.tab_bar_slide.should_render_panel() {
                        target.tab_item_fade_in.insert(tab_id, now);
                    }
                    target.stage_unsaved_session_snapshot(now);
                }
                target.bump_animation_pacing();
                cx.notify();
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
}
