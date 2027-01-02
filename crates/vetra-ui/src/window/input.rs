use super::*;

enum TabShortcutTarget {
    Index(usize),
    Last,
}

fn tab_position_for_shortcut(action: ShortcutAction) -> Option<TabShortcutTarget> {
    match action {
        ShortcutAction::SelectTab1 => Some(TabShortcutTarget::Index(0)),
        ShortcutAction::SelectTab2 => Some(TabShortcutTarget::Index(1)),
        ShortcutAction::SelectTab3 => Some(TabShortcutTarget::Index(2)),
        ShortcutAction::SelectTab4 => Some(TabShortcutTarget::Index(3)),
        ShortcutAction::SelectTab5 => Some(TabShortcutTarget::Index(4)),
        ShortcutAction::SelectTab6 => Some(TabShortcutTarget::Index(5)),
        ShortcutAction::SelectTab7 => Some(TabShortcutTarget::Index(6)),
        ShortcutAction::SelectTab8 => Some(TabShortcutTarget::Index(7)),
        ShortcutAction::SelectLastTab => Some(TabShortcutTarget::Last),
        _ => None,
    }
}

impl VetraWindow {
    pub(super) fn sync_dialog_palettes(&self, cx: &mut Context<Self>) {
        let palette = self.ui_palette();
        if let Some(menu) = self.main_menu.window {
            let _ = menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(dl) = self.downloads_popup.window {
            let _ = dl.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(ext) = self.extensions.popup.window {
            let _ = ext.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(ext_act) = self.extensions.action_popup.window {
            let _ = ext_act.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(tab_menu) = self.tab_context_menu.window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(tab_sub) = self.tab_context_menu.submenu_window {
            let _ = tab_sub.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(page_menu) = self.page_context_menu.window {
            let _ = page_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(page_sub) = self.page_context_menu.submenu_window {
            let _ = page_sub.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(nav_menu) = self.nav_history.window {
            let _ = nav_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(tb_menu) = self.toolbar.context_menu_window {
            let _ = tb_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(popover) = self.widget_popover.window {
            let _ = popover.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(bar) = self.toolbar.bar_window {
            let _ = bar.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(toast) = self.fullscreen_ui.toast_window {
            let _ = toast.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(bp) = self.blocked_popups.window {
            let _ = bp.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(pz) = self.page_zoom.window {
            let _ = pz.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(bm) = self.bookmark_popup.window {
            let _ = bm.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        for slot in &self.bookmarks_bar.menu_stack {
            if let Some(win) = slot.window {
                let _ = win.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
            }
        }
        if let Some(ctx_menu) = self.bookmarks_bar.context_menu.window {
            let _ = ctx_menu.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(js_dlg) = self.js_dialogs.window {
            let _ = js_dlg.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        if let Some(fb) = self.find_bar.window {
            let _ = fb.update(cx, |view, _win, cx| view.set_palette(&palette, cx));
        }
        self.sync_address_suggestions_palette(&palette, cx);
    }

    fn sync_main_menu_shortcut_hints(&self, cx: &mut Context<Self>) {
        let Some(menu) = self.main_menu.window else {
            return;
        };
        let hint = |action| {
            self.settings
                .shortcuts
                .primary_display(action)
                .map(SharedString::from)
        };
        let new_window_hint = hint(ShortcutAction::NewWindow);
        let new_anonymous_window_hint = hint(ShortcutAction::NewAnonymousWindow);
        let open_file_hint = hint(ShortcutAction::OpenFile);
        let find_in_page_hint = hint(ShortcutAction::FindInPage);
        let bookmarks_hint = hint(ShortcutAction::OpenBookmarks);
        let history_hint = hint(ShortcutAction::OpenHistory);
        let settings_hint = hint(ShortcutAction::OpenSettings);
        let close_window_hint = hint(ShortcutAction::CloseWindow);
        let restart_hint = hint(ShortcutAction::RestartApp);
        let exit_hint = hint(ShortcutAction::ExitApp);
        let _ = menu.update(cx, |view, _win, cx| {
            view.set_new_window_hint(new_window_hint, cx);
            view.set_new_anonymous_window_hint(new_anonymous_window_hint, cx);
            view.set_open_file_hint(open_file_hint, cx);
            view.set_find_in_page_hint(find_in_page_hint, cx);
            view.set_close_window_hint(close_window_hint, cx);
            view.set_bookmarks_hint(bookmarks_hint, cx);
            view.set_history_hint(history_hint, cx);
            view.set_settings_hint(settings_hint, cx);
            view.set_restart_hint(restart_hint, cx);
            view.set_exit_hint(exit_hint, cx);
        });
    }

    pub(super) fn sync_dialog_shortcut_hints(&mut self, cx: &mut Context<Self>) {
        self.sync_main_menu_shortcut_hints(cx);
        let tab_hints = resolve_tab_context_menu_hints(&self.settings.shortcuts);
        if let Some(tab_menu) = self.tab_context_menu.window {
            let _ = tab_menu.update(cx, |view, _win, cx| view.set_hints(tab_hints, cx));
        }
        let find_bar_hints = self.find_bar_shortcut_hints();
        if let Some(find_bar) = self.find_bar.window {
            let _ = find_bar.update(cx, |view, _win, cx| {
                view.set_shortcut_hints(find_bar_hints, cx);
            });
        }
        if let Some(tab_sub) = self.tab_context_menu.submenu_window {
            let move_hints = resolve_tab_move_submenu_hints(&self.settings.shortcuts);
            let _ = tab_sub.update(cx, |view, _win, cx| {
                view.set_move_submenu_hints(&move_hints, cx);
            });
        }
        if let Some(tb_menu) = self.toolbar.context_menu_window {
            let reload_no_cache_hint = self
                .settings
                .shortcuts
                .primary_display(ShortcutAction::ReloadTabIgnoreCache)
                .map(SharedString::from);
            let _ = tb_menu.update(cx, |view, _win, cx| {
                view.set_reload_ignore_cache_hint(reload_no_cache_hint, cx);
            });
        }
        if let Some(toast) = self.fullscreen_ui.toast_window {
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
                self.fullscreen_ui.toast_width_px = w;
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
        self.fullscreen_ui.toast_opening = false;
        self.fullscreen_ui.toast_dismissed_in_trigger = false;
        if let Some(existing) = self.fullscreen_ui.toast_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn exit_all_fullscreen(&mut self, cx: &mut Context<Self>) {
        self.close_fullscreen_toast(cx);
        let active_web = self.active_web_tab_id();
        self.fullscreen_ui.state.browser_fullscreen = false;
        if let Some(tab_id) = active_web
            && self
                .fullscreen_ui
                .state
                .is_tab_content_fullscreen(Some(tab_id))
        {
            let (exit_tab, will_resize) = self.fullscreen_ui.state.request_exit_content_fullscreen(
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
        self.fullscreen_ui.toast_width_px = toast_width;

        let parent_scale_factor = window.scale_factor();
        let display = window.display(cx);
        let display_id = display.as_ref().map(|d| d.id());
        let monitor_bounds = display.map_or_else(|| window.bounds(), |d| d.bounds());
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
                    this.fullscreen_ui.toast_opening = false;
                    this.fullscreen_ui.toast_window = None;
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
                    this.fullscreen_ui.toast_dismissed_in_trigger = true;
                });
            })
            .detach();
        });

        self.fullscreen_ui.toast_opening = true;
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

        Self::attach_fullscreen_toast_window(open_task, cx);
    }

    fn attach_fullscreen_toast_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<FullscreenToastView>>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let _ = this.update(cx, |view, cx| {
                    view.fullscreen_ui.toast_opening = false;
                    if view.fullscreen_ui.applied_window_fullscreen {
                        view.fullscreen_ui.toast_window = Some(handle);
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
                    view.fullscreen_ui.toast_opening = false;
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
                        self.fullscreen_ui.state.forget_tab(*id);
                        let _ = self.engine.unload_tab(*id);
                    }
                }
                BrowserCommand::OpenTab { url } => self.apply_script_open_tab(&url),
                BrowserCommand::CloseActiveTab => self.apply_script_close_active_tab(),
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
                BrowserCommand::ActivateTab { index } => self.apply_script_activate_tab(index),
                BrowserCommand::Log { level, message } => {
                    emit_script_log(level, &message);
                }
            }
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_session_persistence(Instant::now(), false);
    }

    fn apply_script_open_tab(&mut self, url: &str) {
        self.select_state.dismiss();
        let id = self.state.open_tab(
            normalize_url_with_search_engines(url, &self.settings.search_engines),
            false,
        );
        if self.settings.animations {
            self.tab_strip.opening_tabs.insert(id, None);
        }
        let unloaded = self.state.activate_tab(id);
        debug!(tab_id = ?id, "Activated tab");
        self.tab_strip.pending_reveal_tab.set(self.state.active_tab);
        for dead_id in unloaded {
            let _ = self.engine.unload_tab(dead_id);
        }
        if let Some(tab) = self.state.active_tab() {
            self.address.input.set_text(address_bar_text_for_tab(tab));
        }
        self.sync_active_tab_with_engine();
    }

    fn apply_script_close_active_tab(&mut self) {
        let Some(active) = self.state.active_tab else {
            return;
        };
        self.select_state.dismiss();
        if self.is_live_attached_web_tab(active) {
            let _ = self.engine.request_close_tab(active);
            return;
        }
        self.internal_pages.settings_tabs.remove(&active);
        self.startup_load_queue.borrow_mut().remove(active);
        if self.state.tabs.len() <= 1 {
            let _ = self.engine.unload_tab(active);
            self.pending_close_window = true;
            return;
        }
        self.record_closing_tab(active);
        self.favicons.tab_favicons.remove(&active);
        self.favicons
            .tab_favicon_opacity
            .borrow_mut()
            .remove(&active);
        self.fullscreen_ui.state.forget_tab(active);
        let _ = self.engine.unload_tab(active);
        let close_policy = self.close_tab_policy();
        if let Some(next_id) = self.state.close_tab_with_settings(active, close_policy) {
            let unloaded = self
                .state
                .activate_tab_with_policy(next_id, self.settings.auto_load_unloaded_tabs);
            for dead_id in unloaded {
                let _ = self.engine.unload_tab(dead_id);
            }
            debug!(tab_id = ?next_id, "Activated tab");
        }
        self.flush_closed_tabs_to_hub();
        self.tab_strip.pending_reveal_tab.set(self.state.active_tab);
        if let Some(tab) = self.state.active_tab() {
            self.address.input.set_text(address_bar_text_for_tab(tab));
        }
        self.sync_active_tab_with_engine();
    }

    fn apply_script_activate_tab(&mut self, index: usize) {
        if let Some(target_id) = self.state.tabs.get(index).map(|t| t.id)
            && !is_tab_already_active(&self.state, target_id)
        {
            self.select_state.dismiss();
            let unloaded = self
                .state
                .activate_tab_with_policy(target_id, self.settings.auto_load_unloaded_tabs);
            debug!(tab_id = ?target_id, "Activated tab");
            self.tab_strip.pending_reveal_tab.set(self.state.active_tab);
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

    pub(super) fn sync_intercepted_shortcuts(&self) {
        let shortcuts =
            collect_intercepted_shortcuts(&self.settings.shortcuts, self.script_engine.as_ref());
        let _ = self.engine.set_intercepted_shortcuts(&shortcuts);
    }

    pub(super) fn chrome_claims_keyboard_focus(&self) -> bool {
        self.address.focused
            || self.internal_pages.history_search.focused
            || self.internal_pages.downloads_search.focused
            || self.internal_pages.extensions_search.focused
            || self.internal_pages.bookmarks.any_input_focused()
            || self.active_settings_state().is_some_and(|st| {
                st.settings_search.focused
                    || st.search_engine_editor.has_focus()
                    || st.sites_settings_ui.add_site_input.focused
                    || st.shortcut_edit != ShortcutEditState::Idle
            })
            || self.toolbar.customize_active
            || self.active_web_tab_id().is_none()
    }

    pub(super) fn sync_engine_keyboard_focus_claim(&self) {
        self.engine
            .set_host_keyboard_focus_claimed(self.chrome_claims_keyboard_focus());
    }

    pub(super) fn focus_address_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_fullscreen() {
            for (tab_id, will_resize) in self.fullscreen_ui.state.exit_all_for_ui_reveal() {
                let _ = self.engine.exit_fullscreen(tab_id, will_resize);
            }
            self.sync_window_fullscreen(window, cx);
        }
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        self.blur_active_settings_inputs();
        self.address.focus_select_all(Instant::now());
        self.set_js_dialog_chrome_focus_override(true, cx);
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let find_hwnd = self.find_bar.hwnd;
        if find_hwnd != 0 && parent_hwnd_raw != 0 {
            let bg_test = is_background_test_mode();
            cx.foreground_executor()
                .spawn(async move {
                    focus_owner_from_modal_popup_hwnd(parent_hwnd_raw, find_hwnd, bg_test);
                })
                .detach();
        }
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
        if let Some(target) = tab_position_for_shortcut(action) {
            let slot = match target {
                TabShortcutTarget::Index(index) => Some(index),
                TabShortcutTarget::Last => None,
            };
            if let Some(id) = self.state.tab_id_for_position(slot) {
                self.activate_tab(id, cx);
            }
            return;
        }
        if self.execute_tab_shortcut_action(action, window, cx) {
            return;
        }
        match action {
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
            ShortcutAction::FocusAddressBar => self.focus_address_bar(window, cx),
            ShortcutAction::DeleteAddressSuggestion => {
                if self.address.focused {
                    self.suppress_selected_address_suggestion(cx);
                }
            }
            ShortcutAction::FindInPage => self.trigger_find_in_page(true, window, cx),
            ShortcutAction::FindNext => self.step_find_in_page(true, window, cx),
            ShortcutAction::FindPrevious => self.step_find_in_page(false, window, cx),
            ShortcutAction::BookmarkPage => self.open_bookmark_popup(window, cx),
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
                for (tab_id, will_resize) in self
                    .fullscreen_ui
                    .state
                    .toggle_f11(active_web, Instant::now())
                {
                    let _ = self.engine.exit_fullscreen(tab_id, will_resize);
                }
            }
            ShortcutAction::ToggleBookmarksBar => {
                self.toggle_bookmarks_bar(cx);
            }
            ShortcutAction::ToggleSidePanels => {
                self.toggle_side_panels_auto_hide(None, cx);
            }
            ShortcutAction::ToggleLeftSidePanel => {
                self.toggle_side_panels_auto_hide(Some(PanelEdge::Left), cx);
            }
            ShortcutAction::ToggleRightSidePanel => {
                self.toggle_side_panels_auto_hide(Some(PanelEdge::Right), cx);
            }
            ShortcutAction::OpenFile => self.prompt_and_open_files(cx),
            ShortcutAction::OpenBookmarks => {
                self.open_internal_tab(InternalPage::BOOKMARKS_ROOT, cx);
            }
            ShortcutAction::OpenHistory => self.open_internal_tab(InternalPage::History, cx),
            ShortcutAction::OpenDownloads => self.open_internal_tab(InternalPage::Downloads, cx),
            ShortcutAction::OpenSettings => self.open_settings_tab(None, cx),
            ShortcutAction::NewWindow => self.open_new_window(window, cx),
            ShortcutAction::NewAnonymousWindow => self.open_new_anonymous_window(window, cx),
            ShortcutAction::CloseWindow => self.request_close_window(cx),
            ShortcutAction::RestartApp => self.restart_app(window, cx),
            ShortcutAction::ExitApp => self.exit_app(window, cx),
            _ => {}
        }
    }

    fn toggle_side_panels_auto_hide(
        &mut self,
        edge_filter: Option<PanelEdge>,
        cx: &mut Context<Self>,
    ) {
        let Some(target_auto_hide) =
            apply_side_panels_auto_hide_toggle(&mut self.settings, &mut self.state, edge_filter)
        else {
            return;
        };
        if target_auto_hide {
            match edge_filter {
                Some(PanelEdge::Left) => self.chrome_metrics.pointer_near_left = false,
                Some(PanelEdge::Right) => self.chrome_metrics.pointer_near_right = false,
                _ => {
                    self.chrome_metrics.pointer_near_left = false;
                    self.chrome_metrics.pointer_near_right = false;
                }
            }
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    fn execute_tab_shortcut_action(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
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
            ShortcutAction::ReopenClosedTab => self.reopen_closed_tab_ui(cx),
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
            _ => return self.execute_active_tab_manage_shortcut_action(action, window, cx),
        }
        true
    }

    fn execute_active_tab_manage_shortcut_action(
        &mut self,
        action: ShortcutAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(active) = self.state.active_tab else {
            return matches!(
                action,
                ShortcutAction::MoveTabLeft
                    | ShortcutAction::MoveTabRight
                    | ShortcutAction::MoveTabToBeginning
                    | ShortcutAction::MoveTabToEnd
                    | ShortcutAction::MoveTabToNewWindow
                    | ShortcutAction::MuteTab
                    | ShortcutAction::PinTab
                    | ShortcutAction::DuplicateTab
                    | ShortcutAction::CopyTabAddress
                    | ShortcutAction::UnloadTab
                    | ShortcutAction::UnloadOtherTabs
                    | ShortcutAction::CloseOtherTabs
                    | ShortcutAction::CloseTabsToRight
            );
        };
        match action {
            ShortcutAction::MoveTabLeft => {
                if let Some(idx) = self.state.tabs.iter().position(|t| t.id == active) {
                    self.move_tab_within_window(active, idx.saturating_sub(1), cx);
                }
            }
            ShortcutAction::MoveTabRight => {
                if let Some(idx) = self.state.tabs.iter().position(|t| t.id == active) {
                    self.move_tab_within_window(active, idx + 1, cx);
                }
            }
            ShortcutAction::MoveTabToBeginning => {
                self.move_tab_within_window(active, 0, cx);
            }
            ShortcutAction::MoveTabToEnd => {
                let last = self.state.tabs.len().saturating_sub(1);
                self.move_tab_within_window(active, last, cx);
            }
            ShortcutAction::MoveTabToNewWindow => {
                self.move_tab_to_new_window(active, Some(window), cx);
            }
            ShortcutAction::MuteTab => {
                if self
                    .state
                    .active_tab()
                    .is_some_and(vetra_core::Tab::shows_audio_indicator)
                {
                    self.toggle_tab_mute(active, cx);
                }
            }
            ShortcutAction::PinTab => {
                self.toggle_tab_pin(active, cx);
            }
            ShortcutAction::DuplicateTab => self.duplicate_tab_ui(active, cx),
            ShortcutAction::CopyTabAddress => self.copy_tab_address(active, cx),
            ShortcutAction::UnloadTab => self.unload_single_tab(active, cx),
            ShortcutAction::UnloadOtherTabs => self.unload_other_tabs_ui(active, cx),
            ShortcutAction::CloseOtherTabs => self.close_other_tabs_ui(active, cx),
            ShortcutAction::CloseTabsToRight => self.close_tabs_to_right_ui(active, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn focus_active_internal_page_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self
            .state
            .active_tab()
            .and_then(vetra_core::Tab::internal_page)
            && matches!(
                page,
                InternalPage::Settings(_)
                    | InternalPage::Bookmarks(_)
                    | InternalPage::History
                    | InternalPage::Downloads
                    | InternalPage::Extensions
            )
        {
            self.address.blur();
            self.select_state.dismiss();
            self.cancel_active_shortcut_recording();
            let now = Instant::now();
            if page.is_settings() {
                self.internal_pages.history_search.blur();
                self.internal_pages.downloads_search.blur();
                self.internal_pages.bookmarks.blur_inputs();
                if let Some(st) = self.active_settings_state_mut() {
                    st.settings_search.focus_select_all(now);
                }
            } else if page == InternalPage::Downloads {
                self.blur_active_settings_inputs();
                self.internal_pages.history_search.blur();
                self.internal_pages.extensions_search.blur();
                self.internal_pages.bookmarks.blur_inputs();
                self.internal_pages.downloads_search.focus_select_all(now);
            } else if page == InternalPage::Extensions {
                self.blur_active_settings_inputs();
                self.internal_pages.history_search.blur();
                self.internal_pages.downloads_search.blur();
                self.internal_pages.bookmarks.blur_inputs();
                self.internal_pages.extensions_search.focus_select_all(now);
            } else if page.is_bookmarks() {
                self.blur_active_settings_inputs();
                self.internal_pages.history_search.blur();
                self.internal_pages.downloads_search.blur();
                if let Some(ref mut ed) = self.internal_pages.bookmarks.editor {
                    ed.blur();
                }
                self.internal_pages.bookmarks.search.focus_select_all(now);
            } else {
                self.blur_active_settings_inputs();
                self.internal_pages.downloads_search.blur();
                self.internal_pages.bookmarks.blur_inputs();
                self.internal_pages.history_search.focus_select_all(now);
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
        self.internal_pages
            .history_smooth_scroll
            .borrow_mut()
            .sync_direct(0.0);
        self.internal_pages
            .history_scroll
            .set_offset(point(px(0.0), px(0.0)));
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

        if self.try_handle_shortcut_capture_key(event, cx) {
            return;
        }

        let key_canonical = map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_lowercase());

        if self.toolbar.customize_active && ctrl && !alt {
            if key_canonical == "z" {
                if shift {
                    self.redo_customize_toolbar(cx);
                } else {
                    self.undo_customize_toolbar(cx);
                }
                return;
            }
            if !shift && key_canonical == "y" {
                self.redo_customize_toolbar(cx);
                return;
            }
        }

        if key_canonical == "escape" && self.try_handle_escape_overlay(cx) {
            return;
        }
        if self.try_handle_address_bar_key(event, &key_canonical, window, cx)
            || self.try_handle_settings_input_key(event, &key_canonical, cx)
            || self.try_handle_page_search_key(event, &key_canonical, cx)
        {
            return;
        }

        if !ctrl && !alt && key_canonical == "escape" && self.try_dismiss_settings_popups(cx) {
            return;
        }
        if !ctrl
            && !alt
            && !shift
            && key_canonical == "escape"
            && self.try_exit_content_fullscreen_on_escape(event.is_held, window, cx)
        {
            return;
        }
        if !ctrl
            && !alt
            && self.try_handle_internal_page_keyboard_scroll(&key_canonical, shift, window, cx)
        {
            return;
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

    fn try_handle_shortcut_capture_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(settings_tab_id) = self.active_settings_tab_id() else {
            return false;
        };
        let Some(st) = self.internal_pages.settings_tabs.get_mut(&settings_tab_id) else {
            return false;
        };
        if st.shortcut_edit == ShortcutEditState::Idle {
            return false;
        }
        if event.is_held {
            return true;
        }
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        match record_key_during_capture(
            &mut st.shortcut_edit,
            &mut self.settings.shortcuts,
            ctrl,
            ks.modifiers.shift,
            ks.modifiers.alt,
            &ks.key,
        ) {
            CaptureKeyOutcome::SavedAndChanged => {
                self.persist_and_sync_shortcuts(cx);
                true
            }
            CaptureKeyOutcome::ConsumedNoSave => {
                cx.notify();
                true
            }
            CaptureKeyOutcome::NotCapturing => false,
        }
    }

    fn try_handle_escape_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        if self.address.focused && self.escape_address_suggestions(cx) {
            return true;
        }
        if self.is_any_popup_menu_open(cx) {
            self.dismiss_all_popup_menus(cx);
            cx.notify();
            return true;
        }
        if self.toolbar.customize_active {
            self.cancel_customize_toolbar(cx);
            return true;
        }
        if self.tab_strip.drag.is_some() {
            self.finish_tab_drag(cx);
            return true;
        }
        if self.is_find_bar_open(cx) {
            self.close_active_find_bar(true, cx);
            return true;
        }
        false
    }

    fn try_handle_address_bar_key(
        &mut self,
        event: &KeyDownEvent,
        key_canonical: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.address.focused {
            return false;
        }
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;

        if let Some(shortcut) = format_shortcut(ctrl, shift, alt, key_canonical)
            && self.settings.shortcuts.action_for_shortcut(&shortcut)
                == Some(ShortcutAction::DeleteAddressSuggestion)
            && self.suppress_selected_address_suggestion(cx)
        {
            return true;
        }
        if !ctrl && !alt && !shift {
            let step = match key_canonical {
                "down" => Some(1),
                "up" => Some(-1),
                _ => None,
            };
            if let Some(delta) = step
                && self.step_address_suggestion_selection(delta, cx)
            {
                return true;
            }
        }

        let outcome = self.address.handle_key_down(event, key_canonical, cx);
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
                true
            }
            TextInputKeyOutcome::Escaped => {
                self.close_address_suggestions(true, cx);
                self.address.blur();
                if let Some(tab) = self.state.active_tab() {
                    self.address.input.set_text(address_bar_text_for_tab(tab));
                }
                self.focus_active_js_dialog_if_open(cx);
                cx.notify();
                true
            }
            TextInputKeyOutcome::TextChanged => {
                let suppress_inline = matches!(key_canonical, "backspace" | "delete")
                    || (ctrl && key_canonical == "x");
                self.refresh_address_suggestions(suppress_inline, window, cx);
                cx.notify();
                true
            }
            TextInputKeyOutcome::Handled => {
                self.address_suggestions.inline_target_url = None;
                cx.notify();
                true
            }
            TextInputKeyOutcome::Ignored => false,
        }
    }

    fn try_handle_settings_input_key(
        &mut self,
        event: &KeyDownEvent,
        key_canonical: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(settings_tab_id) = self.active_settings_tab_id() else {
            return false;
        };
        self.try_handle_settings_search_key(settings_tab_id, event, key_canonical, cx)
            || self.try_handle_add_site_input_key(settings_tab_id, event, key_canonical, cx)
            || self.try_handle_search_engine_editor_key(settings_tab_id, event, key_canonical, cx)
    }

    fn try_handle_settings_search_key(
        &mut self,
        settings_tab_id: TabId,
        event: &KeyDownEvent,
        key_canonical: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(st) = self.internal_pages.settings_tabs.get_mut(&settings_tab_id) else {
            return false;
        };
        if !st.settings_search.focused {
            return false;
        }
        let ks = &event.keystroke;
        let outcome = st.settings_search.handle_key_down(event, key_canonical, cx);
        debug!(
            field = "settings_search",
            key = %key_canonical,
            ctrl = ks.modifiers.control || ks.modifiers.platform,
            shift = ks.modifiers.shift,
            alt = ks.modifiers.alt,
            has_key_char = ks.key_char.is_some(),
            ?outcome,
            "Text input key down"
        );
        match outcome {
            TextInputKeyOutcome::Escaped => {
                if st.settings_search.input.is_empty() {
                    st.settings_search.blur();
                } else {
                    st.settings_search.input.set_text("");
                    st.cancel_shortcut_recording();
                    if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                        st.link_click_edit = LinkClickEditState::Idle;
                    }
                    st.reset_scroll();
                    self.select_state.dismiss();
                }
                cx.notify();
                true
            }
            TextInputKeyOutcome::TextChanged => {
                st.cancel_shortcut_recording();
                if matches!(st.link_click_edit, LinkClickEditState::Selecting { .. }) {
                    st.link_click_edit = LinkClickEditState::Idle;
                }
                st.reset_scroll();
                self.select_state.dismiss();
                cx.notify();
                true
            }
            TextInputKeyOutcome::Handled => {
                cx.notify();
                true
            }
            TextInputKeyOutcome::Submitted | TextInputKeyOutcome::Ignored => false,
        }
    }

    fn try_handle_add_site_input_key(
        &mut self,
        settings_tab_id: TabId,
        event: &KeyDownEvent,
        key_canonical: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(st) = self.internal_pages.settings_tabs.get_mut(&settings_tab_id) else {
            return false;
        };
        if !st.sites_settings_ui.add_site_input.focused {
            return false;
        }
        match st
            .sites_settings_ui
            .add_site_input
            .handle_key_down(event, key_canonical, cx)
        {
            TextInputKeyOutcome::Submitted => {
                self.submit_add_site(cx);
                true
            }
            TextInputKeyOutcome::Escaped => {
                st.sites_settings_ui.add_site_open = false;
                st.sites_settings_ui.add_site_invalid = false;
                st.sites_settings_ui.add_site_input.input.set_text("");
                st.sites_settings_ui.add_site_input.blur();
                cx.notify();
                true
            }
            TextInputKeyOutcome::TextChanged => {
                st.sites_settings_ui.add_site_invalid = false;
                cx.notify();
                true
            }
            TextInputKeyOutcome::Handled => {
                cx.notify();
                true
            }
            TextInputKeyOutcome::Ignored => false,
        }
    }

    fn try_handle_search_engine_editor_key(
        &mut self,
        settings_tab_id: TabId,
        event: &KeyDownEvent,
        key_canonical: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(st) = self.internal_pages.settings_tabs.get_mut(&settings_tab_id) else {
            return false;
        };
        let Some(focused_se_field) = st.search_engine_editor.focused_field() else {
            return false;
        };
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        if !ctrl && !ks.modifiers.alt && key_canonical == "tab" {
            st.search_engine_editor
                .cycle_tab_focus(ks.modifiers.shift, Instant::now());
            cx.notify();
            return true;
        }
        match st
            .search_engine_editor
            .controller_mut(focused_se_field)
            .handle_key_down(event, key_canonical, cx)
        {
            TextInputKeyOutcome::Submitted => {
                let _ = self.save_search_engine_edit(cx);
                true
            }
            TextInputKeyOutcome::Escaped => {
                if st.search_engine_editor.is_adding || st.search_engine_editor.is_dirty() {
                    self.cancel_search_engine_edit(cx);
                } else {
                    st.search_engine_editor.blur_all();
                    cx.notify();
                }
                true
            }
            TextInputKeyOutcome::TextChanged => {
                st.search_engine_editor.submit_attempted = false;
                cx.notify();
                true
            }
            TextInputKeyOutcome::Handled => {
                cx.notify();
                true
            }
            TextInputKeyOutcome::Ignored => false,
        }
    }

    fn try_handle_bookmarks_page_key(
        &mut self,
        event: &KeyDownEvent,
        key_canonical: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if key_canonical == "escape" && self.cancel_bookmark_drag(cx) {
            return true;
        }

        if self.internal_pages.bookmarks.editor_open
            && self
                .internal_pages
                .bookmarks
                .editor
                .as_ref()
                .is_some_and(BookmarkInlineEditorState::any_focused)
        {
            let ks = &event.keystroke;
            let ctrl = ks.modifiers.control || ks.modifiers.platform;
            let alt = ks.modifiers.alt;
            if !ctrl
                && !alt
                && key_canonical == "tab"
                && let Some(ref mut ed) = self.internal_pages.bookmarks.editor
                && ed.has_url_field()
            {
                let next = match ed.active_field {
                    BookmarkEditorField::Title => BookmarkEditorField::Url,
                    BookmarkEditorField::Url => BookmarkEditorField::Title,
                };
                ed.set_active_field(next, true);
                cx.notify();
                return true;
            }
            if !ctrl && !alt && !ks.modifiers.shift && key_canonical == "enter" {
                self.submit_bookmarks_inline_editor(cx);
                return true;
            }
            if !ctrl && !alt && !ks.modifiers.shift && key_canonical == "escape" {
                self.cancel_bookmarks_inline_editor(cx);
                return true;
            }
            if let Some(ref mut ed) = self.internal_pages.bookmarks.editor {
                match ed
                    .active_controller_mut()
                    .handle_key_down(event, key_canonical, cx)
                {
                    TextInputKeyOutcome::TextChanged => {
                        ed.error = None;
                        cx.notify();
                        return true;
                    }
                    TextInputKeyOutcome::Handled | TextInputKeyOutcome::Submitted => {
                        cx.notify();
                        return true;
                    }
                    TextInputKeyOutcome::Escaped => {
                        self.cancel_bookmarks_inline_editor(cx);
                        return true;
                    }
                    TextInputKeyOutcome::Ignored => {}
                }
            }
        }

        if self.internal_pages.bookmarks.search.focused {
            match self
                .internal_pages
                .bookmarks
                .search
                .handle_key_down(event, key_canonical, cx)
            {
                TextInputKeyOutcome::Escaped => {
                    if self.internal_pages.bookmarks.search.input.is_empty() {
                        self.internal_pages.bookmarks.search.blur();
                    } else {
                        self.internal_pages.bookmarks.search.input.set_text("");
                    }
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::TextChanged
                | TextInputKeyOutcome::Handled
                | TextInputKeyOutcome::Submitted => {
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::Ignored => {}
            }
        }

        false
    }

    fn try_handle_page_search_key(
        &mut self,
        event: &KeyDownEvent,
        key_canonical: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.try_handle_bookmarks_page_key(event, key_canonical, cx) {
            return true;
        }

        if self.internal_pages.downloads_search.focused {
            match self
                .internal_pages
                .downloads_search
                .handle_key_down(event, key_canonical, cx)
            {
                TextInputKeyOutcome::Escaped => {
                    if self.internal_pages.downloads_search.input.is_empty() {
                        self.internal_pages.downloads_search.blur();
                    } else {
                        self.internal_pages.downloads_search.input.set_text("");
                    }
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::TextChanged
                | TextInputKeyOutcome::Handled
                | TextInputKeyOutcome::Submitted => {
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::Ignored => {}
            }
        }

        if self.internal_pages.extensions_search.focused {
            match self
                .internal_pages
                .extensions_search
                .handle_key_down(event, key_canonical, cx)
            {
                TextInputKeyOutcome::Escaped => {
                    if self.internal_pages.extensions_search.input.is_empty() {
                        self.internal_pages.extensions_search.blur();
                    } else {
                        self.internal_pages.extensions_search.input.set_text("");
                    }
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::TextChanged
                | TextInputKeyOutcome::Handled
                | TextInputKeyOutcome::Submitted => {
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::Ignored => {}
            }
        }

        if self.internal_pages.history_search.focused {
            let ks = &event.keystroke;
            let ctrl = ks.modifiers.control || ks.modifiers.platform;
            let outcome =
                self.internal_pages
                    .history_search
                    .handle_key_down(event, key_canonical, cx);
            debug!(
                field = "history_search",
                key = %key_canonical,
                ctrl,
                shift = ks.modifiers.shift,
                alt = ks.modifiers.alt,
                has_key_char = ks.key_char.is_some(),
                ?outcome,
                "Text input key down"
            );
            match outcome {
                TextInputKeyOutcome::Escaped => {
                    if self.internal_pages.history_search.input.is_empty() {
                        self.internal_pages.history_search.blur();
                    } else {
                        self.internal_pages.history_search.input.set_text("");
                        self.select_state.dismiss();
                        self.internal_pages.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                        self.reset_history_scroll();
                    }
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::TextChanged => {
                    self.select_state.dismiss();
                    self.internal_pages.history_visible_limit = HISTORY_PAGE_INITIAL_LIMIT;
                    self.reset_history_scroll();
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::Handled => {
                    cx.notify();
                    return true;
                }
                TextInputKeyOutcome::Submitted | TextInputKeyOutcome::Ignored => {}
            }
        }
        false
    }

    fn try_dismiss_settings_popups(&mut self, cx: &mut Context<Self>) -> bool {
        let mut dismissed = self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut()
            && st.link_click_edit != LinkClickEditState::Idle
        {
            st.link_click_edit = LinkClickEditState::Idle;
            dismissed = true;
        }
        if dismissed {
            cx.notify();
        }
        dismissed
    }

    fn try_exit_content_fullscreen_on_escape(
        &mut self,
        is_held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(active_web) = self.active_web_tab_id() else {
            return false;
        };
        if !self
            .fullscreen_ui
            .state
            .is_tab_content_fullscreen(Some(active_web))
        {
            return false;
        }
        if !is_held {
            let (exit_tab, will_resize) = self.fullscreen_ui.state.request_exit_content_fullscreen(
                active_web,
                Some(active_web),
                Instant::now(),
            );
            let _ = self.engine.exit_fullscreen(exit_tab, will_resize);
            self.sync_window_fullscreen(window, cx);
            cx.notify();
        }
        true
    }

    fn try_handle_internal_page_keyboard_scroll(
        &mut self,
        key_canonical: &str,
        shift: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.select_state.has_open() {
            return false;
        }
        let Some(internal_page) = self
            .state
            .active_tab()
            .and_then(vetra_core::Tab::internal_page)
        else {
            return false;
        };
        let Some((scroll_handle, smooth_scroll)) = (match internal_page {
            InternalPage::NewTab => None,
            InternalPage::Bookmarks(_) => Some((
                &self.internal_pages.bookmarks.content_scroll,
                &self.internal_pages.bookmarks.content_smooth_scroll,
            )),
            InternalPage::History => Some((
                &self.internal_pages.history_scroll,
                &self.internal_pages.history_smooth_scroll,
            )),
            InternalPage::Downloads => Some((
                &self.internal_pages.downloads_scroll,
                &self.internal_pages.downloads_smooth_scroll,
            )),
            InternalPage::Extensions => Some((
                &self.internal_pages.extensions_scroll,
                &self.internal_pages.extensions_smooth_scroll,
            )),
            InternalPage::Settings(_) => self
                .active_settings_state()
                .map(|st| (&st.settings_scroll, &st.settings_smooth_scroll)),
            InternalPage::About => Some((
                &self.internal_pages.about_scroll,
                &self.internal_pages.about_smooth_scroll,
            )),
            InternalPage::Credits => Some((
                &self.internal_pages.credits_scroll,
                &self.internal_pages.credits_smooth_scroll,
            )),
        }) else {
            return false;
        };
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
        let chrome_bottom = (*self.chrome_metrics.expanded_chrome_bottom_y.borrow()).max(0.0);
        let page_viewport_h = (f32::from(window.viewport_size().height) - chrome_bottom).max(120.0);
        if let Some(next_target) = keyboard_scroll_target_top(
            key_canonical,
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
            return true;
        }
        false
    }

    pub(super) fn is_any_text_input_dragging(&self) -> bool {
        self.address.is_dragging()
            || self.active_settings_state().is_some_and(|st| {
                st.settings_search.is_dragging()
                    || st.search_engine_editor.is_dragging()
                    || st.sites_settings_ui.add_site_input.is_dragging()
            })
            || self.internal_pages.history_search.is_dragging()
            || self.internal_pages.downloads_search.is_dragging()
            || self.internal_pages.extensions_search.is_dragging()
            || self.internal_pages.bookmarks.any_text_dragging()
    }

    pub(super) fn stop_all_text_input_drags(&mut self) -> bool {
        let mut changed = self.address.stop_dragging();
        if let Some(st) = self.active_settings_state_mut() {
            st.settings_search.stop_dragging();
            st.search_engine_editor.stop_dragging();
            st.sites_settings_ui.add_site_input.stop_dragging();
        }
        changed |= self.internal_pages.history_search.stop_dragging();
        changed |= self.internal_pages.downloads_search.stop_dragging();
        changed |= self.internal_pages.extensions_search.stop_dragging();
        changed |= self.internal_pages.bookmarks.stop_text_drags();
        changed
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
            || self
                .internal_pages
                .history_search
                .handle_drag_move(drag_x, drag_now)
            || self
                .internal_pages
                .downloads_search
                .handle_drag_move(drag_x, drag_now)
            || self
                .internal_pages
                .extensions_search
                .handle_drag_move(drag_x, drag_now)
            || self
                .internal_pages
                .bookmarks
                .handle_text_drag_move(drag_x, drag_now)
    }

    fn try_handle_active_drag_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.toolbar.drag.is_some() {
            if let Some((sx, sy)) = capture_cursor_screen_pos() {
                self.update_toolbar_drag_at_screen_pos(sx, sy, cx);
            }
            return true;
        }
        let ex = f32::from(event.position.x);
        let ey = f32::from(event.position.y);
        let is_real_release = ex != crate::widgets::OFF_WINDOW_CURSOR_COORD
            || ey != crate::widgets::OFF_WINDOW_CURSOR_COORD;
        if self.bookmarks_bar.drag.is_some() {
            if event.pressed_button == Some(gpui::MouseButton::Left) {
                self.update_bookmarks_bar_drag_at_local(event.position, cx);
            } else if is_real_release {
                self.finish_bookmarks_bar_drag(cx);
            }
            return true;
        }
        if self.internal_pages.bookmarks.drag.is_some() {
            if event.pressed_button == Some(gpui::MouseButton::Left) {
                self.update_bookmark_drag_move(event.position, cx);
            } else if is_real_release {
                self.finish_bookmark_drag(cx);
            }
            return true;
        }
        false
    }

    pub(super) fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.try_handle_active_drag_mouse_move(event, cx) {
            return;
        }

        if cx.has_active_drag() {
            self.sync_external_file_drag_hover_raise(cx);
            cx.notify();
        } else {
            let drag_x = f32::from(event.position.x);
            let drag_now = Instant::now();
            if event.pressed_button == Some(gpui::MouseButton::Left) {
                if self.update_text_input_drag(drag_x, drag_now) {
                    cx.notify();
                }
            } else if self.is_any_text_input_dragging() {
                let drag_y = f32::from(event.position.y);
                if (drag_x != crate::widgets::OFF_WINDOW_CURSOR_COORD
                    || drag_y != crate::widgets::OFF_WINDOW_CURSOR_COORD)
                    && self.stop_all_text_input_drags()
                {
                    cx.notify();
                }
            }

            if let Some(mut press) = self.nav_history.press_state
                && !press.menu_opened
                && should_trigger_nav_drag_menu(
                    f32::from(press.start_pos.y),
                    f32::from(event.position.y),
                )
            {
                press.menu_opened = true;
                self.nav_history.press_state = Some(press);
                *self.nav_history.hold_task.borrow_mut() = None;
                self.open_nav_history_menu(press.direction, None, window, cx);
                return;
            }
        }

        if self.is_fullscreen() {
            return;
        }

        let vp_size = window.viewport_size();
        let px_x = f32::from(event.position.x);
        let py = f32::from(event.position.y);
        let vp_w = f32::from(vp_size.width);
        let vp_h = f32::from(vp_size.height);
        let menu_open = self.is_any_popup_menu_open(cx);
        let near_top = next_top_edge_state(
            self.chrome_metrics.pointer_near_top,
            TopEdgePointerSample::WindowMove {
                x: px_x,
                y: py,
                client_width: vp_w,
            },
            *self.chrome_metrics.expanded_chrome_bottom_y.borrow(),
            menu_open,
        );
        let next_edges = compute_side_and_bottom_edge_hover(
            EdgeHoverState {
                near_left: self.chrome_metrics.pointer_near_left,
                near_right: self.chrome_metrics.pointer_near_right,
                near_bottom: self.chrome_metrics.pointer_near_bottom,
            },
            Some((px_x, py)),
            self.build_side_and_bottom_edge_geometry(vp_w, vp_h),
            menu_open,
        );
        let bottom_changed = self.chrome_metrics.pointer_near_bottom != next_edges.near_bottom;
        self.chrome_metrics.pointer_near_bottom = next_edges.near_bottom;
        let left_changed = self.chrome_metrics.pointer_near_left != next_edges.near_left;
        self.chrome_metrics.pointer_near_left = next_edges.near_left;
        let right_changed = self.chrome_metrics.pointer_near_right != next_edges.near_right;
        self.chrome_metrics.pointer_near_right = next_edges.near_right;

        if self.update_pointer_near_top(near_top) || bottom_changed || left_changed || right_changed
        {
            cx.notify();
        }
    }
}

pub(in crate::window) fn apply_side_panels_auto_hide_toggle(
    settings: &mut AppSettings,
    state: &mut BrowserState,
    edge_filter: Option<PanelEdge>,
) -> Option<bool> {
    let matching_indices: Vec<usize> = settings
        .panels
        .iter()
        .enumerate()
        .filter_map(|(idx, p)| {
            let matches_edge = match edge_filter {
                Some(edge) => p.edge == edge,
                None => p.edge.is_vertical(),
            };
            matches_edge.then_some(idx)
        })
        .collect();
    if matching_indices.is_empty() {
        return None;
    }
    let target_auto_hide = matching_indices
        .iter()
        .any(|&idx| !settings.panels[idx].auto_hide);
    for idx in matching_indices {
        settings.panels[idx].auto_hide = target_auto_hide;
        let panel_id = settings.panels[idx].id.clone();
        state.set_panel_visible(&panel_id, !target_auto_hide);
    }
    Some(target_auto_hide)
}
