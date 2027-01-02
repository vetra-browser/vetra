use super::super::*;

struct PopupCreatedPayload {
    source_tab_id: TabId,
    tab_id: TabId,
    url: String,
    activate: bool,
    gesture: Option<vetra_core::LinkClickGesture>,
    popup_window: Option<vetra_engine::PopupWindowSpec>,
}

impl VetraWindow {
    pub(in crate::window) fn handle_engine_event(
        &mut self,
        ev: EngineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match ev {
            EngineEvent::UrlChanged { tab_id, url } => {
                self.handle_url_changed_event(tab_id, &url, cx)
            }
            EngineEvent::TitleChanged { tab_id, title } => {
                self.handle_title_changed_event(tab_id, title)
            }
            EngineEvent::LoadingStateChanged {
                tab_id, is_loading, ..
            } => self.handle_loading_state_changed_event(tab_id, is_loading),
            EngineEvent::HistoryEntriesReceived {
                tab_id,
                back,
                current,
                forward,
            } => self.handle_history_entries_event(tab_id, back, current.as_ref(), forward, cx),
            EngineEvent::FaviconChanged { tab_id, png_bytes } => {
                self.handle_favicon_changed_event(tab_id, png_bytes, cx)
            }
            EngineEvent::StandaloneFaviconFetched {
                cache_url,
                image_bytes,
            } => self.handle_standalone_favicon_event(cache_url, image_bytes, cx),
            EngineEvent::SearchSuggestionsFetched { request_id, body } => {
                self.handle_search_suggestions_fetched(request_id, body.as_deref(), window, cx);
                false
            }
            EngineEvent::FullscreenChanged { tab_id, fullscreen } => {
                let active_web = self.active_web_tab_id();
                if let Some((reject_tab, will_resize)) = self
                    .fullscreen_ui
                    .state
                    .on_content_fullscreen_changed(tab_id, fullscreen, active_web)
                {
                    let _ = self.engine.exit_fullscreen(reject_tab, will_resize);
                } else {
                    debug!(?tab_id, fullscreen, "Tab HTML5 fullscreen changed");
                }
                true
            }
            EngineEvent::FullscreenExitRequested { tab_id } => {
                let active_web = self.active_web_tab_id();
                let (exit_tab, will_resize) = self
                    .fullscreen_ui
                    .state
                    .request_exit_content_fullscreen(tab_id, active_web, Instant::now());
                let _ = self.engine.exit_fullscreen(exit_tab, will_resize);
                true
            }
            EngineEvent::MediaPlaybackChanged {
                tab_id,
                is_playing,
                is_audible,
            } => {
                let changed = self
                    .state
                    .set_tab_media_state(tab_id, is_playing, is_audible);
                if changed {
                    debug!(
                        ?tab_id,
                        is_playing, is_audible, "Tab media playback state changed"
                    );
                }
                changed
            }
            EngineEvent::BeforeUnloadRequested { tab_id, is_reload } => {
                self.handle_before_unload_requested_event(tab_id, is_reload, window, cx)
            }
            EngineEvent::BeforeUnloadDismissed { tab_id } => {
                self.handle_before_unload_dismissed_event(tab_id, cx)
            }
            EngineEvent::TabCloseApproved { tab_id } => {
                self.handle_tab_close_approved_event(tab_id, cx)
            }
            other => self.handle_engine_interaction_event(other, window, cx),
        }
    }

    fn handle_engine_interaction_event(
        &mut self,
        ev: EngineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match ev {
            EngineEvent::PopupCreated {
                source_tab_id,
                tab_id,
                url,
                activate,
                gesture,
                popup_window,
            } => self.handle_popup_created_event(
                PopupCreatedPayload {
                    source_tab_id,
                    tab_id,
                    url,
                    activate,
                    gesture,
                    popup_window,
                },
                window,
                cx,
            ),
            EngineEvent::OpenUrlFromTab {
                source_tab_id,
                url,
                disposition,
                gesture,
            } => self.handle_open_url_from_tab_event(
                source_tab_id,
                &url,
                disposition,
                gesture,
                window,
                cx,
            ),
            EngineEvent::HotkeyIntercepted { shortcut } => {
                self.handle_hotkey_intercepted_event(shortcut, window, cx)
            }
            EngineEvent::WebViewFocused { tab_id } => {
                self.handle_web_view_focused_event(tab_id, cx)
            }
            EngineEvent::ExternalFileDragEntered { .. } => {
                self.schedule_external_file_drag_hover_raise(cx);
                false
            }
            EngineEvent::ExternalFileDropped { url, .. } => {
                self.handle_external_file_dropped_event(url, cx)
            }
            EngineEvent::ContextMenuRequested { tab_id, request } => {
                self.open_page_context_menu(tab_id, request, window, cx);
                true
            }
            EngineEvent::ClipboardImageReady {
                png_bytes,
                width,
                height,
                bgra_bytes,
                ..
            } => {
                self.handle_clipboard_image_ready_event(&png_bytes, width, height, &bgra_bytes, cx)
            }
            EngineEvent::PermissionPromptRequested { tab_id, request } => {
                self.handle_permission_prompt_requested(tab_id, request, window, cx);
                true
            }
            EngineEvent::PermissionPromptDismissed { tab_id, request_id } => {
                self.handle_permission_prompt_dismissed(tab_id, request_id, window, cx);
                true
            }
            EngineEvent::JsDialogRequested { tab_id, request } => {
                self.handle_js_dialog_requested(tab_id, request, window, cx);
                true
            }
            EngineEvent::JsDialogDismissed { tab_id, request_id } => {
                self.handle_js_dialog_dismissed(tab_id, request_id, window, cx);
                true
            }
            EngineEvent::PopupBlocked {
                tab_id,
                source_origin,
                target_url,
                popup_window,
            } => {
                self.handle_popup_blocked(tab_id, source_origin, target_url, popup_window, cx);
                true
            }
            EngineEvent::ZoomChanged {
                tab_id,
                zoom_percent,
            } => {
                self.handle_engine_zoom_changed(tab_id, zoom_percent, cx);
                true
            }
            EngineEvent::DownloadUpdated(ev) => {
                self.handle_download_updated(&ev, window, cx);
                true
            }
            other => self.handle_engine_extension_event(other, window, cx),
        }
    }

    fn handle_engine_extension_event(
        &mut self,
        ev: EngineEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match ev {
            EngineEvent::ExtensionsListUpdated {
                extensions,
                bridge_available,
            } => {
                self.handle_extensions_list_updated(extensions, bridge_available, cx);
                true
            }
            EngineEvent::ExtensionActionsUpdated { tab_id, actions } => {
                self.handle_extension_actions_updated(tab_id, actions, cx);
                true
            }
            EngineEvent::ExtensionIconUpdated {
                extension_id,
                tab_id: _,
                png_bytes,
            } => {
                self.handle_extension_icon_updated(&extension_id, &png_bytes, cx);
                true
            }
            EngineEvent::ExtensionActionPopupRequested { popup_url, .. } => {
                self.handle_extension_action_popup_requested(popup_url, window, cx);
                true
            }
            EngineEvent::ExtensionInstallCompleted { ok, error, .. } => {
                self.handle_extension_install_completed(ok, error, cx);
                true
            }
            other => self.handle_engine_site_info_event(other, window, cx),
        }
    }

    fn handle_engine_site_info_event(
        &mut self,
        ev: EngineEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match ev {
            EngineEvent::FindResult {
                tab_id,
                count,
                active_match_ordinal,
                selection_rect,
                final_update,
            } => self.handle_engine_find_result(
                tab_id,
                crate::dialogs::FindBarMatchState {
                    active_match: active_match_ordinal,
                    total_matches: count,
                    final_update,
                },
                selection_rect,
                window,
                cx,
            ),
            EngineEvent::SecurityInfoChanged { tab_id, security } => {
                self.handle_security_info_changed(tab_id, security, cx);
                true
            }
            EngineEvent::SiteCookiesCountReceived {
                tab_id,
                origin,
                count,
            } => {
                self.handle_site_cookies_count_received(tab_id, &origin, count, cx);
                true
            }
            EngineEvent::SiteDataCleared {
                tab_id,
                origin,
                deleted_cookies,
            } => {
                self.handle_site_data_cleared(tab_id, &origin, deleted_cookies, cx);
                true
            }
            _ => false,
        }
    }

    fn handle_clipboard_image_ready_event(
        &self,
        png_bytes: &[u8],
        width: u32,
        height: u32,
        bgra_bytes: &[u8],
        cx: &mut Context<Self>,
    ) -> bool {
        write_image_to_clipboard(
            self.window_hwnd.load(Ordering::Relaxed),
            png_bytes,
            width,
            height,
            bgra_bytes,
            cx,
        );
        false
    }

    fn handle_external_file_dropped_event(&mut self, url: String, cx: &mut Context<Self>) -> bool {
        if self.is_popup_window {
            self.navigate_active(&url, cx);
        } else {
            self.open_new_tab(url, cx);
        }
        let hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        if hwnd_raw != 0 && !is_background_test_mode() {
            cx.spawn(async move |_this, _cx| {
                activate_browser_window(hwnd_raw);
            })
            .detach();
        }
        true
    }

    fn handle_open_url_from_tab_event(
        &mut self,
        source_tab_id: TabId,
        url: &str,
        disposition: OpenTabDisposition,
        gesture: Option<vetra_core::LinkClickGesture>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let resolved = match gesture {
            Some(g) => self
                .settings
                .link_clicks
                .action_for(g)
                .map(OpenTabDisposition::from_link_open_action),
            None => Some(disposition),
        };
        if let Some(effective) = resolved {
            self.open_url_from_link(Some(source_tab_id), url, effective, Some(window), cx);
            true
        } else {
            false
        }
    }

    fn handle_url_changed_event(
        &mut self,
        tab_id: TabId,
        url: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut origin_changed = false;
        let mut document_changed = false;
        let updated = if let Some(tab) = self.state.tab_mut(tab_id)
            && !tab.is_internal()
            && !tab.should_ignore_placeholder_url(url)
        {
            let prev_doc = tab.url.split('#').next().unwrap_or("");
            let next_doc = url.split('#').next().unwrap_or("");
            document_changed = prev_doc != next_doc;
            origin_changed = tab.set_url(url.to_string());
            true
        } else {
            false
        };
        if origin_changed {
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.security = vetra_core::TabSecurityInfo::from_url_fallback(url);
            }
            self.refresh_tab_cached_favicon(tab_id, Some(cx));
            if self.state.active_tab == Some(tab_id) {
                self.sync_open_zoom_controls(cx);
                self.sync_open_site_info_popup(cx);
            }
        }
        if document_changed {
            self.clear_blocked_popups_for_tab(tab_id, cx);
            self.clear_tab_site_info_dirty(tab_id);
            self.clear_find_bar_for_tab(tab_id, cx);
        }
        if updated {
            self.record_or_redirect_tab_visit(tab_id, url, Instant::now());
            if self.state.active_tab == Some(tab_id) && !self.address.focused {
                self.address
                    .input
                    .set_text(vetra_core::format_url_for_display(url));
            }
            return true;
        }
        false
    }

    fn handle_title_changed_event(&mut self, tab_id: TabId, title: String) -> bool {
        if !title.is_empty()
            && let Some(tab) = self.state.tab_mut(tab_id)
            && !tab.is_internal()
        {
            let resolved_title = if vetra_core::strip_view_source_prefix(&tab.url).is_some()
                && vetra_core::strip_view_source_prefix(&title).is_none()
            {
                tab.url.clone()
            } else {
                title
            };
            tab.title.clone_from(&resolved_title);
            tab.update_current_nav_title(&resolved_title);
            let tab_url = tab.url.clone();
            self.update_recorded_tab_visit_title(tab_id, &tab_url, &resolved_title, Instant::now());
            return true;
        }
        false
    }

    fn handle_loading_state_changed_event(&mut self, tab_id: TabId, is_loading: bool) -> bool {
        self.startup_load_queue
            .borrow_mut()
            .on_tab_loading_state_changed(tab_id, is_loading, Instant::now());
        if let Some(tab) = self.state.tab_mut(tab_id)
            && !tab.is_internal()
            && tab.lifecycle != TabLifecycle::Unloaded
        {
            let loading_changed = tab.is_loading != is_loading;
            if loading_changed {
                tab.is_loading = is_loading;
                debug!("Tab {tab_id:?} loading={is_loading}");
                if is_loading {
                    self.clear_tab_site_info_dirty(tab_id);
                }
            }
            if !is_loading && let Some(slot) = self.internal_pages.tab_active_visit.get_mut(&tab_id)
            {
                slot.2 = true;
            }
            let _ = self.engine.request_history(tab_id);
            return loading_changed;
        }
        false
    }

    fn handle_history_entries_event(
        &mut self,
        tab_id: TabId,
        back: Vec<vetra_engine::NavigationHistoryEntry>,
        current: Option<&vetra_engine::NavigationHistoryEntry>,
        forward: Vec<vetra_engine::NavigationHistoryEntry>,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut ordered: Vec<TabHistoryItem> = Vec::with_capacity(back.len() + 1 + forward.len());
        for entry in back.iter().rev() {
            ordered.push(TabHistoryItem {
                url: entry.url.clone(),
                title: entry.title.clone(),
            });
        }
        let cur_idx = ordered.len();
        if let Some(cur) = current {
            ordered.push(TabHistoryItem {
                url: cur.url.clone(),
                title: cur.title.clone(),
            });
        } else if let Some(tab) = self.state.tabs.iter().find(|t| t.id == tab_id)
            && !tab.is_internal()
            && !tab.url.is_empty()
        {
            ordered.push(TabHistoryItem {
                url: tab.url.clone(),
                title: tab.title.clone(),
            });
        }
        for entry in &forward {
            ordered.push(TabHistoryItem {
                url: entry.url.clone(),
                title: entry.title.clone(),
            });
        }
        self.nav_history.cache.insert(tab_id, (back, forward));
        let mut needs_redraw = false;
        if !ordered.is_empty() {
            let prev_state = self
                .state
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .map(|t| (t.url.clone(), t.can_go_back, t.can_go_forward));
            let mut reconciled_item = None;
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.reconcile_engine_history(&ordered, cur_idx);
                if let Some(slot) = self.internal_pages.tab_active_visit.get_mut(&tab_id)
                    && !slot.2
                {
                    slot.0 = tab.nav_index;
                }
                reconciled_item = tab.nav_entries.get(tab.nav_index).cloned();
            }
            if let Some(item) = reconciled_item
                && !item.title.is_empty()
                && item.title != item.url
            {
                self.update_recorded_tab_visit_title(
                    tab_id,
                    &item.url,
                    &item.title,
                    Instant::now(),
                );
            }
            if let Some((prev_url, prev_back, prev_fwd)) = prev_state {
                let post_state = self.state.tabs.iter().find(|t| t.id == tab_id).map(|t| {
                    (
                        t.url != prev_url,
                        address_bar_text_for_tab(t),
                        t.can_go_back != prev_back || t.can_go_forward != prev_fwd,
                    )
                });
                if let Some((url_changed, addr_text, nav_changed)) = post_state {
                    if url_changed {
                        self.refresh_tab_cached_favicon(tab_id, Some(cx));
                        if self.state.active_tab == Some(tab_id) {
                            if !self.address.focused {
                                self.address.input.set_text(addr_text);
                            }
                            self.sync_open_zoom_controls(cx);
                        }
                    }
                    if url_changed || nav_changed {
                        needs_redraw = true;
                    }
                }
            }
        }
        self.refresh_open_nav_history_menu_for_tab(tab_id, cx);
        needs_redraw
    }

    fn refresh_open_nav_history_menu_for_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if let Some((Some(menu_tab_id), dir)) = self.nav_history.context
            && menu_tab_id == tab_id
            && let Some(handle) = self.nav_history.window
        {
            let entries = self.build_nav_history_menu_entries(tab_id, dir, cx);
            let new_h = compute_nav_history_menu_height(entries.len());
            let language = self.settings.language;
            let mut hwnd_info = None;
            let _ = handle.update(cx, |view, win, cx| {
                let new_w = measure_nav_history_menu_width(language, &entries, win);
                view.set_entries(entries, cx);
                hwnd_info = Some((raw_window_hwnd_usize(win), win.scale_factor(), new_w));
            });
            if let Some((hwnd_raw, sf, new_w)) = hwnd_info {
                resize_popup_hwnd(hwnd_raw, new_w, new_h, sf);
            }
        }
    }

    fn handle_favicon_changed_event(
        &mut self,
        tab_id: TabId,
        png_bytes: Option<Vec<u8>>,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_web_tab = self
            .state
            .tab_mut(tab_id)
            .is_some_and(|tab| !tab.is_internal());
        if !is_web_tab {
            return false;
        }
        if let Some(bytes) = png_bytes {
            let Some(render_img) = decode_favicon_render_image(&bytes, cx) else {
                return false;
            };
            let arc_bytes: Arc<[u8]> = Arc::from(bytes);
            let mut tab_url = None;
            let mut is_unloaded = false;
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.favicon_png = Some(arc_bytes.clone());
                tab_url = Some(tab.url.clone());
                is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
            }
            let had_favicon = self
                .favicons
                .tab_favicons
                .insert(tab_id, render_img.clone())
                .is_some();
            if !had_favicon {
                self.favicons.tab_favicon_opacity.borrow_mut().insert(
                    tab_id,
                    TabFaviconOpacityState::new_entering(
                        is_unloaded,
                        Instant::now(),
                        cx.reduce_motion(),
                    ),
                );
            }
            if let Some(ref url) = tab_url
                && let Some(tab_origin) = vetra_core::url_origin_key(url)
            {
                self.favicons
                    .site_favicons
                    .insert(format!("{tab_origin}/"), render_img.clone());
            }
            if let Some(url) = tab_url
                && self.favicons.cache.insert(&url, arc_bytes)
            {
                self.stage_unsaved_favicons_snapshot(Instant::now());
            }
            debug!(?tab_id, "Updated tab favicon");
            true
        } else {
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.favicon_png = None;
            }
            self.favicons
                .tab_favicon_opacity
                .borrow_mut()
                .remove(&tab_id);
            self.favicons.tab_favicons.remove(&tab_id).is_some()
        }
    }

    fn handle_standalone_favicon_event(
        &mut self,
        cache_url: String,
        image_bytes: Option<Vec<u8>>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.favicons.in_flight_standalone.remove(&cache_url);
        let now = Instant::now();
        if let Some(bytes) = image_bytes
            && let Some(render_img) = decode_favicon_render_image(&bytes, cx)
        {
            self.favicons.failed_standalone.remove(&cache_url);
            let is_new = !self.favicons.site_favicons.contains_key(&cache_url);
            self.favicons
                .site_favicons
                .insert(cache_url.clone(), render_img);
            if is_new && !cx.reduce_motion() {
                self.favicons
                    .site_favicon_fade_in
                    .insert(cache_url.clone(), now);
                self.bump_animation_pacing();
            }
            let arc_bytes: Arc<[u8]> = Arc::from(bytes);
            if self.favicons.cache.insert(&cache_url, arc_bytes) {
                self.stage_unsaved_favicons_snapshot(now);
            }
            debug!(cache_url = %cache_url, "Cached standalone site favicon");
            if self.is_address_suggestions_open(cx)
                && (!self.address_suggestions.search_items.is_empty()
                    || !self.address_suggestions.bookmark_items.is_empty()
                    || !self.address_suggestions.history_items.is_empty())
            {
                self.update_open_address_suggestions_popup_in_place(cx);
            }
            true
        } else {
            self.favicons
                .failed_standalone
                .insert(cache_url, now + STANDALONE_FAVICON_RETRY_COOLDOWN);
            false
        }
    }

    fn handle_before_unload_requested_event(
        &mut self,
        tab_id: TabId,
        is_reload: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_auto_unload = self
            .close_confirm
            .active_close_batch
            .as_ref()
            .is_some_and(|b| {
                b.kind == CloseBatchKind::AutoUnloadIdleTabs && b.waiting_tab == Some(tab_id)
            });
        if !self.state.tabs.iter().any(|t| t.id == tab_id) {
            let _ = self.engine.respond_before_unload(tab_id, true);
            return false;
        }
        if is_auto_unload {
            debug!(?tab_id, "Auto-unload skipped tab requesting beforeunload");
            let _ = self.engine.respond_before_unload(tab_id, false);
            if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                batch.waiting_tab = None;
            }
            self.advance_close_batch(cx);
            return false;
        }
        if !is_background_test_mode() {
            let hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
            cx.foreground_executor()
                .spawn(async move {
                    activate_browser_window(hwnd_raw);
                })
                .detach();
        }
        if self.state.active_tab != Some(tab_id) {
            self.activate_tab(tab_id, cx);
        }
        self.open_before_unload_dialog(tab_id, is_reload, window, cx);
        true
    }

    fn handle_before_unload_dismissed_event(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut needs_redraw = false;
        if self.close_confirm.active_before_unload_tab == Some(tab_id) {
            self.close_confirm.active_before_unload_tab = None;
            self.dismiss_modal_confirm_dialog(cx);
            needs_redraw = true;
        }
        if self
            .close_confirm
            .active_close_batch
            .as_ref()
            .is_some_and(|b| b.waiting_tab == Some(tab_id))
        {
            self.cancel_close_batch(cx);
            needs_redraw = true;
        }
        needs_redraw
    }

    fn handle_tab_close_approved_event(&mut self, tab_id: TabId, cx: &mut Context<Self>) -> bool {
        let mut needs_redraw = false;
        if self.close_confirm.active_before_unload_tab == Some(tab_id) {
            self.close_confirm.active_before_unload_tab = None;
            self.dismiss_modal_confirm_dialog(cx);
            needs_redraw = true;
        }
        let is_auto_waiting = self
            .close_confirm
            .active_close_batch
            .as_ref()
            .is_some_and(|b| {
                b.kind == CloseBatchKind::AutoUnloadIdleTabs && b.waiting_tab == Some(tab_id)
            });
        if is_auto_waiting {
            if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                batch.waiting_tab = None;
            }
            self.finalize_unload_batch_tabs(&[tab_id], None, true, cx);
            self.advance_close_batch(cx);
            return true;
        }
        if self
            .close_confirm
            .active_close_batch
            .as_ref()
            .is_some_and(|b| b.waiting_tab == Some(tab_id))
        {
            if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                batch.waiting_tab = None;
                batch.approved.push(tab_id);
            }
            self.advance_close_batch(cx);
            return needs_redraw;
        }
        self.finalize_close_tab(tab_id, cx);
        true
    }

    fn handle_popup_created_event(
        &mut self,
        payload: PopupCreatedPayload,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let PopupCreatedPayload {
            source_tab_id,
            tab_id,
            url,
            activate,
            gesture,
            popup_window,
        } = payload;
        if let Some(spec) = popup_window {
            let mut tab = Tab::new_localized(tab_id, url, self.settings.language);
            tab.parent = Some(source_tab_id);
            tab.lifecycle = TabLifecycle::Active;
            self.open_popup_browser_window(spec, Some(tab), Vec::new(), cx);
            return true;
        }
        let resolved_disposition = match gesture {
            Some(g) => self
                .settings
                .link_clicks
                .action_for(g)
                .map(OpenTabDisposition::from_link_open_action),
            None => Some(if activate {
                OpenTabDisposition::ForegroundTab
            } else {
                OpenTabDisposition::BackgroundTab
            }),
        };
        let Some(effective_disposition) = resolved_disposition else {
            let _ = self.engine.unload_tab(tab_id);
            return false;
        };
        if effective_disposition == OpenTabDisposition::NewWindow {
            let mut tab = Tab::new_localized(tab_id, url, self.settings.language);
            tab.parent = Some(source_tab_id);
            tab.lifecycle = TabLifecycle::Active;
            tab.begin_engine_session();
            self.open_new_regular_window(
                Some((tab, true)),
                Vec::new(),
                true,
                false,
                self.is_anonymous,
                Some(window),
                cx,
            );
            return true;
        }
        let eff_activate = effective_disposition == OpenTabDisposition::ForegroundTab;
        if self.is_popup_window {
            self.adopt_popup_tab_into_regular_window(
                source_tab_id,
                tab_id,
                url,
                eff_activate,
                window,
                cx,
            );
        } else {
            self.insert_adopted_live_popup_tab(tab_id, Some(source_tab_id), url, eff_activate, cx);
        }
        true
    }

    fn adopt_popup_tab_into_regular_window(
        &mut self,
        source_tab_id: TabId,
        tab_id: TabId,
        url: String,
        eff_activate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_anonymous = self.is_anonymous;
        let regular_target = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .rev()
            .find(|w| !w.is_popup && w.is_anonymous == is_anonymous)
            .map(|w| (w.host_id, w.handle, w.hwnd_raw));
        if let Some((target_host, target_handle, target_hwnd)) = regular_target {
            let _ = self.engine.transfer_tab(tab_id, target_host);
            cx.spawn(async move |_this, cx| {
                let _ = target_handle.update(cx, |target, _win, cx| {
                    let anchor = target.state.active_tab;
                    target.insert_adopted_live_popup_tab(tab_id, anchor, url, eff_activate, cx);
                });
                if eff_activate && !is_background_test_mode() && target_hwnd != 0 {
                    activate_browser_window(target_hwnd);
                }
            })
            .detach();
        } else {
            let mut tab = Tab::new_localized(tab_id, url, self.settings.language);
            tab.parent = Some(source_tab_id);
            tab.lifecycle = TabLifecycle::Active;
            tab.begin_engine_session();
            self.open_new_regular_window(
                Some((tab, true)),
                Vec::new(),
                eff_activate,
                false,
                self.is_anonymous,
                Some(window),
                cx,
            );
        }
    }

    fn handle_hotkey_intercepted_event(
        &mut self,
        shortcut: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let recording_target = self
            .active_settings_state()
            .and_then(|st| match st.shortcut_edit {
                ShortcutEditState::Recording {
                    action,
                    replace_index,
                } => Some((action, replace_index)),
                _ => None,
            });
        if let Some((action, replace_index)) = recording_target {
            match self
                .settings
                .shortcuts
                .assign_shortcut(action, replace_index, &shortcut, false)
            {
                Ok(()) => {
                    if let Some(st) = self.active_settings_state_mut() {
                        st.shortcut_edit = ShortcutEditState::Idle;
                    }
                    self.persist_and_sync_shortcuts(cx);
                }
                Err(conflicting_action) => {
                    if let Some(st) = self.active_settings_state_mut() {
                        st.shortcut_edit = ShortcutEditState::Conflict {
                            action,
                            conflicting_action,
                            pending: PendingShortcutOp::Assign {
                                replace_index,
                                shortcut,
                            },
                        };
                    }
                }
            }
            return true;
        }
        self.handle_browser_shortcut(&shortcut, window, cx)
    }

    fn handle_web_view_focused_event(&mut self, tab_id: TabId, cx: &mut Context<Self>) -> bool {
        if self.active_web_tab_id() != Some(tab_id) {
            self.sync_engine_keyboard_focus_claim();
            return false;
        }
        let mut changed = false;
        if self.address.focused {
            self.address.blur();
            self.close_address_suggestions(false, cx);
            changed = true;
        }
        if self.blur_active_settings_inputs() {
            changed = true;
        }
        if self.internal_pages.history_search.focused {
            self.internal_pages.history_search.blur();
            changed = true;
        }
        if self.select_state.dismiss() {
            changed = true;
        }
        if self.is_any_popup_menu_open(cx) {
            self.dismiss_all_popup_menus(cx);
            changed = true;
        }
        self.sync_engine_keyboard_focus_claim();
        changed
    }
}
