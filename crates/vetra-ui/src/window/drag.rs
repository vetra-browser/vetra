use super::*;

#[expect(
    clippy::struct_excessive_bools,
    reason = "snapshot mirrors independent toolbar customization booleans from AppSettings"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CustomizeToolbarSnapshot {
    pub(super) panels: Vec<vetra_core::ChromePanelConfig>,
    pub(super) menu_button_icon: vetra_core::MenuButtonIcon,
    pub(super) menu_button_logo_color: bool,
    pub(super) menu_button_logo_chevron: bool,
    pub(super) hide_back_when_empty: bool,
    pub(super) hide_forward_when_empty: bool,
    pub(super) hide_downloads_when_empty: bool,
    pub(super) hide_bookmarks_bar_when_empty: bool,
    pub(super) bookmarks_bar_folder_id: vetra_core::BookmarkId,
    pub(super) bookmarks_bar_display: vetra_core::BookmarksBarDisplayMode,
    pub(super) tab_min_width: vetra_core::TabMinWidth,
    pub(super) tab_max_width_px: u16,
    pub(super) tab_audio_icon_position: vetra_core::TabAudioIconPosition,
    pub(super) vertical_new_tab_show_label: bool,
}

impl CustomizeToolbarSnapshot {
    pub(super) fn from_settings(settings: &AppSettings) -> Self {
        Self {
            panels: settings.panels.clone(),
            menu_button_icon: settings.menu_button_icon,
            menu_button_logo_color: settings.menu_button_logo_color,
            menu_button_logo_chevron: settings.menu_button_logo_chevron,
            hide_back_when_empty: settings.hide_back_when_empty,
            hide_forward_when_empty: settings.hide_forward_when_empty,
            hide_downloads_when_empty: settings.hide_downloads_when_empty,
            hide_bookmarks_bar_when_empty: settings.hide_bookmarks_bar_when_empty,
            bookmarks_bar_folder_id: settings.bookmarks_bar_folder_id,
            bookmarks_bar_display: settings.bookmarks_bar_display,
            tab_min_width: settings.tab_min_width,
            tab_max_width_px: settings.tab_max_width_px,
            tab_audio_icon_position: settings.tab_audio_icon_position,
            vertical_new_tab_show_label: settings.vertical_new_tab_show_label,
        }
    }

    pub(super) fn apply_to(&self, settings: &mut AppSettings) -> bool {
        let changed = settings.panels != self.panels
            || settings.menu_button_icon != self.menu_button_icon
            || settings.menu_button_logo_color != self.menu_button_logo_color
            || settings.menu_button_logo_chevron != self.menu_button_logo_chevron
            || settings.hide_back_when_empty != self.hide_back_when_empty
            || settings.hide_forward_when_empty != self.hide_forward_when_empty
            || settings.hide_downloads_when_empty != self.hide_downloads_when_empty
            || settings.hide_bookmarks_bar_when_empty != self.hide_bookmarks_bar_when_empty
            || settings.bookmarks_bar_folder_id != self.bookmarks_bar_folder_id
            || settings.bookmarks_bar_display != self.bookmarks_bar_display
            || settings.tab_min_width != self.tab_min_width
            || settings.tab_max_width_px != self.tab_max_width_px
            || settings.tab_audio_icon_position != self.tab_audio_icon_position
            || settings.vertical_new_tab_show_label != self.vertical_new_tab_show_label;
        if !changed {
            return false;
        }
        settings.panels.clone_from(&self.panels);
        settings.menu_button_icon = self.menu_button_icon;
        settings.menu_button_logo_color = self.menu_button_logo_color;
        settings.menu_button_logo_chevron = self.menu_button_logo_chevron;
        settings.hide_back_when_empty = self.hide_back_when_empty;
        settings.hide_forward_when_empty = self.hide_forward_when_empty;
        settings.hide_downloads_when_empty = self.hide_downloads_when_empty;
        settings.hide_bookmarks_bar_when_empty = self.hide_bookmarks_bar_when_empty;
        settings.bookmarks_bar_folder_id = self.bookmarks_bar_folder_id;
        settings.bookmarks_bar_display = self.bookmarks_bar_display;
        settings.tab_min_width = self.tab_min_width;
        settings.tab_max_width_px = self.tab_max_width_px;
        settings.tab_audio_icon_position = self.tab_audio_icon_position;
        settings.vertical_new_tab_show_label = self.vertical_new_tab_show_label;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CustomizeParentGeometryKey {
    client_left_px: i32,
    client_top_px: i32,
    vp_w_bits: u32,
    vp_h_bits: u32,
    scale_bits: u32,
    chrome_bottom_bits: u32,
    scrim_bottom_bits: u32,
    real_bottom_bits: u32,
    left_right_bits: u32,
    right_left_bits: u32,
    bar_width_bits: u32,
    bar_height_bits: u32,
    needs_scroll: bool,
    is_fullscreen: bool,
}

impl CustomizeParentGeometryKey {
    #[expect(
        clippy::too_many_arguments,
        reason = "geometry cache key captures independent parent screen origin, viewport, chrome bands, and palette dimensions"
    )]
    pub(super) fn new(
        client_origin_px: (i32, i32),
        parent_vp: gpui::Size<Pixels>,
        scale_factor: f32,
        chrome_bottom: f32,
        scrim_bottom_top: f32,
        real_bottom_top: f32,
        bar_width: f32,
        bar_height: f32,
        needs_scroll: bool,
        is_fullscreen: bool,
    ) -> Self {
        Self {
            client_left_px: client_origin_px.0,
            client_top_px: client_origin_px.1,
            vp_w_bits: f32::from(parent_vp.width).to_bits(),
            vp_h_bits: f32::from(parent_vp.height).to_bits(),
            scale_bits: scale_factor.to_bits(),
            chrome_bottom_bits: chrome_bottom.to_bits(),
            scrim_bottom_bits: scrim_bottom_top.to_bits(),
            real_bottom_bits: real_bottom_top.to_bits(),
            left_right_bits: (-1.0_f32).to_bits(),
            right_left_bits: (-1.0_f32).to_bits(),
            bar_width_bits: bar_width.to_bits(),
            bar_height_bits: bar_height.to_bits(),
            needs_scroll,
            is_fullscreen,
        }
    }

    pub(super) fn with_side_edges(mut self, left_right: f32, right_left: f32) -> Self {
        self.left_right_bits = left_right.to_bits();
        self.right_left_bits = right_left.to_bits();
        self
    }
}

impl VetraWindow {
    pub(super) fn set_customize_toolbar_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.toolbar.customize_active == active {
            return;
        }
        self.toolbar.customize_active = active;
        self.toolbar.drag = None;
        self.toolbar.drag_generation = self.toolbar.drag_generation.wrapping_add(1);
        self.tab_strip.drag = None;
        self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
        self.tab_strip.detached_drag = None;
        self.tab_strip.detached_drag_generation =
            self.tab_strip.detached_drag_generation.wrapping_add(1);
        self.tab_strip.slide_offsets.clear();
        self.tab_strip.slide_last_step = None;
        self.toolbar.palette_drag = None;
        self.toolbar.palette_drag_generation = self.toolbar.palette_drag_generation.wrapping_add(1);
        self.toolbar.drag_start_snapshot = None;
        self.hide_drag_ghost(cx);
        if active {
            self.chrome_metrics
                .side_panels_collapsing_from_customize
                .clear();
            self.chrome_metrics.left_hover_left_at = None;
            self.chrome_metrics.right_hover_left_at = None;
            self.toolbar.customize_started_at = Some(Instant::now());
            self.toolbar.customize_snapshot =
                Some(CustomizeToolbarSnapshot::from_settings(&self.settings));
            self.toolbar.undo_stack.clear();
            self.toolbar.redo_stack.clear();
            self.bump_animation_pacing();
            self.address.blur();
            self.close_address_suggestions(true, cx);
            self.nav_history.press_state = None;
            *self.nav_history.hold_task.borrow_mut() = None;
            let _ = self.engine.focus_host();
        } else {
            let committing = self.toolbar.customize_snapshot.take().is_some();
            self.toolbar.customize_started_at = None;
            self.toolbar.undo_stack.clear();
            self.toolbar.redo_stack.clear();
            self.widget_popover.pending_open_target = None;
            self.close_widget_popover(false, cx);
            self.dismiss_customize_toolbar_bar(cx);
            self.prune_empty_panels();
            self.chrome_metrics.left_hover_entered_at = None;
            self.chrome_metrics.right_hover_entered_at = None;
            self.chrome_metrics.left_hover_left_at = None;
            self.chrome_metrics.right_hover_left_at = None;
            self.chrome_metrics
                .side_panels_collapsing_from_customize
                .clear();
            for panel in &self.settings.panels {
                if panel.edge.is_vertical()
                    && panel.auto_hide
                    && self
                        .chrome_metrics
                        .panel_slides
                        .get(&panel.id)
                        .is_some_and(|s| s.phase() > 0.005)
                {
                    self.chrome_metrics
                        .side_panels_collapsing_from_customize
                        .insert(panel.id.clone());
                }
            }
            if committing {
                self.persist_and_sync_settings(cx);
            }
        }
        if let Some(menu) = self.main_menu.window {
            let _ = menu.update(cx, |view, _win, cx| {
                view.set_customizing_toolbar(active, cx);
            });
        }
        if let Some(tb_menu) = self.toolbar.context_menu_window {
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
        if self.toolbar.customize_active {
            self.set_customize_toolbar_active(false, cx);
            return;
        }
        self.set_customize_toolbar_active(true, cx);
        if matches!(
            item,
            ToolbarItem::Menu
                | ToolbarItem::Back
                | ToolbarItem::Forward
                | ToolbarItem::Downloads
                | ToolbarItem::BookmarksBar
                | ToolbarItem::TabStrip
        ) && let Some((panel_idx, index)) = self.settings.find_toolbar_item(item)
        {
            self.widget_popover.pending_open_target = Some((panel_idx, index));
        }
    }

    pub(super) fn panel_items(&self, panel: ChromePanel) -> &[ToolbarItem] {
        self.settings
            .panels
            .get(panel)
            .map_or(&[], |p| p.items.as_slice())
    }

    pub(super) fn panel_items_mut(&mut self, panel: ChromePanel) -> &mut Vec<ToolbarItem> {
        &mut self.settings.panels[panel].items
    }

    pub(super) fn push_customize_undo(&mut self) {
        if !self.toolbar.customize_active {
            return;
        }
        let snap = CustomizeToolbarSnapshot::from_settings(&self.settings);
        if self.toolbar.undo_stack.last() != Some(&snap) {
            self.toolbar.undo_stack.push(snap);
        }
        self.toolbar.redo_stack.clear();
    }

    pub(super) fn push_customize_undo_snapshot(&mut self, snap: CustomizeToolbarSnapshot) {
        if !self.toolbar.customize_active {
            return;
        }
        if self.toolbar.undo_stack.last() != Some(&snap) {
            self.toolbar.undo_stack.push(snap);
        }
        self.toolbar.redo_stack.clear();
    }

    pub(super) fn undo_customize_toolbar(&mut self, cx: &mut Context<Self>) {
        if !self.toolbar.customize_active {
            return;
        }
        let Some(prev) = self.toolbar.undo_stack.pop() else {
            return;
        };
        let current = CustomizeToolbarSnapshot::from_settings(&self.settings);
        self.toolbar.redo_stack.push(current);
        let mut next = self.settings.clone();
        if prev.apply_to(&mut next) {
            self.apply_loaded_settings(next, cx);
            self.persist_and_sync_settings(cx);
        }
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn redo_customize_toolbar(&mut self, cx: &mut Context<Self>) {
        if !self.toolbar.customize_active {
            return;
        }
        let Some(redo_snap) = self.toolbar.redo_stack.pop() else {
            return;
        };
        let current = CustomizeToolbarSnapshot::from_settings(&self.settings);
        self.toolbar.undo_stack.push(current);
        let mut next = self.settings.clone();
        if redo_snap.apply_to(&mut next) {
            self.apply_loaded_settings(next, cx);
            self.persist_and_sync_settings(cx);
        }
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn insert_new_panel_at(
        &mut self,
        edge: PanelEdge,
        edge_slot_idx: usize,
        items: Vec<ToolbarItem>,
    ) -> Option<usize> {
        if self.settings.panel_count_on_edge(edge) >= vetra_core::MAX_PANELS_PER_EDGE {
            return None;
        }
        let edge_indices: Vec<usize> = self
            .settings
            .panels_on_edge(edge)
            .map(|(idx, _)| idx)
            .collect();
        let insert_global_idx = if edge_slot_idx < edge_indices.len() {
            edge_indices[edge_slot_idx]
        } else if let Some(&last_idx) = edge_indices.last() {
            last_idx + 1
        } else {
            self.settings.panels.len()
        };
        let id = self.settings.next_panel_id();
        self.settings.panels.insert(
            insert_global_idx,
            vetra_core::ChromePanelConfig {
                id,
                edge,
                auto_hide: false,
                items,
                width_px: None,
                full_height: false,
            },
        );
        Some(insert_global_idx)
    }

    pub(super) fn prune_empty_panels(&mut self) -> bool {
        if self.settings.panels.len() <= 1 {
            return false;
        }
        let before = self.settings.panels.len();
        let mut kept: Vec<vetra_core::ChromePanelConfig> = self
            .settings
            .panels
            .iter()
            .filter(|p| !p.items.is_empty())
            .cloned()
            .collect();
        if kept.is_empty() {
            kept.push(self.settings.panels[0].clone());
        }
        if kept.len() == before {
            false
        } else {
            self.settings.panels = kept;
            true
        }
    }

    pub(super) fn toggle_panel_auto_hide(
        &mut self,
        panel_idx: ChromePanel,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.settings.panels.get(panel_idx) else {
            return;
        };
        let next_val = !panel.auto_hide;
        let panel_id = panel.id.clone();
        self.push_customize_undo();
        if let Some(panel_mut) = self.settings.panels.get_mut(panel_idx) {
            panel_mut.auto_hide = next_val;
        }
        self.state.set_panel_visible(&panel_id, !next_val);
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    pub(super) fn toggle_panel_full_height(
        &mut self,
        panel_idx: ChromePanel,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.settings.panels.get(panel_idx) else {
            return;
        };
        if !panel.edge.is_vertical() {
            return;
        }
        let next_val = !panel.full_height;
        self.push_customize_undo();
        if let Some(panel_mut) = self.settings.panels.get_mut(panel_idx) {
            panel_mut.full_height = next_val;
        }
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    pub(super) fn move_panel_within_edge(
        &mut self,
        panel_idx: ChromePanel,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        let Some(edge) = self.settings.panels.get(panel_idx).map(|p| p.edge) else {
            return;
        };
        let edge_indices: Vec<usize> = self
            .settings
            .panels_on_edge(edge)
            .map(|(idx, _)| idx)
            .collect();
        let Some(pos) = edge_indices.iter().position(|&idx| idx == panel_idx) else {
            return;
        };
        let Ok(target_pos) = usize::try_from(isize::try_from(pos).unwrap_or(0) + delta) else {
            return;
        };
        if target_pos >= edge_indices.len() || target_pos == pos {
            return;
        }
        self.push_customize_undo();
        self.settings
            .panels
            .swap(edge_indices[pos], edge_indices[target_pos]);
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

    pub(super) fn move_panel_to_edge(
        &mut self,
        panel_idx: ChromePanel,
        target_edge: PanelEdge,
        cx: &mut Context<Self>,
    ) {
        let Some(current_edge) = self.settings.panels.get(panel_idx).map(|p| p.edge) else {
            return;
        };
        if current_edge == target_edge
            || self.settings.panel_count_on_edge(target_edge) >= vetra_core::MAX_PANELS_PER_EDGE
        {
            return;
        }
        self.push_customize_undo();
        if let Some(panel_mut) = self.settings.panels.get_mut(panel_idx) {
            panel_mut.edge = target_edge;
            if !target_edge.is_vertical() {
                panel_mut.full_height = false;
            }
        }
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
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
        if let Some(bar) = self.toolbar.bar_window {
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_drop_hover(hover, cx);
            });
        }
    }

    pub(super) fn sync_customize_palette_state(&self, cx: &mut Context<Self>) {
        if let Some(bar) = self.toolbar.bar_window {
            let (available, dragged_item) = self.effective_customize_palette_items();
            let is_default = is_toolbar_layout_default(&self.settings);
            let menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
            let can_undo = !self.toolbar.undo_stack.is_empty();
            let can_redo = !self.toolbar.redo_stack.is_empty();
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_dragged_item(dragged_item, cx);
                view.set_available_items(available, cx);
                view.set_is_default_order(is_default, cx);
                view.set_menu_icon(menu_icon, cx);
                view.set_undo_redo_state(can_undo, can_redo, cx);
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
            ToolbarItem::BookmarksBar => {
                let root_label = self.settings.language.strings().bookmarks_root_folder;
                let (folder_id, folders) = {
                    let guard = self
                        .shared_bookmarks
                        .lock()
                        .expect("shared_bookmarks mutex poisoned");
                    let resolved = if guard.store.is_folder(self.settings.bookmarks_bar_folder_id) {
                        self.settings.bookmarks_bar_folder_id
                    } else {
                        vetra_core::BookmarkId::ROOT
                    };
                    (resolved, guard.store.folder_tree_options(None, root_label))
                };
                ToolbarWidgetSettingsState::BookmarksBar {
                    folder_id,
                    folders,
                    display_mode: self.settings.bookmarks_bar_display,
                    hide_when_empty: self.settings.hide_bookmarks_bar_when_empty,
                }
            }
            ToolbarItem::TabStrip => ToolbarWidgetSettingsState::TabStrip {
                is_vertical: self.is_tab_strip_vertical(),
                tab_min_width_lower_px: resolve_theme_min_tab_width_px(&self.stylesheet),
                tab_min_width: self.settings.tab_min_width,
                tab_max_width_px: self.settings.tab_max_width_px,
                tab_audio_icon_position: self.settings.tab_audio_icon_position,
                show_new_tab_label: self.settings.vertical_new_tab_show_label,
            },
            ToolbarItem::Reload
            | ToolbarItem::AddressBar
            | ToolbarItem::History
            | ToolbarItem::WindowControls
            | ToolbarItem::Separator
            | ToolbarItem::Spacer
            | ToolbarItem::FlexibleSpacer => ToolbarWidgetSettingsState::None,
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
        if panel >= self.settings.panels.len() || index >= self.settings.panels[panel].items.len() {
            return;
        }
        self.push_customize_undo();
        self.remove_panel_item_with_slides(panel, index);
        self.prune_empty_panels();
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        cx.notify();
    }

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

    fn collect_panel_item_bounds(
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

    pub(super) fn apply_toolbar_reorder_in_panel(
        &mut self,
        panel: ChromePanel,
        next_keys: Vec<ToolbarItemKey>,
        dragged_new_index: Option<usize>,
    ) {
        if self
            .settings
            .panels
            .get(panel)
            .is_some_and(|p| p.edge.is_vertical())
        {
            *self.panel_items_mut(panel) = next_keys.into_iter().map(|k| k.item).collect();
            return;
        }
        let panel_id = self
            .settings
            .panels
            .get(panel)
            .map_or("panel", |p| p.id.as_str());
        let gap_px = self
            .stylesheet
            .resolve(Some(panel_id), &["panel"])
            .gap
            .unwrap_or(6.0)
            .max(0.0);
        let old_keys = self.global_panel_keys(panel);
        let old_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_keys
            .iter()
            .copied()
            .filter_map(|key| {
                self.toolbar
                    .item_bounds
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
                        self.toolbar
                            .slide_offsets
                            .entry(key)
                            .or_default()
                            .add_delta(delta);
                    }
                }
                if let Some(slot) = self.toolbar.item_bounds.get(&key) {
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
            self.toolbar.slide_last_step = None;
        }
        *self.panel_items_mut(panel) = next_keys.into_iter().map(|k| k.item).collect();
    }

    fn update_panel_bounds_and_slides(
        &mut self,
        order: &[ToolbarItemKey],
        old_bounds: &[(ToolbarItemKey, f32, f32)],
        lookup_bounds: &[(ToolbarItemKey, f32, f32)],
        gap_px: f32,
        skip_slide: Option<ToolbarItemKey>,
    ) {
        let predicted = predict_toolbar_slot_lefts_by_key(order, lookup_bounds, gap_px);
        for (key, new_left, new_width) in predicted {
            if let Some(&(_, old_left, _)) = old_bounds.iter().find(|(b_key, _, _)| *b_key == key)
                && skip_slide != Some(key)
            {
                let delta = old_left - new_left;
                if delta.abs() > 0.1 {
                    self.toolbar
                        .slide_offsets
                        .entry(key)
                        .or_default()
                        .add_delta(delta);
                }
            }
            if let Some(slot) = self.toolbar.item_bounds.get(&key) {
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
    }

    fn remove_panel_item_with_slides(&mut self, panel: ChromePanel, index: usize) {
        let Some(panel_cfg) = self.settings.panels.get(panel) else {
            return;
        };
        if index >= panel_cfg.items.len() {
            return;
        }
        if !panel_cfg.edge.is_vertical() {
            let panel_id = panel_cfg.id.clone();
            let gap_px = self
                .stylesheet
                .resolve(Some(panel_id.as_str()), &["panel"])
                .gap
                .unwrap_or(6.0)
                .max(0.0);
            let old_keys = self.global_panel_keys(panel);
            let old_bounds = self.collect_panel_item_bounds(&old_keys);
            let mut next_keys = old_keys;
            let removed_key = next_keys.remove(index);
            self.update_panel_bounds_and_slides(
                &next_keys,
                &old_bounds,
                &old_bounds,
                gap_px,
                Some(removed_key),
            );
            self.toolbar.slide_offsets.remove(&removed_key);
            self.toolbar.slide_last_step = None;
        }
        self.settings.panels[panel].items.remove(index);
    }

    pub(super) fn apply_toolbar_panel_transfer(
        &mut self,
        source_panel: ChromePanel,
        source_index: usize,
        target_panel: ChromePanel,
        insert_idx: usize,
    ) -> usize {
        let panel_gap_and_pl = |panel: ChromePanel| {
            let panel_id = self
                .settings
                .panels
                .get(panel)
                .map_or("panel", |p| p.id.as_str());
            let st = self.stylesheet.resolve(Some(panel_id), &["panel"]);
            (
                st.gap.unwrap_or(6.0).max(0.0),
                st.padding.map_or(8.0, |p| p.left.max(0.0)),
            )
        };
        let (source_gap, _) = panel_gap_and_pl(source_panel);
        let (target_gap, target_pl) = panel_gap_and_pl(target_panel);

        let old_source_keys = self.global_panel_keys(source_panel);
        let old_target_keys = self.global_panel_keys(target_panel);
        let Some(&dragged_key) = old_source_keys.get(source_index) else {
            return insert_idx;
        };

        let old_source_bounds = self.collect_panel_item_bounds(&old_source_keys);
        let old_target_bounds = self.collect_panel_item_bounds(&old_target_keys);
        let dragged_width = self
            .toolbar
            .item_bounds
            .get(&dragged_key)
            .and_then(|slot| *slot.borrow())
            .map_or(32.0, |b| f32::from(b.size.width));

        let mut next_source_keys = old_source_keys;
        let removed = next_source_keys.remove(source_index);
        let mut next_target_keys = old_target_keys;
        let clamped_idx = insert_idx.min(next_target_keys.len());
        next_target_keys.insert(clamped_idx, removed);

        let source_is_vertical = self
            .settings
            .panels
            .get(source_panel)
            .is_some_and(|p| p.edge.is_vertical());
        let target_is_vertical = self
            .settings
            .panels
            .get(target_panel)
            .is_some_and(|p| p.edge.is_vertical());

        if !source_is_vertical {
            self.update_panel_bounds_and_slides(
                &next_source_keys,
                &old_source_bounds,
                &old_source_bounds,
                source_gap,
                Some(dragged_key),
            );
        }

        if !target_is_vertical {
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
                    target_pl
                };
                target_lookup_bounds.push((dragged_key, seed_x, dragged_width));
            }
            self.update_panel_bounds_and_slides(
                &next_target_keys,
                &old_target_bounds,
                &target_lookup_bounds,
                target_gap,
                Some(dragged_key),
            );
        }

        self.toolbar.slide_last_step = None;
        *self.panel_items_mut(source_panel) =
            next_source_keys.into_iter().map(|k| k.item).collect();
        *self.panel_items_mut(target_panel) =
            next_target_keys.into_iter().map(|k| k.item).collect();
        clamped_idx
    }

    pub(super) fn hide_drag_ghost(&mut self, cx: &mut Context<Self>) {
        self.toolbar.drag_ghost_item = None;
        self.toolbar.drag_ghost_last_screen_pos = None;
        let hwnd = self.toolbar.drag_ghost_hwnd;
        if hwnd != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    hide_drag_ghost_hwnd(hwnd);
                })
                .detach();
        }
    }

    pub(super) fn close_drag_ghost(&mut self, cx: &mut Context<Self>) {
        self.toolbar.drag_ghost_opening = false;
        self.toolbar.drag_ghost_hwnd = 0;
        self.toolbar.drag_ghost_item = None;
        self.toolbar.drag_ghost_last_screen_pos = None;
        if let Some(existing) = self.toolbar.drag_ghost_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn move_drag_ghost(
        &mut self,
        screen_left_px: i32,
        screen_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        let pos = (screen_left_px, screen_top_px, scale_factor);
        if self.toolbar.drag_ghost_last_screen_pos == Some(pos) {
            return;
        }
        self.toolbar.drag_ghost_last_screen_pos = Some(pos);
        let hwnd = self.toolbar.drag_ghost_hwnd;
        let Some(item) = self.toolbar.drag_ghost_item else {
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
                    screen_left_px,
                    screen_top_px,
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
        screen_left_px: i32,
        screen_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.toolbar.drag_ghost_item = Some(item);
        self.toolbar.drag_ghost_last_screen_pos =
            Some((screen_left_px, screen_top_px, scale_factor));
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let palette = self.ui_palette();
        let language = self.settings.language;
        let bg_test = is_background_test_mode();

        let menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
        let (ghost_w, ghost_h) = toolbar_drag_ghost_size_for(item, menu_icon);
        if let Some(existing) = self.toolbar.drag_ghost_window {
            let _ = existing.update(cx, |view, win, cx| {
                view.set_state(&palette, language, item, menu_icon, cx);
                win.refresh();
                cx.notify();
            });
            let hwnd = self.toolbar.drag_ghost_hwnd;
            cx.foreground_executor()
                .spawn(async move {
                    configure_drag_ghost_hwnd(
                        hwnd,
                        owner_hwnd_raw,
                        screen_left_px,
                        screen_top_px,
                        ghost_w,
                        ghost_h,
                        scale_factor,
                        bg_test,
                    );
                })
                .detach();
            return;
        }
        if self.toolbar.drag_ghost_opening {
            return;
        }
        self.spawn_drag_ghost_window(
            item,
            menu_icon,
            (ghost_w, ghost_h),
            owner_hwnd_raw,
            screen_left_px,
            screen_top_px,
            scale_factor,
            cx,
        );
    }

    fn compute_drag_ghost_bounds(
        ghost_w: f32,
        ghost_h: f32,
        screen_left_px: i32,
        screen_top_px: i32,
        scale_factor: f32,
    ) -> Bounds<Pixels> {
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        bounds(
            point(
                px(vetra_core::num::i32_to_f32(screen_left_px) / s - ghost_w * 0.5),
                px(vetra_core::num::i32_to_f32(screen_top_px) / s - ghost_h * 0.5),
            ),
            size(px(ghost_w), px(ghost_h)),
        )
    }

    fn attach_opened_drag_ghost(
        &mut self,
        handle: WindowHandle<ToolbarDragGhostView>,
        ghost_hwnd: usize,
        fallback_pos: (i32, i32, f32),
        cx: &mut Context<Self>,
    ) -> Option<(i32, i32, f32, ToolbarItem, MenuButtonIconConfig)> {
        self.toolbar.drag_ghost_opening = false;
        self.toolbar.drag_ghost_hwnd = ghost_hwnd;
        self.toolbar.drag_ghost_window = Some(handle);
        let active_item = self.toolbar.drag_ghost_item?;
        let (cursor_left_px, cursor_top_px, cur_sf) = self
            .toolbar
            .drag_ghost_last_screen_pos
            .unwrap_or(fallback_pos);
        let active_menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
        let _ = handle.update(cx, |ghost, win, cx| {
            ghost.set_state(
                &self.ui_palette(),
                self.settings.language,
                active_item,
                active_menu_icon,
                cx,
            );
            win.refresh();
        });
        Some((
            cursor_left_px,
            cursor_top_px,
            cur_sf,
            active_item,
            active_menu_icon,
        ))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "spawns drag ghost overlay with precomputed size, owner HWND, and screen cursor"
    )]
    fn spawn_drag_ghost_window(
        &mut self,
        item: ToolbarItem,
        menu_icon: MenuButtonIconConfig,
        ghost_size: (f32, f32),
        owner_hwnd_raw: usize,
        screen_left_px: i32,
        screen_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        let (ghost_w, ghost_h) = ghost_size;
        let palette = self.ui_palette();
        let language = self.settings.language;
        let bg_test = is_background_test_mode();
        self.toolbar.drag_ghost_opening = true;
        let ghost_bounds = Self::compute_drag_ghost_bounds(
            ghost_w,
            ghost_h,
            screen_left_px,
            screen_top_px,
            scale_factor,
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
                            view.attach_opened_drag_ghost(
                                handle,
                                ghost_hwnd,
                                (screen_left_px, screen_top_px, sf),
                                cx,
                            )
                        })
                        .ok()
                        .flatten();
                    if let Some((
                        cursor_left_px,
                        cursor_top_px,
                        cur_sf,
                        active_item,
                        active_menu_icon,
                    )) = show_target
                    {
                        let (gw, gh) = toolbar_drag_ghost_size_for(active_item, active_menu_icon);
                        configure_drag_ghost_hwnd(
                            ghost_hwnd,
                            owner_hwnd_raw,
                            cursor_left_px,
                            cursor_top_px,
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
                        view.toolbar.drag_ghost_opening = false;
                        view.toolbar.drag_ghost_hwnd = 0;
                    });
                    warn!(%err, "Failed to open toolbar drag ghost window");
                }
            }
        })
        .detach();
    }
}
