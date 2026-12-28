use super::*;

impl VetraWindow {
    pub(super) fn render_viewport_slot(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let engine_rc = self.engine.clone();
        let host_attached = self.host_attached.clone();
        let host_id = self.host_id;
        let pending_adopt_transfer_tab = self.pending_adopt_transfer_tab.clone();
        let startup_load_queue = self.startup_load_queue.clone();
        let last_viewport = self.last_viewport.clone();
        let viewport_guard = self.viewport_guard.clone();
        let pending_paint_flush = self.pending_paint_flush.clone();
        let active_tab = self.state.active_tab().cloned();
        let adopt_skip_id = pending_adopt_transfer_tab.get();
        let initial_active_web_tab: Option<(TabId, String)> = if !*self.host_attached.borrow() {
            active_tab
                .as_ref()
                .filter(|t| {
                    !t.is_internal()
                        && !t.url.trim().is_empty()
                        && t.lifecycle != TabLifecycle::Unloaded
                        && Some(t.id) != adopt_skip_id
                })
                .map(|t| (t.id, t.url.clone()))
        } else {
            None
        };
        let active_internal = active_tab.as_ref().and_then(|t| t.internal_page());
        let active_unloaded_web = active_tab
            .as_ref()
            .filter(|t| !t.is_internal() && t.lifecycle == TabLifecycle::Unloaded)
            .cloned();
        let initial_chrome_claims_focus = self.chrome_claims_keyboard_focus();
        let backend_name = self.engine.backend_name();
        let is_fullscreen = self.visual_fullscreen();
        let web_fullscreen_backdrop = is_fullscreen
            && active_internal.is_none()
            && active_unloaded_web.is_none()
            && backend_name != "stub";

        let cef_extra_reserve_logical = if !is_fullscreen
            && self.tab_bar_slide.cef_reserves_tab_bar()
            && !self.tab_bar_slide.is_settled()
        {
            self.measured_tab_bar_height.get() * (1.0 - self.tab_bar_slide.phase())
        } else {
            0.0
        };

        let slot_canvas = canvas(
            move |bounds, window, _cx| {
                let scale = window.scale_factor();
                let win_phys = window_physical_size(window);
                let adj_y_logical = f32::from(bounds.origin.y) + cef_extra_reserve_logical;
                let adj_h_logical =
                    (f32::from(bounds.size.height) - cef_extra_reserve_logical).max(1.0);
                let rect = ViewportRect {
                    x: (f32::from(bounds.origin.x) * scale).round() as i32,
                    y: (adj_y_logical * scale).round() as i32,
                    width: (f32::from(bounds.size.width) * scale).max(1.0).round() as u32,
                    height: (adj_h_logical * scale).max(1.0).round() as u32,
                };

                if f32::from(bounds.size.width) < 2.0 || f32::from(bounds.size.height) < 2.0 {
                    return;
                }
                pending_paint_flush.store(false, Ordering::Release);
                let mut attached = host_attached.borrow_mut();
                if !*attached {
                    match window.window_handle() {
                        Ok(wh) => {
                            debug!(?rect, "Attaching web engine to GPUI host window");
                            match engine_rc.attach_host(wh.as_raw(), rect) {
                                Ok(()) => {
                                    *attached = true;
                                    *last_viewport.borrow_mut() = rect;
                                    engine_rc.set_host_keyboard_focus_claimed(
                                        initial_chrome_claims_focus,
                                    );
                                    if let Some(adopted_id) = pending_adopt_transfer_tab.take() {
                                        debug!(
                                            ?adopted_id,
                                            ?host_id,
                                            "Transferring adopted live tab into new host window"
                                        );
                                        if let Err(err) =
                                            engine_rc.transfer_tab(adopted_id, host_id)
                                        {
                                            warn!(%err, "transfer_tab failed on adopt");
                                        }
                                    }
                                    if let Some((tab_id, ref tab_url)) = initial_active_web_tab {
                                        debug!(
                                            ?tab_id,
                                            url = %tab_url,
                                            "Ensuring initial active tab loaded"
                                        );
                                        if let Err(err) =
                                            engine_rc.ensure_tab_loaded(tab_id, tab_url)
                                        {
                                            warn!(%err, "ensure_tab_loaded failed");
                                        }
                                    }
                                    let prio_id =
                                        initial_active_web_tab.as_ref().map(|(id, _)| *id);
                                    startup_load_queue.borrow_mut().arm(prio_id, Instant::now());
                                    if let Some(ref tab) = active_tab {
                                        if tab.is_internal()
                                            || tab.url.trim().is_empty()
                                            || tab.lifecycle == TabLifecycle::Unloaded
                                        {
                                            let _ = engine_rc.set_active_tab(None);
                                        } else if let Err(err) =
                                            engine_rc.set_active_tab(Some(tab.id))
                                        {
                                            warn!(%err, "set_active_tab failed");
                                        }
                                    }
                                }
                                Err(err) => warn!(%err, "attach_host failed"),
                            }
                        }
                        Err(err) => warn!(%err, "window_handle() failed"),
                    }
                } else if let Some(filtered) = viewport_guard.borrow_mut().filter_canvas_viewport(
                    win_phys,
                    rect,
                    Instant::now(),
                ) && *last_viewport.borrow() != filtered
                {
                    *last_viewport.borrow_mut() = filtered;
                    let _ = engine_rc.set_viewport(filtered);
                }
            },
            |_bounds, _state, _window, _cx| {},
        )
        .size_full();

        let mut container = div().relative().flex_1().size_full().child(slot_canvas);
        if web_fullscreen_backdrop {
            container = container.bg(gpui::black());
        }

        if let Some(page) = active_internal {
            let palette = self.ui_palette();
            let page_overlay = div().absolute().inset_0().on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let mut changed = false;
                    if this.address.focused {
                        this.address.blur();
                        debug!(target_page = ?page, "Blurred address input via internal page overlay click");
                        changed = true;
                    }
                    if this.blur_active_settings_inputs() {
                        debug!(target_page = ?page, "Blurred settings inputs via internal page overlay click");
                        changed = true;
                    }
                    if this.history_search.focused {
                        this.history_search.blur();
                        debug!(target_page = ?page, "Blurred history search via internal page overlay click");
                        changed = true;
                    }
                    if let Some(st) = this.active_settings_state_mut()
                        && matches!(st.shortcut_edit, ShortcutEditState::Recording { .. })
                    {
                        st.shortcut_edit = ShortcutEditState::Idle;
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            );

            container = match page {
                InternalPage::NewTab => {
                    let data = NewTabPageData {
                        palette,
                        app_name: APP_NAME.to_string(),
                        is_anonymous: self.is_anonymous,
                        language: self.settings.language,
                    };
                    container.child(page_overlay.child(render_new_tab_page(data)))
                }
                InternalPage::Downloads => {
                    let entries = self.downloads_entries_snapshot();
                    let has_finished = entries.iter().any(|e| e.state.is_finished());
                    let data = crate::pages::DownloadsPageData {
                        palette,
                        language: self.settings.language,
                        scroll_handle: self.downloads_scroll.clone(),
                        smooth_scroll: self.downloads_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        is_anonymous: self.is_anonymous,
                        filter: self.downloads_filter,
                        entries,
                        has_finished,
                        search_query: self.downloads_search.input.text().to_string(),
                        search_focused: self.downloads_search.focused,
                        search_cursor: self.downloads_search.input.cursor(),
                        search_selection: self.downloads_search.input.selected_range(),
                        search_caret_active_at: self.downloads_search.caret_active_at,
                        search_text_line: self.downloads_search.shaped_line.clone(),
                        search_text_origin_x: self.downloads_search.text_origin_x.clone(),
                    };
                    let actions = crate::pages::DownloadsPageActions {
                        on_search_mouse_down: Box::new(cx.listener(
                            |this, event: &gpui::MouseDownEvent, window, cx| {
                                this.address.blur();
                                this.history_search.blur();
                                this.blur_active_settings_inputs();
                                this.downloads_search.handle_mouse_down(
                                    f32::from(event.position.x),
                                    event.click_count,
                                    event.modifiers.shift,
                                    Instant::now(),
                                );
                                this.focus_handle.focus(window, cx);
                                this.sync_engine_keyboard_focus_claim();
                                cx.notify();
                            },
                        )),
                        on_clear_search: Box::new(cx.listener(|this, _, _, cx| {
                            this.downloads_search.input.set_text("");
                            cx.notify();
                        })),
                        on_select_filter: Rc::new(cx.listener(|this, &filter, _, cx| {
                            this.downloads_filter = filter;
                            cx.notify();
                        })),
                        on_open_downloads_folder: Box::new(cx.listener(|this, _, _, _| {
                            this.open_downloads_folder_in_os();
                        })),
                        on_clear_finished: Box::new(cx.listener(|this, _, _, cx| {
                            this.clear_finished_downloads(cx);
                        })),
                        on_open_file: Rc::new(cx.listener(|this, &id, _, cx| {
                            this.open_download_file(id, cx);
                        })),
                        on_show_in_folder: Rc::new(cx.listener(|this, &id, _, cx| {
                            this.show_download_in_folder(id, cx);
                        })),
                        on_pause: Rc::new(cx.listener(|this, &id, _, cx| {
                            this.pause_download_by_id(id, cx);
                        })),
                        on_resume: Rc::new(cx.listener(|this, &id, _, cx| {
                            this.resume_download_by_id(id, cx);
                        })),
                        on_cancel: Rc::new(cx.listener(|this, &id, _, cx| {
                            this.cancel_download_by_id(id, cx);
                        })),
                        on_retry: Rc::new(cx.listener(|this, &id, _, cx| {
                            this.retry_download_by_id(id, cx);
                        })),
                        on_copy_link: Rc::new(cx.listener(|this, &id, _, cx| {
                            this.copy_download_link(id, cx);
                        })),
                        on_remove: Rc::new(cx.listener(|this, &id, _, cx| {
                            this.remove_download_by_id(id, cx);
                        })),
                    };
                    container.child(
                        page_overlay.child(crate::pages::render_downloads_page(data, actions)),
                    )
                }
                InternalPage::History => {
                    let now_ms = current_unix_ms();
                    let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
                    let day_bucket = local_day_bucket(now_ms, offset_min);
                    let search_query = self.history_search.input.text().to_string();
                    let current_rev = self.shared_history.lock().map(|g| g.revision).unwrap_or(0);
                    let cache_hit = self.history_query_cache.as_ref().is_some_and(|c| {
                        c.revision == current_rev
                            && c.local_day_bucket == day_bucket
                            && c.language == self.settings.language
                            && c.search_query == search_query
                    });
                    if !cache_hit {
                        let (total_entries_count, groups) = self
                            .shared_history
                            .lock()
                            .map(|g| {
                                (
                                    g.history.len(),
                                    g.history.query_grouped(
                                        &search_query,
                                        now_ms,
                                        offset_min,
                                        self.settings.language,
                                    ),
                                )
                            })
                            .unwrap_or((0, Vec::new()));
                        self.history_query_cache = Some(HistoryQueryCache {
                            revision: current_rev,
                            search_query: search_query.clone(),
                            language: self.settings.language,
                            local_day_bucket: day_bucket,
                            total_entries_count,
                            groups,
                        });
                    }
                    let (total_entries_count, raw_groups): (usize, &[vetra_core::HistoryDayGroup]) =
                        self.history_query_cache
                            .as_ref()
                            .map(|c| (c.total_entries_count, c.groups.as_slice()))
                            .unwrap_or((0, &[]));

                    let total_matching: usize = raw_groups.iter().map(|g| g.entries.len()).sum();
                    let limit = self.history_visible_limit.max(HISTORY_PAGE_INITIAL_LIMIT);
                    let remaining_hidden_count = total_matching.saturating_sub(limit);
                    let mut visible_ordered_ids: Vec<HistoryEntryId> = Vec::new();
                    let mut budget = limit;
                    let mut group_views = Vec::new();
                    let mut selected_matching_count = 0usize;

                    for grp in raw_groups {
                        let all_matching_ids: Vec<HistoryEntryId> =
                            grp.entries.iter().map(|e| e.id).collect();
                        for &id in &all_matching_ids {
                            if self.history_selected_ids.contains(&id) {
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
                            &self.history_selected_ids,
                        );
                        let mut rows = Vec::with_capacity(take_n);
                        for entry in grp.entries.iter().take(take_n) {
                            visible_ordered_ids.push(entry.id);
                            let dt = civil_datetime_from_unix_ms(entry.visited_at_ms, offset_min);
                            let favicon = self.resolve_cached_favicon_image(&entry.url, cx);
                            let selected = self.history_selected_ids.contains(&entry.id);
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

                    let page_data = HistoryPageData {
                        palette,
                        language: self.settings.language,
                        scroll_handle: self.history_scroll.clone(),
                        smooth_scroll: self.history_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        retention: self.settings.history_retention,
                        clear_range: self.history_clear_range,
                        clear_range_select_open: self
                            .select_state
                            .is_open("history-clear-range-select"),
                        total_entries_count,
                        selected_count: selected_matching_count,
                        remaining_hidden_count,
                        groups: group_views,
                        search_query,
                        search_focused: self.history_search.focused,
                        search_cursor: self.history_search.input.cursor(),
                        search_selection: self.history_search.input.selected_range(),
                        search_caret_active_at: self.history_search.caret_active_at,
                        search_text_line: self.history_search.shaped_line.clone(),
                        search_text_origin_x: self.history_search.text_origin_x.clone(),
                    };

                    let page_actions = HistoryPageActions {
                        on_search_mouse_down: Box::new(cx.listener(
                            |this, event: &gpui::MouseDownEvent, window, cx| {
                                this.address.blur();
                                this.blur_active_settings_inputs();
                                this.select_state.dismiss();
                                this.focus_handle.focus(window, cx);
                                let _ = this.engine.focus_host();
                                let was_focused = this.history_search.focused;
                                this.history_search.handle_mouse_down(
                                    f32::from(event.position.x),
                                    event.click_count,
                                    event.modifiers.shift,
                                    Instant::now(),
                                );
                                debug!(
                                    was_focused,
                                    now_focused = this.history_search.focused,
                                    window_focused = this.focus_handle.is_focused(window),
                                    click_count = event.click_count,
                                    "History search mouse down"
                                );
                                cx.stop_propagation();
                                cx.notify();
                            },
                        )),
                        on_clear_search: Box::new(cx.listener(|this, _, window, cx| {
                            this.history_search.input.set_text("");
                            this.history_search.focused = true;
                            this.history_search.stop_dragging();
                            this.history_search.caret_active_at = Instant::now();
                            this.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                            this.select_state.dismiss();
                            this.reset_history_scroll();
                            this.focus_handle.focus(window, cx);
                            let _ = this.engine.focus_host();
                            debug!(
                                window_focused = this.focus_handle.is_focused(window),
                                "History search cleared and focused"
                            );
                            cx.notify();
                        })),
                        on_toggle_clear_range_select: Box::new(cx.listener(
                            |this, _, window, cx| {
                                this.address.blur();
                                this.history_search.blur();
                                this.focus_handle.focus(window, cx);
                                this.select_state.toggle("history-clear-range-select");
                                cx.notify();
                            },
                        )),
                        on_dismiss_clear_range_select: Box::new(cx.listener(|this, _, _, cx| {
                            if this.select_state.dismiss() {
                                cx.notify();
                            }
                        })),
                        on_select_clear_range: Rc::new(cx.listener(|this, &range, _, cx| {
                            this.select_state.dismiss();
                            this.history_clear_range = range;
                            cx.notify();
                        })),
                        on_request_clear_range: Box::new(cx.listener(|this, _, window, cx| {
                            this.select_state.dismiss();
                            this.request_clear_history_range(window, cx);
                        })),
                        on_open_settings: Box::new(cx.listener(
                            |this, &disp: &LinkClickDisposition, window, cx| {
                                match disp.resolve_link_click(&this.settings.link_clicks, None) {
                                    ResolvedLinkClick::Open(open_disp) => {
                                        this.open_url_from_link(
                                            this.state.active_tab,
                                            SettingsSection::General.url().to_string(),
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
                        on_open_entry: Rc::new(cx.listener(
                            |this, (url, disp): &(String, LinkClickDisposition), window, cx| {
                                match disp.resolve_link_click(&this.settings.link_clicks, None) {
                                    ResolvedLinkClick::Open(open_disp) => {
                                        this.open_url_from_link(
                                            this.state.active_tab,
                                            url.clone(),
                                            open_disp,
                                            Some(window),
                                            cx,
                                        );
                                    }
                                    ResolvedLinkClick::Default => {
                                        if let Some(active_id) = this.state.active_tab {
                                            this.address.input.set_text(url.clone());
                                            this.address.blur();
                                            this.navigate_tab_normalized(
                                                active_id,
                                                url.clone(),
                                                Some(cx),
                                            );
                                            this.sync_session_persistence(Instant::now(), false);
                                            cx.notify();
                                        }
                                    }
                                    ResolvedLinkClick::Ignored => {}
                                }
                            },
                        )),
                        on_toggle_entry: Rc::new(cx.listener(
                            move |this, &(entry_id, shift): &(HistoryEntryId, bool), _, cx| {
                                apply_history_item_toggle(
                                    &mut this.history_selected_ids,
                                    &mut this.history_selection_anchor,
                                    &visible_ordered_ids,
                                    entry_id,
                                    shift,
                                );
                                cx.notify();
                            },
                        )),
                        on_toggle_day_group: Rc::new(cx.listener(
                            |this, group_ids: &Vec<HistoryEntryId>, _, cx| {
                                apply_history_day_group_toggle(
                                    &mut this.history_selected_ids,
                                    group_ids,
                                );
                                cx.notify();
                            },
                        )),
                        on_delete_selected: Box::new(cx.listener(|this, _, window, cx| {
                            this.select_state.dismiss();
                            this.request_delete_selected_history_entries(window, cx);
                        })),
                        on_clear_selection: Box::new(cx.listener(|this, _, _, cx| {
                            if this.history_search.input.text().trim().is_empty() {
                                this.history_selected_ids.clear();
                            } else {
                                let matching = this.matching_selected_history_ids();
                                this.history_selected_ids
                                    .retain(|id| !matching.contains(id));
                            }
                            this.history_selection_anchor = None;
                            cx.notify();
                        })),
                        on_show_more: Box::new(cx.listener(|this, _, _, cx| {
                            this.history_visible_limit = this
                                .history_visible_limit
                                .saturating_add(HISTORY_PAGE_LOAD_MORE_STEP);
                            cx.notify();
                        })),
                    };

                    container
                        .child(page_overlay.child(render_history_page(page_data, page_actions)))
                }
                InternalPage::Settings(active_section) => {
                    self.sync_active_settings_view(active_section);
                    let Some(settings_tab_id) = self.state.active_tab else {
                        return container;
                    };
                    let settings_path = std::path::absolute(&self.config.settings_path)
                        .unwrap_or_else(|_| self.config.settings_path.clone())
                        .display()
                        .to_string();
                    let has_search_query = self
                        .settings_tabs
                        .get(&settings_tab_id)
                        .is_some_and(|st| !st.settings_search.input.text().trim().is_empty());
                    let should_fetch_search_favicons =
                        active_section == SettingsSection::Search || has_search_query;
                    let (search_engine_items, search_engine_editor) = self
                        .collect_search_engine_items_and_editor(
                            settings_tab_id,
                            should_fetch_search_favicons,
                            cx,
                        );
                    let site_permissions = self.current_site_permissions();
                    let is_sites_visible =
                        active_section == SettingsSection::Sites || has_search_query;
                    if let Some(st) = self.settings_tabs.get_mut(&settings_tab_id) {
                        st.sites_settings_ui
                            .reconcile_sites_for_render(&site_permissions, is_sites_visible);
                    }
                    let st = &self.settings_tabs[&settings_tab_id];
                    let site_favicons: HashMap<String, Arc<RenderImage>> = site_permissions
                        .sites
                        .keys()
                        .chain(site_permissions.site_zoom.keys())
                        .chain(st.sites_settings_ui.added_empty_sites.iter())
                        .chain(st.sites_settings_ui.closing_sites.keys())
                        .filter_map(|origin| {
                            self.resolve_cached_favicon_image(origin, cx)
                                .map(|img| (origin.clone(), img))
                        })
                        .collect();
                    let page_data = SettingsPageData {
                        palette,
                        language: self.settings.language,
                        active_section,
                        scroll_handle: st.settings_scroll.clone(),
                        smooth_scroll: st.settings_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        language_select_open: self.select_state.is_open("setting-language-select"),
                        history_retention_select_open: self
                            .select_state
                            .is_open("setting-history-retention-select"),
                        idle_unload_select_open: self
                            .select_state
                            .is_open("setting-idle-unload-select"),
                        search_engines: self.settings.search_engines.clone(),
                        search_engine_list_scroll: st.search_engine_list_scroll.clone(),
                        search_engine_list_smooth_scroll: st
                            .search_engine_list_smooth_scroll
                            .clone(),
                        search_engine_items,
                        search_engine_editor,
                        address_bar_history_suggestions: self
                            .settings
                            .address_bar_history_suggestions,
                        address_bar_inline_autocomplete: self
                            .settings
                            .address_bar_inline_autocomplete,
                        address_bar_search_suggestions: self
                            .settings
                            .address_bar_search_suggestions,
                        address_bar_search_suggestions_in_anonymous: self
                            .settings
                            .address_bar_search_suggestions_in_anonymous,
                        animations: self.settings.animations,
                        system_window_frame: self.settings.system_window_frame,
                        restore_previous_tabs: self.settings.restore_previous_tabs,
                        unload_background_tabs_on_startup: self
                            .settings
                            .unload_background_tabs_on_startup,
                        defer_background_tab_media: self.settings.defer_background_tab_media,
                        history_retention: self.settings.history_retention,
                        downloads_dir_display: self.effective_downloads_dir_display(),
                        downloads_dir_is_custom: self.settings.downloads_dir.is_some(),
                        ask_where_to_save_downloads: self.settings.ask_where_to_save_downloads,
                        auto_load_unloaded_tabs: self.settings.auto_load_unloaded_tabs,
                        idle_unload_timeout: self.settings.idle_unload_timeout,
                        alt_click_toggle_tab_load: self.settings.alt_click_toggle_tab_load,
                        middle_click_close_tab: self.settings.middle_click_close_tab,
                        tab_drag_reorder: self.settings.tab_drag_reorder,
                        tab_bar_wheel_scroll: self.settings.tab_bar_wheel_scroll,
                        link_clicks: self.settings.link_clicks.clone(),
                        link_click_edit: st.link_click_edit.clone(),
                        shortcuts: self.settings.shortcuts.clone(),
                        shortcut_edit: st.shortcut_edit.clone(),
                        numbered_shortcuts_expanded: st.numbered_shortcuts_expanded,
                        restart_required: self.settings_require_restart(),
                        settings_path,
                        search_query: st.settings_search.input.text().to_string(),
                        search_focused: st.settings_search.focused,
                        search_cursor: st.settings_search.input.cursor(),
                        search_selection: st.settings_search.input.selected_range(),
                        search_caret_active_at: st.settings_search.caret_active_at,
                        search_text_line: st.settings_search.shaped_line.clone(),
                        search_text_origin_x: st.settings_search.text_origin_x.clone(),
                        is_anonymous: self.is_anonymous,
                        site_permissions,
                        site_favicons,
                        site_add_input: crate::pages::SiteAddInputView {
                            open: st.sites_settings_ui.add_site_open,
                            value: st.sites_settings_ui.add_site_input.input.text().to_string(),
                            invalid: st.sites_settings_ui.add_site_invalid,
                            focused: st.sites_settings_ui.add_site_input.focused,
                            cursor: st.sites_settings_ui.add_site_input.input.cursor(),
                            selection: st.sites_settings_ui.add_site_input.input.selected_range(),
                            caret_active_at: st.sites_settings_ui.add_site_input.caret_active_at,
                            text_line: st.sites_settings_ui.add_site_input.shaped_line.clone(),
                            text_origin_x: st
                                .sites_settings_ui
                                .add_site_input
                                .text_origin_x
                                .clone(),
                        },
                        added_empty_sites: st.sites_settings_ui.added_empty_sites.clone(),
                        expanded_site_origins: st.sites_settings_ui.expanded_site_origins.clone(),
                        expanded_default_groups: st
                            .sites_settings_ui
                            .expanded_default_groups
                            .clone(),
                        entering_site_origins: st.sites_settings_ui.entering_site_origins.clone(),
                        closing_sites: st.sites_settings_ui.closing_sites.clone(),
                        settled_closed_sites: st.sites_settings_ui.settled_closed_sites.clone(),
                        entering_site_perms: st.sites_settings_ui.entering_site_perms.clone(),
                        closing_site_perms: st.sites_settings_ui.closing_site_perms.clone(),
                        settled_closed_site_perms: st
                            .sites_settings_ui
                            .settled_closed_site_perms
                            .clone(),
                        entering_site_zoom: st.sites_settings_ui.entering_site_zoom.clone(),
                        closing_site_zoom: st.sites_settings_ui.closing_site_zoom.clone(),
                        settled_closed_site_zoom: st
                            .sites_settings_ui
                            .settled_closed_site_zoom
                            .clone(),
                        select_state: self.select_state.clone(),
                    };
                    let page_actions = SettingsPageActions {
                        on_select_section: Rc::new(cx.listener(
                            |this,
                             &(section, disp): &(SettingsSection, LinkClickDisposition),
                             window,
                             cx| {
                                match disp.resolve_link_click(&this.settings.link_clicks, None) {
                                    ResolvedLinkClick::Open(open_disp) => {
                                        this.open_url_from_link(
                                            this.state.active_tab,
                                            section.url().to_string(),
                                            open_disp,
                                            Some(window),
                                            cx,
                                        );
                                    }
                                    ResolvedLinkClick::Default => {
                                        this.address.blur();
                                        this.blur_active_settings_inputs();
                                        this.focus_handle.focus(window, cx);
                                        let current_section = this
                                            .state
                                            .active_tab()
                                            .and_then(|t| t.internal_page())
                                            .and_then(|p| p.settings_section())
                                            .unwrap_or_default();
                                        if current_section != section {
                                            if let Some(active_id) = this.state.active_tab {
                                                if this.has_unsaved_settings_changes(active_id) {
                                                    this.request_settings_before_unload(
                                                        active_id,
                                                        PendingSettingsLeaveAction::NavigateUrl {
                                                            url: section.url().to_string(),
                                                            clear_search: true,
                                                        },
                                                        cx,
                                                    );
                                                    cx.notify();
                                                    return;
                                                }
                                                if let Some(st) =
                                                    this.settings_tabs.get_mut(&active_id)
                                                    && !st.settings_search.input.is_empty()
                                                {
                                                    st.settings_search.input.set_text("");
                                                }
                                                this.navigate_tab_normalized(
                                                    active_id,
                                                    section.url().to_string(),
                                                    Some(cx),
                                                );
                                            }
                                            this.sync_active_settings_view(section);
                                            this.sync_session_persistence(Instant::now(), false);
                                        } else {
                                            this.select_state.dismiss();
                                            let had_search = if let Some(st) =
                                                this.active_settings_state_mut()
                                            {
                                                if matches!(
                                                    st.link_click_edit,
                                                    LinkClickEditState::Selecting { .. }
                                                ) {
                                                    st.link_click_edit = LinkClickEditState::Idle;
                                                }
                                                let had = !st.settings_search.input.is_empty();
                                                if had {
                                                    st.settings_search.input.set_text("");
                                                }
                                                had
                                            } else {
                                                false
                                            };
                                            if had_search {
                                                this.reset_settings_scroll();
                                            }
                                        }
                                        cx.notify();
                                    }
                                    ResolvedLinkClick::Ignored => {}
                                }
                            },
                        )),
                        on_search_mouse_down: Box::new(cx.listener(
                            |this, event: &gpui::MouseDownEvent, window, cx| {
                                this.address.blur();
                                this.select_state.dismiss();
                                let (was_focused, now_focused) =
                                    if let Some(st) = this.active_settings_state_mut() {
                                        st.search_engine_editor.blur_all();
                                        st.sites_settings_ui.blur();
                                        st.cancel_shortcut_recording();
                                        if matches!(
                                            st.link_click_edit,
                                            LinkClickEditState::Selecting { .. }
                                        ) {
                                            st.link_click_edit = LinkClickEditState::Idle;
                                        }
                                        let was = st.settings_search.focused;
                                        st.settings_search.handle_mouse_down(
                                            f32::from(event.position.x),
                                            event.click_count,
                                            event.modifiers.shift,
                                            Instant::now(),
                                        );
                                        (was, st.settings_search.focused)
                                    } else {
                                        (false, false)
                                    };
                                this.focus_handle.focus(window, cx);
                                let _ = this.engine.focus_host();
                                debug!(
                                    was_focused,
                                    now_focused,
                                    window_focused = this.focus_handle.is_focused(window),
                                    click_count = event.click_count,
                                    "Settings search mouse down"
                                );
                                cx.stop_propagation();
                                cx.notify();
                            },
                        )),
                        on_clear_search: Box::new(cx.listener(|this, _, window, cx| {
                            this.select_state.dismiss();
                            if let Some(st) = this.active_settings_state_mut() {
                                st.search_engine_editor.blur_all();
                                st.settings_search.input.set_text("");
                                st.settings_search.focused = true;
                                st.settings_search.stop_dragging();
                                st.settings_search.caret_active_at = Instant::now();
                                st.cancel_shortcut_recording();
                                if matches!(
                                    st.link_click_edit,
                                    LinkClickEditState::Selecting { .. }
                                ) {
                                    st.link_click_edit = LinkClickEditState::Idle;
                                }
                                st.reset_scroll();
                            }
                            this.focus_handle.focus(window, cx);
                            let _ = this.engine.focus_host();
                            debug!(
                                window_focused = this.focus_handle.is_focused(window),
                                "Settings search cleared and focused"
                            );
                            cx.notify();
                        })),
                        on_toggle_language_select: Box::new(cx.listener(|this, _, window, cx| {
                            this.address.blur();
                            if let Some(st) = this.active_settings_state_mut() {
                                st.clear_transient_interaction();
                            }
                            this.focus_handle.focus(window, cx);
                            this.select_state.toggle("setting-language-select");
                            cx.notify();
                        })),
                        on_dismiss_language_select: Box::new(cx.listener(|this, _, _, cx| {
                            if this.select_state.dismiss() {
                                cx.notify();
                            }
                        })),
                        on_select_language: Rc::new(cx.listener(|this, &lang, window, cx| {
                            this.select_state.dismiss();
                            this.set_language(lang, window, cx);
                            cx.notify();
                        })),
                        on_inspect_search_engine: Rc::new(cx.listener(
                            |this, id: &str, window, cx| {
                                this.address.blur();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.clear_transient_interaction();
                                }
                                this.select_state.dismiss();
                                this.focus_handle.focus(window, cx);
                                this.inspect_search_engine(id, cx);
                            },
                        )),
                        on_set_default_search_engine: Rc::new(cx.listener(
                            |this, id: &str, window, cx| {
                                this.address.blur();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.clear_transient_interaction();
                                }
                                this.select_state.dismiss();
                                this.focus_handle.focus(window, cx);
                                this.set_default_search_engine_by_id(id, cx);
                            },
                        )),
                        on_start_add_search_engine: Box::new(cx.listener(|this, _, window, cx| {
                            this.start_add_search_engine(window, cx);
                        })),
                        on_restore_default_search_engines: Box::new(cx.listener(
                            |this, _, window, cx| {
                                this.address.blur();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.clear_transient_interaction();
                                }
                                this.select_state.dismiss();
                                this.focus_handle.focus(window, cx);
                                this.restore_default_search_engines(cx);
                            },
                        )),
                        on_search_engine_field_mouse_down: Rc::new(cx.listener(
                            |this,
                             (field, event): &(
                                crate::pages::SearchEngineEditorField,
                                gpui::MouseDownEvent,
                            ),
                             window,
                             cx| {
                                this.address.blur();
                                this.select_state.dismiss();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.settings_search.blur();
                                    st.cancel_shortcut_recording();
                                    if matches!(
                                        st.link_click_edit,
                                        LinkClickEditState::Selecting { .. }
                                    ) {
                                        st.link_click_edit = LinkClickEditState::Idle;
                                    }
                                    st.search_engine_editor.handle_field_mouse_down(
                                        *field,
                                        f32::from(event.position.x),
                                        event.click_count,
                                        event.modifiers.shift,
                                        Instant::now(),
                                    );
                                }
                                this.focus_handle.focus(window, cx);
                                let _ = this.engine.focus_host();
                                cx.stop_propagation();
                                cx.notify();
                            },
                        )),
                        on_clear_search_engine_field: Rc::new(cx.listener(
                            |this, field: &crate::pages::SearchEngineEditorField, window, cx| {
                                this.address.blur();
                                this.select_state.dismiss();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.settings_search.blur();
                                    st.search_engine_editor.clear_field(*field, Instant::now());
                                    st.search_engine_editor.submit_attempted = false;
                                }
                                this.focus_handle.focus(window, cx);
                                let _ = this.engine.focus_host();
                                cx.notify();
                            },
                        )),
                        on_delete_search_engine: Box::new(cx.listener(|this, _, window, cx| {
                            this.address.blur();
                            if let Some(st) = this.active_settings_state_mut() {
                                st.clear_transient_interaction();
                            }
                            this.select_state.dismiss();
                            this.focus_handle.focus(window, cx);
                            this.request_delete_inspected_search_engine(window, cx);
                        })),
                        on_cancel_search_engine_edit: Box::new(cx.listener(
                            |this, _, window, cx| {
                                this.focus_handle.focus(window, cx);
                                this.cancel_search_engine_edit(cx);
                            },
                        )),
                        on_save_search_engine_edit: Box::new(cx.listener(|this, _, window, cx| {
                            this.focus_handle.focus(window, cx);
                            let _ = this.save_search_engine_edit(cx);
                        })),
                        on_toggle_address_bar_history_suggestions: Box::new(cx.listener(
                            |this, _, _, cx| {
                                this.set_address_bar_history_suggestions(
                                    !this.settings.address_bar_history_suggestions,
                                    cx,
                                );
                            },
                        )),
                        on_toggle_address_bar_inline_autocomplete: Box::new(cx.listener(
                            |this, _, _, cx| {
                                this.set_address_bar_inline_autocomplete(
                                    !this.settings.address_bar_inline_autocomplete,
                                    cx,
                                );
                            },
                        )),
                        on_toggle_address_bar_search_suggestions: Box::new(cx.listener(
                            |this, _, _, cx| {
                                this.set_address_bar_search_suggestions(
                                    !this.settings.address_bar_search_suggestions,
                                    cx,
                                );
                            },
                        )),
                        on_toggle_address_bar_search_suggestions_anonymous: Box::new(cx.listener(
                            |this, _, _, cx| {
                                this.set_address_bar_search_suggestions_in_anonymous(
                                    !this.settings.address_bar_search_suggestions_in_anonymous,
                                    cx,
                                );
                            },
                        )),
                        on_toggle_animations: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_animations(!this.settings.animations, cx);
                        })),
                        on_toggle_system_window_frame: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_system_window_frame(!this.settings.system_window_frame, cx);
                        })),
                        on_toggle_restore_tabs: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_restore_previous_tabs(
                                !this.settings.restore_previous_tabs,
                                cx,
                            );
                        })),
                        on_toggle_unload_bg_tabs_on_startup: Box::new(cx.listener(
                            |this, _, _, cx| {
                                this.set_unload_background_tabs_on_startup(
                                    !this.settings.unload_background_tabs_on_startup,
                                    cx,
                                );
                            },
                        )),
                        on_toggle_defer_bg_tab_media: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_defer_background_tab_media(
                                !this.settings.defer_background_tab_media,
                                cx,
                            );
                        })),
                        on_toggle_history_retention_select: Box::new(cx.listener(
                            |this, _, window, cx| {
                                this.address.blur();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.clear_transient_interaction();
                                }
                                this.focus_handle.focus(window, cx);
                                this.select_state.toggle("setting-history-retention-select");
                                cx.notify();
                            },
                        )),
                        on_dismiss_history_retention_select: Box::new(cx.listener(
                            |this, _, _, cx| {
                                if this.select_state.dismiss() {
                                    cx.notify();
                                }
                            },
                        )),
                        on_select_history_retention: Rc::new(cx.listener(
                            |this, &retention, window, cx| {
                                this.select_state.dismiss();
                                this.request_set_history_retention(retention, window, cx);
                                cx.notify();
                            },
                        )),
                        on_choose_downloads_dir: Box::new(cx.listener(|this, _, window, cx| {
                            this.choose_downloads_dir(window, cx);
                        })),
                        on_reset_downloads_dir: Box::new(cx.listener(|this, _, _, cx| {
                            this.reset_downloads_dir(cx);
                        })),
                        on_toggle_ask_where_to_save_downloads: Box::new(cx.listener(
                            |this, _, _, cx| {
                                this.toggle_ask_where_to_save_downloads(cx);
                            },
                        )),
                        on_toggle_auto_load_unloaded: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_auto_load_unloaded_tabs(
                                !this.settings.auto_load_unloaded_tabs,
                                cx,
                            );
                        })),
                        on_toggle_idle_unload_select: Box::new(cx.listener(
                            |this, _, window, cx| {
                                this.address.blur();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.clear_transient_interaction();
                                }
                                this.focus_handle.focus(window, cx);
                                this.select_state.toggle("setting-idle-unload-select");
                                cx.notify();
                            },
                        )),
                        on_dismiss_idle_unload_select: Box::new(cx.listener(|this, _, _, cx| {
                            if this.select_state.dismiss() {
                                cx.notify();
                            }
                        })),
                        on_select_idle_unload_timeout: Rc::new(cx.listener(
                            |this, &timeout, _, cx| {
                                this.select_state.dismiss();
                                this.set_idle_unload_timeout(timeout, cx);
                            },
                        )),
                        on_toggle_alt_click_toggle_tab_load: Box::new(cx.listener(
                            |this, _, _, cx| {
                                this.set_alt_click_toggle_tab_load(
                                    !this.settings.alt_click_toggle_tab_load,
                                    cx,
                                );
                            },
                        )),
                        on_toggle_middle_click_close_tab: Box::new(cx.listener(
                            |this, _, _, cx| {
                                this.set_middle_click_close_tab(
                                    !this.settings.middle_click_close_tab,
                                    cx,
                                );
                            },
                        )),
                        on_toggle_tab_drag_reorder: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_tab_drag_reorder(!this.settings.tab_drag_reorder, cx);
                        })),
                        on_toggle_tab_bar_wheel_scroll: Box::new(cx.listener(|this, _, _, cx| {
                            this.set_tab_bar_wheel_scroll(!this.settings.tab_bar_wheel_scroll, cx);
                        })),
                        on_toggle_link_click_picker: Rc::new(cx.listener(
                            |this, &(action, replace_index), window, cx| {
                                this.address.blur();
                                this.select_state.dismiss();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.settings_search.blur();
                                    st.cancel_shortcut_recording();
                                    let next = LinkClickEditState::Selecting {
                                        action,
                                        replace_index,
                                    };
                                    if st.link_click_edit == next {
                                        st.link_click_edit = LinkClickEditState::Idle;
                                    } else {
                                        st.link_click_edit = next;
                                    }
                                }
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            },
                        )),
                        on_dismiss_link_click_picker: Rc::new(cx.listener(|this, _, _, cx| {
                            if let Some(st) = this.active_settings_state_mut()
                                && matches!(
                                    st.link_click_edit,
                                    LinkClickEditState::Selecting { .. }
                                )
                            {
                                st.link_click_edit = LinkClickEditState::Idle;
                                cx.notify();
                            }
                        })),
                        on_select_link_click_gesture: Rc::new(cx.listener(
                            |this, &(action, replace_index, gesture), _, cx| {
                                let Some(tab_id) = this.active_settings_tab_id() else {
                                    return;
                                };
                                let Some(st) = this.settings_tabs.get_mut(&tab_id) else {
                                    return;
                                };
                                match select_link_click_gesture(
                                    &mut st.link_click_edit,
                                    &mut this.settings.link_clicks,
                                    action,
                                    replace_index,
                                    gesture,
                                ) {
                                    LinkClickSelectOutcome::SavedAndChanged => {
                                        this.persist_and_sync_settings(cx);
                                        cx.notify();
                                    }
                                    LinkClickSelectOutcome::NoChange
                                    | LinkClickSelectOutcome::ConflictPending => {
                                        cx.notify();
                                    }
                                }
                            },
                        )),
                        on_remove_link_click_gesture: Rc::new(cx.listener(
                            |this, &(action, index), _, cx| {
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.link_click_edit = LinkClickEditState::Idle;
                                }
                                if this.settings.link_clicks.remove_gesture_at(action, index) {
                                    this.persist_and_sync_settings(cx);
                                }
                                cx.notify();
                            },
                        )),
                        on_reset_link_click_action: Rc::new(cx.listener(|this, &action, _, cx| {
                            let Some(tab_id) = this.active_settings_tab_id() else {
                                return;
                            };
                            let Some(st) = this.settings_tabs.get_mut(&tab_id) else {
                                return;
                            };
                            match reset_link_click_action(
                                &mut st.link_click_edit,
                                &mut this.settings.link_clicks,
                                action,
                            ) {
                                LinkClickSelectOutcome::SavedAndChanged => {
                                    this.persist_and_sync_settings(cx);
                                    cx.notify();
                                }
                                LinkClickSelectOutcome::NoChange
                                | LinkClickSelectOutcome::ConflictPending => {
                                    cx.notify();
                                }
                            }
                        })),
                        on_confirm_link_click_conflict: Box::new(cx.listener(|this, _, _, cx| {
                            let confirmed = this
                                .active_settings_tab_id()
                                .and_then(|tab_id| this.settings_tabs.get_mut(&tab_id))
                                .is_some_and(|st| {
                                    confirm_pending_link_click_conflict(
                                        &mut st.link_click_edit,
                                        &mut this.settings.link_clicks,
                                    )
                                });
                            if confirmed {
                                this.persist_and_sync_settings(cx);
                            }
                            cx.notify();
                        })),
                        on_cancel_link_click_edit: Box::new(cx.listener(|this, _, _, cx| {
                            if let Some(st) = this.active_settings_state_mut()
                                && st.link_click_edit != LinkClickEditState::Idle
                            {
                                st.link_click_edit = LinkClickEditState::Idle;
                                cx.notify();
                            }
                        })),
                        on_start_record_shortcut: Rc::new(cx.listener(
                            |this, &(action, replace_index), window, cx| {
                                this.address.blur();
                                this.select_state.dismiss();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.settings_search.blur();
                                    if matches!(
                                        st.link_click_edit,
                                        LinkClickEditState::Selecting { .. }
                                    ) {
                                        st.link_click_edit = LinkClickEditState::Idle;
                                    }
                                    st.shortcut_edit = ShortcutEditState::Recording {
                                        action,
                                        replace_index,
                                    };
                                }
                                this.focus_handle.focus(window, cx);
                                let _ = this.engine.focus_host();
                                cx.notify();
                            },
                        )),
                        on_remove_shortcut: Rc::new(cx.listener(
                            |this, &(action, index), _window, cx| {
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.shortcut_edit = ShortcutEditState::Idle;
                                }
                                if this.settings.shortcuts.remove_shortcut_at(action, index) {
                                    this.persist_and_sync_shortcuts(cx);
                                } else {
                                    cx.notify();
                                }
                            },
                        )),
                        on_reset_shortcut_action: Rc::new(cx.listener(
                            |this, &action, _window, cx| {
                                match this.settings.shortcuts.reset_action(action, false) {
                                    Ok(()) => {
                                        if let Some(st) = this.active_settings_state_mut() {
                                            st.shortcut_edit = ShortcutEditState::Idle;
                                        }
                                        this.persist_and_sync_shortcuts(cx);
                                    }
                                    Err((conflicting_shortcut, conflicting_action)) => {
                                        if let Some(st) = this.active_settings_state_mut() {
                                            st.shortcut_edit = ShortcutEditState::Conflict {
                                                action,
                                                conflicting_action,
                                                pending: PendingShortcutOp::ResetAction {
                                                    conflicting_shortcut,
                                                },
                                            };
                                        }
                                        cx.notify();
                                    }
                                }
                            },
                        )),
                        on_reset_all_shortcuts: Box::new(cx.listener(|this, _, _, cx| {
                            if let Some(st) = this.active_settings_state_mut() {
                                st.shortcut_edit = ShortcutEditState::Idle;
                                st.link_click_edit = LinkClickEditState::Idle;
                            }
                            if !are_all_shortcuts_and_link_clicks_default(
                                &this.settings.shortcuts,
                                &this.settings.link_clicks,
                            ) {
                                this.settings.shortcuts.reset_all();
                                this.settings.link_clicks.reset_all();
                                this.persist_and_sync_shortcuts(cx);
                            } else {
                                cx.notify();
                            }
                        })),
                        on_confirm_shortcut_conflict: Box::new(cx.listener(|this, _, _, cx| {
                            let confirmed = this
                                .active_settings_tab_id()
                                .and_then(|tab_id| this.settings_tabs.get_mut(&tab_id))
                                .is_some_and(|st| {
                                    confirm_pending_shortcut_conflict(
                                        &mut st.shortcut_edit,
                                        &mut this.settings.shortcuts,
                                    )
                                });
                            if confirmed {
                                this.persist_and_sync_shortcuts(cx);
                            } else {
                                cx.notify();
                            }
                        })),
                        on_cancel_shortcut_edit: Box::new(cx.listener(|this, _, _, cx| {
                            if let Some(st) = this.active_settings_state_mut()
                                && st.shortcut_edit != ShortcutEditState::Idle
                            {
                                st.shortcut_edit = ShortcutEditState::Idle;
                                cx.notify();
                            }
                        })),
                        on_toggle_numbered_shortcuts: Box::new(cx.listener(|this, _, _, cx| {
                            if let Some(st) = this.active_settings_state_mut() {
                                st.numbered_shortcuts_expanded = !st.numbered_shortcuts_expanded;
                            }
                            cx.notify();
                        })),
                        on_restart_app: Box::new(cx.listener(|this, _, window, cx| {
                            this.restart_app(window, cx);
                        })),
                        on_open_settings_file: Box::new(cx.listener(|this, _, _, cx| {
                            this.reveal_settings_file(cx);
                        })),
                        on_toggle_site_select: Rc::new(cx.listener(
                            |this, select_id: &SharedString, window, cx| {
                                this.address.blur();
                                this.blur_active_settings_inputs();
                                this.focus_handle.focus(window, cx);
                                this.select_state.toggle(select_id.clone());
                                cx.notify();
                            },
                        )),
                        on_dismiss_site_select: Rc::new(cx.listener(|this, _, _, cx| {
                            if this.select_state.dismiss() {
                                cx.notify();
                            }
                        })),
                        on_set_site_permission: Rc::new(cx.listener(
                            |this,
                             (origin, perm, decision): &(
                                String,
                                vetra_core::SitePermission,
                                Option<vetra_core::PermissionDecision>,
                            ),
                             _,
                             cx| {
                                this.select_state.dismiss();
                                this.set_site_permission_from_settings(
                                    origin.clone(),
                                    *perm,
                                    *decision,
                                    cx,
                                );
                            },
                        )),
                        on_set_site_zoom: Rc::new(cx.listener(
                            |this, (origin, zoom): &(String, Option<u16>), _, cx| {
                                this.select_state.dismiss();
                                this.set_site_zoom_from_settings(origin.clone(), *zoom, cx);
                            },
                        )),
                        on_remove_site_permissions: Rc::new(cx.listener(
                            |this, origin: &String, _, cx| {
                                this.select_state.dismiss();
                                this.remove_site_permissions_from_settings(origin.clone(), cx);
                            },
                        )),
                        on_request_clear_all_site_permissions: Rc::new(cx.listener(
                            |this, _, window, cx| {
                                this.select_state.dismiss();
                                let strings = this.settings.language.strings();
                                this.open_single_danger_confirm_dialog(
                                    "clear-site-permissions-confirm",
                                    strings.sites_permissions_clear_confirm_title,
                                    strings.sites_permissions_clear_confirm_message,
                                    "clear-site-permissions-cancel",
                                    "clear-site-permissions-ok",
                                    strings.sites_permissions_clear_all,
                                    |this, cx| {
                                        this.clear_all_site_permissions_from_settings(cx);
                                    },
                                    window,
                                    cx,
                                );
                            },
                        )),
                        on_set_default_permission: Rc::new(cx.listener(
                            |this, (perm, policy), _, cx| {
                                this.select_state.dismiss();
                                this.set_default_permission_policy_from_settings(
                                    *perm, *policy, cx,
                                );
                            },
                        )),
                        on_set_default_zoom: Rc::new(cx.listener(|this, &percent: &u16, _, cx| {
                            this.select_state.dismiss();
                            this.set_default_zoom_from_settings(percent, cx);
                        })),
                        on_reset_default_permissions: Rc::new(cx.listener(|this, _, _, cx| {
                            this.select_state.dismiss();
                            this.reset_default_permissions_from_settings(cx);
                        })),
                        on_toggle_add_site_form: Box::new(cx.listener(|this, _, window, cx| {
                            this.toggle_add_site_form(window, cx);
                        })),
                        on_add_site_mouse_down: Box::new(cx.listener(
                            |this, event: &gpui::MouseDownEvent, window, cx| {
                                this.address.blur();
                                this.select_state.dismiss();
                                if let Some(st) = this.active_settings_state_mut() {
                                    st.settings_search.blur();
                                    st.search_engine_editor.blur_all();
                                    st.sites_settings_ui.add_site_input.handle_mouse_down(
                                        f32::from(event.position.x),
                                        event.click_count,
                                        event.modifiers.shift,
                                        Instant::now(),
                                    );
                                }
                                this.focus_handle.focus(window, cx);
                                let _ = this.engine.focus_host();
                                cx.stop_propagation();
                                cx.notify();
                            },
                        )),
                        on_clear_add_site: Box::new(cx.listener(|this, _, _, cx| {
                            if let Some(st) = this.active_settings_state_mut() {
                                st.sites_settings_ui.add_site_input.input.set_text("");
                                st.sites_settings_ui.add_site_input.stop_dragging();
                                st.sites_settings_ui.add_site_invalid = false;
                            }
                            cx.notify();
                        })),
                        on_submit_add_site: Box::new(cx.listener(|this, _, _, cx| {
                            this.submit_add_site(cx);
                        })),
                        on_toggle_site_expanded: Rc::new(cx.listener(
                            |this, origin: &String, _, cx| {
                                this.toggle_site_expanded(origin.clone(), cx);
                            },
                        )),
                        on_toggle_default_group_expanded: Rc::new(cx.listener(
                            |this, group: &vetra_core::SitePermissionGroup, _, cx| {
                                this.toggle_default_group_expanded(*group, cx);
                            },
                        )),
                    };
                    container
                        .child(page_overlay.child(render_settings_page(page_data, page_actions)))
                }
                InternalPage::About => {
                    let profile_dir = resolve_profile_dir_path(
                        &self.config.theme_path,
                        &self.config.settings_path,
                    )
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                    let engine_info = self.engine.build_info();
                    let about_data = AboutPageData {
                        palette,
                        language: self.settings.language,
                        scroll_handle: self.about_scroll.clone(),
                        smooth_scroll: self.about_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        app_name: APP_NAME.to_string(),
                        version: self.config.app_version.clone(),
                        author_label: APP_AUTHOR_LABEL.to_string(),
                        engine_display: engine_info.display_name,
                        profile_dir,
                    };
                    let about_actions = AboutPageActions {
                        on_open_author_url: Box::new(cx.listener(
                            |this, &disp: &LinkClickDisposition, window, cx| {
                                if let ResolvedLinkClick::Open(open_disp) = disp.resolve_link_click(
                                    &this.settings.link_clicks,
                                    Some(OpenTabDisposition::ForegroundTab),
                                ) {
                                    this.open_url_from_link(
                                        this.state.active_tab,
                                        APP_AUTHOR_URL.to_string(),
                                        open_disp,
                                        Some(window),
                                        cx,
                                    );
                                }
                            },
                        )),
                        on_open_profile_dir: Box::new(cx.listener(|this, _, _, cx| {
                            this.open_profile_directory(cx);
                        })),
                        on_open_credits: Box::new(cx.listener(
                            |this, &disp: &LinkClickDisposition, window, cx| {
                                match disp.resolve_link_click(&this.settings.link_clicks, None) {
                                    ResolvedLinkClick::Open(open_disp) => {
                                        this.open_url_from_link(
                                            this.state.active_tab,
                                            InternalPage::Credits.url().to_string(),
                                            open_disp,
                                            Some(window),
                                            cx,
                                        );
                                    }
                                    ResolvedLinkClick::Default => {
                                        this.open_internal_tab(InternalPage::Credits, cx);
                                    }
                                    ResolvedLinkClick::Ignored => {}
                                }
                            },
                        )),
                    };
                    container
                        .child(page_overlay.child(render_about_page(about_data, about_actions)))
                }
                InternalPage::Credits => {
                    let engine_info = self.engine.build_info();
                    let credits_data = CreditsPageData {
                        palette,
                        language: self.settings.language,
                        scroll_handle: self.credits_scroll.clone(),
                        smooth_scroll: self.credits_smooth_scroll.clone(),
                        overlay_scrollbars: self.prefers_overlay_scrollbars,
                        engine_display: engine_info.display_name,
                        engine_source_label: engine_info.source_label,
                        engine_source_url: engine_info.source_url,
                        has_live_cef_pages: backend_name == "cef",
                        expanded_ids: self.credits_expanded.clone(),
                    };
                    let credits_actions = CreditsPageActions {
                        on_open_url: Rc::new(cx.listener(
                            |this, (url, disp): &(String, LinkClickDisposition), window, cx| {
                                if let ResolvedLinkClick::Open(open_disp) = disp.resolve_link_click(
                                    &this.settings.link_clicks,
                                    Some(OpenTabDisposition::ForegroundTab),
                                ) {
                                    this.open_url_from_link(
                                        this.state.active_tab,
                                        url.clone(),
                                        open_disp,
                                        Some(window),
                                        cx,
                                    );
                                }
                            },
                        )),
                        on_toggle_section: Rc::new(cx.listener(|this, section_id: &str, _, cx| {
                            if !this.credits_expanded.remove(section_id) {
                                this.credits_expanded.insert(section_id.to_string());
                            }
                            cx.notify();
                        })),
                    };
                    container.child(
                        page_overlay.child(render_credits_page(credits_data, credits_actions)),
                    )
                }
            };
        } else if let Some(unloaded_tab) = active_unloaded_web {
            let palette = self.ui_palette();
            let target_id = unloaded_tab.id;
            let page_overlay = div().absolute().inset_0().on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.address.focused {
                        this.address.blur();
                        cx.notify();
                    }
                }),
            );
            let placeholder_data = UnloadedTabPageData {
                tab_id: target_id,
                palette,
                language: self.settings.language,
                title: unloaded_tab.title,
                url: unloaded_tab.url,
                favicon: self.tab_favicons.get(&target_id).cloned(),
            };
            let on_load = Box::new(cx.listener(move |this, _, _, cx| {
                this.reload_or_load_tab(target_id, cx);
            }));
            container = container
                .child(page_overlay.child(render_unloaded_tab_page(placeholder_data, on_load)));
        } else if backend_name == "stub" {
            let url = self
                .state
                .active_tab()
                .map(|t| t.url.clone())
                .unwrap_or_default();
            let hint = self.settings.language.strings().stub_viewport_hint;
            let msg = format!("StubEngine viewport — {url}\n{hint}");
            container = container.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(SharedString::from(msg)),
            );
        }

        container
    }
}

impl Render for VetraWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        if self.pending_close_window {
            self.pending_close_window = false;
            self.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
        }
        if self.pending_focus_address_bar {
            self.pending_focus_address_bar = false;
            self.focus_address_bar(window, cx);
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_window_fullscreen(window, cx);
        self.sync_permission_prompt_for_active_tab(window, cx);
        self.sync_js_dialog_for_active_tab(window, cx);
        if !self.address.focused && self.is_address_suggestions_open(cx) {
            self.close_address_suggestions(false, cx);
        }
        self.sync_engine_keyboard_focus_claim();
        self.sync_window_title(window);
        if self.window_hwnd.load(Ordering::Relaxed) == 0 {
            let hwnd = raw_window_hwnd_usize(window);
            if hwnd != 0 {
                self.window_hwnd.store(hwnd, Ordering::Relaxed);
            }
        }
        self.window_scale_bits
            .store(window.scale_factor().to_bits(), Ordering::Relaxed);

        let root_style = self.resolve_chrome_style(Some("root"), &[]);
        let mut root = apply_style(div(), &root_style)
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.stop_all_text_input_drags();
                    this.nav_press_state = None;
                    *this.nav_hold_task.borrow_mut() = None;
                    *this.tab_scroll_hold_task.borrow_mut() = None;
                    if let Some(drag) = this.window_controls_drag.take() {
                        if drag.initial_side != this.settings.window_controls_side {
                            this.persist_and_sync_settings(cx);
                            if let Some(bar) = this.customize_toolbar_bar_window {
                                let is_default = is_toolbar_layout_default(&this.settings);
                                let _ = bar.update(cx, |view, _win, cx| {
                                    view.set_is_default_order(is_default, cx);
                                });
                            }
                        }
                        cx.notify();
                    }
                    if let Some(drag) = this.chrome_bar_drag.take() {
                        if drag.dirty {
                            this.persist_and_sync_settings(cx);
                            if let Some(bar) = this.customize_toolbar_bar_window {
                                let is_default = is_toolbar_layout_default(&this.settings);
                                let _ = bar.update(cx, |view, _win, cx| {
                                    view.set_is_default_order(is_default, cx);
                                });
                            }
                        }
                        cx.notify();
                    }
                    this.finish_toolbar_drag(cx);
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.stop_all_text_input_drags();
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Middle,
                cx.listener(|this, _, _, _| {
                    this.middle_pressed_tab = None;
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, _| {
                    this.right_pressed_tab = None;
                    this.right_pressed_nav = None;
                    this.right_pressed_toolbar = false;
                }),
            );
        let visual_fullscreen = self.visual_fullscreen();
        if visual_fullscreen
            && self.active_web_tab_id().is_some()
            && self.engine.backend_name() != "stub"
        {
            root = root.bg(gpui::black());
        }

        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let scale_factor = window.scale_factor();
        let viewport_width_px = f32::from(window.viewport_size().width);
        self.opening_tabs.retain(|_, opened_at| {
            if reduce_motion {
                return false;
            }
            let started = *opened_at.get_or_insert(now);
            now.saturating_duration_since(started) < TAB_OPEN_ANIM_DURATION
        });
        self.closing_tabs
            .retain(|v| !v.ghost.is_finished(now, reduce_motion));
        self.tab_fade_ghosts
            .retain(|g| !g.is_finished(now, reduce_motion));
        self.tab_item_fade_in.retain(|_, &mut started| {
            !reduce_motion && now.saturating_duration_since(started) < TOOLBAR_CROSSFADE_DURATION
        });
        self.toolbar_fade_ghosts
            .retain(|g| !g.is_finished(now, reduce_motion));
        self.toolbar_item_fade_in.retain(|_, &mut started| {
            !reduce_motion && now.saturating_duration_since(started) < TOOLBAR_CROSSFADE_DURATION
        });
        self.tab_bar_slide
            .set_target(self.state.is_panel_visible("tab-bar"), now, reduce_motion);
        let (tab_bar_phase, tab_bar_settled) = self.tab_bar_slide.step(now, reduce_motion);
        let (chrome_reveal_phase, chrome_reveal_settled) =
            fullscreen_chrome_reveal_phase(self.chrome_reveal_started_at, now, reduce_motion);
        if chrome_reveal_settled {
            self.chrome_reveal_started_at = None;
        }
        let toolbar_dt = self
            .toolbar_slide_last_step
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0);
        let mut toolbar_slides_settled = true;
        for state in self.toolbar_slide_offsets.values_mut() {
            if !state.step(toolbar_dt, reduce_motion) {
                toolbar_slides_settled = false;
            }
        }
        self.toolbar_slide_last_step = if toolbar_slides_settled {
            None
        } else {
            Some(now)
        };
        let tab_slide_dt = self
            .tab_slide_last_step
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0);
        let mut tab_slides_settled = true;
        for state in self.tab_slide_offsets.values_mut() {
            if !state.step(tab_slide_dt, reduce_motion) {
                tab_slides_settled = false;
            }
        }
        if !self.tab_strip_extra_width.step(tab_slide_dt, reduce_motion) {
            tab_slides_settled = false;
        }
        self.tab_slide_last_step = if tab_slides_settled { None } else { Some(now) };
        if !self.opening_tabs.is_empty()
            || !self.closing_tabs.is_empty()
            || !self.tab_fade_ghosts.is_empty()
            || !self.tab_item_fade_in.is_empty()
            || !tab_bar_settled
            || !chrome_reveal_settled
            || !toolbar_slides_settled
            || !tab_slides_settled
            || !self.toolbar_fade_ghosts.is_empty()
            || !self.toolbar_item_fade_in.is_empty()
            || (self.customize_toolbar_active && !reduce_motion)
        {
            window.request_animation_frame();
        }

        if !visual_fullscreen {
            let chrome_style = self.resolve_chrome_style(Some("chrome"), &[]);
            let tab_bar_visible = !self.is_popup_window && self.state.is_panel_visible("tab-bar");

            // Respect user-chosen panel order (settings.tab_bar_above_url_bar) with CSS fallback.
            let tab_bar_rendered =
                !self.is_popup_window && self.tab_bar_slide.should_render_panel();
            let (default_tab_order, default_url_order) = if self.settings.tab_bar_above_url_bar {
                (1, 2)
            } else {
                (2, 1)
            };
            let tab_bar_order = default_tab_order;
            let url_bar_visible = self.state.is_panel_visible("url-bar");
            let url_bar_order = default_url_order;
            let frameless = !self.startup_system_window_frame;
            let tab_bar_is_top =
                tab_bar_rendered && (!url_bar_visible || tab_bar_order <= url_bar_order);
            let controls_on_tab_bar = frameless && tab_bar_is_top;
            let controls_on_url_bar = frameless && !tab_bar_is_top && url_bar_visible;
            let active_controls_side = if frameless {
                Some(self.settings.window_controls_side)
            } else {
                None
            };
            let tab_bar_controls_side = if controls_on_tab_bar {
                active_controls_side
            } else {
                None
            };
            let url_bar_controls_side = if controls_on_url_bar {
                active_controls_side
            } else {
                None
            };
            let tab_bar_controls_reserve =
                tab_bar_controls_side.map(|side| (side, WINDOW_CONTROLS_TOTAL_WIDTH_PX));
            let url_bar_controls_reserve = if let Some(side) = url_bar_controls_side {
                Some((side, WINDOW_CONTROLS_TOTAL_WIDTH_PX))
            } else if frameless && url_bar_visible && controls_on_tab_bar && !tab_bar_settled {
                let factor =
                    crate::motion::m3_emphasized_decelerate((1.0 - tab_bar_phase).clamp(0.0, 1.0));
                let reserve_px = WINDOW_CONTROLS_TOTAL_WIDTH_PX * factor;
                active_controls_side
                    .filter(|_| reserve_px > 0.5)
                    .map(|side| (side, reserve_px))
            } else {
                None
            };

            let tab_strip_in_tab_bar = self.settings.tab_bar_items.contains(&ToolbarItem::TabStrip);
            let tab_strip_in_url_bar = self.settings.url_bar_items.contains(&ToolbarItem::TabStrip);
            let tab_strip_controls_side = if tab_strip_in_tab_bar {
                tab_bar_controls_side
            } else if tab_strip_in_url_bar {
                url_bar_controls_side
            } else {
                None
            };
            let built_tab_strip = if (tab_bar_rendered && tab_strip_in_tab_bar)
                || (url_bar_visible && tab_strip_in_url_bar)
            {
                Some(self.render_tab_strip_widget(
                    viewport_width_px,
                    scale_factor,
                    now,
                    reduce_motion,
                    tab_strip_controls_side,
                    window,
                    cx,
                ))
            } else {
                None
            };
            let (tab_bar_strip, url_bar_strip) = if tab_strip_in_tab_bar {
                (built_tab_strip, None)
            } else {
                (None, built_tab_strip)
            };

            let mut chrome_panels: Vec<(i32, AnyElement)> = Vec::new();
            for key in self
                .global_panel_keys(ChromePanel::TabBar)
                .into_iter()
                .chain(self.global_panel_keys(ChromePanel::UrlBar))
            {
                self.toolbar_item_bounds
                    .entry(key)
                    .or_insert_with(|| Rc::new(RefCell::new(None)));
            }
            if tab_bar_rendered {
                let tab_bar_el = self.render_chrome_panel(
                    ChromePanel::TabBar,
                    tab_bar_strip,
                    tab_bar_controls_side,
                    tab_bar_controls_reserve,
                    tab_bar_settled,
                    scale_factor,
                    now,
                    reduce_motion,
                    window,
                    cx,
                );
                let panel_el: AnyElement = if tab_bar_settled {
                    tab_bar_el.into_any_element()
                } else {
                    let bar_h = self.measured_tab_bar_height.get();
                    div()
                        .w_full()
                        .h(px((bar_h * tab_bar_phase).max(0.0)))
                        .overflow_hidden()
                        .opacity(tab_bar_phase)
                        .child(
                            div()
                                .w_full()
                                .mt(px(-bar_h * (1.0 - tab_bar_phase)))
                                .child(tab_bar_el),
                        )
                        .into_any_element()
                };
                chrome_panels.push((tab_bar_order, panel_el));
            }
            if url_bar_visible {
                chrome_panels.push((
                    url_bar_order,
                    self.render_chrome_panel(
                        ChromePanel::UrlBar,
                        url_bar_strip,
                        url_bar_controls_side,
                        url_bar_controls_reserve,
                        tab_bar_settled,
                        scale_factor,
                        now,
                        reduce_motion,
                        window,
                        cx,
                    )
                    .into_any_element(),
                ));
            }
            chrome_panels.sort_by_key(|(order, _)| *order);

            let expanded_bottom_slot = self.expanded_chrome_bottom_y.clone();
            let chrome_bounds_probe = canvas(
                move |bounds, _window, _cx| {
                    if tab_bar_visible && tab_bar_settled && chrome_reveal_settled {
                        let bottom = f32::from(bounds.origin.y + bounds.size.height);
                        if bottom > 0.0 {
                            *expanded_bottom_slot.borrow_mut() = bottom;
                        }
                    }
                },
                |_bounds, (), _window, _cx| {},
            )
            .absolute()
            .inset_0();

            let chrome_controls_side = if frameless {
                Some(self.settings.window_controls_side)
            } else {
                None
            };
            let chrome_controls_h = if controls_on_tab_bar {
                if tab_bar_settled {
                    self.measured_tab_bar_height.get()
                } else {
                    self.measured_url_bar_height.get()
                        + (self.measured_tab_bar_height.get() - self.measured_url_bar_height.get())
                            * tab_bar_phase
                }
            } else {
                self.measured_url_bar_height.get()
            }
            .max(24.0);
            let mut chrome = apply_style(div(), &chrome_style)
                .relative()
                .when(
                    !self.customize_toolbar_active && frameless && !visual_fullscreen,
                    |el| {
                        el.on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                if let Some(side) = chrome_controls_side {
                                    let vp_w = f32::from(window.viewport_size().width);
                                    if window_controls_rect_contains_point(
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        vp_w,
                                        chrome_controls_h,
                                        side,
                                    ) {
                                        // Leave event propagating so gpui passes WM_NCLBUTTONDOWN to DefWindowProcW.
                                        return;
                                    }
                                }
                                if event.click_count == 2 {
                                    window.zoom_window();
                                } else {
                                    request_system_window_move(
                                        this.window_hwnd.load(Ordering::Relaxed),
                                        window,
                                    );
                                }
                                cx.stop_propagation();
                            }),
                        )
                    },
                )
                .child(chrome_bounds_probe);
            for (_, panel) in chrome_panels {
                chrome = chrome.child(panel);
            }
            if url_bar_visible {
                self.sync_customize_toolbar_bar_window(window, cx);
            } else if self.customize_toolbar_bar_window.is_some()
                || self.customize_toolbar_bar_opening
            {
                self.close_customize_toolbar_bar(cx);
            }
            if frameless {
                let tab_h = self.measured_tab_bar_height.get();
                let url_h = self.measured_url_bar_height.get();
                let controls_h = if controls_on_tab_bar {
                    if tab_bar_settled {
                        tab_h
                    } else {
                        url_h + (tab_h - url_h) * tab_bar_phase
                    }
                } else {
                    url_h
                };
                let side = self.settings.window_controls_side;
                #[cfg(target_os = "windows")]
                {
                    let sf = window.scale_factor();
                    update_window_controls_hit_rect(
                        !visual_fullscreen && !self.customize_toolbar_active,
                        controls_h.max(24.0) * sf,
                        WINDOW_CONTROL_BTN_WIDTH_PX * sf,
                        side == WindowControlsSide::Left,
                    );
                }
                let controls_pulse = if self.customize_toolbar_active {
                    let elapsed = self
                        .customize_toolbar_started_at
                        .map(|start| now.saturating_duration_since(start).as_secs_f32())
                        .unwrap_or(0.0);
                    toolbar_customize_pulse(elapsed, reduce_motion)
                } else {
                    0.5
                };
                let tab_bar_style = self.resolve_chrome_style(Some("tab-bar"), &[]);
                let url_bar_style = self.resolve_chrome_style(Some("url-bar"), &[]);
                let (tab_pt, tab_pb) = resolve_tab_bar_vertical_padding(
                    tab_bar_style.padding,
                    url_bar_style.padding,
                    self.settings.tab_bar_above_url_bar,
                );
                let url_pt = url_bar_style.padding.map(|p| p.top.max(0.0)).unwrap_or(0.0);
                let url_pb = url_bar_style
                    .padding
                    .map(|p| p.bottom.max(0.0))
                    .unwrap_or(0.0);
                let (controls_pt, controls_pb) = if controls_on_tab_bar {
                    if tab_bar_settled {
                        (tab_pt, tab_pb)
                    } else {
                        (
                            url_pt + (tab_pt - url_pt) * tab_bar_phase,
                            url_pb + (tab_pb - url_pb) * tab_bar_phase,
                        )
                    }
                } else {
                    (url_pt, url_pb)
                };
                let mut controls_anchor = div().absolute().top_0();
                controls_anchor = match side {
                    WindowControlsSide::Right => controls_anchor.right_0(),
                    WindowControlsSide::Left => controls_anchor.left_0(),
                };
                chrome = chrome.child(controls_anchor.child(self.render_window_controls(
                    controls_h,
                    controls_pt,
                    controls_pb,
                    side,
                    self.customize_toolbar_active,
                    controls_pulse,
                    window,
                    cx,
                )));
            } else {
                #[cfg(target_os = "windows")]
                update_window_controls_hit_rect(false, 0.0, 0.0, false);
            }
            if !self.toolbar_fade_ghosts.is_empty() {
                let ghost_color = self.ui_palette().text_strong;
                let menu_icon_cfg = MenuButtonIconConfig::from_settings(&self.settings);
                for ghost in &self.toolbar_fade_ghosts {
                    let opacity = ghost.opacity(now, reduce_motion);
                    if opacity <= 0.005 {
                        continue;
                    }
                    chrome = chrome.child(
                        div()
                            .absolute()
                            .left(px(ghost.x))
                            .top(px(ghost.y))
                            .w(px(ghost.w))
                            .h(px(ghost.h))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(opacity)
                            .text_color(ghost_color)
                            .child(if ghost.payload == ToolbarItem::Menu {
                                render_static_menu_button_content(menu_icon_cfg, 14.0)
                                    .into_any_element()
                            } else {
                                VectorIcon::new(toolbar_item_icon(ghost.payload))
                                    .size(14.0)
                                    .into_any_element()
                            }),
                    );
                }
            }
            if self.tab_drag.is_some_and(|d| d.dragging) || self.detached_tab_drag.is_some() {
                chrome = chrome.child(
                    div()
                        .id("chrome-tab-drag-shield")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor_grabbing(),
                );
            }
            if chrome_reveal_settled {
                root = root.child(chrome);
            } else {
                let est_chrome_h = if tab_bar_visible {
                    *self.expanded_chrome_bottom_y.borrow()
                } else {
                    (*self.expanded_chrome_bottom_y.borrow() - self.measured_tab_bar_height.get())
                        .max(36.0)
                };
                let slide_offset = (est_chrome_h * (1.0 - chrome_reveal_phase)).max(0.0);
                root = root.child(
                    div().w_full().flex_shrink_0().overflow_hidden().child(
                        chrome
                            .mt(px(-slide_offset))
                            .mb(px(slide_offset))
                            .opacity(chrome_reveal_phase),
                    ),
                );
            }
            if !self.tab_scroll_buttons.borrow().is_settled() {
                window.request_animation_frame();
            }
        }

        if self.is_any_text_input_dragging() {
            let weak_move = cx.entity().downgrade();
            let weak_up = cx.entity().downgrade();
            root = root.child(div().absolute().left_0().top_0().size(px(0.0)).child(
                crate::text_input::text_drag_capture_canvas(
                    move |event, _window, cx| {
                        let ex = f32::from(event.position.x);
                        let ey = f32::from(event.position.y);
                        if event.pressed_button.is_none()
                            && ex == crate::widgets::OFF_WINDOW_CURSOR_COORD
                            && ey == crate::widgets::OFF_WINDOW_CURSOR_COORD
                        {
                            return;
                        }
                        let _ = weak_move.update(cx, |this, cx| {
                            if event.pressed_button == Some(gpui::MouseButton::Left) {
                                if this.update_text_input_drag(ex, Instant::now()) {
                                    cx.notify();
                                }
                            } else {
                                this.stop_all_text_input_drags();
                            }
                        });
                    },
                    move |_event, _window, cx| {
                        let _ = weak_up.update(cx, |this, _cx| {
                            this.stop_all_text_input_drags();
                        });
                    },
                ),
            ));
        }

        root.child(self.render_viewport_slot(cx))
    }
}
