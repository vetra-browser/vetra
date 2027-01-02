use gpui::{Context, RenderImage, Window, WindowBounds, bounds, point, px, size};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;
use tracing::debug;
use vetra_core::{BrowserEvent, Tab, TabId, TabLifecycle};
use vetra_engine::EngineHostId;

use crate::motion::TabFaviconOpacityState;
use crate::platform::{
    activate_browser_window, hide_window_immediately_for_exit, is_background_test_mode,
    is_persist_window_test_mode, quiesce_removed_gpui_hwnd, remove_gpui_window_cleanly,
};
use crate::toolbar_drag::detect_single_moved_strip_item;
use crate::window::{
    CloseBatch, CloseBatchKind, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, OpenBrowserWindowSpec,
    PendingSettingsLeaveAction, ResolvedInitialWindow, TabSwitchCtx, VetraWindow,
    address_bar_text_for_tab, cascade_window_placement, open_browser_window,
    ordered_tabs_for_window_close, resolve_initial_window_for_app,
};

impl VetraWindow {
    pub(in crate::window) fn finish_bulk_close_sync(
        &mut self,
        prev_active: Option<TabId>,
        cx: &mut Context<Self>,
    ) {
        let switched = prev_active != self.state.active_tab;
        if switched {
            self.select_state.dismiss();
            self.tab_strip.pending_reveal_tab.set(self.state.active_tab);
            if let Some(tab) = self.state.active_tab() {
                self.address.input.set_text(address_bar_text_for_tab(tab));
                self.address.blur();
                self.close_address_suggestions(true, cx);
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

    pub(in crate::window) fn is_live_attached_web_tab(&self, id: TabId) -> bool {
        *self.host_attached.borrow()
            && !self.is_tab_queued_for_startup_load(id)
            && self
                .state
                .tabs
                .iter()
                .find(|t| t.id == id)
                .is_some_and(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
    }

    pub(in crate::window) fn has_live_attached_web_tabs(&self) -> bool {
        *self.host_attached.borrow()
            && self.state.tabs.iter().any(|t| {
                !t.is_internal()
                    && t.lifecycle != TabLifecycle::Unloaded
                    && !self.is_tab_queued_for_startup_load(t.id)
            })
    }

    pub(in crate::window) fn has_close_guarded_tabs(&self) -> bool {
        self.has_live_attached_web_tabs() || self.has_any_unsaved_internal_page_tabs()
    }

    fn is_tab_guarded_for_batch(&self, id: TabId, kind: CloseBatchKind) -> bool {
        if self.is_live_attached_web_tab(id) {
            return true;
        }
        matches!(
            kind,
            CloseBatchKind::TabsOnly | CloseBatchKind::CloseWindow | CloseBatchKind::ExitApproval
        ) && self.has_unsaved_internal_page_changes(id)
    }

    pub(in crate::window) fn request_close_window(&mut self, cx: &mut Context<Self>) {
        if self
            .close_confirm
            .active_close_batch
            .as_ref()
            .is_some_and(|b| b.kind == CloseBatchKind::CloseWindow)
        {
            return;
        }
        if !self.has_close_guarded_tabs() {
            self.close_confirm.confirmed_single_window_close = true;
            self.close_current_window(false, cx);
            return;
        }
        let all_tabs = ordered_tabs_for_window_close(&self.state.tabs, self.state.active_tab);
        self.begin_close_batch(all_tabs, CloseBatchKind::CloseWindow, cx);
    }

    pub(in crate::window) fn begin_close_batch(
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
                self.close_confirm.confirmed_single_window_close = true;
                self.close_current_window(false, cx);
            }
            return;
        }
        // Fast path when no targeted tab can trigger `beforeunload`.
        if !unique
            .iter()
            .any(|id| self.is_tab_guarded_for_batch(*id, kind))
        {
            match kind {
                CloseBatchKind::CloseWindow => {
                    self.close_confirm.confirmed_single_window_close = true;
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
                    self.close_confirm.exit_approved_tabs = unique;
                    self.on_window_exit_approved(cx);
                }
            }
            return;
        }
        // Replace any previously active batch cleanly by releasing its tabs first.
        self.cancel_close_batch(cx);
        self.close_confirm.active_close_batch = Some(CloseBatch {
            kind,
            waiting_tab: None,
            remaining: std::collections::VecDeque::from(unique),
            approved: Vec::new(),
            restore_active_tab: self.state.active_tab,
        });
        self.advance_close_batch(cx);
    }

    pub(in crate::window) fn advance_close_batch(&mut self, cx: &mut Context<Self>) {
        loop {
            let next = match self.close_confirm.active_close_batch.as_mut() {
                Some(batch) if batch.waiting_tab.is_none() => batch.remaining.pop_front(),
                _ => return,
            };
            let Some(tab_id) = next else {
                let Some(batch) = self.close_confirm.active_close_batch.take() else {
                    return;
                };
                match batch.kind {
                    CloseBatchKind::CloseWindow => {
                        self.close_confirm.confirmed_single_window_close = true;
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
                        self.close_confirm.exit_approved_tabs = batch.approved;
                        self.on_window_exit_approved(cx);
                    }
                }
                return;
            };
            if !self.state.tabs.iter().any(|t| t.id == tab_id) {
                continue;
            }
            if self.is_live_attached_web_tab(tab_id) {
                if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                    batch.waiting_tab = Some(tab_id);
                }
                let _ = self.engine.request_close_tab(tab_id);
                return;
            }
            let batch_kind = self
                .close_confirm
                .active_close_batch
                .as_ref()
                .map(|b| b.kind);
            if let Some(kind) = batch_kind
                && self.is_tab_guarded_for_batch(tab_id, kind)
            {
                if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                    batch.waiting_tab = Some(tab_id);
                }
                self.request_settings_before_unload(
                    tab_id,
                    PendingSettingsLeaveAction::CloseBatch,
                    cx,
                );
                return;
            }
            if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                batch.approved.push(tab_id);
            }
        }
    }

    pub(in crate::window) fn cancel_close_batch(&mut self, cx: &mut Context<Self>) {
        let Some(batch) = self.close_confirm.active_close_batch.take() else {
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

    pub(in crate::window) fn release_exit_approved_tabs(&mut self) {
        for tab_id in self.close_confirm.exit_approved_tabs.drain(..) {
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
            self.close_confirm.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
            return;
        }
        let prev_active = self.state.active_tab;
        for id in &existing {
            self.startup_load_queue.borrow_mut().remove(*id);
            self.record_closing_tab(*id);
            self.internal_pages.tab_active_visit.remove(id);
            self.favicons.tab_favicons.remove(id);
            self.favicons.tab_favicon_opacity.borrow_mut().remove(id);
            self.favicons.tab_audio_reveal.borrow_mut().remove(id);
            self.tab_strip.tab_close_reveal.borrow_mut().remove(id);
            self.tab_strip.bounds.borrow_mut().remove(id);
            self.tab_strip.slide_offsets.remove(id);
            if self.tab_strip.drag.is_some_and(|d| d.tab_id == *id) {
                self.tab_strip.drag = None;
                self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
            }
            self.fullscreen_ui.state.forget_tab(*id);
            let _ = self.engine.set_tab_audio_muted(*id, false);
            let _ = self.engine.unload_tab(*id);
            let _ = self
                .state
                .close_tab_with_settings(*id, self.close_tab_policy());
        }
        self.flush_closed_tabs_to_hub();
        self.finish_bulk_close_sync(prev_active, cx);
    }

    pub(in crate::window) fn close_other_tabs_ui(
        &mut self,
        keep_id: TabId,
        cx: &mut Context<Self>,
    ) {
        if !self.state.tabs.iter().any(|t| t.id == keep_id) {
            return;
        }
        let victims: Vec<TabId> = self
            .state
            .tabs
            .iter()
            .filter(|t| t.id != keep_id && !t.pinned)
            .map(|t| t.id)
            .collect();
        self.begin_close_batch(victims, CloseBatchKind::TabsOnly, cx);
    }

    pub(in crate::window) fn close_tabs_to_right_ui(
        &mut self,
        anchor_id: TabId,
        cx: &mut Context<Self>,
    ) {
        let Some(idx) = self.state.tabs.iter().position(|t| t.id == anchor_id) else {
            return;
        };
        let victims: Vec<TabId> = self.state.tabs[(idx + 1)..]
            .iter()
            .filter(|t| !t.pinned)
            .map(|t| t.id)
            .collect();
        self.begin_close_batch(victims, CloseBatchKind::TabsOnly, cx);
    }

    pub(in crate::window) fn move_tab_within_window(
        &mut self,
        tab_id: TabId,
        to_index: usize,
        cx: &mut Context<Self>,
    ) {
        let old_order: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        let old_strip = self
            .settings
            .animations
            .then(|| self.compute_settled_tab_strip_slots())
            .flatten();
        let fade_now = Instant::now();
        let jumped_candidate_pre =
            old_order
                .iter()
                .position(|&id| id == tab_id)
                .is_some_and(|from_idx| {
                    from_idx.abs_diff(to_index.min(old_order.len().saturating_sub(1))) >= 2
                });
        if jumped_candidate_pre && let Some(ref old) = old_strip {
            self.queue_tab_crossfade_out(tab_id, old.is_scrollable, fade_now);
        }
        let Some((from_idx, final_idx)) = self.state.move_tab(tab_id, to_index) else {
            return;
        };
        debug!(
            ?tab_id,
            from_index = from_idx,
            to_index = final_idx,
            "Moved tab within window"
        );
        let new_order: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        if old_order != new_order
            && let Some(ref old) = old_strip
        {
            let moved_jump = detect_single_moved_strip_item(&old_order, &new_order, |_| true);
            if let Some(jumped_id) = moved_jump {
                self.tab_strip.item_fade_in.insert(jumped_id, fade_now);
                self.tab_strip.slide_offsets.remove(&jumped_id);
            }
            self.apply_tab_strip_sync(old, moved_jump);
        }
        self.tab_strip.pending_reveal_tab.set(Some(tab_id));
        self.stage_unsaved_session_snapshot(Instant::now());
        cx.notify();
    }

    pub(in crate::window) fn detach_tab_for_transfer(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> Option<(Tab, Option<Arc<RenderImage>>, bool, bool)> {
        self.detach_tab_for_transfer_with_options(tab_id, true, cx)
    }

    pub(in crate::window) fn detach_tab_for_transfer_with_options(
        &mut self,
        tab_id: TabId,
        fade_out_ghost: bool,
        cx: &mut Context<Self>,
    ) -> Option<(Tab, Option<Arc<RenderImage>>, bool, bool)> {
        let idx = self.state.tabs.iter().position(|t| t.id == tab_id)?;
        let was_startup_queued = self.startup_load_queue.borrow_mut().remove(tab_id);
        let will_remain_open = self.state.tabs.len() > 1;
        let old_strip = (self.settings.animations && will_remain_open)
            .then(|| self.compute_settled_tab_strip_slots())
            .flatten();
        if fade_out_ghost && let Some(ref old) = old_strip {
            self.queue_tab_crossfade_out(tab_id, old.is_scrollable, Instant::now());
        } else {
            self.tab_strip.item_fade_in.remove(&tab_id);
        }

        let tab = self.state.tabs.remove(idx);
        let favicon_img = self.favicons.tab_favicons.remove(&tab_id);
        let was_active = self.state.active_tab == Some(tab_id);

        self.tab_strip.opening_tabs.remove(&tab_id);
        self.internal_pages.settings_tabs.remove(&tab_id);
        self.tab_strip.widths.borrow_mut().remove(&tab_id);
        self.internal_pages.tab_active_visit.remove(&tab_id);
        self.favicons
            .tab_favicon_opacity
            .borrow_mut()
            .remove(&tab_id);
        self.favicons.tab_audio_reveal.borrow_mut().remove(&tab_id);
        self.tab_strip.tab_close_reveal.borrow_mut().remove(&tab_id);
        self.tab_strip.bounds.borrow_mut().remove(&tab_id);
        self.tab_strip.slide_offsets.remove(&tab_id);
        if self.tab_strip.drag.is_some_and(|d| d.tab_id == tab_id) {
            self.tab_strip.drag = None;
            self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
        }
        self.fullscreen_ui.state.forget_tab(tab_id);
        self.stash_js_dialog_for_tab_transfer(tab_id, cx);

        let window_empty = self.state.tabs.is_empty();
        if window_empty {
            self.state.active_tab = None;
            let _ = self.engine.set_active_tab(None);
        } else {
            if was_active {
                let next_idx = idx.min(self.state.tabs.len() - 1);
                let next_id = self.state.tabs[next_idx].id;
                self.state.active_tab = Some(next_id);
                let _ = self
                    .state
                    .activate_tab_with_policy(next_id, self.settings.auto_load_unloaded_tabs);
                self.sync_active_tab_with_engine();
            }
            if let Some(ref old) = old_strip {
                self.apply_tab_strip_sync(old, None);
            }
        }

        let live_in_engine =
            !tab.is_internal() && tab.lifecycle != TabLifecycle::Unloaded && !was_startup_queued;
        self.stage_unsaved_session_snapshot(Instant::now());
        cx.notify();
        Some((tab, favicon_img, window_empty, live_in_engine))
    }

    pub(in crate::window) fn move_tab_to_window(
        &mut self,
        tab_id: TabId,
        target_host_raw: u64,
        cx: &mut Context<Self>,
    ) {
        let target_host = EngineHostId(target_host_raw);
        if target_host == self.host_id {
            return;
        }
        let target_entry = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .find(|e| e.host_id == target_host)
            .map(|e| (e.handle, e.hwnd_raw));
        let Some((target_handle, target_hwnd)) = target_entry else {
            return;
        };
        let transferred_settings = self.internal_pages.settings_tabs.remove(&tab_id);
        let Some((mut tab, favicon_img, source_empty, live_in_engine)) =
            self.detach_tab_for_transfer(tab_id, cx)
        else {
            if let Some(st) = transferred_settings {
                self.internal_pages.settings_tabs.insert(tab_id, st);
            }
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

        let target_tab_id = tab.id;
        cx.spawn(async move |_this, cx| {
            let _ = target_handle.update(cx, |target, _win, cx| {
                let old_strip = target
                    .settings
                    .animations
                    .then(|| target.compute_settled_tab_strip_slots())
                    .flatten();
                let now = Instant::now();
                if let Some(st) = transferred_settings {
                    target
                        .internal_pages
                        .settings_tabs
                        .insert(target_tab_id, st);
                }
                if let Some(img) = favicon_img {
                    target.favicons.tab_favicons.insert(target_tab_id, img);
                }
                let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
                target.favicons.tab_favicon_opacity.borrow_mut().insert(
                    target_tab_id,
                    TabFaviconOpacityState::new_settled(is_unloaded, now),
                );
                let insert_idx = if tab.pinned {
                    target.state.pinned_tab_count()
                } else {
                    target.state.tabs.len()
                };
                target.state.tabs.insert(insert_idx, tab);
                target.state.activate_tab(target_tab_id);
                target.tab_strip.pending_reveal_tab.set(Some(target_tab_id));
                target.sync_active_tab_with_engine();
                if target.settings.animations && target.tab_strip.slide.should_render_panel() {
                    target.tab_strip.item_fade_in.insert(target_tab_id, now);
                    if let Some(ref old) = old_strip {
                        target.apply_tab_strip_sync(old, Some(target_tab_id));
                    }
                }
                target.stage_unsaved_session_snapshot(now);
                cx.notify();
            });
            if !is_background_test_mode() && target_hwnd != 0 {
                activate_browser_window(target_hwnd);
            }
        })
        .detach();

        if source_empty {
            self.close_confirm.confirmed_single_window_close = true;
            self.close_window_after_tab_transfer(cx);
        }
    }

    pub(in crate::window) fn move_tab_to_new_window(
        &mut self,
        tab_id: TabId,
        main_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.state.tabs.len() <= 1 {
            return;
        }
        if let Some(win) = main_window {
            self.refresh_tracked_window_placement(win, cx);
        }
        let Some((tab, _favicon_img, _, live_in_engine)) = self.detach_tab_for_transfer(tab_id, cx)
        else {
            return;
        };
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
            let cascaded = cascade_window_placement(self.session.tracked_window_placement.as_ref());
            resolve_initial_window_for_app(cascaded.as_ref(), cx)
        };
        let hub = self.window_hub.clone();
        let is_anonymous = self.is_anonymous;
        open_browser_window(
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
        )
        .detach();
    }

    pub(in crate::window) fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        if self.is_live_attached_web_tab(id) {
            let _ = self.engine.request_close_tab(id);
            return;
        }
        if self.has_unsaved_internal_page_changes(id) {
            self.request_settings_before_unload(id, PendingSettingsLeaveAction::CloseTab, cx);
            return;
        }
        self.finalize_close_tab(id, cx);
    }

    pub(in crate::window) fn finalize_close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.internal_pages.settings_tabs.remove(&id);
        if self.internal_pages.bookmarks.editor_tab_id == Some(id) {
            self.internal_pages.bookmarks.discard_inline_editor();
        }
        self.startup_load_queue.borrow_mut().remove(id);
        self.record_closing_tab(id);
        self.internal_pages.tab_active_visit.remove(&id);
        self.favicons.tab_favicons.remove(&id);
        self.favicons.tab_favicon_opacity.borrow_mut().remove(&id);
        self.favicons.tab_audio_reveal.borrow_mut().remove(&id);
        self.tab_strip.tab_close_reveal.borrow_mut().remove(&id);
        self.tab_strip.bounds.borrow_mut().remove(&id);
        self.tab_strip.slide_offsets.remove(&id);
        if self.tab_strip.drag.is_some_and(|d| d.tab_id == id) {
            self.tab_strip.drag = None;
            self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
        }
        self.fullscreen_ui.state.forget_tab(id);
        let _ = self.engine.set_tab_audio_muted(id, false);
        if self.state.tabs.len() <= 1 && self.state.tabs.iter().any(|t| t.id == id) {
            let _ = self.engine.unload_tab(id);
            self.close_confirm.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
            return;
        }
        let close_policy = self.close_tab_policy();
        let outcome = TabSwitchCtx {
            state: &mut self.state,
            select_state: &mut self.select_state,
            address_input: &mut self.address.input,
            address_focused: &mut self.address.focused,
            address_drag: &mut self.address.drag,
            pending_reveal_tab: &self.tab_strip.pending_reveal_tab,
            engine: self.engine.as_ref(),
            host_attached: *self.host_attached.borrow(),
            script_engine: &mut self.script_engine,
        }
        .close_and_sync_with_policy(id, close_policy);
        if let Some(outcome) = outcome {
            if outcome.switched
                && let Some(active_id) = self.state.active_tab
                && self
                    .startup_load_queue
                    .borrow_mut()
                    .promote_on_activate(active_id, Instant::now())
                && let Some(tab) = self.state.tab_mut(active_id)
            {
                debug!(
                    tab_id = ?active_id,
                    "Promoted startup-queued tab after closing active tab"
                );
                tab.begin_engine_session();
            }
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

    pub(in crate::window) fn close_window_after_tab_transfer(&self, cx: &mut Context<Self>) {
        let handle = {
            let mut hub = self.window_hub.borrow_mut();
            hub.windows
                .iter_mut()
                .find(|entry| entry.host_id == self.host_id)
                .map(|entry| {
                    entry.closed_via_last_tab = true;
                    entry.closed_via_tab_transfer = true;
                    entry.handle
                })
        };
        if let Some(handle) = handle {
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |this, win, cx| {
                    this.close_close_confirm_dialog(cx);
                    this.prepare_for_window_close(win, cx);
                    remove_gpui_window_cleanly(win);
                });
            })
            .detach();
        }
    }

    pub(in crate::window) fn close_current_window(
        &self,
        from_last_tab: bool,
        cx: &mut Context<Self>,
    ) {
        let (handle, is_last_window) = {
            let mut hub = self.window_hub.borrow_mut();
            let is_last = hub.windows.len() <= 1;
            if is_last {
                hub.acquire_shutdown_guard();
            }
            let h = hub
                .windows
                .iter_mut()
                .find(|entry| entry.host_id == self.host_id)
                .map(|entry| {
                    if from_last_tab {
                        entry.closed_via_last_tab = true;
                    }
                    entry.handle
                });
            (h, is_last)
        };
        if let Some(handle) = handle {
            cx.spawn(async move |_, cx| {
                let mut hwnd_to_hide = 0usize;
                let _ = handle.update(cx, |this, win, cx| {
                    this.close_close_confirm_dialog(cx);
                    this.prepare_for_window_close(win, cx);
                    hwnd_to_hide = this.window_hwnd.load(Ordering::Relaxed);
                });
                if hwnd_to_hide != 0 {
                    quiesce_removed_gpui_hwnd(hwnd_to_hide);
                    if is_last_window {
                        hide_window_immediately_for_exit(hwnd_to_hide);
                    }
                }
                let _ = handle.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            })
            .detach();
        }
    }
}
