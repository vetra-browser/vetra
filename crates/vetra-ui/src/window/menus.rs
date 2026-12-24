use super::*;

impl VetraWindow {
    pub(super) fn is_popup_window_open<V: 'static>(
        opening: bool,
        handle: Option<WindowHandle<V>>,
        cx: &App,
    ) -> bool {
        opening
            || handle.is_some_and(|h| {
                cx.windows()
                    .iter()
                    .any(|win| win.window_id() == h.window_id())
            })
    }

    pub(super) fn close_popup_window<V: 'static>(
        opening: &mut bool,
        handle: &mut Option<WindowHandle<V>>,
        cx: &mut Context<Self>,
    ) {
        *opening = false;
        if let Some(existing) = handle.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
    }

    pub(super) fn is_menu_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.menu_popup_opening, self.menu_window, cx)
    }

    pub(super) fn is_tab_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.tab_context_menu_opening,
            self.tab_context_menu_window,
            cx,
        )
    }

    pub(super) fn is_nav_history_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.nav_history_menu_opening,
            self.nav_history_menu_window,
            cx,
        )
    }

    pub(super) fn is_toolbar_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.toolbar_context_menu_opening,
            self.toolbar_context_menu_window,
            cx,
        )
    }

    pub(super) fn is_any_popup_menu_open(&self, cx: &App) -> bool {
        self.is_menu_popup_open(cx)
            || self.is_tab_context_menu_open(cx)
            || self.is_nav_history_menu_open(cx)
            || self.is_toolbar_context_menu_open(cx)
    }

    pub(super) fn close_menu_popup(&mut self, cx: &mut Context<Self>) {
        Self::close_popup_window(&mut self.menu_popup_opening, &mut self.menu_window, cx);
    }

    pub(super) fn close_tab_context_menu(&mut self, cx: &mut Context<Self>) {
        Self::close_popup_window(
            &mut self.tab_context_menu_opening,
            &mut self.tab_context_menu_window,
            cx,
        );
    }

    pub(super) fn close_nav_history_menu(&mut self, cx: &mut Context<Self>) {
        self.nav_history_menu_context = None;
        Self::close_popup_window(
            &mut self.nav_history_menu_opening,
            &mut self.nav_history_menu_window,
            cx,
        );
    }

    pub(super) fn close_toolbar_context_menu(&mut self, cx: &mut Context<Self>) {
        Self::close_popup_window(
            &mut self.toolbar_context_menu_opening,
            &mut self.toolbar_context_menu_window,
            cx,
        );
    }

    pub(super) fn close_all_popup_menus(&mut self, cx: &mut Context<Self>) {
        self.popup_dismiss_watcher_gen = self.popup_dismiss_watcher_gen.wrapping_add(1);
        self.close_menu_popup(cx);
        self.close_tab_context_menu(cx);
        self.close_nav_history_menu(cx);
        self.close_toolbar_context_menu(cx);
    }

    pub(super) fn dismiss_all_popup_menus_from_outside_click(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.is_menu_popup_open(cx) {
            self.menu_popup_closed_at = Some(now);
        }
        if let Some((_, dir)) = self.nav_history_menu_context
            && self.is_nav_history_menu_open(cx)
        {
            self.nav_history_menu_closed_at = Some((dir, now));
        }
        self.close_all_popup_menus(cx);
        cx.notify();
    }

    pub(super) fn spawn_popup_dismiss_watcher(
        &mut self,
        popup_hwnd: usize,
        cx: &mut Context<Self>,
    ) {
        if popup_hwnd == 0 || !cfg!(target_os = "windows") {
            return;
        }
        self.popup_dismiss_watcher_gen = self.popup_dismiss_watcher_gen.wrapping_add(1);
        let watcher_gen = self.popup_dismiss_watcher_gen;
        let initial_pressed = any_mouse_button_down();
        cx.spawn(async move |this, cx| {
            let mut prev_pressed = initial_pressed;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let pressed = any_mouse_button_down();
                let rising_edge = pressed && !prev_pressed;
                prev_pressed = pressed;
                let cursor = if rising_edge {
                    capture_cursor_screen_pos()
                } else {
                    None
                };
                let keep_going = this
                    .update(cx, |view, cx| {
                        if view.popup_dismiss_watcher_gen != watcher_gen
                            || !view.is_any_popup_menu_open(cx)
                        {
                            return false;
                        }
                        if let Some((cx_px, cy_px)) = cursor
                            && !is_point_inside_hwnd_rect(popup_hwnd, cx_px, cy_px)
                        {
                            view.dismiss_all_popup_menus_from_outside_click(cx);
                            return false;
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn dismiss_open_nav_history_menu(
        &mut self,
        direction: NavHistoryDirection,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_open_for_dir = self
            .nav_history_menu_context
            .is_some_and(|(_, d)| d == direction)
            && self.is_nav_history_menu_open(cx);
        if is_open_for_dir {
            self.close_nav_history_menu(cx);
            self.nav_history_menu_closed_at = Some((direction, Instant::now()));
            cx.notify();
            return true;
        }
        if was_nav_menu_recently_closed(self.nav_history_menu_closed_at, direction, Instant::now())
        {
            self.nav_history_menu_closed_at = None;
            return true;
        }
        false
    }

    pub(super) fn build_nav_history_menu_entries(
        &self,
        tab_id: TabId,
        direction: NavHistoryDirection,
        cx: &App,
    ) -> Vec<NavHistoryMenuEntry> {
        let Some(tab) = self.state.tabs.iter().find(|t| t.id == tab_id) else {
            return Vec::new();
        };
        let source = match direction {
            NavHistoryDirection::Back => tab.back_nav_entries(),
            NavHistoryDirection::Forward => tab.forward_nav_entries(),
        };
        let language = self.settings.language;
        source
            .into_iter()
            .map(|(delta, entry)| {
                if let Some(page) = InternalPage::parse(&entry.url) {
                    NavHistoryMenuEntry {
                        delta,
                        title: SharedString::from(page.title_in(language)),
                        favicon: None,
                        icon: Some(internal_page_icon(page)),
                    }
                } else {
                    let favicon = self
                        .favicon_cache
                        .get(&entry.url)
                        .and_then(|bytes| decode_favicon_render_image(&bytes, cx));
                    NavHistoryMenuEntry {
                        delta,
                        title: SharedString::from(entry.title.clone()),
                        favicon,
                        icon: None,
                    }
                }
            })
            .collect()
    }

    pub(super) fn execute_nav_history_action(
        &mut self,
        tab_id: Option<TabId>,
        action: NavHistoryMenuAction,
        cx: &mut Context<Self>,
    ) {
        match action {
            NavHistoryMenuAction::GoToDelta(delta) => {
                if let Some(id) = tab_id {
                    self.step_tab_history(id, delta, cx);
                }
            }
            NavHistoryMenuAction::CustomizeToolbar => {
                self.set_customize_toolbar_active(!self.customize_toolbar_active, cx);
            }
        }
    }

    pub(super) fn toggle_hide_nav_when_empty(
        &mut self,
        direction: NavHistoryDirection,
        cx: &mut Context<Self>,
    ) {
        match direction {
            NavHistoryDirection::Back => {
                self.settings.hide_back_when_empty = !self.settings.hide_back_when_empty;
            }
            NavHistoryDirection::Forward => {
                self.settings.hide_forward_when_empty = !self.settings.hide_forward_when_empty;
            }
        }
        if let Err(err) = self.settings.save_to_file(&self.config.settings_path) {
            warn!(%err, path = %self.config.settings_path.display(), "Failed to save settings");
        }
        cx.notify();
    }

    pub(super) fn open_nav_history_menu(
        &mut self,
        direction: NavHistoryDirection,
        cursor_pos: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        self.select_state.dismiss();
        self.menu_popup_opening = false;
        if let Some(existing) = self.menu_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
        self.close_tab_context_menu(cx);
        self.close_nav_history_menu(cx);

        let active_tab = self.state.active_tab();
        let target_tab_id = active_tab.map(|t| t.id);
        let live_web_id = active_tab
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .map(|t| t.id);
        let can_nav = active_tab.is_some_and(|t| match direction {
            NavHistoryDirection::Back => t.can_go_back,
            NavHistoryDirection::Forward => t.can_go_forward,
        });
        let entries = if can_nav && let Some(tid) = target_tab_id {
            if let Some(live_id) = live_web_id {
                let _ = self.engine.request_history(live_id);
            }
            self.build_nav_history_menu_entries(tid, direction, cx)
        } else {
            Vec::new()
        };
        let popup_h = compute_nav_history_menu_height(entries.len());

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let (raw_x, raw_y) = if let Some(pos) = cursor_pos {
            (
                f32::from(parent_bounds.origin.x + pos.x) + NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX,
                f32::from(parent_bounds.origin.y + pos.y) + NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX,
            )
        } else {
            let bounds_opt = match direction {
                NavHistoryDirection::Back => *self.nav_back_btn_bounds.borrow(),
                NavHistoryDirection::Forward => *self.nav_fwd_btn_bounds.borrow(),
            };
            if let Some(b) = bounds_opt {
                (
                    f32::from(parent_bounds.origin.x + b.origin.x),
                    f32::from(parent_bounds.origin.y + b.origin.y + b.size.height) + 4.0,
                )
            } else {
                (
                    f32::from(parent_bounds.origin.x) + 8.0,
                    f32::from(parent_bounds.origin.y) + DEFAULT_EXPANDED_CHROME_BOTTOM_Y,
                )
            }
        };
        let language = self.settings.language;
        let popup_w = measure_nav_history_menu_width(language, &entries, window);
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
            popup_w,
            popup_h,
            f32::from(area_bounds.origin.x),
            f32::from(area_bounds.origin.y),
            f32::from(area_bounds.size.width),
            f32::from(area_bounds.size.height),
        );
        let popup_bounds = bounds(
            point(px(clamped_x), px(clamped_y)),
            size(px(popup_w), px(popup_h)),
        );

        let weak_self = cx.entity().downgrade();
        let on_action = Rc::new(move |action: NavHistoryMenuAction, app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.nav_history_menu_window = None;
                    this.nav_history_menu_context = None;
                    this.nav_history_menu_closed_at = None;
                    this.execute_nav_history_action(target_tab_id, action, cx);
                });
            })
            .detach();
        });

        self.nav_history_menu_opening = true;
        self.nav_history_menu_closed_at = None;
        self.nav_history_menu_context = Some((target_tab_id, direction));
        cx.notify();
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-nav-history-menu".to_string()),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    NavHistoryMenuView::new(
                        palette, language, direction, entries, on_action, win, cx,
                    )
                })
            },
        );

        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let cursor_screen_px = if cursor_pos.is_some() {
            capture_cursor_screen_pos()
        } else {
            None
        };
        let btn_anchor_screen_px = if cursor_pos.is_none() {
            let bounds_opt = match direction {
                NavHistoryDirection::Back => *self.nav_back_btn_bounds.borrow(),
                NavHistoryDirection::Forward => *self.nav_fwd_btn_bounds.borrow(),
            };
            bounds_opt.and_then(|b| {
                client_point_to_screen_px(
                    parent_hwnd_raw,
                    f32::from(b.origin.x),
                    f32::from(b.origin.y + b.size.height) + 4.0,
                    parent_scale,
                )
            })
        } else {
            None
        };
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut synced_entries: Option<Vec<NavHistoryMenuEntry>> = None;
                let _ = this.update(cx, |view, cx| {
                    view.nav_history_menu_opening = false;
                    view.nav_history_menu_window = Some(handle);
                    if let Some((Some(menu_tid), menu_dir)) = view.nav_history_menu_context {
                        synced_entries =
                            Some(view.build_nav_history_menu_entries(menu_tid, menu_dir, cx));
                    }
                    if !bg_test {
                        view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    }
                });
                let (final_w, final_h) = if let Some(latest_entries) = synced_entries {
                    let h = compute_nav_history_menu_height(latest_entries.len());
                    let mut w = popup_w;
                    let _ = handle.update(cx, |menu_view, win, cx| {
                        w = measure_nav_history_menu_width(language, &latest_entries, win);
                        menu_view.set_entries(latest_entries, cx);
                        win.refresh();
                        cx.notify();
                    });
                    (w, h)
                } else {
                    let _ = handle.update(cx, |_, win, cx| {
                        win.refresh();
                        cx.notify();
                    });
                    (popup_w, popup_h)
                };
                let w_px = (final_w * sf).round().max(1.0) as i32;
                let h_px = (final_h * sf).round().max(1.0) as i32;
                let (target_x_px, target_y_px) = if let Some((cx_px, cy_px)) = cursor_screen_px {
                    let offset_px =
                        (NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX * sf).round().max(1.0) as i32;
                    align_popup_hwnd_origin_for_cursor(
                        cx_px,
                        cy_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                        offset_px,
                    )
                } else if let Some((ax_px, ay_px)) = btn_anchor_screen_px {
                    align_popup_hwnd_origin_for_anchor(
                        ax_px,
                        ay_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    )
                } else {
                    (
                        (clamped_x * sf).round() as i32,
                        (clamped_y * sf).round() as i32,
                    )
                };
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    final_w,
                    final_h,
                    sf,
                    bg_test,
                );
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.nav_history_menu_opening = false;
                    view.nav_history_menu_context = None;
                    cx.notify();
                });
                warn!(%err, "Failed to open navigation history menu popup");
            }
        })
        .detach();
    }

    pub(super) fn open_tab_context_menu(
        &mut self,
        tab_id: TabId,
        cursor_pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut flags) = resolve_tab_context_menu_flags(&self.state, tab_id) else {
            return;
        };
        flags.can_reopen_closed = !self.window_hub.borrow().recently_closed.is_empty();
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        self.select_state.dismiss();
        self.menu_popup_opening = false;
        if let Some(existing) = self.menu_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                win.remove_window();
            });
        }
        self.close_tab_context_menu(cx);

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let raw_x = f32::from(parent_bounds.origin.x + cursor_pos.x);
        let raw_y = f32::from(parent_bounds.origin.y + cursor_pos.y);
        let language = self.settings.language;
        let hints = resolve_tab_context_menu_hints(&self.settings.shortcuts);
        let customizing_toolbar = self.customize_toolbar_active;
        let popup_w =
            measure_tab_context_menu_width(language, flags, &hints, customizing_toolbar, window);
        let popup_h = tab_context_menu_height(flags.show_mute_tab);
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
            popup_w,
            popup_h,
            f32::from(area_bounds.origin.x),
            f32::from(area_bounds.origin.y),
            f32::from(area_bounds.size.width),
            f32::from(area_bounds.size.height),
        );
        let popup_bounds = bounds(
            point(px(clamped_x), px(clamped_y)),
            size(px(popup_w), px(popup_h)),
        );

        let main_window_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let weak_self = cx.entity().downgrade();
        let on_action = Rc::new(move |action: TabContextAction, app: &mut App| {
            if let Some(main_handle) = main_window_handle {
                app.spawn(async move |cx| {
                    let _ = main_handle.update(cx, |this, main_win, cx| {
                        this.popup_dismiss_watcher_gen =
                            this.popup_dismiss_watcher_gen.wrapping_add(1);
                        this.tab_context_menu_window = None;
                        this.execute_tab_context_action(tab_id, action, Some(main_win), cx);
                    });
                })
                .detach();
            } else {
                let weak = weak_self.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.popup_dismiss_watcher_gen =
                            this.popup_dismiss_watcher_gen.wrapping_add(1);
                        this.tab_context_menu_window = None;
                        this.execute_tab_context_action(tab_id, action, None, cx);
                    });
                })
                .detach();
            }
        });

        self.tab_context_menu_opening = true;
        cx.notify();
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let bg_test = is_background_test_mode();
        let cursor_screen_px = capture_cursor_screen_pos();
        let parent_scale = window.scale_factor();
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-tab-menu".to_string()),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    TabContextMenuView::new(
                        palette,
                        language,
                        flags,
                        hints,
                        customizing_toolbar,
                        on_action,
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let w_px = (popup_w * sf).round().max(1.0) as i32;
                let h_px = (popup_h * sf).round().max(1.0) as i32;
                let (target_x_px, target_y_px) = if let Some((cx_px, cy_px)) = cursor_screen_px {
                    let offset_px =
                        (NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX * sf).round().max(1.0) as i32;
                    align_popup_hwnd_origin_for_cursor(
                        cx_px,
                        cy_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                        offset_px,
                    )
                } else {
                    (
                        (clamped_x * sf).round() as i32,
                        (clamped_y * sf).round() as i32,
                    )
                };
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                let _ = this.update(cx, |view, cx| {
                    view.tab_context_menu_opening = false;
                    view.tab_context_menu_window = Some(handle);
                    if !bg_test {
                        view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    }
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.tab_context_menu_opening = false;
                    cx.notify();
                });
                warn!(%err, "Failed to open tab context menu popup");
            }
        })
        .detach();
    }

    pub(super) fn update_pointer_near_top(&mut self, near_top: bool) -> bool {
        if near_top == self.pointer_near_top {
            return false;
        }
        self.pointer_near_top = near_top;
        let mut changed = false;
        if self.settings.auto_hide_tabs {
            self.state.set_panel_visible("tab-bar", near_top);
            changed = true;
        }
        if let Some(ref mut se) = self.script_engine
            && let Ok(cmds) = se.emit_event(BrowserEvent::PointerTopEdge(near_top))
        {
            self.apply_script_commands(cmds);
            changed = true;
        }
        changed
    }

    pub(super) fn toggle_menu_popup(
        &mut self,
        fallback_y: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        self.select_state.dismiss();
        let was_open = self.is_menu_popup_open(cx);
        let recently_closed = was_menu_recently_closed(self.menu_popup_closed_at, Instant::now());
        self.menu_popup_closed_at = None;
        self.close_all_popup_menus(cx);
        if was_open || recently_closed {
            cx.notify();
            return;
        }

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let language = self.settings.language;
        let customizing_toolbar = self.customize_toolbar_active;
        let new_window_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::NewWindow)
            .map(SharedString::from);
        let close_window_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::CloseWindow)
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

        let popup_w = measure_main_menu_width(
            language,
            customizing_toolbar,
            new_window_hint.as_deref(),
            close_window_hint.as_deref(),
            history_hint.as_deref(),
            settings_hint.as_deref(),
            restart_hint.as_deref(),
            exit_hint.as_deref(),
            window,
        );
        let popup_h = MENU_POPUP_HEIGHT;
        let (local_x, local_y) = if let Some(btn_bounds) = *self.menu_btn_bounds.borrow() {
            let right_edge = btn_bounds.origin.x + btn_bounds.size.width;
            let x = (right_edge - px(popup_w)).max(px(4.0));
            let y = btn_bounds.origin.y + btn_bounds.size.height + px(4.0);
            (x, y)
        } else {
            (
                parent_bounds.size.width - px(popup_w + 8.0),
                fallback_y + px(20.0),
            )
        };
        let popup_x = f32::from(parent_bounds.origin.x + local_x);
        let popup_y = f32::from(parent_bounds.origin.y + local_y);
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            popup_x,
            popup_y,
            popup_w,
            popup_h,
            f32::from(area_bounds.origin.x),
            f32::from(area_bounds.origin.y),
            f32::from(area_bounds.size.width),
            f32::from(area_bounds.size.height),
        );
        let popup_bounds = bounds(
            point(px(clamped_x), px(clamped_y)),
            size(px(popup_w), px(popup_h)),
        );
        let anchor_screen_px = client_point_to_screen_px(
            parent_hwnd_raw,
            f32::from(local_x),
            f32::from(local_y),
            parent_scale,
        );
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        let weak_for_customize = cx.entity().downgrade();
        let on_toggle_customize = Rc::new(move |app: &mut App| {
            let weak = weak_for_customize.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.set_customize_toolbar_active(!this.customize_toolbar_active, cx);
                });
            })
            .detach();
        });

        let weak_for_history = cx.entity().downgrade();
        let on_open_history = Rc::new(move |app: &mut App| {
            let weak = weak_for_history.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.open_internal_tab(InternalPage::History, cx);
                });
            })
            .detach();
        });

        let weak_for_settings = cx.entity().downgrade();
        let on_open_settings = Rc::new(move |app: &mut App| {
            let weak = weak_for_settings.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.open_internal_tab(InternalPage::Settings, cx);
                });
            })
            .detach();
        });

        let weak_for_about = cx.entity().downgrade();
        let on_open_about = Rc::new(move |app: &mut App| {
            let weak = weak_for_about.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.open_internal_tab(InternalPage::About, cx);
                });
            })
            .detach();
        });

        let main_window_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let main_handle_for_new_win = main_window_handle;
        let on_new_window = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_handle_for_new_win else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, main_win, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.open_new_window(main_win, cx);
                });
            })
            .detach();
        });
        let main_handle_for_close_window = main_window_handle;
        let on_close_window = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_handle_for_close_window else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, _main_win, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.request_close_window(cx);
                });
            })
            .detach();
        });
        let main_handle_for_restart = main_window_handle;
        let on_restart = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_handle_for_restart else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, main_win, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.restart_app(main_win, cx);
                });
            })
            .detach();
        });
        let on_exit = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_window_handle else {
                app.quit();
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, main_win, cx| {
                    this.popup_dismiss_watcher_gen = this.popup_dismiss_watcher_gen.wrapping_add(1);
                    this.menu_window = None;
                    this.exit_app(main_win, cx);
                });
            })
            .detach();
        });

        self.menu_popup_opening = true;
        cx.notify();
        let palette = UiPalette::from_stylesheet(&self.stylesheet);
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
                titlebar: None,
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("vetra-menu".to_string()),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    MenuPopupView::new(
                        palette,
                        language,
                        new_window_hint,
                        close_window_hint,
                        history_hint,
                        settings_hint,
                        restart_hint,
                        exit_hint,
                        customizing_toolbar,
                        on_new_window,
                        on_close_window,
                        on_toggle_customize,
                        on_open_history,
                        on_open_settings,
                        on_open_about,
                        on_restart,
                        on_exit,
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let w_px = (popup_w * sf).round().max(1.0) as i32;
                let h_px = (popup_h * sf).round().max(1.0) as i32;
                let (target_x_px, target_y_px) = if let Some((ax_px, ay_px)) = anchor_screen_px {
                    align_popup_hwnd_origin_for_anchor(
                        ax_px,
                        ay_px,
                        w_px,
                        h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    )
                } else {
                    ((popup_x * sf).round() as i32, (popup_y * sf).round() as i32)
                };
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                let _ = this.update(cx, |view, cx| {
                    view.menu_popup_opening = false;
                    view.menu_window = Some(handle);
                    if !bg_test {
                        view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    }
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.menu_popup_opening = false;
                    cx.notify();
                });
                warn!(%err, "Failed to open menu popup");
            }
        })
        .detach();
    }
}
