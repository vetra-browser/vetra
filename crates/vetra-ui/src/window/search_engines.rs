use super::*;
use crate::motion::m3_emphasized_accelerate;
use crate::pages::{SearchEngineEditorField, SearchEngineEditorView, SearchEngineFieldView};
use vetra_core::{SearchEngineCatalog, SearchEngineDraft, SearchEngineEntry};

const SEARCH_ENGINE_ROW_ENTER_DURATION: Duration = Duration::from_millis(150);
const SEARCH_ENGINE_ROW_EXIT_DURATION: Duration = Duration::from_millis(135);

struct ClosingSearchEngineRow {
    insert_index: usize,
    ghost_id: String,
    title: String,
    keyword: String,
    favicon: Option<Arc<RenderImage>>,
    started_at: Instant,
}

pub(super) struct SearchEngineEditorState {
    pub(super) inspected_id: String,
    pub(super) is_adding: bool,
    pub(super) submit_attempted: bool,
    pub(super) name: TextInputController,
    pub(super) keyword: TextInputController,
    pub(super) url: TextInputController,
    loaded_snapshot: Option<(String, String, String, String, Language)>,
    opening_rows: HashMap<String, Instant>,
    closing_rows: Vec<ClosingSearchEngineRow>,
    closing_seq: u64,
}

impl SearchEngineEditorState {
    pub(super) fn new(catalog: &SearchEngineCatalog, language: Language, now: Instant) -> Self {
        let default_entry = catalog.default_engine();
        let shown_name = default_entry.display_name(language).to_string();
        let kw = default_entry.keyword.clone();
        let url = default_entry.url_template.clone();
        let id = default_entry.id.clone();
        Self {
            inspected_id: id.clone(),
            is_adding: false,
            submit_attempted: false,
            name: TextInputController::new(shown_name.clone(), now),
            keyword: TextInputController::new(kw.clone(), now),
            url: TextInputController::new(url.clone(), now),
            loaded_snapshot: Some((id, shown_name, kw, url, language)),
            opening_rows: HashMap::new(),
            closing_rows: Vec::new(),
            closing_seq: 0,
        }
    }

    pub(super) fn is_animating(&self, now: Instant) -> bool {
        self.opening_rows
            .values()
            .any(|t| now.saturating_duration_since(*t) < SEARCH_ENGINE_ROW_ENTER_DURATION)
            || self.closing_rows.iter().any(|g| {
                now.saturating_duration_since(g.started_at) < SEARCH_ENGINE_ROW_EXIT_DURATION
            })
    }

    pub(super) fn clear_animations(&mut self) {
        self.opening_rows.clear();
        self.closing_rows.clear();
    }

    pub(super) fn has_focus(&self) -> bool {
        self.name.focused || self.keyword.focused || self.url.focused
    }

    pub(super) fn focused_field(&self) -> Option<SearchEngineEditorField> {
        if self.name.focused {
            Some(SearchEngineEditorField::Name)
        } else if self.keyword.focused {
            Some(SearchEngineEditorField::Keyword)
        } else if self.url.focused {
            Some(SearchEngineEditorField::Url)
        } else {
            None
        }
    }

    pub(super) fn controller_mut(
        &mut self,
        field: SearchEngineEditorField,
    ) -> &mut TextInputController {
        match field {
            SearchEngineEditorField::Name => &mut self.name,
            SearchEngineEditorField::Keyword => &mut self.keyword,
            SearchEngineEditorField::Url => &mut self.url,
        }
    }

    pub(super) fn blur_all(&mut self) -> bool {
        let was_focused = self.has_focus();
        self.name.blur();
        self.keyword.blur();
        self.url.blur();
        was_focused
    }

    pub(super) fn is_dragging(&self) -> bool {
        self.name.is_dragging() || self.keyword.is_dragging() || self.url.is_dragging()
    }

    pub(super) fn stop_dragging(&mut self) {
        self.name.stop_dragging();
        self.keyword.stop_dragging();
        self.url.stop_dragging();
    }

    pub(super) fn handle_drag_move(&mut self, window_x: f32, now: Instant) -> bool {
        self.name.handle_drag_move(window_x, now)
            || self.keyword.handle_drag_move(window_x, now)
            || self.url.handle_drag_move(window_x, now)
    }

    pub(super) fn handle_field_mouse_down(
        &mut self,
        field: SearchEngineEditorField,
        window_x: f32,
        click_count: usize,
        shift: bool,
        now: Instant,
    ) {
        for other in [
            SearchEngineEditorField::Name,
            SearchEngineEditorField::Keyword,
            SearchEngineEditorField::Url,
        ] {
            if other != field {
                self.controller_mut(other).blur();
            }
        }
        self.controller_mut(field)
            .handle_mouse_down(window_x, click_count, shift, now);
    }

    pub(super) fn clear_field(&mut self, field: SearchEngineEditorField, now: Instant) {
        for other in [
            SearchEngineEditorField::Name,
            SearchEngineEditorField::Keyword,
            SearchEngineEditorField::Url,
        ] {
            if other != field {
                self.controller_mut(other).blur();
            }
        }
        let ctrl = self.controller_mut(field);
        ctrl.input.set_text("");
        ctrl.focused = true;
        ctrl.stop_dragging();
        ctrl.caret_active_at = now;
    }

    pub(super) fn cycle_tab_focus(&mut self, reverse: bool, now: Instant) -> bool {
        let Some(cur) = self.focused_field() else {
            return false;
        };
        let next = match (cur, reverse) {
            (SearchEngineEditorField::Name, false) => SearchEngineEditorField::Keyword,
            (SearchEngineEditorField::Keyword, false) => SearchEngineEditorField::Url,
            (SearchEngineEditorField::Url, false) => SearchEngineEditorField::Name,
            (SearchEngineEditorField::Name, true) => SearchEngineEditorField::Url,
            (SearchEngineEditorField::Keyword, true) => SearchEngineEditorField::Name,
            (SearchEngineEditorField::Url, true) => SearchEngineEditorField::Keyword,
        };
        self.blur_all();
        self.controller_mut(next).focus_select_all(now);
        true
    }

    pub(super) fn is_dirty(&self) -> bool {
        if self.is_adding {
            return !self.name.input.text().is_empty()
                || !self.keyword.input.text().is_empty()
                || !self.url.input.text().is_empty();
        }
        let Some((_, ref saved_name, ref saved_kw, ref saved_url, _)) = self.loaded_snapshot else {
            return false;
        };
        self.name.input.text() != saved_name
            || self.keyword.input.text() != saved_kw
            || self.url.input.text() != saved_url
    }

    fn load_from_entry(&mut self, entry: &SearchEngineEntry, language: Language) {
        let shown_name = entry.display_name(language).to_string();
        let kw = entry.keyword.clone();
        let url = entry.url_template.clone();
        self.inspected_id = entry.id.clone();
        self.is_adding = false;
        self.submit_attempted = false;
        self.blur_all();
        self.name.input.set_text(shown_name.clone());
        self.keyword.input.set_text(kw.clone());
        self.url.input.set_text(url.clone());
        self.loaded_snapshot = Some((entry.id.clone(), shown_name, kw, url, language));
    }

    pub(super) fn inspect_entry(
        &mut self,
        id: &str,
        catalog: &SearchEngineCatalog,
        language: Language,
    ) {
        if let Some(entry) = catalog.get(id) {
            self.load_from_entry(entry, language);
        }
    }

    pub(super) fn start_add(&mut self, now: Instant) {
        self.blur_all();
        self.is_adding = true;
        self.submit_attempted = false;
        self.name.input.set_text("");
        self.keyword.input.set_text("");
        self.url.input.set_text("");
        self.name.focus_select_all(now);
    }

    pub(super) fn cancel_or_revert(&mut self, catalog: &SearchEngineCatalog, language: Language) {
        self.is_adding = false;
        self.submit_attempted = false;
        self.blur_all();
        if let Some(entry) = catalog.get(&self.inspected_id) {
            self.load_from_entry(entry, language);
        } else {
            self.load_from_entry(catalog.default_engine(), language);
        }
    }

    pub(super) fn reconcile_with_catalog(
        &mut self,
        catalog: &SearchEngineCatalog,
        language: Language,
    ) {
        if self.is_adding {
            return;
        }
        let Some(entry) = catalog.get(&self.inspected_id) else {
            self.load_from_entry(catalog.default_engine(), language);
            return;
        };
        let expected = (
            entry.id.clone(),
            entry.display_name(language).to_string(),
            entry.keyword.clone(),
            entry.url_template.clone(),
            language,
        );
        if self.loaded_snapshot.is_none()
            || (!self.is_dirty()
                && !self.has_focus()
                && self.loaded_snapshot.as_ref() != Some(&expected))
        {
            self.load_from_entry(entry, language);
        }
    }

    pub(super) fn draft(&self) -> SearchEngineDraft {
        SearchEngineDraft {
            name: self.name.input.text().to_string(),
            keyword: self.keyword.input.text().to_string(),
            url_template: self.url.input.text().to_string(),
        }
    }

    fn field_view(ctrl: &TextInputController) -> SearchEngineFieldView {
        SearchEngineFieldView {
            value: ctrl.input.text().to_string(),
            focused: ctrl.focused,
            cursor: ctrl.input.cursor(),
            selection: ctrl.input.selected_range(),
            caret_active_at: ctrl.caret_active_at,
            text_line: ctrl.shaped_line.clone(),
            text_origin_x: ctrl.text_origin_x.clone(),
        }
    }
}

impl VetraWindow {
    pub(super) fn inspect_search_engine(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.settings.search_engines.get(id).is_some()
            && let Some(tab_id) = self.active_settings_tab_id()
        {
            let catalog = &self.settings.search_engines;
            let language = self.settings.language;
            self.settings_tabs
                .entry(tab_id)
                .or_insert_with(|| {
                    SettingsTabState::new(
                        SettingsSection::Search,
                        catalog,
                        language,
                        Instant::now(),
                    )
                })
                .search_engine_editor
                .inspect_entry(id, catalog, language);
            cx.notify();
        }
    }

    pub(super) fn set_default_search_engine_by_id(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.settings.search_engines.get(id).is_none() {
            return;
        }
        if let Some(tab_id) = self.active_settings_tab_id()
            && let Some(st) = self.settings_tabs.get_mut(&tab_id)
            && !st.search_engine_editor.is_adding
            && !st.search_engine_editor.is_dirty()
            && st.search_engine_editor.inspected_id != id
        {
            st.search_engine_editor.inspect_entry(
                id,
                &self.settings.search_engines,
                self.settings.language,
            );
        }
        if self.settings.search_engines.set_default(id) {
            self.persist_and_sync_settings(cx);
        }
        cx.notify();
    }

    pub(super) fn start_add_search_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.address.blur();
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut() {
            st.settings_search.blur();
            st.cancel_shortcut_recording();
            if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                st.link_click_edit = LinkClickEditState::Idle;
            }
            st.search_engine_editor.start_add(Instant::now());
        }
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        cx.notify();
    }

    pub(super) fn cancel_search_engine_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(tab_id) = self.active_settings_tab_id()
            && let Some(st) = self.settings_tabs.get_mut(&tab_id)
        {
            st.search_engine_editor
                .cancel_or_revert(&self.settings.search_engines, self.settings.language);
        }
        cx.notify();
    }

    pub(super) fn save_search_engine_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tab_id) = self.active_settings_tab_id() else {
            return false;
        };
        let Some((draft, is_adding, inspected_id)) = self.settings_tabs.get(&tab_id).map(|st| {
            (
                st.search_engine_editor.draft(),
                st.search_engine_editor.is_adding,
                st.search_engine_editor.inspected_id.clone(),
            )
        }) else {
            return false;
        };
        let reduce_motion = should_reduce_motion(&self.settings);
        let now = Instant::now();

        if is_adding {
            match self
                .settings
                .search_engines
                .add_custom(&draft, self.settings.language)
            {
                Ok(new_id) => {
                    if let Some(st) = self.settings_tabs.get_mut(&tab_id) {
                        if !reduce_motion {
                            st.search_engine_editor
                                .opening_rows
                                .insert(new_id.clone(), now);
                        }
                        st.search_engine_editor.inspect_entry(
                            &new_id,
                            &self.settings.search_engines,
                            self.settings.language,
                        );
                        let count = self.settings.search_engines.entries().len();
                        let content_h = 2.0 * crate::widgets::SEARCH_ENGINE_LIST_PADDING_PX
                            + (count as f32)
                                * (crate::widgets::SEARCH_ENGINE_ROW_HEIGHT_PX
                                    + crate::widgets::SEARCH_ENGINE_ROW_GAP_PX);
                        let max_scroll = (content_h
                            - crate::widgets::SEARCH_ENGINE_LIST_VIEWPORT_HEIGHT_PX)
                            .max(0.0);
                        let cur_top = (-f32::from(st.search_engine_list_scroll.offset().y))
                            .clamp(0.0, max_scroll);
                        let out = st
                            .search_engine_list_smooth_scroll
                            .borrow_mut()
                            .animate_to_target(max_scroll, cur_top, max_scroll, reduce_motion);
                        if reduce_motion {
                            st.search_engine_list_scroll
                                .set_offset(point(px(0.0), px(-out)));
                        }
                    }
                    if !reduce_motion {
                        self.bump_animation_pacing();
                    }
                    self.failed_standalone_favicons.clear();
                    self.persist_and_sync_settings(cx);
                    cx.notify();
                    true
                }
                Err(_) => {
                    if let Some(st) = self.settings_tabs.get_mut(&tab_id) {
                        st.search_engine_editor.submit_attempted = true;
                    }
                    cx.notify();
                    false
                }
            }
        } else {
            match self.settings.search_engines.update_entry(
                &inspected_id,
                &draft,
                self.settings.language,
            ) {
                Ok(changed) => {
                    if let Some(st) = self.settings_tabs.get_mut(&tab_id) {
                        st.search_engine_editor.inspect_entry(
                            &inspected_id,
                            &self.settings.search_engines,
                            self.settings.language,
                        );
                    }
                    if changed {
                        self.failed_standalone_favicons.clear();
                        self.persist_and_sync_settings(cx);
                    }
                    cx.notify();
                    true
                }
                Err(_) => {
                    if let Some(st) = self.settings_tabs.get_mut(&tab_id) {
                        st.search_engine_editor.submit_attempted = true;
                    }
                    cx.notify();
                    false
                }
            }
        }
    }

    pub(super) fn request_delete_inspected_search_engine(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target_id) = self.active_settings_state().and_then(|st| {
            (!st.search_engine_editor.is_adding && self.settings.search_engines.can_remove())
                .then(|| st.search_engine_editor.inspected_id.clone())
        }) else {
            return;
        };
        let Some(entry) = self.settings.search_engines.get(&target_id) else {
            return;
        };
        let lang = self.settings.language;
        let strings = lang.strings();
        let engine_name = entry.display_name(lang).to_string();
        let fallback_default_name = self
            .settings
            .search_engines
            .fallback_default_after_removing(&target_id)
            .map(|next| next.display_name(lang).to_string());
        let message = lang.format_search_engine_delete_confirm_message(
            &engine_name,
            fallback_default_name.as_deref(),
        );

        self.open_single_danger_confirm_dialog(
            "search-engine-delete-confirm-dialog",
            strings.settings_search_engine_delete_confirm_title,
            message,
            "search-engine-delete-confirm-cancel",
            "search-engine-delete-confirm-ok",
            strings.settings_search_engine_delete,
            move |this, cx| {
                this.delete_search_engine_by_id(&target_id, cx);
            },
            window,
            cx,
        );
    }

    pub(super) fn delete_search_engine_by_id(&mut self, victim_id: &str, cx: &mut Context<Self>) {
        if !self.settings.search_engines.can_remove() {
            return;
        }
        let reduce_motion = should_reduce_motion(&self.settings);
        let ghost_snapshot = (!reduce_motion)
            .then(|| {
                self.settings.search_engines.get(victim_id).map(|entry| {
                    let favicon = entry
                        .origin_url()
                        .and_then(|orig| self.site_favicons.get(&orig).cloned());
                    (
                        entry.display_name(self.settings.language).to_string(),
                        entry.keyword.clone(),
                        favicon,
                    )
                })
            })
            .flatten();

        let Some(removed_idx) = self.settings.search_engines.remove_entry(victim_id) else {
            return;
        };

        let active_settings_id = self.active_settings_tab_id();
        let mut bumped = false;
        for (&tab_id, st) in self.settings_tabs.iter_mut() {
            let was_inspecting_victim = !st.search_engine_editor.is_adding
                && st.search_engine_editor.inspected_id == victim_id;
            if Some(tab_id) == active_settings_id
                && let Some((ref title, ref keyword, ref favicon)) = ghost_snapshot
            {
                st.search_engine_editor.closing_seq =
                    st.search_engine_editor.closing_seq.wrapping_add(1);
                let seq = st.search_engine_editor.closing_seq;
                st.search_engine_editor
                    .closing_rows
                    .push(ClosingSearchEngineRow {
                        insert_index: removed_idx,
                        ghost_id: format!("closing-{victim_id}-{seq}"),
                        title: title.clone(),
                        keyword: keyword.clone(),
                        favicon: favicon.clone(),
                        started_at: Instant::now(),
                    });
                bumped = true;
            }
            if was_inspecting_victim {
                let entries = self.settings.search_engines.entries();
                let next_idx = removed_idx.min(entries.len() - 1);
                let next_id = entries[next_idx].id.clone();
                st.search_engine_editor.inspect_entry(
                    &next_id,
                    &self.settings.search_engines,
                    self.settings.language,
                );
            } else {
                st.search_engine_editor
                    .reconcile_with_catalog(&self.settings.search_engines, self.settings.language);
            }
        }
        if bumped {
            self.bump_animation_pacing();
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn restore_default_search_engines(&mut self, cx: &mut Context<Self>) {
        let reduce_motion = should_reduce_motion(&self.settings);
        let existing_ids: HashSet<String> = self
            .settings
            .search_engines
            .entries()
            .iter()
            .map(|e| e.id.clone())
            .collect();

        if !self.settings.search_engines.restore_builtin_engines() {
            return;
        }

        let active_settings_id = self.active_settings_tab_id();
        let mut bumped = false;
        let now = Instant::now();
        for (&tab_id, st) in self.settings_tabs.iter_mut() {
            if !reduce_motion && Some(tab_id) == active_settings_id {
                for entry in self.settings.search_engines.entries() {
                    if !existing_ids.contains(&entry.id) {
                        st.search_engine_editor
                            .opening_rows
                            .insert(entry.id.clone(), now);
                    }
                }
                if !st.search_engine_editor.opening_rows.is_empty() {
                    bumped = true;
                }
            }
            if !st.search_engine_editor.is_adding && !st.search_engine_editor.is_dirty() {
                let keep_id = if self
                    .settings
                    .search_engines
                    .get(&st.search_engine_editor.inspected_id)
                    .is_some()
                {
                    st.search_engine_editor.inspected_id.clone()
                } else {
                    self.settings.search_engines.default_id().to_string()
                };
                st.search_engine_editor.inspect_entry(
                    &keep_id,
                    &self.settings.search_engines,
                    self.settings.language,
                );
            }
        }
        if bumped {
            self.bump_animation_pacing();
        }
        self.failed_standalone_favicons.clear();
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn resolve_favicon_for_entry(
        &mut self,
        entry: &SearchEngineEntry,
        should_fetch_missing: bool,
        reduce_motion: bool,
        now: Instant,
        cx: &App,
    ) -> (Option<Arc<RenderImage>>, f32) {
        let Some(origin) = entry.origin_url() else {
            return (None, 1.0);
        };
        let candidates = entry.favicon_candidate_urls();
        let entry_id = entry.id.as_str();
        let origin = origin.as_str();
        let mut favicon = self.site_favicons.get(origin).cloned();
        if favicon.is_none()
            && let Some(bytes) = self.favicon_cache.get(origin)
            && let Some(decoded) = decode_favicon_render_image(&bytes, cx)
        {
            self.site_favicons
                .insert(origin.to_string(), decoded.clone());
            favicon = Some(decoded);
        }
        if should_fetch_missing
            && favicon.is_none()
            && !candidates.is_empty()
            && !self.in_flight_standalone_favicons.contains(origin)
            && self
                .failed_standalone_favicons
                .get(origin)
                .is_none_or(|&retry_at| now >= retry_at)
        {
            self.in_flight_standalone_favicons
                .insert(origin.to_string());
            if let Some(base) = std::env::var("VETRA_TEST_SEARCH_FAVICON_BASE_URL")
                .ok()
                .map(|s| s.trim().trim_end_matches('/').to_string())
                .filter(|s| !s.is_empty())
            {
                let override_url = format!("{base}/{entry_id}.ico");
                let _ = self
                    .engine
                    .fetch_standalone_favicon(origin, &[override_url.as_str()]);
            } else {
                let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
                let _ = self.engine.fetch_standalone_favicon(origin, &refs);
            }
        }

        let favicon_opacity = if reduce_motion {
            1.0
        } else if let Some(&started) = self.site_favicon_fade_in.get(origin) {
            let raw = (now.saturating_duration_since(started).as_secs_f32()
                / STANDALONE_FAVICON_FADE_DURATION.as_secs_f32())
            .clamp(0.0, 1.0);
            m3_standard(raw)
        } else {
            1.0
        };
        (favicon, favicon_opacity)
    }

    pub(super) fn collect_search_engine_items_and_editor(
        &mut self,
        tab_id: TabId,
        should_fetch_missing: bool,
        cx: &App,
    ) -> (Vec<SearchEngineItemView>, SearchEngineEditorView) {
        let now = Instant::now();
        let reduce_motion = should_reduce_motion(&self.settings);
        let language = self.settings.language;

        {
            let _ = self.settings_tab_state_mut(tab_id);
        }
        {
            let st = self
                .settings_tabs
                .get_mut(&tab_id)
                .expect("settings tab state");
            st.search_engine_editor
                .reconcile_with_catalog(&self.settings.search_engines, language);

            let search_q = st.settings_search.input.text().trim();
            if !search_q.is_empty()
                && !st.search_engine_editor.is_adding
                && !st.search_engine_editor.is_dirty()
                && !st.search_engine_editor.has_focus()
            {
                let matches = crate::pages::collect_settings_search_matches_with_links_and_engines(
                    search_q,
                    language,
                    "",
                    &self.settings.shortcuts,
                    &self.settings.link_clicks,
                    &self.settings.search_engines,
                );
                if let Some(first_id) = matches.search_engine_ids.first()
                    && !matches
                        .search_engine_ids
                        .contains(&st.search_engine_editor.inspected_id)
                {
                    st.search_engine_editor.inspect_entry(
                        first_id,
                        &self.settings.search_engines,
                        language,
                    );
                }
            }

            if reduce_motion {
                self.site_favicon_fade_in.clear();
                st.search_engine_editor.clear_animations();
            } else {
                self.site_favicon_fade_in.retain(|_, started| {
                    now.saturating_duration_since(*started) < STANDALONE_FAVICON_FADE_DURATION
                });
                st.search_engine_editor.opening_rows.retain(|_, started| {
                    now.saturating_duration_since(*started) < SEARCH_ENGINE_ROW_ENTER_DURATION
                });
                st.search_engine_editor.closing_rows.retain(|ghost| {
                    now.saturating_duration_since(ghost.started_at)
                        < SEARCH_ENGINE_ROW_EXIT_DURATION
                });
            }
        }

        let entries_snapshot: Vec<SearchEngineEntry> =
            self.settings.search_engines.entries().to_vec();
        let mut live_items = Vec::with_capacity(entries_snapshot.len());
        let mut inspected_favicon: (Option<Arc<RenderImage>>, f32) = (None, 1.0);

        let (is_adding, inspected_id, typed_url_for_preview) = {
            let st = &self.settings_tabs[&tab_id];
            (
                st.search_engine_editor.is_adding,
                st.search_engine_editor.inspected_id.clone(),
                st.search_engine_editor.url.input.text().to_string(),
            )
        };

        for entry in &entries_snapshot {
            let (favicon, favicon_opacity) =
                self.resolve_favicon_for_entry(entry, should_fetch_missing, reduce_motion, now, cx);

            if !is_adding && entry.id == inspected_id {
                inspected_favicon = (favicon.clone(), favicon_opacity);
            }

            let transition_phase = self.settings_tabs[&tab_id]
                .search_engine_editor
                .opening_rows
                .get(&entry.id)
                .map(|&started| {
                    let raw = (now.saturating_duration_since(started).as_secs_f32()
                        / SEARCH_ENGINE_ROW_ENTER_DURATION.as_secs_f32())
                    .clamp(0.0, 1.0);
                    m3_emphasized_decelerate(raw)
                });

            live_items.push(SearchEngineItemView {
                id: entry.id.clone(),
                title: entry.display_name(language).to_string(),
                keyword: entry.keyword.clone(),
                favicon,
                favicon_opacity,
                transition_phase,
                is_closing_ghost: false,
            });
        }

        // In Add mode, preview a cached favicon if the typed URL already matches a known origin
        // without firing live network requests on every half-typed keystroke.
        let (preview_favicon, preview_favicon_opacity) = if is_adding {
            let typed_url = typed_url_for_preview.as_str();
            let candidate_origin = vetra_core::url_origin_key(typed_url)
                .map(|o| format!("{o}/"))
                .or_else(|| {
                    let trimmed = typed_url.trim();
                    (!trimmed.is_empty() && !trimmed.contains("://"))
                        .then(|| format!("https://{trimmed}"))
                        .and_then(|u| vetra_core::url_origin_key(&u))
                        .map(|o| format!("{o}/"))
                });
            if let Some(orig) = candidate_origin {
                if let Some(cached) = self.site_favicons.get(&orig).cloned() {
                    (Some(cached), 1.0)
                } else if let Some(bytes) = self.favicon_cache.get(&orig)
                    && let Some(decoded) = decode_favicon_render_image(&bytes, cx)
                {
                    self.site_favicons.insert(orig, decoded.clone());
                    (Some(decoded), 1.0)
                } else {
                    (None, 1.0)
                }
            } else {
                (None, 1.0)
            }
        } else {
            inspected_favicon
        };

        let st = &self.settings_tabs[&tab_id];
        // Splice closing row ghosts at their original indices so deleted rows smoothly collapse.
        for ghost in &st.search_engine_editor.closing_rows {
            let raw = (now
                .saturating_duration_since(ghost.started_at)
                .as_secs_f32()
                / SEARCH_ENGINE_ROW_EXIT_DURATION.as_secs_f32())
            .clamp(0.0, 1.0);
            let phase = (1.0 - m3_emphasized_accelerate(raw)).clamp(0.0, 1.0);
            let idx = ghost.insert_index.min(live_items.len());
            live_items.insert(
                idx,
                SearchEngineItemView {
                    id: ghost.ghost_id.clone(),
                    title: ghost.title.clone(),
                    keyword: ghost.keyword.clone(),
                    favicon: ghost.favicon.clone(),
                    favicon_opacity: 1.0,
                    transition_phase: Some(phase),
                    is_closing_ghost: true,
                },
            );
        }

        let editor_view = SearchEngineEditorView {
            inspected_id: st.search_engine_editor.inspected_id.clone(),
            is_adding: st.search_engine_editor.is_adding,
            is_dirty: st.search_engine_editor.is_dirty(),
            submit_attempted: st.search_engine_editor.submit_attempted,
            preview_favicon,
            preview_favicon_opacity,
            name: SearchEngineEditorState::field_view(&st.search_engine_editor.name),
            keyword: SearchEngineEditorState::field_view(&st.search_engine_editor.keyword),
            url: SearchEngineEditorState::field_view(&st.search_engine_editor.url),
        };

        (live_items, editor_view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_state_cycles_tab_focus_tracks_dirty_drafts_and_syncs_language_and_deletions() {
        let now = Instant::now();
        let mut catalog = SearchEngineCatalog::default();
        let mut editor = SearchEngineEditorState::new(&catalog, Language::English, now);
        assert_eq!(editor.inspected_id, "google");
        assert_eq!(editor.name.input.text(), "Google");
        assert_eq!(editor.keyword.input.text(), "g");
        assert!(!editor.is_dirty());

        // Inspect Yandex in English -> switch catalog language to Russian -> untouched name updates to Яндекс.
        editor.inspect_entry("yandex", &catalog, Language::English);
        assert_eq!(editor.name.input.text(), "Yandex");
        editor.reconcile_with_catalog(&catalog, Language::Russian);
        assert_eq!(editor.name.input.text(), "Яндекс");
        assert!(!editor.is_dirty());

        // Dirty edits are preserved across reconcile until explicitly cancelled or saved.
        editor.keyword.input.set_text("ян");
        assert!(editor.is_dirty());
        editor.reconcile_with_catalog(&catalog, Language::English);
        assert_eq!(editor.keyword.input.text(), "ян");

        editor.cancel_or_revert(&catalog, Language::Russian);
        assert!(!editor.is_dirty());
        assert_eq!(editor.keyword.input.text(), "ya");

        // Add mode focuses Name and cycles Tab / Shift+Tab across Name <-> Keyword <-> Url.
        editor.start_add(now);
        assert!(editor.is_adding);
        assert_eq!(editor.focused_field(), Some(SearchEngineEditorField::Name));
        assert!(editor.cycle_tab_focus(false, now));
        assert_eq!(
            editor.focused_field(),
            Some(SearchEngineEditorField::Keyword)
        );
        assert!(editor.cycle_tab_focus(false, now));
        assert_eq!(editor.focused_field(), Some(SearchEngineEditorField::Url));
        assert!(editor.cycle_tab_focus(false, now));
        assert_eq!(editor.focused_field(), Some(SearchEngineEditorField::Name));
        assert!(editor.cycle_tab_focus(true, now));
        assert_eq!(editor.focused_field(), Some(SearchEngineEditorField::Url));

        // Cancelling Add mode returns to the previously inspected entry.
        editor.cancel_or_revert(&catalog, Language::Russian);
        assert!(!editor.is_adding);
        assert_eq!(editor.inspected_id, "yandex");

        // External removal of the inspected entry reconciles cleanly onto the default engine.
        catalog.remove_entry("yandex");
        editor.reconcile_with_catalog(&catalog, Language::Russian);
        assert_eq!(editor.inspected_id, "google");
        assert_eq!(editor.name.input.text(), "Google");
    }
}
