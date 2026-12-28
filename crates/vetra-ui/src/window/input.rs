use super::*;

impl VetraWindow {
    pub(super) fn sync_dialog_palettes(&self, cx: &mut Context<Self>) {
        let palette = self.ui_palette();
        if let Some(menu) = self.menu_window {
            let _ = menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(dl) = self.downloads_window {
            let _ = dl.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(tab_menu) = self.tab_context_menu_window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(tab_sub) = self.tab_submenu_window {
            let _ = tab_sub.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(page_menu) = self.page_context_menu.window {
            let _ = page_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(page_sub) = self.page_context_menu.submenu_window {
            let _ = page_sub.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(nav_menu) = self.nav_history_menu_window {
            let _ = nav_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(tb_menu) = self.toolbar_context_menu_window {
            let _ = tb_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(popover) = self.widget_popover.window {
            let _ = popover.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(bar) = self.customize_toolbar_bar_window {
            let _ = bar.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(toast) = self.fullscreen_toast_window {
            let _ = toast.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(bp) = self.blocked_popups.window {
            let _ = bp.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(pz) = self.page_zoom.window {
            let _ = pz.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(js_dlg) = self.js_dialogs.window {
            let _ = js_dlg.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        self.sync_address_suggestions_palette(&palette, cx);
    }

    pub(super) fn sync_dialog_shortcut_hints(&mut self, cx: &mut Context<Self>) {
        let new_window_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::NewWindow)
            .map(SharedString::from);
        let new_anonymous_window_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::NewAnonymousWindow)
            .map(SharedString::from);
        let history_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::OpenHistory)
            .map(SharedString::from);
        let settings_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::OpenSettings)
            .map(SharedString::from);
        let close_window_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::CloseWindow)
            .map(SharedString::from);
        let restart_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::RestartApp)
            .map(SharedString::from);
        let exit_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::ExitApp)
            .map(SharedString::from);
        if let Some(menu) = self.menu_window {
            let _ = menu.update(cx, |view, _win, cx| {
                view.set_new_window_hint(new_window_hint, cx);
                view.set_new_anonymous_window_hint(new_anonymous_window_hint, cx);
                view.set_close_window_hint(close_window_hint, cx);
                view.set_history_hint(history_hint, cx);
                view.set_settings_hint(settings_hint, cx);
                view.set_restart_hint(restart_hint, cx);
                view.set_exit_hint(exit_hint, cx);
            });
        }
        let tab_hints = resolve_tab_context_menu_hints(&self.settings.shortcuts);
        if let Some(tab_menu) = self.tab_context_menu_window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_hints(tab_hints, cx));
        }
        if let Some(tab_sub) = self.tab_submenu_window {
            let move_hints = resolve_tab_move_submenu_hints(&self.settings.shortcuts);
            let _ = tab_sub.update(cx, |view, _win, cx| {
                view.set_move_submenu_hints(&move_hints, cx);
            });
        }
        if let Some(tb_menu) = self.toolbar_context_menu_window {
            let reload_no_cache_hint = self
                .settings
                .shortcuts
                .primary_display(ShortcutAction::ReloadTabIgnoreCache)
                .map(SharedString::from);
            let _ = tb_menu.update(cx, |view, _win, cx| {
                view.set_reload_ignore_cache_hint(reload_no_cache_hint, cx);
            });
        }
        if let Some(toast) = self.fullscreen_toast_window {
            let fs_shortcuts = self
                .settings
                .shortcuts
                .shortcuts_for(ShortcutAction::ToggleFullscreen)
                .to_vec();
            let fs_display = self
                .settings
                .shortcuts
                .primary_display(ShortcutAction::ToggleFullscreen);
            let mut new_w = None;
            let _ = toast.update(cx, |view, win, cx| {
                new_w = Some(view.set_fullscreen_shortcuts(fs_shortcuts, fs_display, win, cx));
            });
            if let Some(w) = new_w {
                self.fullscreen_toast_width_px = w;
            }
        }
        self.sync_address_suggestions_shortcut_hint(cx);
    }

    pub(super) fn persist_and_sync_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.persist_and_sync_settings(cx);
        self.sync_intercepted_shortcuts();
        self.sync_dialog_shortcut_hints(cx);
        cx.notify();
    }

    pub(super) fn close_fullscreen_toast(&mut self, cx: &mut Context<Self>) {
        self.fullscreen_toast_opening = false;
        self.fullscreen_toast_dismissed_in_trigger = false;
        if let Some(existing) = self.fullscreen_toast_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn exit_all_fullscreen(&mut self, cx: &mut Context<Self>) {
        self.close_fullscreen_toast(cx);
        let active_web = self.active_web_tab_id();
        self.fullscreen.browser_fullscreen = false;
        if let Some(tab_id) = active_web
            && self.fullscreen.is_tab_content_fullscreen(Some(tab_id))
        {
            let (exit_tab, will_resize) = self.fullscreen.request_exit_content_fullscreen(
                tab_id,
                Some(tab_id),
                Instant::now(),
            );
            let _ = self.engine.exit_fullscreen(exit_tab, will_resize);
        }
        cx.notify();
    }

    pub(super) fn open_fullscreen_toast(
        &mut self,
        is_content_fullscreen: bool,
        opened_by_cursor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_fullscreen_toast(cx);

        let language = self.settings.language;
        let fullscreen_shortcuts = self
            .settings
            .shortcuts
            .shortcuts_for(ShortcutAction::ToggleFullscreen)
            .to_vec();
        let fullscreen_key_display = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::ToggleFullscreen);
        let copy = fullscreen_toast_copy(
            language,
            is_content_fullscreen,
            fullscreen_key_display.as_deref(),
        );
        let toast_width = measure_fullscreen_toast_width(&copy, window);
        self.fullscreen_toast_width_px = toast_width;

        let parent_scale_factor = window.scale_factor();
        let display = window.display(cx);
        let display_id = display.as_ref().map(|d| d.id());
        let monitor_bounds = display
            .map(|d| d.bounds())
            .unwrap_or_else(|| window.bounds());
        let popup_x = monitor_bounds.origin.x
            + ((monitor_bounds.size.width - px(toast_width)) * 0.5).max(px(0.0));
        let popup_y = monitor_bounds.origin.y + px(FULLSCREEN_TOAST_TOP_OFFSET_PX);
        let popup_bounds = bounds(
            point(popup_x, popup_y),
            size(px(toast_width), px(FULLSCREEN_TOAST_HEIGHT)),
        );

        let parent_hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                raw_window_hwnd_usize(window)
            }
        };

        let weak_exit = cx.entity().downgrade();
        let on_exit = Rc::new(move |app: &mut App| {
            let weak = weak_exit.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.fullscreen_toast_opening = false;
                    this.fullscreen_toast_window = None;
                    this.exit_all_fullscreen(cx);
                });
            })
            .detach();
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, _| {
                    this.fullscreen_toast_dismissed_in_trigger = true;
                });
            })
            .detach();
        });

        self.fullscreen_toast_opening = true;
        let palette = self.ui_palette();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-fs-toast", false, display_id),
            move |win, cx| {
                cx.new(|cx| {
                    FullscreenToastView::new(
                        &palette,
                        language,
                        is_content_fullscreen,
                        fullscreen_shortcuts,
                        fullscreen_key_display,
                        opened_by_cursor,
                        toast_width,
                        parent_scale_factor,
                        parent_hwnd_raw,
                        on_exit,
                        on_dismiss,
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let _ = this.update(cx, |view, cx| {
                    view.fullscreen_toast_opening = false;
                    if view.applied_window_fullscreen {
                        view.fullscreen_toast_window = Some(handle);
                        let _ = handle.update(cx, |_, win, cx| {
                            win.refresh();
                            cx.notify();
                        });
                    } else {
                        let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                    }
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, _| {
                    view.fullscreen_toast_opening = false;
                });
                warn!(%err, "Failed to open fullscreen toast popup");
            }
        })
        .detach();
    }

    pub(super) fn apply_script_commands(&mut self, commands: Vec<BrowserCommand>) {
        for cmd in commands {
            match cmd {
                BrowserCommand::SetPanelVisible { panel, visible } => {
                    self.state.set_panel_visible(&panel, visible);
                }
                BrowserCommand::UnloadInactiveTabs => {
                    let unloaded = self.state.unload_all_inactive();
                    for id in &unloaded {
                        self.startup_load_queue.borrow_mut().remove(*id);
                        self.fullscreen.forget_tab(*id);
                        let _ = self.engine.unload_tab(*id);
                    }
                }
                BrowserCommand::OpenTab { url } => {
                    self.select_state.dismiss();
                    let id = self.state.open_tab(
                        normalize_url_with_search_engines(&url, &self.settings.search_engines),
                        false,
                    );
                    if self.settings.animations {
                        self.opening_tabs.insert(id, None);
                    }
                    let unloaded = self.state.activate_tab(id);
                    debug!(tab_id = ?id, "Activated tab");
                    self.pending_reveal_tab.set(self.state.active_tab);
                    for dead_id in unloaded {
                        let _ = self.engine.unload_tab(dead_id);
                    }
                    if let Some(tab) = self.state.active_tab() {
                        self.address.input.set_text(address_bar_text_for_tab(tab));
                    }
                    self.sync_active_tab_with_engine();
                }
                BrowserCommand::CloseActiveTab => {
                    if let Some(active) = self.state.active_tab {
                        self.select_state.dismiss();
                        let should_defer = self.is_live_attached_web_tab(active);
                        if should_defer {
                            let _ = self.engine.request_close_tab(active);
                            continue;
                        }
                        self.settings_tabs.remove(&active);
                        self.startup_load_queue.borrow_mut().remove(active);
                        if self.state.tabs.len() <= 1 {
                            let _ = self.engine.unload_tab(active);
                            self.pending_close_window = true;
                            continue;
                        }
                        self.record_closing_tab(active);
                        self.tab_favicons.remove(&active);
                        self.tab_favicon_opacity.borrow_mut().remove(&active);
                        self.fullscreen.forget_tab(active);
                        let _ = self.engine.unload_tab(active);
                        if let Some(next_id) = self
                            .state
                            .close_tab_with_policy(active, self.settings.auto_load_unloaded_tabs)
                        {
                            let unloaded = self.state.activate_tab_with_policy(
                                next_id,
                                self.settings.auto_load_unloaded_tabs,
                            );
                            for dead_id in unloaded {
                                let _ = self.engine.unload_tab(dead_id);
                            }
                            debug!(tab_id = ?next_id, "Activated tab");
                        }
                        self.flush_closed_tabs_to_hub();
                        self.pending_reveal_tab.set(self.state.active_tab);
                        if let Some(tab) = self.state.active_tab() {
                            self.address.input.set_text(address_bar_text_for_tab(tab));
                        }
                        self.sync_active_tab_with_engine();
                    }
                }
                BrowserCommand::Navigate { url } => {
                    let normalized =
                        normalize_url_with_search_engines(&url, &self.settings.search_engines);
                    if let Some(active_id) = self.state.active_tab {
                        self.navigate_tab_normalized(active_id, &normalized, None);
                    }
                    if let Some(tab) = self.state.active_tab() {
                        self.address.input.set_text(address_bar_text_for_tab(tab));
                    }
                }
                BrowserCommand::ActivateTab { index } => {
                    if let Some(target_id) = self.state.tabs.get(index).map(|t| t.id)
                        && !is_tab_already_active(&self.state, target_id)
                    {
                        self.select_state.dismiss();
                        let unloaded = self.state.activate_tab_with_policy(
                            target_id,
                            self.settings.auto_load_unloaded_tabs,
                        );
                        debug!(tab_id = ?target_id, "Activated tab");
                        self.pending_reveal_tab.set(self.state.active_tab);
                        for dead_id in unloaded {
                            let _ = self.engine.unload_tab(dead_id);
                        }
                        if let Some(tab) = self.state.active_tab() {
                            self.address.input.set_text(address_bar_text_for_tab(tab));
                            self.address.blur();
                        }
                        self.sync_active_tab_with_engine();
                    }
                }
                BrowserCommand::Log { level, message } => {
                    emit_script_log(level, &message);
                }
            }
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_session_persistence(Instant::now(), false);
    }

    pub(super) fn sync_intercepted_shortcuts(&self) {
        let shortcuts =
            collect_intercepted_shortcuts(&self.settings.shortcuts, self.script_engine.as_ref());
        let _ = self.engine.set_intercepted_shortcuts(&shortcuts);
    }

    pub(super) fn chrome_claims_keyboard_focus(&self) -> bool {
        self.address.focused
            || self.history_search.focused
            || self.downloads_search.focused
            || self.active_settings_state().is_some_and(|st| {
                st.settings_search.focused
                    || st.search_engine_editor.has_focus()
                    || st.sites_settings_ui.add_site_input.focused
                    || st.shortcut_edit != ShortcutEditState::Idle
            })
            || self.customize_toolbar_active
            || self.active_web_tab_id().is_none()
    }

    pub(super) fn sync_engine_keyboard_focus_claim(&self) {
        self.engine
            .set_host_keyboard_focus_claimed(self.chrome_claims_keyboard_focus());
    }

    pub(super) fn focus_address_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_fullscreen() {
            for (tab_id, will_resize) in self.fullscreen.exit_all_for_ui_reveal() {
                let _ = self.engine.exit_fullscreen(tab_id, will_resize);
            }
            self.sync_window_fullscreen(window, cx);
        }
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        self.blur_active_settings_inputs();
        self.address.focus_select_all(Instant::now());
        self.set_js_dialog_chrome_focus_override(true, cx);
        self.focus_handle.focus(window, cx);
        self.sync_engine_keyboard_focus_claim();
        let _ = self.engine.focus_host();
        if self.address.input.text().trim().is_empty() {
            self.close_address_suggestions(true, cx);
        } else {
            self.refresh_address_suggestions(true, window, cx);
        }
    }

    pub(super) fn dispatch_shortcut(&mut self, shortcut: &str) -> bool {
        if let Some(ref mut se) = self.script_engine
            && let Ok((true, cmds)) = se.trigger_hotkey(shortcut)
        {
            self.apply_script_commands(cmds);
            return true;
        }
        false
    }

    pub(super) fn execute_shortcut_action(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ShortcutAction::NewTab => {
                self.open_new_tab(InternalPage::NewTab.url().to_string(), cx);
                self.focus_address_bar(window, cx);
            }
            ShortcutAction::NewTabLeft => {
                self.open_new_tab_before(
                    self.state.active_tab,
                    InternalPage::NewTab.url().to_string(),
                    cx,
                );
                self.focus_address_bar(window, cx);
            }
            ShortcutAction::NewTabRight => {
                self.open_new_tab_after(
                    self.state.active_tab,
                    InternalPage::NewTab.url().to_string(),
                    cx,
                );
                self.focus_address_bar(window, cx);
            }
            ShortcutAction::CloseTab => {
                if let Some(active) = self.state.active_tab {
                    self.close_tab(active, cx);
                }
            }
            ShortcutAction::ReopenClosedTab => {
                self.reopen_closed_tab_ui(cx);
            }
            ShortcutAction::NextTab => {
                if let Some(next_id) = self.state.adjacent_tab_id(1) {
                    self.activate_tab(next_id, cx);
                }
            }
            ShortcutAction::PreviousTab => {
                if let Some(prev_id) = self.state.adjacent_tab_id(-1) {
                    self.activate_tab(prev_id, cx);
                }
            }
            ShortcutAction::MoveTabLeft => {
                if let Some(active) = self.state.active_tab
                    && let Some(idx) = self.state.tabs.iter().position(|t| t.id == active)
                {
                    self.move_tab_within_window(active, idx.saturating_sub(1), cx);
                }
            }
            ShortcutAction::MoveTabRight => {
                if let Some(active) = self.state.active_tab
                    && let Some(idx) = self.state.tabs.iter().position(|t| t.id == active)
                {
                    self.move_tab_within_window(active, idx + 1, cx);
                }
            }
            ShortcutAction::MoveTabToBeginning => {
                if let Some(active) = self.state.active_tab {
                    self.move_tab_within_window(active, 0, cx);
                }
            }
            ShortcutAction::MoveTabToEnd => {
                if let Some(active) = self.state.active_tab {
                    let last = self.state.tabs.len().saturating_sub(1);
                    self.move_tab_within_window(active, last, cx);
                }
            }
            ShortcutAction::MoveTabToNewWindow => {
                if let Some(active) = self.state.active_tab {
                    self.move_tab_to_new_window(active, Some(window), cx);
                }
            }
            ShortcutAction::ReloadTab => {
                if let Some(active) = self.state.active_tab {
                    self.reload_or_load_tab(active, cx);
                }
            }
            ShortcutAction::ReloadTabIgnoreCache => {
                if let Some(active) = self.state.active_tab {
                    self.reload_or_load_tab_with_cache_mode(active, true, cx);
                }
            }
            ShortcutAction::GoBack => {
                if let Some(active_id) = self.state.active_tab {
                    self.step_tab_history(active_id, -1, cx);
                }
            }
            ShortcutAction::GoForward => {
                if let Some(active_id) = self.state.active_tab {
                    self.step_tab_history(active_id, 1, cx);
                }
            }
            ShortcutAction::FocusAddressBar => {
                self.focus_address_bar(window, cx);
            }
            ShortcutAction::DeleteAddressSuggestion => {
                if self.address.focused {
                    self.suppress_selected_address_suggestion(cx);
                }
            }
            ShortcutAction::FindInPage => {
                if let Some(page) = self
                    .state
                    .active_tab()
                    .and_then(vetra_core::Tab::internal_page)
                    && matches!(
                        page,
                        InternalPage::Settings(_) | InternalPage::History | InternalPage::Downloads
                    )
                {
                    self.address.blur();
                    self.select_state.dismiss();
                    self.cancel_active_shortcut_recording();
                    let now = Instant::now();
                    if page.is_settings() {
                        self.history_search.blur();
                        self.downloads_search.blur();
                        if let Some(st) = self.active_settings_state_mut() {
                            st.settings_search.focus_select_all(now);
                        }
                    } else if page == InternalPage::Downloads {
                        self.blur_active_settings_inputs();
                        self.history_search.blur();
                        self.downloads_search.focus_select_all(now);
                    } else {
                        self.blur_active_settings_inputs();
                        self.downloads_search.blur();
                        self.history_search.focus_select_all(now);
                    }
                    self.focus_handle.focus(window, cx);
                    self.sync_engine_keyboard_focus_claim();
                    let _ = self.engine.focus_host();
                    debug!(
                        ?page,
                        window_focused = self.focus_handle.is_focused(window),
                        "Focused internal page search via shortcut"
                    );
                }
            }
            ShortcutAction::ZoomIn => {
                self.step_active_tab_zoom(true, cx);
            }
            ShortcutAction::ZoomOut => {
                self.step_active_tab_zoom(false, cx);
            }
            ShortcutAction::ResetZoom => {
                self.reset_active_tab_zoom(cx);
            }
            ShortcutAction::ToggleFullscreen => {
                let active_web = self.active_web_tab_id();
                for (tab_id, will_resize) in self.fullscreen.toggle_f11(active_web, Instant::now())
                {
                    let _ = self.engine.exit_fullscreen(tab_id, will_resize);
                }
            }
            ShortcutAction::OpenHistory => {
                self.open_internal_tab(InternalPage::History, cx);
            }
            ShortcutAction::OpenDownloads => {
                self.open_internal_tab(InternalPage::Downloads, cx);
            }
            ShortcutAction::OpenSettings => {
                self.open_settings_tab(None, cx);
            }
            ShortcutAction::NewWindow => {
                self.open_new_window(window, cx);
            }
            ShortcutAction::NewAnonymousWindow => {
                self.open_new_anonymous_window(window, cx);
            }
            ShortcutAction::CloseWindow => {
                self.request_close_window(cx);
            }
            ShortcutAction::RestartApp => {
                self.restart_app(window, cx);
            }
            ShortcutAction::ExitApp => {
                self.exit_app(window, cx);
            }
            ShortcutAction::MuteTab => {
                if let Some(active_id) = self
                    .state
                    .active_tab()
                    .filter(|t| t.shows_audio_indicator())
                    .map(|t| t.id)
                {
                    self.toggle_tab_mute(active_id, cx);
                }
            }
            ShortcutAction::DuplicateTab => {
                if let Some(active) = self.state.active_tab {
                    self.duplicate_tab_ui(active, cx);
                }
            }
            ShortcutAction::CopyTabAddress => {
                if let Some(active) = self.state.active_tab {
                    self.copy_tab_address(active, cx);
                }
            }
            ShortcutAction::UnloadTab => {
                if let Some(active) = self.state.active_tab {
                    self.unload_single_tab(active, cx);
                }
            }
            ShortcutAction::UnloadOtherTabs => {
                if let Some(active) = self.state.active_tab {
                    self.unload_other_tabs_ui(active, cx);
                }
            }
            ShortcutAction::CloseOtherTabs => {
                if let Some(active) = self.state.active_tab {
                    self.close_other_tabs_ui(active, cx);
                }
            }
            ShortcutAction::CloseTabsToRight => {
                if let Some(active) = self.state.active_tab {
                    self.close_tabs_to_right_ui(active, cx);
                }
            }
            ShortcutAction::SelectTab1 => {
                if let Some(id) = self.state.tab_id_for_position(Some(0)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab2 => {
                if let Some(id) = self.state.tab_id_for_position(Some(1)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab3 => {
                if let Some(id) = self.state.tab_id_for_position(Some(2)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab4 => {
                if let Some(id) = self.state.tab_id_for_position(Some(3)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab5 => {
                if let Some(id) = self.state.tab_id_for_position(Some(4)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab6 => {
                if let Some(id) = self.state.tab_id_for_position(Some(5)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab7 => {
                if let Some(id) = self.state.tab_id_for_position(Some(6)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectTab8 => {
                if let Some(id) = self.state.tab_id_for_position(Some(7)) {
                    self.activate_tab(id, cx);
                }
            }
            ShortcutAction::SelectLastTab => {
                if let Some(id) = self.state.tab_id_for_position(None) {
                    self.activate_tab(id, cx);
                }
            }
        }
    }

    pub(super) fn handle_browser_shortcut(
        &mut self,
        shortcut: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dispatch_shortcut(shortcut) {
            self.sync_window_fullscreen(window, cx);
            return true;
        }
        let Some(action) = self.settings.shortcuts.action_for_shortcut(shortcut) else {
            return false;
        };
        self.execute_shortcut_action(action, window, cx);
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_window_fullscreen(window, cx);
        true
    }

    pub(super) fn reset_settings_scroll(&self) {
        if let Some(st) = self.active_settings_state() {
            st.reset_scroll();
        }
    }

    pub(super) fn reset_history_scroll(&self) {
        self.history_smooth_scroll.borrow_mut().sync_direct(0.0);
        self.history_scroll.set_offset(point(px(0.0), px(0.0)));
    }

    pub(super) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;

        if let Some(settings_tab_id) = self.active_settings_tab_id()
            && let Some(st) = self.settings_tabs.get_mut(&settings_tab_id)
            && st.shortcut_edit != ShortcutEditState::Idle
        {
            if event.is_held {
                return;
            }
            match record_key_during_capture(
                &mut st.shortcut_edit,
                &mut self.settings.shortcuts,
                ctrl,
                shift,
                alt,
                &ks.key,
            ) {
                CaptureKeyOutcome::SavedAndChanged => {
                    self.persist_and_sync_shortcuts(cx);
                    return;
                }
                CaptureKeyOutcome::ConsumedNoSave => {
                    cx.notify();
                    return;
                }
                CaptureKeyOutcome::NotCapturing => {}
            }
        }

        let key_canonical = map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_lowercase());

        if key_canonical == "escape" && self.address.focused && self.escape_address_suggestions(cx)
        {
            return;
        }
        if key_canonical == "escape" && self.is_any_popup_menu_open(cx) {
            self.dismiss_all_popup_menus(cx);
            cx.notify();
            return;
        }
        if key_canonical == "escape" && self.customize_toolbar_active {
            self.cancel_customize_toolbar(cx);
            return;
        }
        if key_canonical == "escape" && self.tab_drag.is_some() {
            self.finish_tab_drag(cx);
            return;
        }

        // Address bar editing takes priority for text/selection/clipboard shortcuts.
        if self.address.focused {
            if let Some(shortcut) = format_shortcut(ctrl, shift, alt, &key_canonical)
                && self.settings.shortcuts.action_for_shortcut(&shortcut)
                    == Some(ShortcutAction::DeleteAddressSuggestion)
                && self.suppress_selected_address_suggestion(cx)
            {
                return;
            }
            if !ctrl && !alt && !shift {
                let step = match key_canonical.as_str() {
                    "down" => Some(1),
                    "up" => Some(-1),
                    _ => None,
                };
                if let Some(delta) = step
                    && self.step_address_suggestion_selection(delta, cx)
                {
                    return;
                }
            }

            let outcome = self.address.handle_key_down(event, &key_canonical, cx);
            debug!(
                field = "address",
                key = %key_canonical,
                ctrl,
                shift,
                alt,
                has_key_char = ks.key_char.is_some(),
                ?outcome,
                "Text input key down"
            );
            match outcome {
                TextInputKeyOutcome::Submitted => {
                    let target = self.resolve_address_bar_submit_target();
                    self.close_address_suggestions(true, cx);
                    self.navigate_active(&target, cx);
                    return;
                }
                TextInputKeyOutcome::Escaped => {
                    self.close_address_suggestions(true, cx);
                    self.address.blur();
                    if let Some(tab) = self.state.active_tab() {
                        self.address.input.set_text(address_bar_text_for_tab(tab));
                    }
                    self.focus_active_js_dialog_if_open(cx);
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::TextChanged => {
                    let suppress_inline = matches!(key_canonical.as_str(), "backspace" | "delete")
                        || (ctrl && key_canonical == "x");
                    self.refresh_address_suggestions(suppress_inline, window, cx);
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Handled => {
                    self.address_suggestions.inline_target_url = None;
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Ignored => {}
            }
        }

        if let Some(settings_tab_id) = self.active_settings_tab_id()
            && let Some(st) = self.settings_tabs.get_mut(&settings_tab_id)
            && st.settings_search.focused
        {
            let outcome = st
                .settings_search
                .handle_key_down(event, &key_canonical, cx);
            debug!(
                field = "settings_search",
                key = %key_canonical,
                ctrl,
                shift,
                alt,
                has_key_char = ks.key_char.is_some(),
                ?outcome,
                "Text input key down"
            );
            match outcome {
                TextInputKeyOutcome::Escaped => {
                    if !st.settings_search.input.is_empty() {
                        st.settings_search.input.set_text("");
                        st.cancel_shortcut_recording();
                        if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                            st.link_click_edit = LinkClickEditState::Idle;
                        }
                        st.reset_scroll();
                        self.select_state.dismiss();
                    } else {
                        st.settings_search.blur();
                    }
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::TextChanged => {
                    st.cancel_shortcut_recording();
                    if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                        st.link_click_edit = LinkClickEditState::Idle;
                    }
                    st.reset_scroll();
                    self.select_state.dismiss();
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Handled => {
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Submitted | TextInputKeyOutcome::Ignored => {}
            }
        }

        if let Some(settings_tab_id) = self.active_settings_tab_id()
            && let Some(st) = self.settings_tabs.get_mut(&settings_tab_id)
            && st.sites_settings_ui.add_site_input.focused
        {
            let outcome =
                st.sites_settings_ui
                    .add_site_input
                    .handle_key_down(event, &key_canonical, cx);
            match outcome {
                TextInputKeyOutcome::Submitted => {
                    self.submit_add_site(cx);
                    return;
                }
                TextInputKeyOutcome::Escaped => {
                    st.sites_settings_ui.add_site_open = false;
                    st.sites_settings_ui.add_site_invalid = false;
                    st.sites_settings_ui.add_site_input.input.set_text("");
                    st.sites_settings_ui.add_site_input.blur();
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::TextChanged => {
                    st.sites_settings_ui.add_site_invalid = false;
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Handled => {
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Ignored => {}
            }
        }

        if let Some(settings_tab_id) = self.active_settings_tab_id()
            && let Some(st) = self.settings_tabs.get_mut(&settings_tab_id)
            && let Some(focused_se_field) = st.search_engine_editor.focused_field()
        {
            if !ctrl && !alt && key_canonical == "tab" {
                st.search_engine_editor
                    .cycle_tab_focus(shift, Instant::now());
                cx.notify();
                return;
            }
            let outcome = st
                .search_engine_editor
                .controller_mut(focused_se_field)
                .handle_key_down(event, &key_canonical, cx);
            match outcome {
                TextInputKeyOutcome::Submitted => {
                    let _ = self.save_search_engine_edit(cx);
                    return;
                }
                TextInputKeyOutcome::Escaped => {
                    if st.search_engine_editor.is_adding || st.search_engine_editor.is_dirty() {
                        self.cancel_search_engine_edit(cx);
                    } else {
                        st.search_engine_editor.blur_all();
                        cx.notify();
                    }
                    return;
                }
                TextInputKeyOutcome::TextChanged => {
                    st.search_engine_editor.submit_attempted = false;
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Handled => {
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Ignored => {}
            }
        }

        if self.downloads_search.focused {
            let outcome = self
                .downloads_search
                .handle_key_down(event, &key_canonical, cx);
            match outcome {
                TextInputKeyOutcome::Escaped => {
                    if !self.downloads_search.input.is_empty() {
                        self.downloads_search.input.set_text("");
                    } else {
                        self.downloads_search.blur();
                    }
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::TextChanged
                | TextInputKeyOutcome::Handled
                | TextInputKeyOutcome::Submitted => {
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Ignored => {}
            }
        }

        if self.history_search.focused {
            let outcome = self
                .history_search
                .handle_key_down(event, &key_canonical, cx);
            debug!(
                field = "history_search",
                key = %key_canonical,
                ctrl,
                shift,
                alt,
                has_key_char = ks.key_char.is_some(),
                ?outcome,
                "Text input key down"
            );
            match outcome {
                TextInputKeyOutcome::Escaped => {
                    if !self.history_search.input.is_empty() {
                        self.history_search.input.set_text("");
                        self.select_state.dismiss();
                        self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                        self.reset_history_scroll();
                    } else {
                        self.history_search.blur();
                    }
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::TextChanged => {
                    self.select_state.dismiss();
                    self.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                    self.reset_history_scroll();
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Handled => {
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Submitted | TextInputKeyOutcome::Ignored => {}
            }
        }

        if !ctrl && !alt && key_canonical == "escape" {
            let mut dismissed = self.select_state.dismiss();
            if let Some(st) = self.active_settings_state_mut()
                && st.link_click_edit != LinkClickEditState::Idle
            {
                st.link_click_edit = LinkClickEditState::Idle;
                dismissed = true;
            }
            if dismissed {
                cx.notify();
                return;
            }
        }

        if !ctrl
            && !alt
            && !shift
            && key_canonical == "escape"
            && let Some(active_web) = self.active_web_tab_id()
            && self.fullscreen.is_tab_content_fullscreen(Some(active_web))
        {
            if !event.is_held {
                let (exit_tab, will_resize) = self.fullscreen.request_exit_content_fullscreen(
                    active_web,
                    Some(active_web),
                    Instant::now(),
                );
                let _ = self.engine.exit_fullscreen(exit_tab, will_resize);
                self.sync_window_fullscreen(window, cx);
                cx.notify();
            }
            return;
        }

        if !ctrl
            && !alt
            && !self.select_state.has_open()
            && let Some(internal_page) = self
                .state
                .active_tab()
                .and_then(vetra_core::Tab::internal_page)
            && let Some((scroll_handle, smooth_scroll)) = match internal_page {
                InternalPage::NewTab => None,
                InternalPage::History => Some((&self.history_scroll, &self.history_smooth_scroll)),
                InternalPage::Downloads => {
                    Some((&self.downloads_scroll, &self.downloads_smooth_scroll))
                }
                InternalPage::Settings(_) => self
                    .active_settings_state()
                    .map(|st| (&st.settings_scroll, &st.settings_smooth_scroll)),
                InternalPage::About => Some((&self.about_scroll, &self.about_smooth_scroll)),
                InternalPage::Credits => Some((&self.credits_scroll, &self.credits_smooth_scroll)),
            }
        {
            let max_scroll_px = f32::from(scroll_handle.max_offset().y).max(0.0);
            let actual_top = (-f32::from(scroll_handle.offset().y)).clamp(0.0, max_scroll_px);
            let base_top = {
                let s = smooth_scroll.borrow();
                if s.active {
                    s.target_top_px
                } else {
                    actual_top
                }
            };
            let chrome_bottom = (*self.expanded_chrome_bottom_y.borrow()).max(0.0);
            let page_viewport_h =
                (f32::from(window.viewport_size().height) - chrome_bottom).max(120.0);
            if let Some(next_target) = keyboard_scroll_target_top(
                &key_canonical,
                shift,
                base_top,
                page_viewport_h,
                max_scroll_px,
            ) {
                let reduce = should_reduce_motion(&self.settings);
                let out = smooth_scroll.borrow_mut().animate_to_target(
                    next_target,
                    actual_top,
                    max_scroll_px,
                    reduce,
                );
                if reduce {
                    scroll_handle.set_offset(point(px(0.0), px(-out)));
                }
                cx.notify();
                return;
            }
        }

        if let Some(shortcut) = format_shortcut(ctrl, shift, alt, &ks.key) {
            if event.is_held {
                return;
            }
            if self.handle_browser_shortcut(&shortcut, window, cx) {
                cx.notify();
            }
        }
    }

    pub(super) fn is_any_text_input_dragging(&self) -> bool {
        self.address.is_dragging()
            || self.active_settings_state().is_some_and(|st| {
                st.settings_search.is_dragging()
                    || st.search_engine_editor.is_dragging()
                    || st.sites_settings_ui.add_site_input.is_dragging()
            })
            || self.history_search.is_dragging()
            || self.downloads_search.is_dragging()
    }

    pub(super) fn stop_all_text_input_drags(&mut self) {
        self.address.stop_dragging();
        if let Some(st) = self.active_settings_state_mut() {
            st.settings_search.stop_dragging();
            st.search_engine_editor.stop_dragging();
            st.sites_settings_ui.add_site_input.stop_dragging();
        }
        self.history_search.stop_dragging();
        self.downloads_search.stop_dragging();
    }

    pub(super) fn update_text_input_drag(&mut self, drag_x: f32, drag_now: Instant) -> bool {
        self.address.handle_drag_move(drag_x, drag_now)
            || self.active_settings_state_mut().is_some_and(|st| {
                st.settings_search.handle_drag_move(drag_x, drag_now)
                    || st.search_engine_editor.handle_drag_move(drag_x, drag_now)
                    || st
                        .sites_settings_ui
                        .add_site_input
                        .handle_drag_move(drag_x, drag_now)
            })
            || self.history_search.handle_drag_move(drag_x, drag_now)
            || self.downloads_search.handle_drag_move(drag_x, drag_now)
    }

    pub(super) fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mut drag) = self.window_controls_drag {
            let cur_x = f32::from(event.position.x);
            drag.current_x = cur_x;
            let vp_w = f32::from(window.viewport_size().width);
            let target_side = if cur_x < vp_w * 0.5 {
                WindowControlsSide::Left
            } else {
                WindowControlsSide::Right
            };
            if self.settings.window_controls_side != target_side {
                self.settings.window_controls_side = target_side;
                self.broadcast_settings_to_sibling_windows(cx);
            }
            self.window_controls_drag = Some(drag);
            cx.notify();
            return;
        }

        if let Some(mut drag) = self.chrome_bar_drag {
            let cur_y = f32::from(event.position.y);
            drag.current_y = cur_y;
            let tab_h = self.measured_tab_bar_height.get();
            let url_h = self.measured_url_bar_height.get();
            let mid_y = ((tab_h + url_h) * 0.5).max(16.0);
            let want_tab_above = if drag.bar_is_tab_bar {
                cur_y < mid_y
            } else {
                cur_y >= mid_y
            };
            if self.settings.tab_bar_above_url_bar != want_tab_above {
                self.settings.tab_bar_above_url_bar = want_tab_above;
                drag.start_y = cur_y;
                drag.dirty = true;
                self.broadcast_settings_to_sibling_windows(cx);
            }
            self.chrome_bar_drag = Some(drag);
            cx.notify();
            return;
        }

        if self.toolbar_drag.is_some() {
            if let Some((sx, sy)) = capture_cursor_screen_pos() {
                self.update_toolbar_drag_at_screen_pos(sx, sy, cx);
            }
            return;
        }

        let drag_x = f32::from(event.position.x);
        let drag_now = Instant::now();
        if event.pressed_button == Some(gpui::MouseButton::Left) {
            if self.update_text_input_drag(drag_x, drag_now) {
                cx.notify();
            }
        } else if self.is_any_text_input_dragging() {
            let drag_y = f32::from(event.position.y);
            if drag_x != crate::widgets::OFF_WINDOW_CURSOR_COORD
                || drag_y != crate::widgets::OFF_WINDOW_CURSOR_COORD
            {
                self.stop_all_text_input_drags();
            }
        }

        if let Some(mut press) = self.nav_press_state
            && !press.menu_opened
            && should_trigger_nav_drag_menu(
                f32::from(press.start_pos.y),
                f32::from(event.position.y),
            )
        {
            press.menu_opened = true;
            self.nav_press_state = Some(press);
            *self.nav_hold_task.borrow_mut() = None;
            self.open_nav_history_menu(press.direction, None, window, cx);
            return;
        }

        if self.is_fullscreen() {
            return;
        }

        let near_top = next_top_edge_state(
            self.pointer_near_top,
            TopEdgePointerSample::WindowMove {
                x: f32::from(event.position.x),
                y: f32::from(event.position.y),
                client_width: f32::from(window.viewport_size().width),
            },
            *self.expanded_chrome_bottom_y.borrow(),
            self.is_any_popup_menu_open(cx),
        );
        if self.update_pointer_near_top(near_top) {
            cx.notify();
        }
    }
}
