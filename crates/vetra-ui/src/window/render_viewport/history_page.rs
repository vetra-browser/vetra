use super::super::*;

struct HistoryPageGroupsSnapshot {
    total_entries_count: usize,
    selected_count: usize,
    remaining_hidden_count: usize,
    visible_ordered_ids: Vec<HistoryEntryId>,
    groups: Vec<HistoryDayGroupView>,
}

impl VetraWindow {
    fn refresh_history_query_cache(
        &mut self,
        search_query: &str,
        now_ms: i64,
        offset_min: i32,
        day_bucket: i64,
    ) {
        let current_rev = self.shared_history.lock().map_or(0, |g| g.revision);
        let cache_hit = self
            .internal_pages
            .history_query_cache
            .as_ref()
            .is_some_and(|c| {
                c.revision == current_rev
                    && c.local_day_bucket == day_bucket
                    && c.language == self.settings.language
                    && c.search_query == search_query
            });
        if cache_hit {
            return;
        }
        let (total_entries_count, groups) =
            self.shared_history.lock().map_or((0, Vec::new()), |g| {
                (
                    g.history.len(),
                    g.history.query_grouped(
                        search_query,
                        now_ms,
                        offset_min,
                        self.settings.language,
                    ),
                )
            });
        self.internal_pages.history_query_cache = Some(HistoryQueryCache {
            revision: current_rev,
            search_query: search_query.to_string(),
            language: self.settings.language,
            local_day_bucket: day_bucket,
            total_entries_count,
            groups,
        });
    }

    fn build_history_page_groups(
        &self,
        offset_min: i32,
        cx: &mut Context<Self>,
    ) -> HistoryPageGroupsSnapshot {
        let (total_entries_count, raw_groups): (usize, &[vetra_core::HistoryDayGroup]) = self
            .internal_pages
            .history_query_cache
            .as_ref()
            .map_or((0, &[]), |c| (c.total_entries_count, c.groups.as_slice()));
        let total_matching: usize = raw_groups.iter().map(|g| g.entries.len()).sum();
        let limit = self
            .internal_pages
            .history_visible_limit
            .max(HISTORY_PAGE_INITIAL_LIMIT);
        let remaining_hidden_count = total_matching.saturating_sub(limit);
        let mut visible_ordered_ids: Vec<HistoryEntryId> = Vec::new();
        let mut budget = limit;
        let mut group_views = Vec::new();
        let mut selected_matching_count = 0usize;

        for grp in raw_groups {
            let all_matching_ids: Vec<HistoryEntryId> = grp.entries.iter().map(|e| e.id).collect();
            for &id in &all_matching_ids {
                if self.internal_pages.history_selected_ids.contains(&id) {
                    selected_matching_count += 1;
                }
            }
            if budget == 0 {
                continue;
            }
            let take_n = grp.entries.len().min(budget);
            budget -= take_n;
            let check_state = resolve_group_check_state(
                &all_matching_ids,
                &self.internal_pages.history_selected_ids,
            );
            let mut rows = Vec::with_capacity(take_n);
            for entry in grp.entries.iter().take(take_n) {
                visible_ordered_ids.push(entry.id);
                let dt = civil_datetime_from_unix_ms(entry.visited_at_ms, offset_min);
                let favicon = self.resolve_cached_favicon_image(&entry.url, cx);
                let selected = self.internal_pages.history_selected_ids.contains(&entry.id);
                rows.push(HistoryEntryRowView {
                    id: entry.id,
                    time_text: format_wall_time(dt.hour, dt.minute),
                    title: entry.title.clone(),
                    url: entry.url.clone(),
                    favicon,
                    selected,
                });
            }
            group_views.push(HistoryDayGroupView {
                date: grp.date,
                heading: grp.heading.clone(),
                all_matching_ids,
                check_state,
                rows,
            });
        }
        HistoryPageGroupsSnapshot {
            total_entries_count,
            selected_count: selected_matching_count,
            remaining_hidden_count,
            visible_ordered_ids,
            groups: group_views,
        }
    }

    fn handle_history_search_mouse_down(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.address.blur();
        self.blur_active_settings_inputs();
        self.select_state.dismiss();
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        let was_focused = self.internal_pages.history_search.focused;
        self.internal_pages.history_search.handle_mouse_down(
            f32::from(event.position.x),
            event.click_count,
            event.modifiers.shift,
            Instant::now(),
        );
        debug!(
            was_focused,
            now_focused = self.internal_pages.history_search.focused,
            window_focused = self.focus_handle.is_focused(window),
            click_count = event.click_count,
            "History search mouse down"
        );
        cx.stop_propagation();
        cx.notify();
    }

    fn handle_history_clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.internal_pages.history_search.input.set_text("");
        self.internal_pages.history_search.focused = true;
        self.internal_pages.history_search.stop_dragging();
        self.internal_pages.history_search.caret_active_at = Instant::now();
        self.internal_pages.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
        self.select_state.dismiss();
        self.reset_history_scroll();
        self.focus_handle.focus(window, cx);
        let _ = self.engine.focus_host();
        debug!(
            window_focused = self.focus_handle.is_focused(window),
            "History search cleared and focused"
        );
        cx.notify();
    }

    fn handle_history_open_entry(
        &mut self,
        url: &str,
        disp: LinkClickDisposition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match disp.resolve_link_click(&self.settings.link_clicks, None) {
            ResolvedLinkClick::Open(open_disp) => {
                self.open_url_from_link(self.state.active_tab, url, open_disp, Some(window), cx);
            }
            ResolvedLinkClick::Default => {
                if let Some(active_id) = self.state.active_tab {
                    self.address.input.set_text(url.to_string());
                    self.address.blur();
                    self.navigate_tab_normalized(active_id, url, Some(cx));
                    self.sync_session_persistence(Instant::now(), false);
                    cx.notify();
                }
            }
            ResolvedLinkClick::Ignored => {}
        }
    }

    fn handle_clear_history_selection(&mut self, cx: &mut Context<Self>) {
        if self
            .internal_pages
            .history_search
            .input
            .text()
            .trim()
            .is_empty()
        {
            self.internal_pages.history_selected_ids.clear();
        } else {
            let matching = self.matching_selected_history_ids();
            self.internal_pages
                .history_selected_ids
                .retain(|id| !matching.contains(id));
        }
        self.internal_pages.history_selection_anchor = None;
        cx.notify();
    }

    fn build_history_page_actions(
        visible_ordered_ids: Vec<HistoryEntryId>,
        cx: &mut Context<Self>,
    ) -> HistoryPageActions {
        HistoryPageActions {
            search_mouse_down: Box::new(cx.listener(Self::handle_history_search_mouse_down)),
            clear_search: Box::new(cx.listener(|this, _, window, cx| {
                this.handle_history_clear_search(window, cx);
            })),
            toggle_clear_range_select: Box::new(cx.listener(|this, _, window, cx| {
                this.address.blur();
                this.internal_pages.history_search.blur();
                this.focus_handle.focus(window, cx);
                this.select_state.toggle("history-clear-range-select");
                cx.notify();
            })),
            dismiss_clear_range_select: Box::new(cx.listener(|this, _, _, cx| {
                if this.select_state.dismiss() {
                    cx.notify();
                }
            })),
            select_clear_range: Rc::new(cx.listener(|this, &range, _, cx| {
                this.select_state.dismiss();
                this.internal_pages.history_clear_range = range;
                cx.notify();
            })),
            request_clear_range: Box::new(cx.listener(|this, _, window, cx| {
                this.select_state.dismiss();
                this.request_clear_history_range(window, cx);
            })),
            open_settings: Box::new(cx.listener(
                |this, &disp: &LinkClickDisposition, window, cx| {
                    match disp.resolve_link_click(&this.settings.link_clicks, None) {
                        ResolvedLinkClick::Open(open_disp) => {
                            this.open_url_from_link(
                                this.state.active_tab,
                                SettingsSection::General.url(),
                                open_disp,
                                Some(window),
                                cx,
                            );
                        }
                        ResolvedLinkClick::Default => {
                            this.open_settings_tab(Some(SettingsSection::General), cx);
                        }
                        ResolvedLinkClick::Ignored => {}
                    }
                },
            )),
            open_entry: Rc::new(cx.listener(
                |this, (url, disp): &(String, LinkClickDisposition), window, cx| {
                    this.handle_history_open_entry(url, *disp, window, cx);
                },
            )),
            toggle_entry: Rc::new(cx.listener(
                move |this, &(entry_id, shift): &(HistoryEntryId, bool), _, cx| {
                    apply_history_item_toggle(
                        &mut this.internal_pages.history_selected_ids,
                        &mut this.internal_pages.history_selection_anchor,
                        &visible_ordered_ids,
                        entry_id,
                        shift,
                    );
                    cx.notify();
                },
            )),
            toggle_day_group: Rc::new(cx.listener(
                |this, group_ids: &Vec<HistoryEntryId>, _, cx| {
                    apply_history_day_group_toggle(
                        &mut this.internal_pages.history_selected_ids,
                        group_ids,
                    );
                    cx.notify();
                },
            )),
            delete_selected: Box::new(cx.listener(|this, _, window, cx| {
                this.select_state.dismiss();
                this.request_delete_selected_history_entries(window, cx);
            })),
            clear_selection: Box::new(cx.listener(|this, _, _, cx| {
                this.handle_clear_history_selection(cx);
            })),
            show_more: Box::new(cx.listener(|this, _, _, cx| {
                this.internal_pages.history_visible_limit = this
                    .internal_pages
                    .history_visible_limit
                    .saturating_add(HISTORY_PAGE_LOAD_MORE_STEP);
                cx.notify();
            })),
        }
    }

    pub(super) fn render_history_internal_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.ui_palette();
        let now_ms = current_unix_ms();
        let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
        let day_bucket = local_day_bucket(now_ms, offset_min);
        let search_query = self.internal_pages.history_search.input.text().to_string();
        self.refresh_history_query_cache(&search_query, now_ms, offset_min, day_bucket);
        let snap = self.build_history_page_groups(offset_min, cx);
        let page_data = HistoryPageData {
            palette,
            language: self.settings.language,
            scroll_handle: self.internal_pages.history_scroll.clone(),
            smooth_scroll: self.internal_pages.history_smooth_scroll.clone(),
            overlay_scrollbars: self.prefers_overlay_scrollbars,
            retention: self.settings.history_retention,
            clear_range: self.internal_pages.history_clear_range,
            clear_range_select_open: self.select_state.is_open("history-clear-range-select"),
            total_entries_count: snap.total_entries_count,
            selected_count: snap.selected_count,
            remaining_hidden_count: snap.remaining_hidden_count,
            groups: snap.groups,
            search_query,
            search_focused: self.internal_pages.history_search.focused,
            search_cursor: self.internal_pages.history_search.input.cursor(),
            search_selection: self.internal_pages.history_search.input.selected_range(),
            search_caret_active_at: self.internal_pages.history_search.caret_active_at,
            search_text_line: self.internal_pages.history_search.shaped_line.clone(),
            search_text_origin_x: self.internal_pages.history_search.text_origin_x.clone(),
        };
        let page_actions = Self::build_history_page_actions(snap.visible_ordered_ids, cx);
        render_history_page(page_data, page_actions).into_any_element()
    }
}
