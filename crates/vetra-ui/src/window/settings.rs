use super::*;

pub(super) struct SettingsTabState {
    pub(super) last_section: SettingsSection,
    pub(super) settings_search: TextInputController,
    pub(super) shortcut_edit: ShortcutEditState,
    pub(super) link_click_edit: LinkClickEditState,
    pub(super) numbered_shortcuts_expanded: bool,
    pub(super) settings_scroll: ScrollHandle,
    pub(super) settings_smooth_scroll: SmoothScrollHandle,
    pub(super) search_engine_list_scroll: ScrollHandle,
    pub(super) search_engine_list_smooth_scroll: SmoothScrollHandle,
    pub(super) search_engine_editor: SearchEngineEditorState,
    pub(super) sites_settings_ui: SitesSettingsUiState,
}

impl SettingsTabState {
    pub(super) fn new(
        section: SettingsSection,
        catalog: &vetra_core::SearchEngineCatalog,
        language: Language,
        now: Instant,
    ) -> Self {
        Self {
            last_section: section,
            settings_search: TextInputController::new("", now),
            shortcut_edit: ShortcutEditState::Idle,
            link_click_edit: LinkClickEditState::Idle,
            numbered_shortcuts_expanded: false,
            settings_scroll: ScrollHandle::new(),
            settings_smooth_scroll: new_smooth_scroll_handle(),
            search_engine_list_scroll: ScrollHandle::new(),
            search_engine_list_smooth_scroll: new_smooth_scroll_handle(),
            search_engine_editor: SearchEngineEditorState::new(catalog, language, now),
            sites_settings_ui: SitesSettingsUiState::new(now),
        }
    }

    pub(super) fn has_unsaved_changes(&self) -> bool {
        self.search_engine_editor.is_dirty()
            || matches!(self.shortcut_edit, ShortcutEditState::Conflict { .. })
            || matches!(self.link_click_edit, LinkClickEditState::Conflict { .. })
            || (self.sites_settings_ui.add_site_open
                && !self
                    .sites_settings_ui
                    .add_site_input
                    .input
                    .text()
                    .trim()
                    .is_empty())
    }

    pub(super) fn discard_unsaved_changes(
        &mut self,
        catalog: &vetra_core::SearchEngineCatalog,
        language: Language,
    ) {
        self.search_engine_editor
            .cancel_or_revert(catalog, language);
        self.shortcut_edit = ShortcutEditState::Idle;
        self.link_click_edit = LinkClickEditState::Idle;
        self.sites_settings_ui.add_site_open = false;
        self.sites_settings_ui.add_site_invalid = false;
        self.sites_settings_ui.add_site_input.input.set_text("");
        self.sites_settings_ui.add_site_input.blur();
    }

    pub(super) fn clear_transient_interaction(&mut self) {
        self.cancel_shortcut_recording();
        if matches!(self.link_click_edit, LinkClickEditState::Selecting { .. }) {
            self.link_click_edit = LinkClickEditState::Idle;
        }
        self.settings_search.blur();
        self.search_engine_editor.blur_all();
        self.sites_settings_ui.blur();
    }

    pub(super) fn cancel_shortcut_recording(&mut self) {
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
    }

    pub(super) fn reset_scroll(&self) {
        self.settings_smooth_scroll.borrow_mut().sync_direct(0.0);
        self.settings_scroll.set_offset(point(px(0.0), px(0.0)));
        self.search_engine_list_smooth_scroll
            .borrow_mut()
            .sync_direct(0.0);
        self.search_engine_list_scroll
            .set_offset(point(px(0.0), px(0.0)));
    }

    pub(super) fn is_animating(&self, now: Instant) -> bool {
        self.settings_smooth_scroll.borrow().active
            || self.search_engine_list_smooth_scroll.borrow().active
            || self.search_engine_editor.is_animating(now)
    }
}

#[derive(Debug, Clone)]
pub(super) enum PendingSettingsLeaveAction {
    CloseTab,
    NavigateUrl { url: String, clear_search: bool },
    StepHistory { delta: isize },
    Reload,
    CloseBatch,
}

impl VetraWindow {
    pub(super) fn active_settings_tab_id(&self) -> Option<TabId> {
        let active_id = self.state.active_tab?;
        self.state
            .tabs
            .iter()
            .find(|t| t.id == active_id)
            .and_then(vetra_core::Tab::internal_page)
            .filter(|p| p.is_settings())
            .map(|_| active_id)
    }

    pub(super) fn active_settings_state(&self) -> Option<&SettingsTabState> {
        let id = self.active_settings_tab_id()?;
        self.internal_pages.settings_tabs.get(&id)
    }

    pub(super) fn settings_tab_state_mut(&mut self, tab_id: TabId) -> &mut SettingsTabState {
        let section = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(vetra_core::Tab::internal_page)
            .and_then(vetra_core::InternalPage::settings_section)
            .unwrap_or_default();
        let catalog = &self.settings.search_engines;
        let language = self.settings.language;
        self.internal_pages
            .settings_tabs
            .entry(tab_id)
            .or_insert_with(|| SettingsTabState::new(section, catalog, language, Instant::now()))
    }

    pub(super) fn active_settings_state_mut(&mut self) -> Option<&mut SettingsTabState> {
        let id = self.active_settings_tab_id()?;
        Some(self.settings_tab_state_mut(id))
    }

    pub(super) fn has_unsaved_settings_changes(&self, tab_id: TabId) -> bool {
        self.state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| {
                t.internal_page()
                    .is_some_and(vetra_core::InternalPage::is_settings)
            })
            && self
                .internal_pages
                .settings_tabs
                .get(&tab_id)
                .is_some_and(SettingsTabState::has_unsaved_changes)
    }

    pub(super) fn has_unsaved_internal_page_changes(&self, tab_id: TabId) -> bool {
        self.has_unsaved_settings_changes(tab_id) || self.has_unsaved_bookmarks_changes(tab_id)
    }

    pub(super) fn has_any_unsaved_internal_page_tabs(&self) -> bool {
        self.state
            .tabs
            .iter()
            .any(|t| self.has_unsaved_internal_page_changes(t.id))
    }

    pub(super) fn cancel_active_shortcut_recording(&mut self) {
        if let Some(st) = self.active_settings_state_mut() {
            st.cancel_shortcut_recording();
        }
    }

    pub(super) fn blur_active_settings_inputs(&mut self) -> bool {
        let Some(st) = self.active_settings_state_mut() else {
            return false;
        };
        let mut changed = false;
        if st.settings_search.focused {
            st.settings_search.blur();
            changed = true;
        }
        if st.search_engine_editor.blur_all() {
            changed = true;
        }
        if st.sites_settings_ui.add_site_input.focused {
            st.sites_settings_ui.blur();
            changed = true;
        }
        changed
    }

    pub(super) fn is_ui_animating(&self, reduce_motion: bool) -> bool {
        let now = Instant::now();
        !reduce_motion
            && (self.toolbar.customize_active
                || !self.tab_strip.opening_tabs.is_empty()
                || !self.tab_strip.closing_tabs.is_empty()
                || !self.tab_strip.fade_ghosts.is_empty()
                || !self.tab_strip.item_fade_in.is_empty()
                || !self.toolbar.fade_ghosts.is_empty()
                || !self.toolbar.item_fade_in.is_empty()
                || self.toolbar.slide_last_step.is_some()
                || self.tab_strip.slide_last_step.is_some()
                || self.tab_strip.drag.is_some_and(|d| d.dragging)
                || self
                    .tab_strip
                    .vertical_layout_reflow
                    .borrow()
                    .is_animating()
                || self
                    .chrome_metrics
                    .panel_slides
                    .values()
                    .any(|s| !s.is_settled())
                || self
                    .chrome_metrics
                    .panel_rail_slides
                    .values()
                    .any(|s| !s.is_settled())
                || self.internal_pages.bookmarks.row_slide_last_step.is_some()
                || self.fullscreen_ui.chrome_reveal_started_at.is_some()
                || !self.tab_strip.slide.is_settled()
                || !self.tab_strip.scroll_buttons.borrow().is_settled()
                || self.tab_strip.smooth_scroll.borrow().active
                || self.tab_strip.vertical_smooth_scroll.borrow().active
                || self.bookmarks_bar.vertical_smooth_scroll.borrow().active
                || self
                    .active_settings_state()
                    .is_some_and(|st| st.is_animating(now))
                || !self.favicons.site_favicon_fade_in.is_empty()
                || self.internal_pages.history_smooth_scroll.borrow().active
                || self.internal_pages.about_smooth_scroll.borrow().active
                || self.internal_pages.credits_smooth_scroll.borrow().active
                || self
                    .internal_pages
                    .bookmarks
                    .sidebar_smooth_scroll
                    .borrow()
                    .active
                || self
                    .internal_pages
                    .bookmarks
                    .content_smooth_scroll
                    .borrow()
                    .active
                || self.chrome_metrics.left_hover_left_at.is_some()
                || self.chrome_metrics.right_hover_left_at.is_some()
                || self.tab_context_menu.closing_submenu_window.is_some()
                || self.toolbar.closing_bar_window.is_some()
                || self.close_confirm.closing_window.is_some()
                || self.js_dialogs.closing_window.is_some()
                || self.find_bar.closing_window.is_some()
                || self.bookmark_popup.closing_window.is_some()
                || self.blocked_popups.closing_window.is_some()
                || self.page_zoom.closing_window.is_some()
                || self.page_context_menu.closing_window.is_some()
                || self.page_context_menu.closing_submenu_window.is_some())
    }

    pub(super) fn bump_animation_pacing(&self) {
        if !is_hwnd_minimized(self.window_hwnd.load(Ordering::Relaxed)) {
            self.pending_paint_flush.store(true, Ordering::Release);
        }
        if !should_reduce_motion(&self.settings) {
            self.window_hub
                .borrow_mut()
                .bump_ui_animation_boost(Instant::now());
        }
    }

    pub(super) fn broadcast_settings_to_sibling_windows(&self, cx: &mut Context<Self>) {
        self.bump_animation_pacing();
        let (siblings, pump_wake): (Vec<WindowHandle<VetraWindow>>, Arc<PumpWakeSignal>) = {
            let hub = self.window_hub.borrow();
            let handles = hub
                .windows
                .iter()
                .filter(|entry| entry.host_id != self.host_id)
                .map(|entry| entry.handle)
                .collect();
            (handles, hub.pump_wake.clone())
        };
        if siblings.is_empty() {
            return;
        }
        let snapshot = self.settings.clone();
        cx.spawn(async move |_, cx| {
            let mut updated_any = false;
            for handle in siblings {
                let _ = handle.update(cx, |view, _win, cx| {
                    if view.settings != snapshot {
                        view.apply_loaded_settings(snapshot.clone(), cx);
                        if !is_hwnd_minimized(view.window_hwnd.load(Ordering::Relaxed)) {
                            view.pending_paint_flush.store(true, Ordering::Release);
                        }
                        cx.notify();
                        updated_any = true;
                    }
                });
            }
            if updated_any {
                pump_wake.wake_ui_now();
            }
        })
        .detach();
    }

    pub(super) fn persist_and_sync_settings(&self, cx: &mut Context<Self>) {
        self.broadcast_settings_to_sibling_windows(cx);
        if self.toolbar.customize_active {
            return;
        }
        let persistence = self.window_hub.borrow().settings_persistence.clone();
        if persistence.stage_for_background_write(self.settings.clone()) {
            cx.background_executor()
                .spawn(async move {
                    persistence.drain_pending_writes();
                })
                .detach();
        }
    }

    pub(super) fn flush_settings_now(&self) {
        let persistence = self.window_hub.borrow().settings_persistence.clone();
        persistence.flush_now(Some(self.settings.clone()));
    }

    pub(super) fn queue_toolbar_crossfade(
        &mut self,
        key: ToolbarItemKey,
        dx: f32,
        dest_y: Option<f32>,
        fade_now: Instant,
    ) {
        let Some(slot) = self.toolbar.item_bounds.get(&key) else {
            return;
        };
        let prev = *slot.borrow();
        let Some(prev) = prev else {
            return;
        };
        if !matches!(key.item, ToolbarItem::Spacer | ToolbarItem::FlexibleSpacer) {
            let initial_opacity = self
                .toolbar
                .item_fade_in
                .remove(&key)
                .map_or(1.0, |started| {
                    toolbar_crossfade_progress(started, fade_now, false)
                });
            self.toolbar.fade_ghosts.push(
                ToolbarFadeGhost::new(
                    key.item,
                    f32::from(prev.origin.x),
                    f32::from(prev.origin.y),
                    f32::from(prev.size.width),
                    f32::from(prev.size.height),
                    fade_now,
                )
                .with_initial_opacity(initial_opacity),
            );
            self.toolbar.item_fade_in.insert(key, fade_now);
        }
        let next_y = dest_y.map_or(prev.origin.y, px);
        *slot.borrow_mut() = Some(Bounds::new(
            point(px(f32::from(prev.origin.x) - dx), next_y),
            prev.size,
        ));
    }

    fn queue_toolbar_layout_sync_animations(&mut self, loaded: &AppSettings) {
        type PanelSyncSnapshot = (
            ChromePanel,
            f32,
            Vec<ToolbarItemKey>,
            Vec<ToolbarItemKey>,
            Vec<(ToolbarItemKey, f32, f32)>,
        );
        let active_tab = self.state.active_tab();
        let can_go_back = active_tab.is_some_and(|t| t.can_go_back);
        let can_go_forward = active_tab.is_some_and(|t| t.can_go_forward);
        let show_back = self.toolbar.customize_active
            || should_show_nav_button(can_go_back, self.settings.hide_back_when_empty);
        let show_forward = self.toolbar.customize_active
            || should_show_nav_button(can_go_forward, self.settings.hide_forward_when_empty);
        let show_bookmarks_bar = self.is_bookmarks_bar_currently_visible();
        let is_item_visible = |key: &ToolbarItemKey| match key.item {
            ToolbarItem::Back => show_back,
            ToolbarItem::Forward => show_forward,
            ToolbarItem::BookmarksBar => show_bookmarks_bar,
            _ => true,
        };
        let snapshots: Vec<PanelSyncSnapshot> = self
            .settings
            .panels
            .iter()
            .enumerate()
            .filter_map(|(panel_idx, old_panel)| {
                let (next_idx, _) = loaded.panel_by_id(&old_panel.id)?;
                let gap_px = self
                    .stylesheet
                    .resolve(Some(&old_panel.id), &["panel"])
                    .gap
                    .unwrap_or(6.0)
                    .max(0.0);
                let old_keys = self.global_panel_keys(panel_idx);
                let next_keys: Vec<ToolbarItemKey> = global_panel_keys_for(loaded, next_idx)
                    .into_iter()
                    .filter(is_item_visible)
                    .collect();
                let old_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_keys
                    .iter()
                    .copied()
                    .filter(is_item_visible)
                    .filter_map(|key| {
                        self.toolbar
                            .item_bounds
                            .get(&key)
                            .and_then(|slot| *slot.borrow())
                            .map(|b| (key, f32::from(b.origin.x), f32::from(b.size.width)))
                    })
                    .collect();
                Some((panel_idx, gap_px, old_keys, next_keys, old_bounds))
            })
            .collect();
        let extra_origins: Vec<(ToolbarItemKey, f32, f32, f32)> = snapshots
            .iter()
            .flat_map(|(_, _, _, _, bounds)| {
                bounds.iter().filter_map(|&(k, x, w)| {
                    let y = self
                        .toolbar
                        .item_bounds
                        .get(&k)
                        .and_then(|slot| *slot.borrow())
                        .map(|b| f32::from(b.origin.y))?;
                    Some((k, x, y, w))
                })
            })
            .collect();
        let extra_widths: Vec<(ToolbarItemKey, f32)> =
            extra_origins.iter().map(|&(k, _, _, w)| (k, w)).collect();

        let mut queued_any = false;
        for (panel, gap_px, old_keys, next_keys, old_bounds) in snapshots {
            let visible_old_keys: Vec<ToolbarItemKey> =
                old_keys.into_iter().filter(is_item_visible).collect();
            if self.apply_panel_toolbar_sync_deltas(
                panel,
                gap_px,
                &visible_old_keys,
                &next_keys,
                &old_bounds,
                &extra_origins,
                &extra_widths,
            ) {
                queued_any = true;
            }
        }
        if queued_any {
            self.toolbar.slide_last_step = None;
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal panel sync delta helper shares computed snapshots across both panels"
    )]
    fn apply_panel_toolbar_sync_deltas(
        &mut self,
        panel: ChromePanel,
        gap_px: f32,
        visible_old_keys: &[ToolbarItemKey],
        next_keys: &[ToolbarItemKey],
        old_bounds: &[(ToolbarItemKey, f32, f32)],
        extra_origins: &[(ToolbarItemKey, f32, f32, f32)],
        extra_widths: &[(ToolbarItemKey, f32)],
    ) -> bool {
        let predicted_lefts = predict_toolbar_panel_sync_lefts(
            visible_old_keys,
            old_bounds,
            next_keys,
            extra_widths,
            gap_px,
        );
        let deltas = compute_toolbar_sync_slide_deltas(
            visible_old_keys,
            old_bounds,
            next_keys,
            extra_widths,
            gap_px,
        );
        let target_y = old_bounds.iter().find_map(|&(k, _, _)| {
            self.toolbar
                .item_bounds
                .get(&k)
                .and_then(|slot| *slot.borrow())
                .map(|b| f32::from(b.origin.y))
        });
        let mut flights: Vec<(ToolbarItemKey, f32, f32)> = Vec::new();
        if let Some(dest_y) = target_y {
            for &(key, new_left) in &predicted_lefts {
                if key.item.is_repeatable() || visible_old_keys.contains(&key) {
                    continue;
                }
                if let Some(&(_, old_x, old_y, _)) =
                    extra_origins.iter().find(|&&(k, _, _, _)| k == key)
                {
                    let dx = old_x - new_left;
                    let dy = old_y - dest_y;
                    if dx.abs() > 0.1 || dy.abs() > 0.1 {
                        flights.push((key, dx, dy));
                    }
                }
            }
        }
        let moved_in_panel = detect_single_moved_toolbar_item(visible_old_keys, next_keys);
        tracing::debug!(
            ?panel,
            old_keys = ?visible_old_keys,
            ?next_keys,
            visible_bounds = old_bounds.len(),
            ?deltas,
            ?flights,
            ?moved_in_panel,
            "sync toolbar slide deltas"
        );
        if deltas.is_empty() && flights.is_empty() {
            return false;
        }
        let mut queued_any = false;
        let fade_now = Instant::now();
        for (key, delta) in deltas {
            if moved_in_panel == Some(key) {
                self.queue_toolbar_crossfade(key, delta, None, fade_now);
                continue;
            }
            self.toolbar
                .slide_offsets
                .entry(key)
                .or_default()
                .add_sync_delta(delta);
            if let Some(slot) = self.toolbar.item_bounds.get(&key) {
                let prev = *slot.borrow();
                if let Some(prev) = prev {
                    *slot.borrow_mut() = Some(Bounds::new(
                        point(px(f32::from(prev.origin.x) - delta), prev.origin.y),
                        prev.size,
                    ));
                }
            }
            queued_any = true;
        }
        for (key, dx, _dy) in flights {
            if target_y.is_some() {
                self.queue_toolbar_crossfade(key, dx, target_y, fade_now);
            }
        }
        queued_any
    }

    fn clear_disabled_motion_animations(&mut self) {
        self.tab_strip.opening_tabs.clear();
        self.tab_strip.closing_tabs.clear();
        self.tab_strip.slide_offsets.clear();
        self.tab_strip.extra_width = ToolbarSlideOffset::default();
        self.tab_strip.slide_last_step = None;
        self.tab_strip.fade_ghosts.clear();
        self.tab_strip.item_fade_in.clear();
        self.toolbar.slide_offsets.clear();
        self.toolbar.slide_last_step = None;
        self.toolbar.fade_ghosts.clear();
        self.toolbar.item_fade_in.clear();
        self.fullscreen_ui.chrome_reveal_started_at = None;
        for st in self.internal_pages.settings_tabs.values_mut() {
            st.search_engine_editor.clear_animations();
        }
        self.tab_strip
            .scroll_buttons
            .borrow_mut()
            .snap_to_targets(Instant::now());
    }

    fn propagate_language_to_popups(&mut self, language: Language, cx: &mut Context<Self>) {
        if let Some(menu) = self.main_menu.window {
            let _ = menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(dl) = self.downloads_popup.window {
            let _ = dl.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(tab_menu) = self.tab_context_menu.window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(js_dlg) = self.js_dialogs.window {
            let _ = js_dlg.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(pz) = self.page_zoom.window {
            let _ = pz.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(bm) = self.bookmark_popup.window {
            let _ = bm.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        for slot in &self.bookmarks_bar.menu_stack {
            if let Some(win) = slot.window {
                let _ = win.update(cx, |view, _win, cx| view.set_language(language, cx));
            }
        }
        if let Some(ctx_menu) = self.bookmarks_bar.context_menu.window {
            let _ = ctx_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(fb) = self.find_bar.window {
            let _ = fb.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(nav_menu) = self.nav_history.window {
            let _ = nav_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(tb_menu) = self.toolbar.context_menu_window {
            let _ = tb_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(popover) = self.widget_popover.window {
            let _ = popover.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(bar) = self.toolbar.bar_window {
            let _ = bar.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(toast) = self.fullscreen_ui.toast_window {
            let mut new_w = None;
            let _ = toast.update(cx, |view, win, cx| {
                new_w = Some(view.set_language(language, win, cx));
            });
            if let Some(w) = new_w {
                self.fullscreen_ui.toast_width_px = w;
            }
        }
    }

    fn apply_history_retention_change(&mut self) {
        let now_ms = current_unix_ms();
        let now_inst = Instant::now();
        let retention = self.settings.history_retention;
        if let Ok(mut guard) = self.shared_history.lock()
            && guard.history.apply_retention(retention, now_ms) > 0
        {
            let live_ids: HashSet<HistoryEntryId> =
                guard.history.entries().iter().map(|e| e.id).collect();
            self.internal_pages
                .history_selected_ids
                .retain(|id| live_ids.contains(id));
            guard.mark_dirty(now_inst);
            guard.flush_if_due(&self.history_path, now_inst, true);
            self.observed_history_revision = guard.revision;
        }
        let persist_tab_history = retention != HistoryRetention::Never;
        if !persist_tab_history {
            self.internal_pages.tab_active_visit.clear();
        }
        self.window_hub
            .borrow_mut()
            .set_persist_tab_history(persist_tab_history);
        self.sync_session_persistence(now_inst, true);
    }

    pub(super) fn apply_loaded_settings(&mut self, loaded: AppSettings, cx: &mut Context<Self>) {
        let lang_changed = self.settings.language != loaded.language;
        let animations_changed = self.settings.animations != loaded.animations;
        let shortcuts_changed = self.settings.shortcuts != loaded.shortcuts;
        let defer_bg_media_changed =
            self.settings.defer_background_tab_media != loaded.defer_background_tab_media;
        let restore_turned_on =
            !self.settings.restore_previous_tabs && loaded.restore_previous_tabs;
        let retention_changed = self.settings.history_retention != loaded.history_retention;
        let menu_icon_changed = self.settings.menu_button_icon != loaded.menu_button_icon
            || self.settings.menu_button_logo_color != loaded.menu_button_logo_color
            || self.settings.menu_button_logo_chevron != loaded.menu_button_logo_chevron;
        let panels_changed = self.settings.panels != loaded.panels;
        let toolbar_layout_changed = panels_changed
            || self.settings.hide_back_when_empty != loaded.hide_back_when_empty
            || self.settings.hide_forward_when_empty != loaded.hide_forward_when_empty;

        if !should_reduce_motion(&loaded) && panels_changed {
            self.queue_toolbar_layout_sync_animations(&loaded);
        }
        if panels_changed {
            for next_panel in &loaded.panels {
                let prev_auto_hide = self
                    .settings
                    .panel_by_id(&next_panel.id)
                    .map(|(_, p)| p.auto_hide);
                if prev_auto_hide != Some(next_panel.auto_hide) {
                    self.state
                        .set_panel_visible(&next_panel.id, !next_panel.auto_hide);
                }
            }
        }
        self.settings = loaded;
        self.state.unload_policy =
            resolve_effective_unload_policy(self.settings.idle_unload_timeout);

        if shortcuts_changed {
            for st in self.internal_pages.settings_tabs.values_mut() {
                st.shortcut_edit = ShortcutEditState::Idle;
            }
            self.sync_intercepted_shortcuts();
            self.sync_dialog_shortcut_hints(cx);
        }
        if defer_bg_media_changed {
            self.engine
                .set_defer_background_tab_media(self.settings.defer_background_tab_media);
        }
        self.engine.set_download_preferences(
            self.settings.downloads_dir.clone(),
            self.settings.ask_where_to_save_downloads,
        );
        if animations_changed {
            if !self.settings.animations {
                self.clear_disabled_motion_animations();
            }
            self.engine.set_animations_enabled(self.settings.animations);
            cx.set_reduce_motion(should_reduce_motion(&self.settings));
        }
        for st in self.internal_pages.settings_tabs.values_mut() {
            st.search_engine_editor
                .reconcile_with_catalog(&self.settings.search_engines, self.settings.language);
        }
        if lang_changed {
            let language = self.settings.language;
            self.state.set_language(language);
            self.propagate_language_to_popups(language, cx);
        }
        if menu_icon_changed {
            self.sync_customize_palette_state(cx);
        }
        if menu_icon_changed || toolbar_layout_changed {
            self.sync_widget_popover_settings(cx);
            self.bump_animation_pacing();
        }
        if retention_changed {
            self.apply_history_retention_change();
        } else if restore_turned_on {
            self.sync_session_persistence(Instant::now(), true);
        }
    }

    pub(super) fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.language == language {
            return;
        }
        self.settings.language = language;
        self.persist_and_sync_settings(cx);
        self.state.set_language(language);
        if let Some(menu) = self.main_menu.window {
            let _ = menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(tab_menu) = self.tab_context_menu.window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(pz) = self.page_zoom.window {
            let _ = pz.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(bm) = self.bookmark_popup.window {
            let _ = bm.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        for slot in &self.bookmarks_bar.menu_stack {
            if let Some(win) = slot.window {
                let _ = win.update(cx, |view, _win, cx| view.set_language(language, cx));
            }
        }
        if let Some(ctx_menu) = self.bookmarks_bar.context_menu.window {
            let _ = ctx_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(fb) = self.find_bar.window {
            let _ = fb.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(nav_menu) = self.nav_history.window {
            let _ = nav_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(tb_menu) = self.toolbar.context_menu_window {
            let _ = tb_menu.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(popover) = self.widget_popover.window {
            let _ = popover.update(cx, |view, _win, cx| view.set_language(language, cx));
        }
        if let Some(bar) = self.toolbar.bar_window {
            let _ = bar.update(cx, |view, _win, cx| {
                view.set_language(language, cx);
            });
        }
        if let Some(toast) = self.fullscreen_ui.toast_window {
            let mut new_w = None;
            let _ = toast.update(cx, |view, win, cx| {
                new_w = Some(view.set_language(language, win, cx));
            });
            if let Some(w) = new_w {
                self.fullscreen_ui.toast_width_px = w;
            }
        }
        self.sync_window_title(window);
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(super) fn set_find_bar_position(
        &mut self,
        position: vetra_core::FindBarPosition,
        cx: &mut Context<Self>,
    ) {
        if self.settings.find_bar_position == position {
            return;
        }
        self.settings.find_bar_position = position;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_find_in_page_toggle_on_shortcut(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.find_in_page_toggle_on_shortcut == enabled {
            return;
        }
        self.settings.find_in_page_toggle_on_shortcut = enabled;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn reset_find_in_page_settings(&mut self, cx: &mut Context<Self>) {
        let defaults = vetra_core::AppSettings::default();
        if self.settings.find_bar_position == defaults.find_bar_position
            && self.settings.find_in_page_toggle_on_shortcut
                == defaults.find_in_page_toggle_on_shortcut
        {
            return;
        }
        self.settings.find_bar_position = defaults.find_bar_position;
        self.settings.find_in_page_toggle_on_shortcut = defaults.find_in_page_toggle_on_shortcut;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_address_bar_history_suggestions(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.address_bar_history_suggestions == enabled {
            return;
        }
        self.settings.address_bar_history_suggestions = enabled;
        if !enabled
            && !self.settings.address_bar_bookmark_suggestions
            && !self.search_suggestions_enabled_for_window()
        {
            self.close_address_suggestions(false, cx);
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_address_bar_bookmark_suggestions(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.address_bar_bookmark_suggestions == enabled {
            return;
        }
        self.settings.address_bar_bookmark_suggestions = enabled;
        if !enabled
            && !self.settings.address_bar_history_suggestions
            && !self.search_suggestions_enabled_for_window()
        {
            self.close_address_suggestions(false, cx);
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_address_bar_inline_autocomplete(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.address_bar_inline_autocomplete == enabled {
            return;
        }
        self.settings.address_bar_inline_autocomplete = enabled;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_url_part_display_mode(
        &mut self,
        part: vetra_core::UrlPart,
        mode: vetra_core::UrlPartDisplayMode,
        cx: &mut Context<Self>,
    ) {
        if self.settings.url_display.mode(part) == mode {
            return;
        }
        self.settings.url_display.set_mode(part, mode);
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn reset_url_parts(&mut self, cx: &mut Context<Self>) {
        let defaults = vetra_core::UrlDisplaySettings::default();
        if self.settings.url_display == defaults {
            return;
        }
        self.settings.url_display = defaults;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn reset_tabs_startup_settings(&mut self, cx: &mut Context<Self>) {
        let defaults = vetra_core::AppSettings::default();
        if self.settings.restore_previous_tabs == defaults.restore_previous_tabs
            && self.settings.unload_background_tabs_on_startup
                == defaults.unload_background_tabs_on_startup
        {
            return;
        }
        self.settings.restore_previous_tabs = defaults.restore_previous_tabs;
        self.settings.unload_background_tabs_on_startup =
            defaults.unload_background_tabs_on_startup;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn reset_tabs_background_settings(&mut self, cx: &mut Context<Self>) {
        let defaults = vetra_core::AppSettings::default();
        if self.settings.defer_background_tab_media == defaults.defer_background_tab_media
            && self.settings.idle_unload_timeout == defaults.idle_unload_timeout
            && self.settings.auto_load_unloaded_tabs == defaults.auto_load_unloaded_tabs
        {
            return;
        }
        self.settings.defer_background_tab_media = defaults.defer_background_tab_media;
        self.settings.idle_unload_timeout = defaults.idle_unload_timeout;
        self.settings.auto_load_unloaded_tabs = defaults.auto_load_unloaded_tabs;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn reset_tabs_closing_settings(&mut self, cx: &mut Context<Self>) {
        let defaults = vetra_core::AppSettings::default();
        if self.settings.prefer_related_tab_on_close == defaults.prefer_related_tab_on_close
            && self.settings.close_tab_activation == defaults.close_tab_activation
        {
            return;
        }
        self.settings.prefer_related_tab_on_close = defaults.prefer_related_tab_on_close;
        self.settings.close_tab_activation = defaults.close_tab_activation;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_address_bar_search_suggestions(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.address_bar_search_suggestions == enabled {
            return;
        }
        self.settings.address_bar_search_suggestions = enabled;
        if !enabled {
            self.cancel_pending_search_suggestions();
            if !self.settings.address_bar_history_suggestions
                && !self.settings.address_bar_bookmark_suggestions
            {
                self.close_address_suggestions(false, cx);
            }
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_address_bar_search_suggestions_in_anonymous(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.address_bar_search_suggestions_in_anonymous == enabled {
            return;
        }
        self.settings.address_bar_search_suggestions_in_anonymous = enabled;
        if !enabled && self.is_anonymous {
            self.cancel_pending_search_suggestions();
            if !self.settings.address_bar_history_suggestions
                && !self.settings.address_bar_bookmark_suggestions
            {
                self.close_address_suggestions(false, cx);
            }
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_animations(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.animations == enabled {
            return;
        }
        self.settings.animations = enabled;
        self.engine.set_animations_enabled(enabled);
        self.persist_and_sync_settings(cx);
        if !enabled {
            self.tab_strip.opening_tabs.clear();
            self.tab_strip.closing_tabs.clear();
            self.tab_strip.slide_offsets.clear();
            self.tab_strip.extra_width = ToolbarSlideOffset::default();
            self.tab_strip.slide_last_step = None;
            self.tab_strip.fade_ghosts.clear();
            self.tab_strip.item_fade_in.clear();
            self.fullscreen_ui.chrome_reveal_started_at = None;
        }
        cx.set_reduce_motion(should_reduce_motion(&self.settings));
        cx.notify();
    }

    pub(super) fn set_system_window_frame(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.system_window_frame == enabled {
            return;
        }
        self.settings.system_window_frame = enabled;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn settings_require_restart(&self) -> bool {
        let mut startup = self.settings.clone();
        startup.system_window_frame = self.startup_system_window_frame;
        self.settings.requires_restart_vs(&startup)
    }

    pub(super) fn handle_window_close_requested(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (regular_open_count, exiting_all) = {
            let hub = self.window_hub.borrow();
            (
                hub.windows
                    .iter()
                    .filter(|w| !w.is_popup && !w.is_anonymous)
                    .count(),
                hub.exiting_all,
            )
        };
        if self.close_confirm.confirmed_single_window_close || exiting_all {
            self.close_close_confirm_dialog(cx);
            self.prepare_for_window_close(window, cx);
            true
        } else if !self.is_popup_window && !self.is_anonymous && regular_open_count > 1 {
            self.open_close_confirm_dialog(window, cx);
            false
        } else if self.has_close_guarded_tabs() {
            let all_tabs = ordered_tabs_for_window_close(&self.state.tabs, self.state.active_tab);
            self.begin_close_batch(all_tabs, CloseBatchKind::CloseWindow, cx);
            false
        } else {
            self.close_close_confirm_dialog(cx);
            self.prepare_for_window_close(window, cx);
            true
        }
    }

    pub(super) fn prepare_for_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.startup_load_queue.borrow_mut().clear();
        self.close_address_suggestions(true, cx);
        self.close_permission_prompt_popup(true, cx);
        self.close_js_dialog_immediately(cx);
        self.close_find_bar_immediately(cx);
        self.close_blocked_popups_popup(true, cx);
        self.close_site_info_popup(true, cx);
        self.close_certificate_modal_immediately(cx);
        if self.internal_pages.settings_slider_dragging {
            self.internal_pages.settings_slider_dragging = false;
            self.flush_settings_now();
        }
        self.refresh_tracked_window_placement(window, cx);
        self.close_confirm.active_popup_hwnds.clear();
        self.close_menu_popup(true, cx);
        self.close_tab_context_menu(true, cx);
        self.close_nav_history_menu(true, cx);
        self.close_toolbar_context_menu(true, cx);
        self.close_fullscreen_toast(cx);
        self.close_page_context_menu(false, cx);
        if self.toolbar.customize_active {
            self.cancel_customize_toolbar(cx);
        }
        self.close_customize_toolbar_bar(cx);
        self.close_side_panel_overlays(cx);
        let close_now = Instant::now();
        let mine = self.current_window_session();
        let defer_favicon_disk_flush = {
            let mut hub = self.window_hub.borrow_mut();
            hub.update_window_snapshot(self.host_id, mine);
            hub.exiting_all || hub.windows.len() <= 1
        };
        if defer_favicon_disk_flush {
            if self.favicons.dirty_since.take().is_some() {
                self.stage_unsaved_favicons_snapshot(close_now);
            }
        } else {
            self.sync_favicons_persistence(close_now, true);
        }
    }

    pub(super) fn open_new_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_window_with_urls(
            vec![InternalPage::NewTab.url().to_string()],
            true,
            true,
            Some(window),
            cx,
        );
    }

    pub(super) fn open_new_anonymous_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_new_regular_window(
            None,
            vec![InternalPage::NewTab.url().to_string()],
            true,
            true,
            true,
            Some(window),
            cx,
        );
    }

    pub(super) fn open_new_window_with_urls(
        &mut self,
        initial_urls: Vec<String>,
        focus_window: bool,
        focus_address_bar: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.open_new_regular_window(
            None,
            initial_urls,
            focus_window,
            focus_address_bar,
            false,
            window,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "window opener forwards hub handles, initial URL, bounds, and placement flags"
    )]
    pub(super) fn open_new_regular_window(
        &mut self,
        adopted_tab: Option<(Tab, bool)>,
        initial_urls: Vec<String>,
        focus_window: bool,
        focus_address_bar: bool,
        is_anonymous: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let Some(win) = window {
            self.refresh_tracked_window_placement(win, cx);
        }
        let background_test = is_background_test_mode();
        let persist_window_test = is_persist_window_test_mode();
        let resolved_initial_window = if background_test && !persist_window_test {
            ResolvedInitialWindow {
                window_bounds: WindowBounds::Windowed(bounds(
                    point(px(-10_000.0), px(-10_000.0)),
                    size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
                )),
                display_id: None,
                minimized: false,
            }
        } else {
            let base_placement = if self.is_popup_window {
                self.window_hub.borrow().last_regular_window_placement()
            } else {
                self.session.tracked_window_placement.clone()
            };
            let cascaded = cascade_window_placement(base_placement.as_ref());
            resolve_initial_window_for_app(cascaded.as_ref(), cx)
        };
        let hub = self.window_hub.clone();
        open_browser_window(
            &hub,
            OpenBrowserWindowSpec {
                restored_window: None,
                adopted_tab,
                initial_urls,
                resolved_initial_window,
                background_test,
                persist_window_test,
                focus_window: focus_window && !background_test,
                paint_immediately: !background_test,
                focus_after_restart: false,
                focus_address_bar,
                is_popup_window: false,
                is_anonymous,
                defer_show: false,
            },
            cx,
        )
        .detach();
    }

    pub(super) fn exit_all_windows(
        &mut self,
        restart: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = {
            let mut hub = self.window_hub.borrow_mut();
            if hub.exiting_all || hub.exit_all_batch.is_some() {
                false
            } else {
                let mut remaining_hosts = std::collections::VecDeque::new();
                // Check the initiating window first, then the remaining open windows in order.
                remaining_hosts.push_back(self.host_id);
                for entry in &hub.windows {
                    if entry.host_id != self.host_id {
                        remaining_hosts.push_back(entry.host_id);
                    }
                }
                hub.exit_all_batch = Some(ExitAllBatch {
                    restart,
                    waiting_host: None,
                    remaining_hosts,
                    approved_hosts: Vec::new(),
                });
                true
            }
        };
        if !start {
            return;
        }
        self.close_close_confirm_dialog(cx);
        self.advance_exit_all_batch(cx);
    }

    pub(super) fn on_window_exit_approved(&mut self, cx: &mut Context<Self>) {
        let matches = {
            let mut hub = self.window_hub.borrow_mut();
            if let Some(batch) = hub.exit_all_batch.as_mut()
                && batch.waiting_host == Some(self.host_id)
            {
                batch.waiting_host = None;
                batch.approved_hosts.push(self.host_id);
                true
            } else {
                false
            }
        };
        if matches {
            self.advance_exit_all_batch(cx);
        }
    }

    pub(super) fn cancel_exit_all_batch(&mut self, cx: &mut Context<Self>) {
        let handles: Vec<WindowHandle<VetraWindow>> = {
            let mut hub = self.window_hub.borrow_mut();
            let Some(batch) = hub.exit_all_batch.take() else {
                return;
            };
            hub.windows
                .iter()
                .filter(|entry| {
                    entry.host_id != self.host_id
                        && (batch.approved_hosts.contains(&entry.host_id)
                            || batch.waiting_host == Some(entry.host_id))
                })
                .map(|entry| entry.handle)
                .collect()
        };
        self.release_exit_approved_tabs();
        if !handles.is_empty() {
            cx.spawn(async move |_, cx| {
                for handle in handles {
                    let _ = handle.update(cx, |view, _, _| {
                        view.release_exit_approved_tabs();
                    });
                }
            })
            .detach();
        }
    }

    fn advance_exit_all_batch(&mut self, cx: &mut Context<Self>) {
        loop {
            let next_entry = {
                let mut hub = self.window_hub.borrow_mut();
                let (waiting, next_host) = match hub.exit_all_batch.as_mut() {
                    Some(batch) if batch.waiting_host.is_some() => (true, None),
                    Some(batch) => (false, batch.remaining_hosts.pop_front()),
                    None => return,
                };
                if waiting {
                    return;
                }
                let Some(next_host) = next_host else {
                    let restart = hub.exit_all_batch.take().is_some_and(|b| b.restart);
                    drop(hub);
                    self.perform_exit_all_now(restart, cx);
                    return;
                };
                let handle = hub
                    .windows
                    .iter()
                    .find(|entry| entry.host_id == next_host)
                    .map(|entry| entry.handle);
                if let Some(handle) = handle {
                    if let Some(batch) = hub.exit_all_batch.as_mut() {
                        batch.waiting_host = Some(next_host);
                    }
                    Some((next_host, handle))
                } else {
                    None
                }
            };
            let Some((next_host, handle)) = next_entry else {
                continue;
            };
            if next_host == self.host_id {
                let all_tabs =
                    ordered_tabs_for_window_close(&self.state.tabs, self.state.active_tab);
                self.begin_close_batch(all_tabs, CloseBatchKind::ExitApproval, cx);
                return;
            }
            let hub_for_next = self.window_hub.clone();
            let weak_self = cx.entity().downgrade();
            cx.spawn(async move |_, cx| {
                let updated = handle.update(cx, |view, _, cx| {
                    let all_tabs =
                        ordered_tabs_for_window_close(&view.state.tabs, view.state.active_tab);
                    view.begin_close_batch(all_tabs, CloseBatchKind::ExitApproval, cx);
                });
                if updated.is_err() {
                    let mut hub = hub_for_next.borrow_mut();
                    if let Some(batch) = hub.exit_all_batch.as_mut()
                        && batch.waiting_host == Some(next_host)
                    {
                        batch.waiting_host = None;
                    }
                    drop(hub);
                    let _ = weak_self.update(cx, |this, cx| {
                        this.advance_exit_all_batch(cx);
                    });
                }
            })
            .detach();
            return;
        }
    }

    fn perform_exit_all_now(&mut self, restart: bool, cx: &mut Context<Self>) {
        let already_exiting = {
            let mut hub = self.window_hub.borrow_mut();
            if hub.exiting_all {
                true
            } else {
                hub.exiting_all = true;
                hub.acquire_shutdown_guard();
                false
            }
        };
        if already_exiting {
            return;
        }
        if restart {
            self.restart_requested.store(true, Ordering::Release);
        }
        self.close_close_confirm_dialog(cx);
        let all_windows: Vec<(EngineHostId, WindowHandle<VetraWindow>)> = {
            let hub = self.window_hub.borrow();
            hub.windows
                .iter()
                .map(|entry| (entry.host_id, entry.handle))
                .collect()
        };
        let hub_for_exit = self.window_hub.clone();
        cx.spawn(async move |_, cx| {
            let mut snapshots = Vec::with_capacity(all_windows.len());
            let mut hwnds_to_hide = Vec::with_capacity(all_windows.len());
            for (hid, handle) in &all_windows {
                if let Ok((hwnd_raw, snap)) = handle.update(cx, |view, win, cx| {
                    view.close_confirm.exit_approved_tabs.clear();
                    view.prepare_for_window_close(win, cx);
                    (
                        view.window_hwnd.load(Ordering::Relaxed),
                        view.current_window_session(),
                    )
                }) {
                    if hwnd_raw != 0 {
                        hwnds_to_hide.push(hwnd_raw);
                    }
                    snapshots.push((*hid, snap));
                }
            }
            for &hwnd_raw in &hwnds_to_hide {
                quiesce_removed_gpui_hwnd(hwnd_raw);
                hide_window_immediately_for_exit(hwnd_raw);
            }
            {
                let mut hub = hub_for_exit.borrow_mut();
                hub.save_updated_snapshots(snapshots);
            }
            for (_, handle) in all_windows {
                let _ = handle.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            }
        })
        .detach();
    }

    pub(super) fn exit_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.exit_all_windows(false, window, cx);
    }

    pub(super) fn restart_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_settings_now();
        self.exit_all_windows(true, window, cx);
    }

    pub(super) fn set_restore_previous_tabs(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.restore_previous_tabs == enabled {
            return;
        }
        self.settings.restore_previous_tabs = enabled;
        self.persist_and_sync_settings(cx);
        if enabled {
            self.sync_session_persistence(Instant::now(), true);
        }
        cx.notify();
    }

    pub(super) fn set_unload_background_tabs_on_startup(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.unload_background_tabs_on_startup == enabled {
            return;
        }
        self.settings.unload_background_tabs_on_startup = enabled;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_defer_background_tab_media(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.defer_background_tab_media == enabled {
            return;
        }
        self.settings.defer_background_tab_media = enabled;
        self.engine.set_defer_background_tab_media(enabled);
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_auto_load_unloaded_tabs(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.auto_load_unloaded_tabs == enabled {
            return;
        }
        self.settings.auto_load_unloaded_tabs = enabled;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_tab_audio_icon_position(
        &mut self,
        position: TabAudioIconPosition,
        cx: &mut Context<Self>,
    ) {
        if self.settings.tab_audio_icon_position == position {
            return;
        }
        self.settings.tab_audio_icon_position = position;
        self.persist_and_sync_settings(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn toggle_vertical_new_tab_show_label(&mut self, cx: &mut Context<Self>) {
        self.push_customize_undo();
        self.settings.vertical_new_tab_show_label = !self.settings.vertical_new_tab_show_label;
        self.persist_and_sync_settings(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    pub(super) fn set_idle_unload_timeout(
        &mut self,
        timeout: IdleUnloadTimeout,
        cx: &mut Context<Self>,
    ) {
        if self.settings.idle_unload_timeout == timeout {
            return;
        }
        self.settings.idle_unload_timeout = timeout;
        self.state.unload_policy = resolve_effective_unload_policy(timeout);
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_prefer_related_tab_on_close(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings.prefer_related_tab_on_close == enabled {
            return;
        }
        self.settings.prefer_related_tab_on_close = enabled;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_close_tab_activation(
        &mut self,
        mode: vetra_core::CloseTabActivation,
        cx: &mut Context<Self>,
    ) {
        if self.settings.close_tab_activation == mode {
            return;
        }
        self.settings.close_tab_activation = mode;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn close_tab_policy(&self) -> vetra_core::CloseTabPolicy {
        vetra_core::CloseTabPolicy {
            auto_load_unloaded: self.settings.auto_load_unloaded_tabs,
            prefer_related: self.settings.prefer_related_tab_on_close,
            fallback: self.settings.close_tab_activation,
        }
    }

    pub(super) fn set_alt_click_toggle_tab_load(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.alt_click_toggle_tab_load == enabled {
            return;
        }
        self.settings.alt_click_toggle_tab_load = enabled;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_middle_click_close_tab(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.middle_click_close_tab == enabled {
            return;
        }
        self.settings.middle_click_close_tab = enabled;
        if !enabled {
            self.tab_context_menu.middle_pressed_tab = None;
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_tab_drag_reorder(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.tab_drag_reorder == enabled {
            return;
        }
        self.settings.tab_drag_reorder = enabled;
        if !enabled && self.tab_strip.drag.is_some() {
            self.finish_tab_drag(cx);
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_tab_bar_wheel_scroll(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.tab_bar_wheel_scroll == enabled {
            return;
        }
        self.settings.tab_bar_wheel_scroll = enabled;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn set_tab_min_width(
        &mut self,
        width_px: u16,
        is_dragging: bool,
        cx: &mut Context<Self>,
    ) {
        let floor_px = resolve_theme_min_tab_width_px(&self.stylesheet);
        let prev = (self.settings.tab_min_width, self.settings.tab_max_width_px);
        self.settings
            .set_tab_min_width_with_floor_px(width_px, floor_px);
        let changed = (self.settings.tab_min_width, self.settings.tab_max_width_px) != prev;
        self.internal_pages.settings_slider_dragging = is_dragging;
        if is_dragging {
            if changed {
                self.broadcast_settings_to_sibling_windows(cx);
            }
        } else {
            self.persist_and_sync_settings(cx);
        }
        if changed {
            self.sync_widget_popover_settings(cx);
        }
        if changed || !is_dragging {
            cx.notify();
        }
    }

    pub(super) fn set_tab_max_width(
        &mut self,
        width_px: u16,
        is_dragging: bool,
        cx: &mut Context<Self>,
    ) {
        let floor_px = resolve_theme_min_tab_width_px(&self.stylesheet);
        let prev = (self.settings.tab_min_width, self.settings.tab_max_width_px);
        self.settings
            .set_tab_max_width_with_floor_px(width_px, floor_px);
        let changed = (self.settings.tab_min_width, self.settings.tab_max_width_px) != prev;
        self.internal_pages.settings_slider_dragging = is_dragging;
        if is_dragging {
            if changed {
                self.broadcast_settings_to_sibling_windows(cx);
            }
        } else {
            self.persist_and_sync_settings(cx);
        }
        if changed {
            self.sync_widget_popover_settings(cx);
        }
        if changed || !is_dragging {
            cx.notify();
        }
    }

    pub(super) fn step_tab_bar_scroll(
        &mut self,
        delta_px: f32,
        max_scroll_px: f32,
        cx: &mut Context<Self>,
    ) {
        let max_s = max_scroll_px.max(0.0);
        if max_s <= 0.5 {
            return;
        }
        let actual_left = (-f32::from(self.tab_strip.scroll.offset().x)).clamp(0.0, max_s);
        let base = {
            let s = self.tab_strip.smooth_scroll.borrow();
            if s.active {
                s.target_top_px
            } else {
                actual_left
            }
        };
        let next_target = (base + delta_px).clamp(0.0, max_s);
        let reduce = should_reduce_motion(&self.settings);
        let out = self.tab_strip.smooth_scroll.borrow_mut().animate_to_target(
            next_target,
            actual_left,
            max_s,
            reduce,
        );
        if reduce {
            self.tab_strip.scroll.set_offset(point(px(-out), px(0.0)));
        }
        cx.notify();
    }

    pub(super) fn start_tab_bar_scroll_hold(
        &mut self,
        direction: f32,
        initial_step_px: f32,
        max_scroll_px: f32,
        cx: &mut Context<Self>,
    ) {
        *self.tab_strip.scroll_hold_task.borrow_mut() = None;
        self.step_tab_bar_scroll(direction * initial_step_px, max_scroll_px, cx);

        let repeat_step = (initial_step_px * 0.55).max(48.0);
        let exec = cx.background_executor().clone();
        *self.tab_strip.scroll_hold_task.borrow_mut() = Some(cx.spawn(async move |weak, cx| {
            exec.timer(TAB_SCROLL_HOLD_INITIAL_DELAY).await;
            loop {
                let keep_holding = weak
                    .update(cx, |this, cx| {
                        let live_max = f32::from(this.tab_strip.scroll.max_offset().x)
                            .max(max_scroll_px)
                            .max(0.0);
                        this.step_tab_bar_scroll(direction * repeat_step, live_max, cx);
                    })
                    .is_ok();
                if !keep_holding {
                    break;
                }
                exec.timer(TAB_SCROLL_HOLD_REPEAT_INTERVAL).await;
            }
        }));
    }

    pub(super) fn reveal_settings_file(&self, cx: &mut App) {
        let resolved = prepare_settings_file_for_reveal(&self.config.settings_path, &self.settings);
        if resolved.exists() {
            cx.reveal_path(&resolved);
        } else if let Some(parent) = resolved.parent() {
            cx.open_with_system(parent);
        }
    }

    pub(super) fn open_profile_directory(&self, cx: &mut App) {
        if let Some(dir) =
            resolve_profile_dir_path(&self.config.theme_path, &self.config.settings_path)
        {
            let _ = std::fs::create_dir_all(&dir);
            let _ = vetra_core::ensure_user_theme_file(&self.config.theme_path);
            let _ = vetra_core::ensure_user_script_file(&self.config.script_path);
            cx.open_with_system(&dir);
        }
    }

    pub(super) fn sync_active_settings_view(&mut self, active_section: SettingsSection) {
        let Some(active_id) = self.state.active_tab else {
            return;
        };
        let catalog = &self.settings.search_engines;
        let language = self.settings.language;
        let st = self
            .internal_pages
            .settings_tabs
            .entry(active_id)
            .or_insert_with(|| {
                SettingsTabState::new(active_section, catalog, language, Instant::now())
            });
        let changed = reconcile_settings_tab_section(
            &mut st.last_section,
            active_section,
            &mut self.select_state,
            &mut st.shortcut_edit,
            &st.settings_scroll,
            &st.settings_smooth_scroll,
        );
        if !changed {
            return;
        }
        st.link_click_edit = LinkClickEditState::Idle;
        st.settings_search.blur();
        if !st.settings_search.input.is_empty() {
            st.settings_search.input.set_text("");
        }
        st.sites_settings_ui.blur();
        st.search_engine_editor.cancel_or_revert(catalog, language);
        st.search_engine_list_smooth_scroll
            .borrow_mut()
            .sync_direct(0.0);
        st.search_engine_list_scroll
            .set_offset(point(px(0.0), px(0.0)));
        if active_section == SettingsSection::Search {
            self.favicons.failed_standalone.clear();
        }
    }
}
