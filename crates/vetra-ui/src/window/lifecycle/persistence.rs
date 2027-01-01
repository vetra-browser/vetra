use super::super::*;

impl VetraWindow {
    pub(in crate::window) fn refresh_tracked_window_placement(
        &mut self,
        window: &Window,
        cx: &App,
    ) {
        if !should_persist_window_bounds() {
            return;
        }
        let in_fullscreen = self.is_fullscreen()
            || self.fullscreen_ui.applied_window_fullscreen
            || self.fullscreen_ui.transition_pending_apply.is_some();
        let sampled = sample_window_placement_state(window, in_fullscreen);
        let display_uuid = window
            .display(cx)
            .and_then(|d| d.uuid().ok())
            .map(|u| u.to_string());
        if let Some(next) = next_tracked_window_placement(
            self.session.tracked_window_placement.as_ref(),
            sampled,
            display_uuid.as_deref(),
        ) {
            self.session.tracked_window_placement = Some(next);
        }
    }

    pub(in crate::window) fn current_window_session(&self) -> SavedWindowSession {
        build_persisted_window_session(
            &self.state,
            self.session.tracked_window_placement.clone(),
            &self.settings,
        )
    }

    pub(in crate::window) fn stage_unsaved_session_snapshot(&mut self, now: Instant) {
        if self.is_popup_window {
            return;
        }
        self.session.last_periodic_stage_at = Some(now);
        let mine = self.current_window_session();
        if self.is_anonymous {
            let mut hub = self.window_hub.borrow_mut();
            hub.update_window_snapshot(self.host_id, mine);
            return;
        }
        let current = {
            let mut hub = self.window_hub.borrow_mut();
            if hub.exiting_all {
                return;
            }
            hub.update_window_snapshot(self.host_id, mine.clone());
            let agg = if hub.windows.is_empty() {
                SavedSession::from_windows(vec![mine])
            } else {
                hub.aggregate_session()
            };
            hub.stage_aggregate_unsaved(agg.clone());
            agg
        };
        if current != self.session.pending_session {
            self.session.pending_session = current.clone();
            if current == self.window_hub.borrow().last_saved_session {
                self.session.dirty_since = None;
            } else {
                self.session.dirty_since.get_or_insert(now);
            }
        }
    }

    pub(in crate::window) fn sync_periodic_session_persistence(
        &mut self,
        now: Instant,
        had_session_events: bool,
    ) {
        if should_stage_periodic_session_snapshot(
            self.session.last_periodic_stage_at,
            now,
            had_session_events,
        ) {
            self.stage_unsaved_session_snapshot(now);
        }
        self.flush_due_session_persistence(now, false);
    }

    pub(in crate::window) fn sync_session_persistence(&mut self, now: Instant, force: bool) {
        self.stage_unsaved_session_snapshot(now);
        self.flush_due_session_persistence(now, force);
    }

    fn flush_due_session_persistence(&mut self, now: Instant, force: bool) {
        if self.is_popup_window || self.is_anonymous {
            return;
        }
        let exiting_all = self.window_hub.borrow().exiting_all;
        if exiting_all {
            return;
        }
        if let Some(since) = self.session.dirty_since
            && (force || now.saturating_duration_since(since) >= SESSION_SAVE_DEBOUNCE)
        {
            self.session.dirty_since = None;
            let mut hub = self.window_hub.borrow_mut();
            let agg = hub.aggregate_session();
            if force {
                hub.save_session_now(agg.clone());
            } else {
                hub.stage_session_background_write(agg.clone());
            }
            self.session.last_saved_session = agg;
        }
    }

    pub(in crate::window) fn stage_unsaved_favicons_snapshot(&mut self, now: Instant) {
        if self.is_anonymous {
            return;
        }
        self.favicons.dirty_since.get_or_insert(now);
        if let Ok(mut guard) = self.favicons.unsaved.lock() {
            *guard = Some(self.favicons.cache.clone());
        }
    }

    pub(in crate::window) fn sync_favicons_persistence(&mut self, now: Instant, force: bool) {
        if self.is_anonymous {
            return;
        }
        if let Some(since) = self.favicons.dirty_since
            && (force || now.saturating_duration_since(since) >= SESSION_SAVE_DEBOUNCE)
        {
            self.favicons.dirty_since = None;
            if let Ok(mut guard) = self.favicons.unsaved.lock() {
                *guard = None;
            }
            let (writer, bg) = {
                let hub = self.window_hub.borrow();
                (hub.favicons_writer.clone(), hub.background_executor.clone())
            };
            let snapshot = self.favicons.cache.clone();
            if force {
                writer.flush_now(Some(snapshot));
            } else {
                writer.spawn_background_write(snapshot, &bg);
            }
        }
    }

    pub(in crate::window) fn sync_history_persistence(
        &mut self,
        now: Instant,
        force: bool,
    ) -> bool {
        let mut rev_changed = false;
        let due_snapshot = if let Ok(mut guard) = self.shared_history.lock() {
            if guard.revision != self.observed_history_revision {
                self.observed_history_revision = guard.revision;
                rev_changed = true;
            }
            guard.take_due_snapshot(now, force)
        } else {
            None
        };
        if let Some(snapshot) = due_snapshot {
            let (writer, bg) = {
                let hub = self.window_hub.borrow();
                (hub.history_writer.clone(), hub.background_executor.clone())
            };
            if force {
                writer.flush_now(Some(snapshot));
            } else {
                writer.spawn_background_write(snapshot, &bg);
            }
        }
        rev_changed
            && self
                .state
                .active_tab()
                .and_then(vetra_core::Tab::internal_page)
                == Some(InternalPage::History)
    }

    pub(in crate::window) fn refresh_tab_cached_favicon(
        &mut self,
        tab_id: TabId,
        cx: Option<&mut App>,
    ) {
        let url_opt = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id && !t.is_internal())
            .map(|t| (t.url.clone(), t.lifecycle == TabLifecycle::Unloaded));
        let Some((url, is_unloaded)) = url_opt else {
            self.favicons.tab_favicons.remove(&tab_id);
            self.favicons
                .tab_favicon_opacity
                .borrow_mut()
                .remove(&tab_id);
            return;
        };
        if let Some(bytes) = self.favicons.cache.get(&url) {
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.favicon_png = Some(bytes.clone());
            }
            if let Some(app_cx) = cx
                && let Some(render_img) = decode_favicon_render_image(&bytes, app_cx)
            {
                self.favicons.tab_favicons.insert(tab_id, render_img);
                self.favicons.tab_favicon_opacity.borrow_mut().insert(
                    tab_id,
                    TabFaviconOpacityState::new_settled(is_unloaded, Instant::now()),
                );
                return;
            }
        }
        self.favicons.tab_favicons.remove(&tab_id);
        self.favicons
            .tab_favicon_opacity
            .borrow_mut()
            .remove(&tab_id);
    }

    pub(in crate::window) fn record_or_redirect_tab_visit(
        &mut self,
        tab_id: TabId,
        url: &str,
        now_instant: Instant,
    ) {
        if self.is_anonymous
            || self.settings.history_retention == HistoryRetention::Never
            || !is_recordable_history_url(url)
        {
            return;
        }
        let (nav_idx, title) =
            self.state
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .map_or((0, String::new()), |t| {
                    let known_title = t
                        .nav_entries
                        .get(t.nav_index)
                        .filter(|entry| entry.url == url && entry.title != url)
                        .map(|entry| entry.title.clone())
                        .or_else(|| (t.url == url && t.title != url).then(|| t.title.clone()))
                        .unwrap_or_default();
                    (t.nav_index, known_title)
                });
        let now_ms = current_unix_ms();
        let existing_in_flight = self
            .internal_pages
            .tab_active_visit
            .get(&tab_id)
            .copied()
            .filter(|&(prev_nav_idx, _, finished)| prev_nav_idx == nav_idx && !finished);

        let mut recorded_id = None;
        if let Ok(mut guard) = self.shared_history.lock() {
            if let Some((_, prev_entry_id, _)) = existing_in_flight {
                recorded_id = guard
                    .history
                    .update_entry_redirect_url(prev_entry_id, url, now_ms);
            }
            if recorded_id.is_none() {
                recorded_id = guard.history.record_visit(
                    url,
                    &title,
                    now_ms,
                    self.settings.history_retention,
                );
            }
            if recorded_id.is_some() {
                guard.mark_dirty(now_instant);
                self.observed_history_revision = guard.revision;
            }
        }
        if let Some(id) = recorded_id {
            self.internal_pages
                .tab_active_visit
                .insert(tab_id, (nav_idx, id, false));
        }
    }

    pub(in crate::window) fn update_recorded_tab_visit_title(
        &mut self,
        tab_id: TabId,
        url: &str,
        title: &str,
        now_instant: Instant,
    ) {
        if self.is_anonymous {
            return;
        }
        let Some(&(_, entry_id, _)) = self.internal_pages.tab_active_visit.get(&tab_id) else {
            return;
        };
        if let Ok(mut guard) = self.shared_history.lock()
            && guard.history.update_entry_title(entry_id, url, title)
        {
            guard.mark_dirty(now_instant);
            self.observed_history_revision = guard.revision;
        }
    }
}
