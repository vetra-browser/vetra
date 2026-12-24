use super::*;

pub(super) fn is_alt_only_modifier(modifiers: &gpui::Modifiers) -> bool {
    modifiers.alt && !modifiers.control && !modifiers.shift && !modifiers.platform
}

impl VetraWindow {
    pub(super) fn sync_active_tab_with_engine(&mut self) {
        sync_active_tab_to_engine(
            &self.state,
            self.engine.as_ref(),
            *self.host_attached.borrow(),
        );
    }

    pub(super) fn activate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.activate_tab_with_load_policy(id, self.settings.auto_load_unloaded_tabs, cx);
    }

    pub(super) fn activate_tab_with_load_policy(
        &mut self,
        id: TabId,
        auto_load_unloaded: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        if self.active_close_batch.as_ref().is_some_and(|b| {
            b.kind == CloseBatchKind::AutoUnloadIdleTabs
                && (b.waiting_tab == Some(id)
                    || b.remaining.contains(&id)
                    || b.approved.contains(&id))
        }) {
            self.cancel_close_batch(cx);
        }
        let outcome = TabSwitchCtx {
            state: &mut self.state,
            select_state: &mut self.select_state,
            address_input: &mut self.address.input,
            address_focused: &mut self.address.focused,
            address_dragging: &mut self.address.dragging,
            pending_reveal_tab: &self.pending_reveal_tab,
            engine: self.engine.as_ref(),
            host_attached: *self.host_attached.borrow(),
            script_engine: &mut self.script_engine,
        }
        .activate_with_policy(id, auto_load_unloaded);
        if outcome.switched {
            self.shortcut_edit = ShortcutEditState::Idle;
            self.reconcile_content_fullscreen_with_active_tab();
            if self
                .state
                .active_tab()
                .is_some_and(|t| t.internal_page() == Some(InternalPage::NewTab))
            {
                self.pending_focus_address_bar = true;
            }
            if !outcome.script_commands.is_empty() {
                self.apply_script_commands(outcome.script_commands);
            }
            self.sync_session_persistence(Instant::now(), false);
        }
        if outcome.needs_notify {
            cx.notify();
        }
    }

    pub(super) fn record_closing_tab(&mut self, id: TabId) {
        if !self.settings.animations {
            self.opening_tabs.remove(&id);
            self.tab_widths.borrow_mut().remove(&id);
            return;
        }
        if let Some((idx, tab)) = self.state.tabs.iter().enumerate().find(|(_, t)| t.id == id) {
            let is_active = self.state.active_tab == Some(id);
            let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
            let classes = tab_css_classes(tab, is_active);
            let leading = resolve_tab_leading_visual(tab, self.tab_favicons.contains_key(&id));
            let favicon = self.tab_favicons.get(&id).cloned();
            let favicon_opacity = self.tab_favicon_opacity.borrow().get(&id).map_or(
                if is_unloaded {
                    TAB_UNLOADED_FAVICON_OPACITY
                } else {
                    1.0
                },
                |s| s.current_opacity(),
            );
            let initial_width_px = self
                .tab_widths
                .borrow()
                .get(&id)
                .copied()
                .unwrap_or(self.settings.tab_max_width_px as f32)
                .max(36.0);
            let gap_px = self
                .stylesheet
                .resolve(Some("tab-bar"), &[])
                .gap
                .unwrap_or(6.0);

            if self.closing_tabs.len() >= MAX_CLOSING_TAB_GHOSTS {
                self.closing_tabs.remove(0);
            }
            let audio_glyph = tab
                .shows_audio_indicator()
                .then_some(if tab.is_audio_muted {
                    IconGlyph::VolumeOff
                } else {
                    IconGlyph::Volume2
                });
            self.closing_tabs.push(ClosingTabVisual {
                ghost: ClosingTabGhost {
                    id,
                    visual_index: idx,
                    initial_width_px,
                    gap_px,
                    started_at: Instant::now(),
                },
                title: tab.title.clone(),
                classes,
                favicon_opacity,
                leading,
                favicon,
                audio_glyph,
                audio_position: self.settings.tab_audio_icon_position,
            });
        }
        self.opening_tabs.remove(&id);
        self.tab_widths.borrow_mut().remove(&id);
    }

    pub(super) fn toggle_tab_mute(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(muted) = self.state.toggle_tab_audio_muted(tab_id) else {
            return;
        };
        let _ = self.engine.set_tab_audio_muted(tab_id, muted);
        debug!(?tab_id, muted, "Toggled tab audio mute");
        cx.notify();
    }

    pub(super) fn open_new_tab(&mut self, url: String, cx: &mut Context<Self>) {
        self.open_new_tab_after(None, url, cx);
    }

    pub(super) fn open_new_tab_before(
        &mut self,
        before_id: Option<TabId>,
        url: String,
        cx: &mut Context<Self>,
    ) {
        let id = self.state.open_tab_before(before_id, url, false);
        if self.settings.animations {
            self.opening_tabs.insert(id, None);
        }
        self.activate_tab_with_load_policy(id, true, cx);
    }

    pub(super) fn open_new_tab_after(
        &mut self,
        after_id: Option<TabId>,
        url: String,
        cx: &mut Context<Self>,
    ) {
        let id = self.state.open_tab_after(after_id, url, false);
        if self.settings.animations {
            self.opening_tabs.insert(id, None);
        }
        self.activate_tab_with_load_policy(id, true, cx);
    }

    pub(super) fn duplicate_tab_ui(&mut self, source_id: TabId, cx: &mut Context<Self>) {
        let Some(new_id) = self.state.duplicate_tab(source_id, false) else {
            return;
        };
        if self
            .state
            .tabs
            .iter()
            .find(|t| t.id == new_id)
            .is_some_and(|t| t.is_audio_muted)
        {
            let _ = self.engine.set_tab_audio_muted(new_id, true);
        }
        if let Some(existing_favicon) = self.tab_favicons.get(&source_id).cloned() {
            self.tab_favicons.insert(new_id, existing_favicon);
            self.tab_favicon_opacity.borrow_mut().insert(
                new_id,
                TabFaviconOpacityState::new_settled(false, Instant::now()),
            );
        }
        if self.settings.animations {
            self.opening_tabs.insert(new_id, None);
        }
        self.activate_tab_with_load_policy(new_id, true, cx);
    }

    pub(super) fn flush_closed_tabs_to_hub(&mut self) {
        if self.state.closed_tabs.is_empty() {
            return;
        }
        let mut hub = self.window_hub.borrow_mut();
        for closed in self.state.closed_tabs.drain(..) {
            hub.recently_closed.push_tab(closed);
        }
    }

    pub(super) fn reopen_closed_tab_ui(&mut self, cx: &mut Context<Self>) {
        let entry = self.window_hub.borrow_mut().recently_closed.pop();
        let Some(entry) = entry else {
            return;
        };
        match entry {
            RecentlyClosedEntry::Tab(closed) => {
                let new_id = self.state.restore_closed_tab(closed, false);
                if self
                    .state
                    .tabs
                    .iter()
                    .find(|t| t.id == new_id)
                    .is_some_and(|t| t.is_audio_muted)
                {
                    let _ = self.engine.set_tab_audio_muted(new_id, true);
                }
                if let Some(png) = self
                    .state
                    .tabs
                    .iter()
                    .find(|t| t.id == new_id)
                    .and_then(|t| t.favicon_png.clone())
                    && let Some(render_img) = decode_favicon_render_image(&png, cx)
                {
                    self.tab_favicons.insert(new_id, render_img);
                    self.tab_favicon_opacity.borrow_mut().insert(
                        new_id,
                        TabFaviconOpacityState::new_settled(false, Instant::now()),
                    );
                }
                if self.settings.animations {
                    self.opening_tabs.insert(new_id, None);
                }
                self.activate_tab_with_load_policy(new_id, true, cx);
            }
            RecentlyClosedEntry::Window(snapshot) => {
                let background_test = is_background_test_mode();
                let persist_window_test = is_persist_window_test_mode();
                let mut snapshot = snapshot;
                if let Some(ref mut placement) = snapshot.window {
                    placement.minimized = false;
                    placement.z_order = None;
                }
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
                    resolve_initial_window_for_app(snapshot.window.as_ref(), cx)
                };
                let hub = self.window_hub.clone();
                open_browser_window(
                    hub,
                    Some(snapshot),
                    vec![InternalPage::NewTab.url().to_string()],
                    resolved_initial_window,
                    background_test,
                    persist_window_test,
                    !background_test,
                    !background_test,
                    false,
                    false,
                    cx,
                )
                .detach();
            }
        }
    }

    pub(super) fn reload_or_load_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some((is_internal, is_unloaded, url)) =
            self.state.tabs.iter().find(|t| t.id == tab_id).map(|t| {
                (
                    t.is_internal(),
                    t.lifecycle == TabLifecycle::Unloaded,
                    t.url.clone(),
                )
            })
        else {
            return;
        };
        if is_internal {
            return;
        }
        let is_active = self.state.active_tab == Some(tab_id);
        if is_active && self.settings.animations {
            self.reload_spin_nonce = self.reload_spin_nonce.wrapping_add(1);
            self.reload_last_anim
                .set(ReloadIconAnim::Spin(self.reload_spin_nonce));
        }
        if let Some(slot) = self.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        if is_unloaded {
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.begin_engine_session();
            }
            let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
            for dead_id in evicted {
                self.fullscreen.forget_tab(dead_id);
                let _ = self.engine.unload_tab(dead_id);
            }
            if is_active {
                self.sync_active_tab_with_engine();
            } else if *self.host_attached.borrow() {
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
            }
        } else {
            self.record_or_redirect_tab_visit(tab_id, &url, Instant::now());
            let _ = self.engine.reload(tab_id);
        }
        cx.notify();
    }

    pub(super) fn stop_tab_loading(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.state.tab_mut(tab_id) else {
            return;
        };
        if tab.is_internal() || tab.lifecycle == TabLifecycle::Unloaded {
            return;
        }
        if tab.is_loading {
            tab.is_loading = false;
            debug!(?tab_id, "Stopped tab loading");
        }
        let _ = self.engine.stop_load(tab_id);
        cx.notify();
    }

    pub(super) fn unload_single_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let can_unload = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded);
        if !can_unload {
            return;
        }
        self.begin_close_batch(vec![tab_id], CloseBatchKind::UnloadTabs, cx);
    }

    pub(super) fn toggle_tab_loaded(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some((is_internal, is_unloaded)) = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| (t.is_internal(), t.lifecycle == TabLifecycle::Unloaded))
        else {
            return;
        };
        if is_internal {
            return;
        }
        if is_unloaded {
            self.reload_or_load_tab(tab_id, cx);
        } else {
            self.unload_single_tab(tab_id, cx);
        }
    }

    pub(super) fn unload_other_tabs_ui(&mut self, keep_id: TabId, cx: &mut Context<Self>) {
        let victims: Vec<TabId> = self
            .state
            .tabs
            .iter()
            .filter(|t| {
                t.id != keep_id && !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded
            })
            .map(|t| t.id)
            .collect();
        if victims.is_empty() {
            return;
        }
        self.begin_close_batch(victims, CloseBatchKind::UnloadTabs, cx);
    }

    pub(super) fn finalize_unload_batch_tabs(
        &mut self,
        ids: &[TabId],
        restore_active: Option<TabId>,
        is_auto: bool,
        cx: &mut Context<Self>,
    ) {
        let mut unloaded = Vec::new();
        for &id in ids {
            if is_auto && self.state.active_tab == Some(id) {
                self.engine.cancel_close_tab(id);
                continue;
            }
            if self.state.unload_tab(id) {
                self.fullscreen.forget_tab(id);
                let _ = self.engine.unload_tab(id);
                unloaded.push(id);
            }
        }
        if unloaded.is_empty() {
            return;
        }
        let restore_target = restore_active
            .filter(|id| !unloaded.contains(id) && self.state.tabs.iter().any(|t| t.id == *id));
        if !is_auto && let Some(target) = restore_target {
            if self.state.active_tab != Some(target) {
                self.activate_tab(target, cx);
            }
        } else if self
            .state
            .active_tab
            .is_some_and(|active| unloaded.contains(&active))
        {
            self.reconcile_content_fullscreen_with_active_tab();
            self.sync_active_tab_with_engine();
        }
        if is_auto {
            debug!(
                count = unloaded.len(),
                ids = ?unloaded,
                "Auto-unloaded idle tabs"
            );
        } else if unloaded.len() == 1 {
            debug!(tab_id = ?unloaded[0], "Manually unloaded tab");
        } else {
            debug!(count = unloaded.len(), "Manually unloaded tabs");
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(super) fn finish_bulk_close_sync(
        &mut self,
        prev_active: Option<TabId>,
        cx: &mut Context<Self>,
    ) {
        let switched = prev_active != self.state.active_tab;
        if switched {
            self.select_state.dismiss();
            self.pending_reveal_tab.set(self.state.active_tab);
            if let Some(tab) = self.state.active_tab() {
                self.address.input.set_text(address_bar_text_for_tab(tab));
                self.address.blur();
            }
            self.sync_active_tab_with_engine();
            if let Some(active_id) = self.state.active_tab
                && let Some(ref mut se) = self.script_engine
                && let Ok(cmds) = se.emit_event(BrowserEvent::TabActivated(active_id.0))
                && !cmds.is_empty()
            {
                self.apply_script_commands(cmds);
            }
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(super) fn is_live_attached_web_tab(&self, id: TabId) -> bool {
        *self.host_attached.borrow()
            && self
                .state
                .tabs
                .iter()
                .find(|t| t.id == id)
                .is_some_and(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
    }

    pub(super) fn has_live_attached_web_tabs(&self) -> bool {
        *self.host_attached.borrow()
            && self
                .state
                .tabs
                .iter()
                .any(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
    }

    pub(super) fn request_close_window(&mut self, cx: &mut Context<Self>) {
        if self
            .active_close_batch
            .as_ref()
            .is_some_and(|b| b.kind == CloseBatchKind::CloseWindow)
        {
            return;
        }
        if !self.has_live_attached_web_tabs() {
            self.confirmed_single_window_close = true;
            self.close_current_window(false, cx);
            return;
        }
        let all_tabs: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        self.begin_close_batch(all_tabs, CloseBatchKind::CloseWindow, cx);
    }

    pub(super) fn begin_close_batch(
        &mut self,
        tabs: Vec<TabId>,
        kind: CloseBatchKind,
        cx: &mut Context<Self>,
    ) {
        let mut unique = Vec::with_capacity(tabs.len());
        for id in tabs {
            if self.state.tabs.iter().any(|t| t.id == id) && !unique.contains(&id) {
                unique.push(id);
            }
        }
        if unique.is_empty() {
            if kind == CloseBatchKind::CloseWindow {
                self.confirmed_single_window_close = true;
                self.close_current_window(false, cx);
            }
            return;
        }
        // Fast path when no targeted tab can trigger `beforeunload`.
        if !unique.iter().any(|id| self.is_live_attached_web_tab(*id)) {
            match kind {
                CloseBatchKind::CloseWindow => {
                    self.confirmed_single_window_close = true;
                    self.close_current_window(false, cx);
                }
                CloseBatchKind::TabsOnly => {
                    self.finalize_close_batch_tabs(&unique, cx);
                }
                CloseBatchKind::UnloadTabs => {
                    self.finalize_unload_batch_tabs(&unique, self.state.active_tab, false, cx);
                }
                CloseBatchKind::AutoUnloadIdleTabs => {
                    self.finalize_unload_batch_tabs(&unique, None, true, cx);
                }
                CloseBatchKind::ExitApproval => {
                    self.exit_approved_tabs = unique;
                    self.on_window_exit_approved(cx);
                }
            }
            return;
        }
        // Replace any previously active batch cleanly by releasing its tabs first.
        self.cancel_close_batch(cx);
        self.active_close_batch = Some(CloseBatch {
            kind,
            waiting_tab: None,
            remaining: std::collections::VecDeque::from(unique),
            approved: Vec::new(),
            restore_active_tab: self.state.active_tab,
        });
        self.advance_close_batch(cx);
    }

    pub(super) fn advance_close_batch(&mut self, cx: &mut Context<Self>) {
        loop {
            let next = match self.active_close_batch.as_mut() {
                Some(batch) if batch.waiting_tab.is_none() => batch.remaining.pop_front(),
                _ => return,
            };
            let Some(tab_id) = next else {
                let Some(batch) = self.active_close_batch.take() else {
                    return;
                };
                match batch.kind {
                    CloseBatchKind::CloseWindow => {
                        self.confirmed_single_window_close = true;
                        self.close_current_window(false, cx);
                    }
                    CloseBatchKind::TabsOnly => {
                        self.finalize_close_batch_tabs(&batch.approved, cx);
                    }
                    CloseBatchKind::UnloadTabs => {
                        self.finalize_unload_batch_tabs(
                            &batch.approved,
                            batch.restore_active_tab,
                            false,
                            cx,
                        );
                    }
                    CloseBatchKind::AutoUnloadIdleTabs => {
                        self.finalize_unload_batch_tabs(&batch.approved, None, true, cx);
                    }
                    CloseBatchKind::ExitApproval => {
                        self.exit_approved_tabs = batch.approved;
                        self.on_window_exit_approved(cx);
                    }
                }
                return;
            };
            if !self.state.tabs.iter().any(|t| t.id == tab_id) {
                continue;
            }
            if self.is_live_attached_web_tab(tab_id) {
                if let Some(batch) = self.active_close_batch.as_mut() {
                    batch.waiting_tab = Some(tab_id);
                }
                let _ = self.engine.request_close_tab(tab_id);
                return;
            }
            if let Some(batch) = self.active_close_batch.as_mut() {
                batch.approved.push(tab_id);
            }
        }
    }

    pub(super) fn cancel_close_batch(&mut self, cx: &mut Context<Self>) {
        let Some(batch) = self.active_close_batch.take() else {
            return;
        };
        if let Some(waiting) = batch.waiting_tab {
            self.engine.cancel_close_tab(waiting);
        }
        for approved in batch.approved {
            self.engine.cancel_close_tab(approved);
        }
        if batch.kind == CloseBatchKind::ExitApproval {
            self.cancel_exit_all_batch(cx);
        }
    }

    pub(super) fn release_exit_approved_tabs(&mut self) {
        for tab_id in self.exit_approved_tabs.drain(..) {
            self.engine.cancel_close_tab(tab_id);
        }
    }

    fn finalize_close_batch_tabs(&mut self, ids: &[TabId], cx: &mut Context<Self>) {
        let existing: Vec<TabId> = ids
            .iter()
            .copied()
            .filter(|id| self.state.tabs.iter().any(|t| t.id == *id))
            .collect();
        if existing.is_empty() {
            return;
        }
        if existing.len() == 1 {
            self.finalize_close_tab(existing[0], cx);
            return;
        }
        if existing.len() >= self.state.tabs.len() {
            for id in &existing {
                let _ = self.engine.unload_tab(*id);
            }
            self.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
            return;
        }
        let prev_active = self.state.active_tab;
        for id in &existing {
            self.record_closing_tab(*id);
            self.tab_active_visit.remove(id);
            self.tab_favicons.remove(id);
            self.tab_favicon_opacity.borrow_mut().remove(id);
            self.tab_audio_reveal.borrow_mut().remove(id);
            self.tab_bounds.borrow_mut().remove(id);
            self.tab_slide_offsets.remove(id);
            if self.tab_drag.is_some_and(|d| d.tab_id == *id) {
                self.tab_drag = None;
                self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
            }
            self.fullscreen.forget_tab(*id);
            let _ = self.engine.set_tab_audio_muted(*id, false);
            let _ = self.engine.unload_tab(*id);
            let _ = self
                .state
                .close_tab_with_policy(*id, self.settings.auto_load_unloaded_tabs);
        }
        self.flush_closed_tabs_to_hub();
        self.finish_bulk_close_sync(prev_active, cx);
    }

    pub(super) fn close_other_tabs_ui(&mut self, keep_id: TabId, cx: &mut Context<Self>) {
        if !self.state.tabs.iter().any(|t| t.id == keep_id) {
            return;
        }
        let victims: Vec<TabId> = self
            .state
            .tabs
            .iter()
            .filter(|t| t.id != keep_id)
            .map(|t| t.id)
            .collect();
        self.begin_close_batch(victims, CloseBatchKind::TabsOnly, cx);
    }

    pub(super) fn close_tabs_to_right_ui(&mut self, anchor_id: TabId, cx: &mut Context<Self>) {
        let Some(idx) = self.state.tabs.iter().position(|t| t.id == anchor_id) else {
            return;
        };
        let victims: Vec<TabId> = self.state.tabs[(idx + 1)..].iter().map(|t| t.id).collect();
        self.begin_close_batch(victims, CloseBatchKind::TabsOnly, cx);
    }

    pub(super) fn execute_tab_context_action(
        &mut self,
        tab_id: TabId,
        action: TabContextAction,
        main_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        match action {
            TabContextAction::ToggleMute => {
                self.toggle_tab_mute(tab_id, cx);
            }
            TabContextAction::Reload => {
                self.reload_or_load_tab(tab_id, cx);
            }
            TabContextAction::Duplicate => {
                self.duplicate_tab_ui(tab_id, cx);
            }
            TabContextAction::CopyAddress => {
                if let Some(url) = self
                    .state
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .map(|t| t.url.trim().to_string())
                    && !url.is_empty()
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(url));
                }
            }
            TabContextAction::UnloadTab => {
                self.unload_single_tab(tab_id, cx);
            }
            TabContextAction::UnloadOtherTabs => {
                self.unload_other_tabs_ui(tab_id, cx);
            }
            TabContextAction::NewTabLeft => {
                self.open_new_tab_before(Some(tab_id), InternalPage::NewTab.url().to_string(), cx);
                self.pending_focus_address_bar = true;
            }
            TabContextAction::NewTabRight => {
                self.open_new_tab_after(Some(tab_id), InternalPage::NewTab.url().to_string(), cx);
                self.pending_focus_address_bar = true;
            }
            TabContextAction::NewWindow => {
                if let Some(win) = main_window {
                    self.open_new_window(win, cx);
                }
            }
            TabContextAction::CloseTab => {
                self.close_tab(tab_id, cx);
            }
            TabContextAction::CloseOtherTabs => {
                self.close_other_tabs_ui(tab_id, cx);
            }
            TabContextAction::CloseTabsToRight => {
                self.close_tabs_to_right_ui(tab_id, cx);
            }
            TabContextAction::ReopenClosedTab => {
                self.reopen_closed_tab_ui(cx);
            }
            TabContextAction::CustomizeToolbar => {
                self.set_customize_toolbar_active(!self.customize_toolbar_active, cx);
            }
        }
    }

    pub(super) fn open_internal_tab(&mut self, page: InternalPage, cx: &mut Context<Self>) {
        if let Some(existing_id) = self
            .state
            .tabs
            .iter()
            .find(|t| t.internal_page() == Some(page))
            .map(|t| t.id)
        {
            self.pending_reveal_tab.set(Some(existing_id));
            self.activate_tab(existing_id, cx);
            cx.notify();
        } else {
            self.open_new_tab(page.url().to_string(), cx);
        }
    }

    pub(super) fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        let should_defer = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == id)
            .is_some_and(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            && *self.host_attached.borrow();
        if should_defer {
            let _ = self.engine.request_close_tab(id);
            return;
        }
        self.finalize_close_tab(id, cx);
    }

    pub(super) fn finalize_close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.shortcut_edit = ShortcutEditState::Idle;
        self.record_closing_tab(id);
        self.tab_active_visit.remove(&id);
        self.tab_favicons.remove(&id);
        self.tab_favicon_opacity.borrow_mut().remove(&id);
        self.tab_audio_reveal.borrow_mut().remove(&id);
        self.tab_bounds.borrow_mut().remove(&id);
        self.tab_slide_offsets.remove(&id);
        if self.tab_drag.is_some_and(|d| d.tab_id == id) {
            self.tab_drag = None;
            self.tab_drag_generation = self.tab_drag_generation.wrapping_add(1);
        }
        self.fullscreen.forget_tab(id);
        let _ = self.engine.set_tab_audio_muted(id, false);
        if self.state.tabs.len() <= 1 && self.state.tabs.iter().any(|t| t.id == id) {
            let _ = self.engine.unload_tab(id);
            self.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
            return;
        }
        let outcome = TabSwitchCtx {
            state: &mut self.state,
            select_state: &mut self.select_state,
            address_input: &mut self.address.input,
            address_focused: &mut self.address.focused,
            address_dragging: &mut self.address.dragging,
            pending_reveal_tab: &self.pending_reveal_tab,
            engine: self.engine.as_ref(),
            host_attached: *self.host_attached.borrow(),
            script_engine: &mut self.script_engine,
        }
        .close_and_sync_with_policy(id, self.settings.auto_load_unloaded_tabs);
        if let Some(outcome) = outcome {
            self.flush_closed_tabs_to_hub();
            self.reconcile_content_fullscreen_with_active_tab();
            if !outcome.script_commands.is_empty() {
                self.apply_script_commands(outcome.script_commands);
            }
            self.sync_session_persistence(Instant::now(), false);
            if outcome.needs_notify {
                cx.notify();
            }
        }
    }

    pub(super) fn close_current_window(&self, from_last_tab: bool, cx: &mut Context<Self>) {
        let handle = {
            let mut hub = self.window_hub.borrow_mut();
            hub.windows
                .iter_mut()
                .find(|entry| entry.host_id == self.host_id)
                .map(|entry| {
                    if from_last_tab {
                        entry.closed_via_last_tab = true;
                    }
                    entry.handle
                })
        };
        if let Some(handle) = handle {
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |_, win, _| {
                    win.remove_window();
                });
            })
            .detach();
        }
    }

    pub(super) fn navigate_tab_normalized(
        &mut self,
        tab_id: TabId,
        url: String,
        mut cx: Option<&mut App>,
    ) {
        self.select_state.dismiss();
        if let Some(slot) = self.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        let is_selected = self.state.active_tab == Some(tab_id);
        let language = self.settings.language;
        let plan = self
            .state
            .tab_mut(tab_id)
            .map(|tab| tab.plan_user_url_navigation(url.clone(), language));
        let Some(plan) = plan else {
            return;
        };

        match plan {
            TabUrlNavPlan::ShowInternal(_page) => {
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.lifecycle = if is_selected {
                        TabLifecycle::Active
                    } else {
                        TabLifecycle::Loaded
                    };
                    tab.last_active_at = Instant::now();
                    tab.is_loading = false;
                }
                self.tab_favicons.remove(&tab_id);
                self.tab_favicon_opacity.borrow_mut().remove(&tab_id);
                self.fullscreen.forget_tab(tab_id);
                let _ = self.engine.unload_tab(tab_id);
                if is_selected {
                    let _ = self.engine.set_active_tab(None);
                    let _ = self.engine.focus_host();
                }
            }
            TabUrlNavPlan::LoadFreshWeb { url } => {
                let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
                for dead_id in evicted {
                    self.fullscreen.forget_tab(dead_id);
                    let _ = self.engine.unload_tab(dead_id);
                }
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.begin_engine_session();
                }
                self.refresh_tab_cached_favicon(tab_id, cx.as_deref_mut());
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if self.engine.backend_name() == "stub" {
                    let _ = self.engine.navigate(tab_id, &url);
                }
            }
            TabUrlNavPlan::NavigateLiveWeb { url, same_url } => {
                self.refresh_tab_cached_favicon(tab_id, cx);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if same_url {
                    self.record_or_redirect_tab_visit(tab_id, &url, Instant::now());
                }
                let _ = self.engine.navigate(tab_id, &url);
            }
        }
    }

    pub(super) fn step_tab_history(&mut self, tab_id: TabId, delta: isize, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        if let Some(slot) = self.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        let is_selected = self.state.active_tab == Some(tab_id);
        let plan = self
            .state
            .tab_mut(tab_id)
            .and_then(|tab| tab.plan_history_delta_navigation(delta));
        let Some(plan) = plan else {
            return;
        };

        match plan {
            TabHistoryDeltaPlan::ShowInternal(_page) => {
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.lifecycle = if is_selected {
                        TabLifecycle::Active
                    } else {
                        TabLifecycle::Loaded
                    };
                    tab.last_active_at = Instant::now();
                    tab.is_loading = false;
                }
                self.tab_favicons.remove(&tab_id);
                self.tab_favicon_opacity.borrow_mut().remove(&tab_id);
                self.fullscreen.forget_tab(tab_id);
                let _ = self.engine.unload_tab(tab_id);
                if is_selected {
                    let _ = self.engine.set_active_tab(None);
                    let _ = self.engine.focus_host();
                }
            }
            TabHistoryDeltaPlan::EngineDelta(engine_delta) => {
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                if engine_delta != 0 {
                    let _ = self.engine.go_to_history_delta(tab_id, engine_delta);
                }
            }
            TabHistoryDeltaPlan::MaterializeInLiveEngine { url } => {
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                let _ = self.engine.navigate(tab_id, &url);
            }
            TabHistoryDeltaPlan::LoadFreshWeb { url } => {
                let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
                for dead_id in evicted {
                    self.fullscreen.forget_tab(dead_id);
                    let _ = self.engine.unload_tab(dead_id);
                }
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.begin_engine_session();
                }
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if self.engine.backend_name() == "stub" {
                    let _ = self.engine.navigate(tab_id, &url);
                }
            }
        }

        if is_selected
            && !self.address.focused
            && let Some(tab) = self.state.active_tab()
        {
            self.address.input.set_text(address_bar_text_for_tab(tab));
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(super) fn navigate_active(&mut self, raw_input: &str, cx: &mut Context<Self>) {
        if raw_input.trim().is_empty() {
            return;
        }
        let url = normalize_url(raw_input);
        let display_text = if InternalPage::parse(&url) == Some(InternalPage::NewTab) {
            String::new()
        } else {
            url.clone()
        };
        self.address.input.set_text(display_text);
        self.address.blur();
        if let Some(active_id) = self.state.active_tab {
            self.navigate_tab_normalized(active_id, url, Some(cx));
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }
}
