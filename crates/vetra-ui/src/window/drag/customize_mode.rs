use super::super::{
    AppSettings, ChromePanel, Context, Instant, MenuButtonIconConfig, PanelEdge, Pixels,
    ToolbarItem, ToolbarItemKey, ToolbarWidgetSettingsState, VetraWindow, global_panel_keys_for,
    is_toolbar_layout_default, resolve_theme_min_tab_width_px,
};

#[expect(
    clippy::struct_excessive_bools,
    reason = "snapshot mirrors independent toolbar customization booleans from AppSettings"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::window) struct CustomizeToolbarSnapshot {
    pub(in crate::window) panels: Vec<vetra_core::ChromePanelConfig>,
    pub(in crate::window) menu_button_icon: vetra_core::MenuButtonIcon,
    pub(in crate::window) menu_button_logo_color: bool,
    pub(in crate::window) menu_button_logo_chevron: bool,
    pub(in crate::window) hide_back_when_empty: bool,
    pub(in crate::window) hide_forward_when_empty: bool,
    pub(in crate::window) hide_downloads_when_empty: bool,
    pub(in crate::window) hide_bookmarks_bar_when_empty: bool,
    pub(in crate::window) bookmarks_bar_folder_id: vetra_core::BookmarkId,
    pub(in crate::window) bookmarks_bar_display: vetra_core::BookmarksBarDisplayMode,
    pub(in crate::window) tab_min_width: vetra_core::TabMinWidth,
    pub(in crate::window) tab_max_width_px: u16,
    pub(in crate::window) tab_audio_icon_position: vetra_core::TabAudioIconPosition,
    pub(in crate::window) vertical_new_tab_show_label: bool,
}

impl CustomizeToolbarSnapshot {
    pub(in crate::window) fn from_settings(settings: &AppSettings) -> Self {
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

    pub(in crate::window) fn apply_to(&self, settings: &mut AppSettings) -> bool {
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
pub(in crate::window) struct CustomizeParentGeometryKey {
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
    pub(in crate::window) fn new(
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

    pub(in crate::window) fn with_side_edges(mut self, left_right: f32, right_left: f32) -> Self {
        self.left_right_bits = left_right.to_bits();
        self.right_left_bits = right_left.to_bits();
        self
    }
}

impl VetraWindow {
    pub(in crate::window) fn set_customize_toolbar_active(
        &mut self,
        active: bool,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::window) fn enter_customize_toolbar_for_item(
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

    pub(in crate::window) fn panel_items(&self, panel: ChromePanel) -> &[ToolbarItem] {
        self.settings
            .panels
            .get(panel)
            .map_or(&[], |p| p.items.as_slice())
    }

    pub(in crate::window) fn panel_items_mut(
        &mut self,
        panel: ChromePanel,
    ) -> &mut Vec<ToolbarItem> {
        &mut self.settings.panels[panel].items
    }

    pub(in crate::window) fn push_customize_undo(&mut self) {
        if !self.toolbar.customize_active {
            return;
        }
        let snap = CustomizeToolbarSnapshot::from_settings(&self.settings);
        if self.toolbar.undo_stack.last() != Some(&snap) {
            self.toolbar.undo_stack.push(snap);
        }
        self.toolbar.redo_stack.clear();
    }

    pub(in crate::window) fn push_customize_undo_snapshot(
        &mut self,
        snap: CustomizeToolbarSnapshot,
    ) {
        if !self.toolbar.customize_active {
            return;
        }
        if self.toolbar.undo_stack.last() != Some(&snap) {
            self.toolbar.undo_stack.push(snap);
        }
        self.toolbar.redo_stack.clear();
    }

    pub(in crate::window) fn undo_customize_toolbar(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn redo_customize_toolbar(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn insert_new_panel_at(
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

    pub(in crate::window) fn prune_empty_panels(&mut self) -> bool {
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

    pub(in crate::window) fn toggle_panel_auto_hide(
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

    pub(in crate::window) fn toggle_panel_full_height(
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

    pub(in crate::window) fn move_panel_within_edge(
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

    pub(in crate::window) fn move_panel_to_edge(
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

    pub(in crate::window) fn global_panel_keys(&self, panel: ChromePanel) -> Vec<ToolbarItemKey> {
        global_panel_keys_for(&self.settings, panel)
    }

    pub(in crate::window) fn key_for_panel_index(
        &self,
        panel: ChromePanel,
        index: usize,
    ) -> Option<ToolbarItemKey> {
        self.global_panel_keys(panel).get(index).copied()
    }

    pub(in crate::window) fn set_customize_palette_drop_hover(
        &self,
        hover: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(bar) = self.toolbar.bar_window {
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_drop_hover(hover, cx);
            });
        }
    }

    pub(in crate::window) fn sync_customize_palette_state(&self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn sync_widget_popover_settings(&self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn widget_settings_state_for(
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
            | ToolbarItem::Extensions
            | ToolbarItem::History
            | ToolbarItem::WindowControls
            | ToolbarItem::Separator
            | ToolbarItem::Spacer
            | ToolbarItem::FlexibleSpacer => ToolbarWidgetSettingsState::None,
        }
    }

    pub(in crate::window) fn set_menu_button_icon(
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

    pub(in crate::window) fn set_menu_button_logo_color(
        &mut self,
        color: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.menu_button_logo_color == color {
            return;
        }
        self.settings.menu_button_logo_color = color;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(in crate::window) fn set_menu_button_logo_chevron(
        &mut self,
        chevron: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.menu_button_logo_chevron == chevron {
            return;
        }
        self.settings.menu_button_logo_chevron = chevron;
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(in crate::window) fn remove_toolbar_item_at(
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
}
