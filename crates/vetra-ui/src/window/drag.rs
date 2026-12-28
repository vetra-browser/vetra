use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CustomizeToolbarSnapshot {
    pub(super) tab_bar_items: Vec<ToolbarItem>,
    pub(super) url_bar_items: Vec<ToolbarItem>,
    pub(super) tab_bar_above_url_bar: bool,
    pub(super) window_controls_side: WindowControlsSide,
    pub(super) menu_button_icon: vetra_core::MenuButtonIcon,
    pub(super) menu_button_logo_color: bool,
    pub(super) menu_button_logo_chevron: bool,
    pub(super) hide_back_when_empty: bool,
    pub(super) hide_forward_when_empty: bool,
    pub(super) hide_downloads_when_empty: bool,
    pub(super) auto_hide_tabs: bool,
    pub(super) tab_min_width: vetra_core::TabMinWidth,
    pub(super) tab_max_width_px: u16,
    pub(super) tab_audio_icon_position: vetra_core::TabAudioIconPosition,
}

impl CustomizeToolbarSnapshot {
    pub(super) fn from_settings(settings: &AppSettings) -> Self {
        Self {
            tab_bar_items: settings.tab_bar_items.clone(),
            url_bar_items: settings.url_bar_items.clone(),
            tab_bar_above_url_bar: settings.tab_bar_above_url_bar,
            window_controls_side: settings.window_controls_side,
            menu_button_icon: settings.menu_button_icon,
            menu_button_logo_color: settings.menu_button_logo_color,
            menu_button_logo_chevron: settings.menu_button_logo_chevron,
            hide_back_when_empty: settings.hide_back_when_empty,
            hide_forward_when_empty: settings.hide_forward_when_empty,
            hide_downloads_when_empty: settings.hide_downloads_when_empty,
            auto_hide_tabs: settings.auto_hide_tabs,
            tab_min_width: settings.tab_min_width,
            tab_max_width_px: settings.tab_max_width_px,
            tab_audio_icon_position: settings.tab_audio_icon_position,
        }
    }

    pub(super) fn apply_to(&self, settings: &mut AppSettings) -> bool {
        let changed = settings.tab_bar_items != self.tab_bar_items
            || settings.url_bar_items != self.url_bar_items
            || settings.tab_bar_above_url_bar != self.tab_bar_above_url_bar
            || settings.window_controls_side != self.window_controls_side
            || settings.menu_button_icon != self.menu_button_icon
            || settings.menu_button_logo_color != self.menu_button_logo_color
            || settings.menu_button_logo_chevron != self.menu_button_logo_chevron
            || settings.hide_back_when_empty != self.hide_back_when_empty
            || settings.hide_forward_when_empty != self.hide_forward_when_empty
            || settings.hide_downloads_when_empty != self.hide_downloads_when_empty
            || settings.auto_hide_tabs != self.auto_hide_tabs
            || settings.tab_min_width != self.tab_min_width
            || settings.tab_max_width_px != self.tab_max_width_px
            || settings.tab_audio_icon_position != self.tab_audio_icon_position;
        if !changed {
            return false;
        }
        settings.tab_bar_items.clone_from(&self.tab_bar_items);
        settings.url_bar_items.clone_from(&self.url_bar_items);
        settings.tab_bar_above_url_bar = self.tab_bar_above_url_bar;
        settings.window_controls_side = self.window_controls_side;
        settings.menu_button_icon = self.menu_button_icon;
        settings.menu_button_logo_color = self.menu_button_logo_color;
        settings.menu_button_logo_chevron = self.menu_button_logo_chevron;
        settings.hide_back_when_empty = self.hide_back_when_empty;
        settings.hide_forward_when_empty = self.hide_forward_when_empty;
        settings.hide_downloads_when_empty = self.hide_downloads_when_empty;
        settings.auto_hide_tabs = self.auto_hide_tabs;
        settings.tab_min_width = self.tab_min_width;
        settings.tab_max_width_px = self.tab_max_width_px;
        settings.tab_audio_icon_position = self.tab_audio_icon_position;
        true
    }
}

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
        self.detached_tab_drag = None;
        self.detached_tab_drag_generation = self.detached_tab_drag_generation.wrapping_add(1);
        self.tab_slide_offsets.clear();
        self.tab_slide_last_step = None;
        self.palette_drag = None;
        self.palette_drag_generation = self.palette_drag_generation.wrapping_add(1);
        self.window_controls_drag = None;
        self.chrome_bar_drag = None;
        self.hide_drag_ghost(cx);
        if active {
            self.customize_toolbar_started_at = Some(Instant::now());
            self.customize_toolbar_snapshot =
                Some(CustomizeToolbarSnapshot::from_settings(&self.settings));
            self.bump_animation_pacing();
            if self.settings.auto_hide_tabs {
                self.state.set_panel_visible("tab-bar", true);
            }
            self.address.blur();
            self.close_address_suggestions(true, cx);
            self.nav_press_state = None;
            *self.nav_hold_task.borrow_mut() = None;
            let _ = self.engine.focus_host();
        } else {
            self.customize_toolbar_started_at = None;
            self.customize_toolbar_snapshot = None;
            self.widget_popover.pending_open_target = None;
            self.close_widget_popover(false, cx);
            self.close_customize_toolbar_bar(cx);
            if self.settings.auto_hide_tabs {
                self.state
                    .set_panel_visible("tab-bar", self.pointer_near_top);
            }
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

    pub(super) fn enter_customize_toolbar_for_item(
        &mut self,
        item: ToolbarItem,
        cx: &mut Context<Self>,
    ) {
        if self.customize_toolbar_active {
            self.set_customize_toolbar_active(false, cx);
            return;
        }
        self.set_customize_toolbar_active(true, cx);
        if matches!(
            item,
            ToolbarItem::Menu | ToolbarItem::Back | ToolbarItem::Forward | ToolbarItem::TabStrip
        ) {
            for panel in [ChromePanel::TabBar, ChromePanel::UrlBar] {
                if let Some(index) = self.panel_items(panel).iter().position(|&i| i == item) {
                    self.widget_popover.pending_open_target = Some((panel, index));
                    break;
                }
            }
        }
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

    pub(super) fn sync_widget_popover_settings(&self, cx: &mut Context<Self>) {
        let Some(popover) = self.widget_popover.window else {
            return;
        };
        let Some((_, _, item)) = self.widget_popover.target else {
            return;
        };
        let state = self.widget_settings_state_for(item);
        let _ = popover.update(cx, |view, _win, cx| {
            view.set_settings(state, cx);
        });
    }

    pub(super) fn widget_settings_state_for(
        &self,
        item: ToolbarItem,
    ) -> ToolbarWidgetSettingsState {
        match item {
            ToolbarItem::Menu => ToolbarWidgetSettingsState::Menu(
                MenuButtonIconConfig::from_settings(&self.settings),
            ),
            ToolbarItem::Back => {
                ToolbarWidgetSettingsState::NavHideWhenEmpty(self.settings.hide_back_when_empty)
            }
            ToolbarItem::Forward => {
                ToolbarWidgetSettingsState::NavHideWhenEmpty(self.settings.hide_forward_when_empty)
            }
            ToolbarItem::Downloads => ToolbarWidgetSettingsState::DownloadsHideWhenEmpty(
                self.settings.hide_downloads_when_empty,
            ),
            ToolbarItem::TabStrip => ToolbarWidgetSettingsState::TabStrip {
                auto_hide_tabs: self.settings.auto_hide_tabs,
                tab_min_width_lower_px: resolve_theme_min_tab_width_px(&self.stylesheet),
                tab_min_width: self.settings.tab_min_width,
                tab_max_width_px: self.settings.tab_max_width_px,
                tab_audio_icon_position: self.settings.tab_audio_icon_position,
            },
            ToolbarItem::Reload
            | ToolbarItem::AddressBar
            | ToolbarItem::History
            | ToolbarItem::Spacer => ToolbarWidgetSettingsState::None,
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
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn set_menu_button_logo_color(&mut self, color: bool, cx: &mut Context<Self>) {
        if self.settings.menu_button_logo_color == color {
            return;
        }
        self.settings.menu_button_logo_color = color;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn set_menu_button_logo_chevron(&mut self, chevron: bool, cx: &mut Context<Self>) {
        if self.settings.menu_button_logo_chevron == chevron {
            return;
        }
        self.settings.menu_button_logo_chevron = chevron;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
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

    pub(super) fn finish_toolbar_drag(&mut self, cx: &mut Context<Self>) {
        self.toolbar_drag_generation = self.toolbar_drag_generation.wrapping_add(1);
        let Some(drag) = self.toolbar_drag.take() else {
            return;
        };
        tracing::debug!(
            panel = ?drag.panel,
            index = drag.index,
            dragging = drag.dragging,
            dirty = drag.dirty,
            over_palette = drag.over_palette,
            "finish_toolbar_drag"
        );
        self.hide_drag_ghost(cx);
        if !drag.dragging {
            if !drag.suppress_click_popover && self.customize_toolbar_active {
                self.open_toolbar_widget_popover(drag.panel, drag.index, None, cx);
            }
            cx.notify();
            return;
        }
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
        if !drag.dragging {
            let dist_px =
                ((sx - drag.start_screen_x) as f32).hypot((sy - drag.start_screen_y) as f32);
            if dist_px < TOOLBAR_DRAG_THRESHOLD_PX * scale {
                return;
            }
            drag.dragging = true;
            self.toolbar_drag = Some(drag);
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
            .and_then(|k| self.toolbar_item_bounds.get(&k))
            .and_then(|slot| *slot.borrow())
            .map(|b| f32::from(b.origin.x))
            .unwrap_or(pointer_x);
        let (start_screen_x, start_screen_y) = capture_cursor_screen_pos().unwrap_or((0, 0));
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
            item: dragged_item,
            start_screen_x,
            start_screen_y,
            dragging: false,
            suppress_click_popover,
            current_x: pointer_x,
            dirty: false,
            over_palette: false,
        });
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
        self.dismiss_all_popup_menus(cx);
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
                view.set_state(&palette, language, item, menu_icon, cx);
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
                        cx.new(|_| ToolbarDragGhostView::new(&palette, language, item, menu_icon))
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
                                        &view.ui_palette(),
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
}
