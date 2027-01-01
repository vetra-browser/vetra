use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PopupCloseDisposition<W> {
    NothingToAnimate {
        flushed_closing: Option<W>,
    },
    CloseImmediate {
        active: W,
        flushed_closing: Option<W>,
    },
    AnimateExit {
        closing: W,
        replaced_closing: Option<W>,
    },
}

pub(super) fn advance_popup_close_slots<W: Copy>(
    active_window: &mut Option<W>,
    active_hwnd: &mut usize,
    closing_window: &mut Option<W>,
    closing_hwnd: &mut usize,
    active_popup_hwnds: &mut Vec<usize>,
    immediate: bool,
    animations_enabled: bool,
) -> PopupCloseDisposition<W> {
    let old_hwnd = *active_hwnd;
    *active_hwnd = 0;
    if old_hwnd != 0 {
        active_popup_hwnds.retain(|&h| h != old_hwnd);
    }

    let take_closing = |closing_window: &mut Option<W>,
                        closing_hwnd: &mut usize,
                        active_popup_hwnds: &mut Vec<usize>|
     -> Option<W> {
        let prev = closing_window.take();
        if prev.is_some() {
            let prev_hwnd = *closing_hwnd;
            *closing_hwnd = 0;
            if prev_hwnd != 0 {
                active_popup_hwnds.retain(|&h| h != prev_hwnd);
            }
        }
        prev
    };

    let Some(active) = active_window.take() else {
        let flushed_closing = if immediate || !animations_enabled {
            take_closing(closing_window, closing_hwnd, active_popup_hwnds)
        } else {
            None
        };
        return PopupCloseDisposition::NothingToAnimate { flushed_closing };
    };

    let prev_closing = take_closing(closing_window, closing_hwnd, active_popup_hwnds);
    if immediate || !animations_enabled {
        return PopupCloseDisposition::CloseImmediate {
            active,
            flushed_closing: prev_closing,
        };
    }

    *closing_window = Some(active);
    *closing_hwnd = old_hwnd;
    PopupCloseDisposition::AnimateExit {
        closing: active,
        replaced_closing: prev_closing,
    }
}

impl VetraWindow {
    /// Resolves the `WindowHandle<VetraWindow>` for this browser window even when an event or
    /// popup trigger originates from an auxiliary `SidePanelOverlayView` window whose own
    /// `WindowHandle` does not downcast to `VetraWindow`.
    pub(super) fn resolve_main_window_handle(&self, window: &Window) -> Option<WindowHandle<Self>> {
        Window::window_handle(window)
            .downcast::<Self>()
            .or_else(|| {
                self.window_hub.try_borrow().ok().and_then(|hub| {
                    hub.windows
                        .iter()
                        .find(|entry| entry.host_id == self.host_id)
                        .map(|entry| entry.handle)
                })
            })
    }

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
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn is_menu_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.main_menu.opening, self.main_menu.window, cx)
    }

    pub(super) fn is_tab_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.tab_context_menu.opening,
            self.tab_context_menu.window,
            cx,
        )
    }

    pub(super) fn is_nav_history_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.nav_history.opening, self.nav_history.window, cx)
    }

    pub(super) fn is_toolbar_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.toolbar.context_menu_opening,
            self.toolbar.context_menu_window,
            cx,
        )
    }

    pub(super) fn is_widget_popover_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.widget_popover.opening, self.widget_popover.window, cx)
    }

    pub(super) fn is_tab_submenu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.tab_context_menu.submenu_opening,
            self.tab_context_menu.submenu_window,
            cx,
        )
    }

    pub(super) fn is_any_popup_menu_open(&self, cx: &App) -> bool {
        self.is_menu_popup_open(cx)
            || self.is_downloads_popup_open(cx)
            || self.is_tab_context_menu_open(cx)
            || self.is_tab_submenu_open(cx)
            || self.is_page_context_menu_open(cx)
            || self.is_page_submenu_open(cx)
            || self.is_nav_history_menu_open(cx)
            || self.is_toolbar_context_menu_open(cx)
            || self.is_widget_popover_open(cx)
            || self.is_address_suggestions_open(cx)
            || self.is_blocked_popups_open(cx)
            || self.is_page_zoom_popup_open(cx)
            || self.is_bookmark_popup_open(cx)
            || self.is_bookmarks_bar_menu_open(cx)
            || self.is_bookmarks_bar_context_menu_open(cx)
            || self.is_site_info_popup_open(cx)
    }

    pub(super) fn close_menu_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.main_menu.open_gen = self.main_menu.open_gen.wrapping_add(1);
        self.main_menu.opening = false;
        let disposition = advance_popup_close_slots(
            &mut self.main_menu.window,
            &mut self.main_menu.hwnd,
            &mut self.main_menu.closing_window,
            &mut self.main_menu.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        self.finish_popup_close_disposition(
            disposition,
            None,
            false,
            |view, closing| {
                if view.main_menu.closing_window == Some(closing) {
                    view.main_menu.closing_window = None;
                    let ch = view.main_menu.closing_hwnd;
                    view.main_menu.closing_hwnd = 0;
                    if ch != 0 {
                        view.close_confirm.active_popup_hwnds.retain(|&h| h != ch);
                    }
                }
            },
            |view, win, on_done, cx| {
                let started = view.begin_exit(on_done, cx);
                win.refresh();
                started
            },
            cx,
        );
    }

    pub(super) fn close_tab_submenu_immediate(&mut self, cx: &mut Context<Self>) {
        self.tab_context_menu.submenu_timer_gen =
            self.tab_context_menu.submenu_timer_gen.wrapping_add(1);
        let old_hwnd = self.tab_context_menu.submenu_hwnd;
        self.tab_context_menu.submenu_hwnd = 0;
        if old_hwnd != 0 {
            self.close_confirm
                .active_popup_hwnds
                .retain(|&h| h != old_hwnd);
        }
        if let Some(closing) = self.tab_context_menu.closing_submenu_window.take() {
            let _ = closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        Self::close_popup_window(
            &mut self.tab_context_menu.submenu_opening,
            &mut self.tab_context_menu.submenu_window,
            cx,
        );
        if let Some(parent) = self.tab_context_menu.window {
            let _ = parent.update(cx, |menu_view, _, cx| {
                menu_view.set_move_submenu_open(false, cx);
            });
        }
    }

    pub(super) fn close_tab_submenu(&mut self, cx: &mut Context<Self>) {
        self.tab_context_menu.submenu_timer_gen =
            self.tab_context_menu.submenu_timer_gen.wrapping_add(1);
        let old_hwnd = self.tab_context_menu.submenu_hwnd;
        self.tab_context_menu.submenu_hwnd = 0;
        if old_hwnd != 0 {
            self.close_confirm
                .active_popup_hwnds
                .retain(|&h| h != old_hwnd);
        }
        self.tab_context_menu.submenu_opening = false;
        if let Some(parent) = self.tab_context_menu.window {
            let _ = parent.update(cx, |menu_view, _, cx| {
                menu_view.set_move_submenu_open(false, cx);
            });
        }
        let Some(existing) = self.tab_context_menu.submenu_window.take() else {
            return;
        };
        if !self.settings.animations {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
            return;
        }
        make_popup_hwnd_clickthrough(old_hwnd);
        if let Some(prev_closing) = self
            .tab_context_menu
            .closing_submenu_window
            .replace(existing)
        {
            let _ = prev_closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        let _ = existing.update(cx, |view, win, cx| {
            view.begin_close(cx);
            win.refresh();
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::motion::POPUP_EXIT_DURATION)
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.tab_context_menu.closing_submenu_window == Some(existing) {
                    view.tab_context_menu.closing_submenu_window = None;
                }
                let _ = existing.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            });
        })
        .detach();
    }

    pub(super) fn close_tab_context_menu(&mut self, immediate: bool, cx: &mut Context<Self>) {
        if immediate {
            self.close_tab_submenu_immediate(cx);
        } else {
            self.close_tab_submenu(cx);
        }
        self.tab_context_menu.open_gen = self.tab_context_menu.open_gen.wrapping_add(1);
        self.tab_context_menu.opening = false;
        self.tab_context_menu.rect_px = None;
        self.tab_context_menu.area_px = None;
        self.tab_context_menu.target = None;
        let disposition = advance_popup_close_slots(
            &mut self.tab_context_menu.window,
            &mut self.tab_context_menu.hwnd,
            &mut self.tab_context_menu.closing_window,
            &mut self.tab_context_menu.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        self.finish_popup_close_disposition(
            disposition,
            None,
            false,
            |view, closing| {
                if view.tab_context_menu.closing_window == Some(closing) {
                    view.tab_context_menu.closing_window = None;
                    let ch = view.tab_context_menu.closing_hwnd;
                    view.tab_context_menu.closing_hwnd = 0;
                    if ch != 0 {
                        view.close_confirm.active_popup_hwnds.retain(|&h| h != ch);
                    }
                }
            },
            |view, win, on_done, cx| {
                let started = view.begin_exit(on_done, cx);
                win.refresh();
                started
            },
            cx,
        );
    }

    pub(super) fn close_nav_history_menu(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.nav_history.open_gen = self.nav_history.open_gen.wrapping_add(1);
        self.nav_history.opening = false;
        self.nav_history.context = None;
        let disposition = advance_popup_close_slots(
            &mut self.nav_history.window,
            &mut self.nav_history.hwnd,
            &mut self.nav_history.closing_window,
            &mut self.nav_history.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        self.finish_popup_close_disposition(
            disposition,
            None,
            false,
            |view, closing| {
                if view.nav_history.closing_window == Some(closing) {
                    view.nav_history.closing_window = None;
                    let ch = view.nav_history.closing_hwnd;
                    view.nav_history.closing_hwnd = 0;
                    if ch != 0 {
                        view.close_confirm.active_popup_hwnds.retain(|&h| h != ch);
                    }
                }
            },
            |view, win, on_done, cx| {
                let started = view.begin_exit(on_done, cx);
                win.refresh();
                started
            },
            cx,
        );
    }

    pub(super) fn close_toolbar_context_menu(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.toolbar.context_menu_open_gen = self.toolbar.context_menu_open_gen.wrapping_add(1);
        self.toolbar.context_menu_opening = false;
        let disposition = advance_popup_close_slots(
            &mut self.toolbar.context_menu_window,
            &mut self.toolbar.context_menu_hwnd,
            &mut self.toolbar.closing_context_menu_window,
            &mut self.toolbar.closing_context_menu_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        self.finish_popup_close_disposition(
            disposition,
            None,
            false,
            |view, closing| {
                if view.toolbar.closing_context_menu_window == Some(closing) {
                    view.toolbar.closing_context_menu_window = None;
                    let ch = view.toolbar.closing_context_menu_hwnd;
                    view.toolbar.closing_context_menu_hwnd = 0;
                    if ch != 0 {
                        view.close_confirm.active_popup_hwnds.retain(|&h| h != ch);
                    }
                }
            },
            |view, win, on_done, cx| {
                let started = view.begin_exit(on_done, cx);
                win.refresh();
                started
            },
            cx,
        );
    }

    pub(super) fn close_widget_popover(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.widget_popover.open_gen = self.widget_popover.open_gen.wrapping_add(1);
        self.widget_popover.opening = false;
        self.widget_popover.target = None;
        let disposition = advance_popup_close_slots(
            &mut self.widget_popover.window,
            &mut self.widget_popover.hwnd,
            &mut self.widget_popover.closing_window,
            &mut self.widget_popover.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        self.finish_popup_close_disposition(
            disposition,
            None,
            false,
            |view, closing| {
                if view.widget_popover.closing_window == Some(closing) {
                    view.widget_popover.closing_window = None;
                    let ch = view.widget_popover.closing_hwnd;
                    view.widget_popover.closing_hwnd = 0;
                    if ch != 0 {
                        view.close_confirm.active_popup_hwnds.retain(|&h| h != ch);
                    }
                }
            },
            |view, win, on_done, cx| {
                let started = view.begin_exit(on_done, cx);
                win.refresh();
                started
            },
            cx,
        );
    }

    pub(super) fn close_all_popup_menus(&mut self, cx: &mut Context<Self>) {
        self.close_all_popup_menus_inner(true, cx);
    }

    pub(super) fn dismiss_all_popup_menus(&mut self, cx: &mut Context<Self>) {
        self.close_all_popup_menus_inner(false, cx);
    }

    pub(super) fn dismiss_popup_menus_on_owner_deactivation(
        &mut self,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_bookmark_popup_holding_activation(cx) {
            return false;
        }
        if self.is_any_popup_menu_open(cx) {
            self.dismiss_all_popup_menus(cx);
            return true;
        }
        false
    }

    pub(super) fn close_all_popup_menus_inner(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.close_confirm.popup_dismiss_watcher_gen =
            self.close_confirm.popup_dismiss_watcher_gen.wrapping_add(1);
        self.close_confirm.active_popup_hwnds.clear();
        self.close_menu_popup(immediate, cx);
        self.close_downloads_popup(immediate, cx);
        self.close_tab_context_menu(immediate, cx);
        self.close_page_context_menu(!immediate, cx);
        self.close_nav_history_menu(immediate, cx);
        self.close_toolbar_context_menu(immediate, cx);
        self.close_widget_popover(immediate, cx);
        self.close_address_suggestions(immediate, cx);
        self.close_blocked_popups_popup(immediate, cx);
        self.close_page_zoom_popup(immediate, cx);
        self.close_bookmark_popup(immediate, false, cx);
        self.close_all_bookmarks_bar_menus(immediate, cx);
        self.close_bookmarks_bar_context_menu(immediate, cx);
        self.close_site_info_popup(immediate, cx);
        self.close_chrome_tooltip(immediate, cx);
    }

    pub(super) fn dismiss_all_popup_menus_from_outside_click(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.is_menu_popup_open(cx) {
            self.main_menu.closed_at = Some(now);
        }
        if self.is_downloads_popup_open(cx) {
            self.downloads_popup.closed_at = Some(now);
        }
        if let Some((_, dir)) = self.nav_history.context
            && self.is_nav_history_menu_open(cx)
        {
            self.nav_history.closed_at = Some((dir, now));
        }
        if self.is_blocked_popups_open(cx) {
            self.blocked_popups.closed_at = Some(now);
        }
        if self.is_page_zoom_popup_open(cx) {
            self.page_zoom.closed_at = Some(now);
        }
        if self.is_bookmark_popup_open(cx) {
            self.bookmark_popup.closed_at = Some(now);
        }
        if let Some(anchor) = self.bookmarks_bar.active_root_anchor
            && self.is_bookmarks_bar_menu_open(cx)
        {
            self.bookmarks_bar.root_menu_closed_at = Some((anchor, now));
        }
        if self.is_site_info_popup_open(cx) {
            self.site_info.closed_at = Some(now);
        }
        if let Some((panel, index, _)) = self.widget_popover.target
            && self.is_widget_popover_open(cx)
        {
            self.widget_popover.closed_at = Some((panel, index, now));
        }
        self.close_all_popup_menus_inner(false, cx);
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
        if !self.close_confirm.active_popup_hwnds.contains(&popup_hwnd) {
            self.close_confirm.active_popup_hwnds.push(popup_hwnd);
        }
        if is_background_test_mode() {
            return;
        }
        self.close_confirm.popup_dismiss_watcher_gen =
            self.close_confirm.popup_dismiss_watcher_gen.wrapping_add(1);
        let watcher_gen = self.close_confirm.popup_dismiss_watcher_gen;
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
                        if view.close_confirm.popup_dismiss_watcher_gen != watcher_gen
                            || !view.is_any_popup_menu_open(cx)
                        {
                            return false;
                        }
                        if let Some((cx_px, cy_px)) = cursor {
                            let inside_any = view
                                .close_confirm
                                .active_popup_hwnds
                                .iter()
                                .any(|&h| h != 0 && is_point_inside_hwnd_rect(h, cx_px, cy_px))
                                || (view.is_address_suggestions_open(cx)
                                    && view.is_screen_point_inside_address_bar(cx_px, cy_px));
                            if !inside_any {
                                view.dismiss_all_popup_menus_from_outside_click(cx);
                                return false;
                            }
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
            .nav_history
            .context
            .is_some_and(|(_, d)| d == direction)
            && self.is_nav_history_menu_open(cx);
        if is_open_for_dir {
            self.close_nav_history_menu(false, cx);
            self.nav_history.closed_at = Some((direction, Instant::now()));
            cx.notify();
            return true;
        }
        if was_nav_menu_recently_closed(self.nav_history.closed_at, direction, Instant::now()) {
            self.nav_history.closed_at = None;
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
                    let favicon = self.resolve_cached_favicon_image(&entry.url, cx);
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
        direction: NavHistoryDirection,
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
                let item = match direction {
                    NavHistoryDirection::Back => ToolbarItem::Back,
                    NavHistoryDirection::Forward => ToolbarItem::Forward,
                };
                self.enter_customize_toolbar_for_item(item, cx);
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
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn open_nav_history_menu(
        &mut self,
        direction: NavHistoryDirection,
        cursor_pos: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        self.dismiss_all_popup_menus(cx);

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
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let (raw_x, raw_y) =
            self.resolve_nav_history_menu_raw_origin(direction, cursor_pos, parent_bounds);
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

        let callbacks = Self::build_nav_history_menu_callbacks(target_tab_id, direction, cx);
        let animations_enabled = self.settings.animations;
        self.nav_history.open_gen = self.nav_history.open_gen.wrapping_add(1);
        let open_gen = self.nav_history.open_gen;
        self.nav_history.opening = true;
        self.nav_history.closed_at = None;
        self.nav_history.context = Some((target_tab_id, direction));
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-nav-history-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    NavHistoryMenuView::new(
                        &palette,
                        language,
                        direction,
                        entries,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        callbacks.on_action,
                        callbacks.on_dismiss,
                        win,
                        cx,
                    )
                })
            },
        );

        let parent_scale = window.scale_factor();
        let anchors = self.capture_nav_history_menu_screen_anchors(direction, cursor_pos, window);
        Self::attach_nav_history_menu_window(
            open_task,
            NavHistoryPopupAttach {
                open_gen,
                language,
                popup_w,
                popup_h,
                clamped_x,
                clamped_y,
                parent_scale,
                cursor_screen_px: anchors.cursor,
                btn_anchor_screen_px: anchors.button,
                area_px: ScreenAreaPx::from_bounds(area_bounds, parent_scale),
                animations_enabled,
                bg_test: is_background_test_mode(),
            },
            cx,
        );
    }

    fn resolve_nav_history_menu_raw_origin(
        &self,
        direction: NavHistoryDirection,
        cursor_pos: Option<Point<Pixels>>,
        parent_bounds: Bounds<Pixels>,
    ) -> (f32, f32) {
        if let Some(pos) = cursor_pos {
            return (
                f32::from(parent_bounds.origin.x + pos.x) + NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX,
                f32::from(parent_bounds.origin.y + pos.y) + NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX,
            );
        }
        let bounds_opt = match direction {
            NavHistoryDirection::Back => *self.nav_history.back_btn_bounds.borrow(),
            NavHistoryDirection::Forward => *self.nav_history.fwd_btn_bounds.borrow(),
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
    }

    fn build_nav_history_menu_callbacks(
        target_tab_id: Option<TabId>,
        direction: NavHistoryDirection,
        cx: &Context<Self>,
    ) -> NavHistoryMenuCallbacks {
        let weak_self = cx.entity().downgrade();
        let on_action = Rc::new(move |action: NavHistoryMenuAction, app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.nav_history.closed_at = None;
                    this.close_nav_history_menu(false, cx);
                    this.execute_nav_history_action(target_tab_id, direction, action, cx);
                });
            })
            .detach();
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_nav_history_menu(false, cx);
                });
            })
            .detach();
        });
        NavHistoryMenuCallbacks {
            on_action,
            on_dismiss,
        }
    }

    fn capture_nav_history_menu_screen_anchors(
        &self,
        direction: NavHistoryDirection,
        cursor_pos: Option<Point<Pixels>>,
        window: &Window,
    ) -> NavHistoryScreenAnchors {
        if cursor_pos.is_some() {
            return NavHistoryScreenAnchors {
                cursor: capture_cursor_screen_pos(),
                button: None,
            };
        }
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let bounds_opt = match direction {
            NavHistoryDirection::Back => *self.nav_history.back_btn_bounds.borrow(),
            NavHistoryDirection::Forward => *self.nav_history.fwd_btn_bounds.borrow(),
        };
        let button = bounds_opt.and_then(|b| {
            client_point_to_screen_px(
                parent_hwnd_raw,
                f32::from(b.origin.x),
                f32::from(b.origin.y + b.size.height) + 4.0,
                parent_scale,
            )
        });
        NavHistoryScreenAnchors {
            cursor: None,
            button,
        }
    }

    fn resolve_nav_history_target_origin(
        attach: NavHistoryPopupAttach,
        final_w: f32,
        final_h: f32,
        sf: f32,
    ) -> (i32, i32) {
        let w_px = vetra_core::num::f32_to_i32((final_w * sf).round().max(1.0));
        let h_px = vetra_core::num::f32_to_i32((final_h * sf).round().max(1.0));
        let area = attach.area_px;
        if let Some((cx_px, cy_px)) = attach.cursor_screen_px {
            let offset_px = vetra_core::num::f32_to_i32(
                (NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX * sf).round().max(1.0),
            );
            align_popup_hwnd_origin_for_cursor(
                cx_px,
                cy_px,
                w_px,
                h_px,
                area.left,
                area.top,
                area.right,
                area.bottom,
                offset_px,
            )
        } else if let Some((ax_px, ay_px)) = attach.btn_anchor_screen_px {
            align_popup_hwnd_origin_for_anchor(
                ax_px,
                ay_px,
                w_px,
                h_px,
                area.left,
                area.top,
                area.right,
                area.bottom,
            )
        } else {
            (
                vetra_core::num::f32_to_i32((attach.clamped_x * sf).round()),
                vetra_core::num::f32_to_i32((attach.clamped_y * sf).round()),
            )
        }
    }

    fn attach_nav_history_menu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<NavHistoryMenuView>>>,
        attach: NavHistoryPopupAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, attach.parent_scale));
                let mut synced_entries: Option<Vec<NavHistoryMenuEntry>> = None;
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.nav_history.open_gen != attach.open_gen {
                        view.nav_history.opening = false;
                        should_close = true;
                        return;
                    }
                    view.nav_history.opening = false;
                    view.nav_history.window = Some(handle);
                    view.nav_history.hwnd = popup_hwnd;
                    if let Some((Some(menu_tid), menu_dir)) = view.nav_history.context {
                        synced_entries =
                            Some(view.build_nav_history_menu_entries(menu_tid, menu_dir, cx));
                    }
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let (final_w, final_h) = if let Some(latest_entries) = synced_entries {
                    let h = compute_nav_history_menu_height(latest_entries.len());
                    let mut w = attach.popup_w;
                    let _ = handle.update(cx, |menu_view, win, cx| {
                        w = measure_nav_history_menu_width(attach.language, &latest_entries, win);
                        menu_view.set_logical_size(w, h);
                        menu_view.set_entries(latest_entries, cx);
                        win.refresh();
                    });
                    (w, h)
                } else {
                    (attach.popup_w, attach.popup_h)
                };
                let (target_left_px, target_top_px) =
                    Self::resolve_nav_history_target_origin(attach, final_w, final_h, sf);
                let initial_ty =
                    initial_popup_slide_y(target_top_px, sf, attach.animations_enabled);
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_left_px,
                    initial_ty,
                    final_w,
                    final_h,
                    sf,
                    attach.bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, attach.bg_test);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.nav_history.opening = false;
                    view.nav_history.context = None;
                    cx.notify();
                });
                warn!(%err, "Failed to open navigation history menu popup");
            }
        })
        .detach();
    }

    pub(super) fn build_tab_move_window_targets(&self, cx: &App) -> Vec<TabMoveWindowTarget> {
        let language = self.settings.language;
        let strings = language.strings();
        let entries: Vec<(EngineHostId, WindowHandle<VetraWindow>, SavedWindowSession)> = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .filter(|e| {
                e.host_id != self.host_id && !e.is_popup && e.is_anonymous == self.is_anonymous
            })
            .map(|e| (e.host_id, e.handle, e.snapshot.clone()))
            .collect();

        entries
            .into_iter()
            .map(|(host_id, handle, fallback_snap)| {
                let live = handle
                    .read_with(cx, |view, _| {
                        let count = view.state.tabs.len();
                        let active = view.state.active_tab();
                        let (title, favicon, icon) = if let Some(tab) = active {
                            let icon = tab.internal_page().map(internal_page_icon);
                            let fav = if icon.is_none() {
                                view.favicons
                                    .tab_favicons
                                    .get(&tab.id)
                                    .cloned()
                                    .or_else(|| {
                                        tab.favicon_png.as_deref().and_then(|bytes| {
                                            decode_favicon_render_image(bytes, cx)
                                        })
                                    })
                            } else {
                                None
                            };
                            let raw_title = tab.title.trim();
                            let display_title = if !raw_title.is_empty() {
                                raw_title.to_string()
                            } else if !tab.url.trim().is_empty() {
                                tab.url.clone()
                            } else {
                                strings.new_tab.to_string()
                            };
                            (display_title, fav, icon)
                        } else {
                            (strings.new_tab.to_string(), None, Some(IconGlyph::Globe))
                        };
                        (count, title, favicon, icon)
                    })
                    .ok();

                let (count, title, favicon, icon) = live.unwrap_or_else(|| {
                    let count = fallback_snap.tabs.len();
                    let active = fallback_snap
                        .tabs
                        .get(fallback_snap.active_index)
                        .or_else(|| fallback_snap.tabs.first());
                    if let Some(tab) = active {
                        let page = InternalPage::parse(&tab.url);
                        let icon = page.map(internal_page_icon);
                        let fav = if icon.is_none() {
                            self.resolve_cached_favicon_image(&tab.url, cx)
                        } else {
                            None
                        };
                        let title = if let Some(p) = page {
                            p.title_in(language)
                        } else if !tab.title.trim().is_empty() {
                            tab.title.clone()
                        } else if !tab.url.trim().is_empty() {
                            tab.url.clone()
                        } else {
                            strings.new_tab.to_string()
                        };
                        (count, title, fav, icon)
                    } else {
                        (
                            count,
                            strings.new_tab.to_string(),
                            None,
                            Some(IconGlyph::Globe),
                        )
                    }
                });

                TabMoveWindowTarget {
                    host_id: host_id.0,
                    window_label: SharedString::from(language.format_window_with_tabs(count)),
                    active_tab_title: SharedString::from(title),
                    favicon,
                    icon: icon.or(Some(IconGlyph::Globe)),
                }
            })
            .collect()
    }

    pub(super) fn schedule_tab_move_submenu(&mut self, open: bool, cx: &mut Context<Self>) {
        if open
            && self
                .tab_context_menu
                .target
                .is_none_or(|(_, f)| !f.can_move())
        {
            return;
        }
        self.tab_context_menu.submenu_timer_gen =
            self.tab_context_menu.submenu_timer_gen.wrapping_add(1);
        let timer_gen = self.tab_context_menu.submenu_timer_gen;
        let delay = if open {
            if self.is_tab_submenu_open(cx) {
                return;
            }
            Duration::from_millis(140)
        } else {
            if !self.is_tab_submenu_open(cx) {
                return;
            }
            Duration::from_millis(220)
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |view, cx| {
                if view.tab_context_menu.submenu_timer_gen != timer_gen
                    || !view.is_tab_context_menu_open(cx)
                {
                    return;
                }
                if open {
                    view.open_tab_move_submenu(cx);
                } else {
                    view.close_tab_submenu(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn open_tab_move_submenu(&mut self, cx: &mut Context<Self>) {
        if self.is_tab_submenu_open(cx) {
            return;
        }
        if let Some(closing) = self.tab_context_menu.closing_submenu_window.take() {
            let _ = closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        let Some((tab_id, flags)) = self.tab_context_menu.target else {
            return;
        };
        if !flags.can_move() {
            return;
        }
        let Some((p_left, p_top, p_right, _p_bottom, sf)) = self.tab_context_menu.rect_px else {
            return;
        };
        let Some((area_left, area_top, area_right, area_bottom)) = self.tab_context_menu.area_px
        else {
            return;
        };
        let Some(main_handle) = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .find_map(|e| (e.host_id == self.host_id).then_some(e.handle))
        else {
            return;
        };

        let entries = self.build_tab_move_submenu_entries(tab_id, flags, main_handle, cx);
        let row_top_px = vetra_core::num::i32_to_f32(p_top)
            + tab_context_menu_move_row_top_y(flags.show_mute_tab) * sf;
        let submenu_h = submenu_popup_height(&entries);
        let approx_w = 240.0_f32;
        let area_px = ScreenAreaPx {
            left: area_left,
            top: area_top,
            right: area_right,
            bottom: area_bottom,
        };
        let (popup_bounds, opened_left) = Self::compute_tab_submenu_initial_bounds(
            p_left, p_right, row_top_px, approx_w, submenu_h, sf, area_px,
        );

        let weak_self = cx.entity().downgrade();
        let on_dismiss_self = Rc::new(move |app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, Self::close_tab_submenu);
            })
            .detach();
        });

        let palette = self.ui_palette();
        self.tab_context_menu.submenu_opening = true;
        if let Some(parent) = self.tab_context_menu.window {
            let _ = parent.update(cx, |menu_view, _, cx| {
                menu_view.set_move_submenu_open(true, cx);
            });
        }

        let entries_for_measure = entries.clone();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-tab-submenu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    SubmenuPopupView::new(
                        &palette,
                        entries,
                        opened_left,
                        Some(on_dismiss_self),
                        win,
                        cx,
                    )
                })
            },
        );

        Self::attach_tab_move_submenu_window(
            open_task,
            entries_for_measure,
            TabSubmenuAttach {
                p_left,
                p_right,
                row_top_px,
                submenu_h,
                approx_w,
                sf,
                area_px,
                bg_test: is_background_test_mode(),
            },
            cx,
        );
    }

    fn compute_tab_submenu_initial_bounds(
        p_left: i32,
        p_right: i32,
        row_top_px: f32,
        approx_w: f32,
        submenu_h: f32,
        sf: f32,
        area_px: ScreenAreaPx,
    ) -> (Bounds<Pixels>, bool) {
        let (init_left_px, init_top_px, opened_left) = clamp_submenu_origin(
            vetra_core::num::i32_to_f32(p_left),
            vetra_core::num::i32_to_f32(p_right),
            row_top_px,
            approx_w * sf,
            submenu_h * sf,
            vetra_core::num::i32_to_f32(area_px.left),
            vetra_core::num::i32_to_f32(area_px.top),
            vetra_core::num::i32_to_f32(area_px.right),
            vetra_core::num::i32_to_f32(area_px.bottom),
        );
        let popup_bounds = bounds(
            point(px(init_left_px / sf), px(init_top_px / sf)),
            size(px(approx_w), px(submenu_h)),
        );
        (popup_bounds, opened_left)
    }

    fn build_tab_move_submenu_entries(
        &self,
        tab_id: TabId,
        flags: TabContextMenuFlags,
        main_handle: WindowHandle<VetraWindow>,
        cx: &App,
    ) -> Vec<SubmenuEntry> {
        let strings = self.settings.language.strings();
        let move_hints = resolve_tab_move_submenu_hints(&self.settings.shortcuts);
        let make_cb = |action: TabContextAction| {
            Rc::new(move |app: &mut App| {
                app.spawn(async move |cx| {
                    let _ = main_handle.update(cx, |this, main_win, cx| {
                        this.dismiss_all_popup_menus(cx);
                        this.execute_tab_context_action(tab_id, action, Some(main_win), cx);
                    });
                })
                .detach();
            })
        };

        let (move_prev_label, move_next_label) = if flags.is_vertical_tabs {
            (strings.tab_menu_move_up, strings.tab_menu_move_down)
        } else {
            (strings.tab_menu_move_left, strings.tab_menu_move_right)
        };
        let mut entries: Vec<SubmenuEntry> = vec![
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-left".into(),
                label: move_prev_label.into(),
                hint: move_hints.left,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_left,
                on_click: make_cb(TabContextAction::MoveLeft),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-right".into(),
                label: move_next_label.into(),
                hint: move_hints.right,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_right,
                on_click: make_cb(TabContextAction::MoveRight),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-beginning".into(),
                label: strings.tab_menu_move_to_beginning.into(),
                hint: move_hints.to_beginning,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_left,
                on_click: make_cb(TabContextAction::MoveToBeginning),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-end".into(),
                label: strings.tab_menu_move_to_end.into(),
                hint: move_hints.to_end,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_right,
                on_click: make_cb(TabContextAction::MoveToEnd),
            }),
        ];

        let window_targets = self.build_tab_move_window_targets(cx);
        if !window_targets.is_empty() {
            entries.push(SubmenuEntry::Divider);
            for (i, target) in window_targets.into_iter().enumerate() {
                let sub_leading = if let Some(fav) = target.favicon {
                    Some(MenuItemSubtitleLeading::Image(fav))
                } else {
                    target.icon.map(MenuItemSubtitleLeading::Icon)
                };
                entries.push(SubmenuEntry::Item(SubmenuItemSpec {
                    id: SharedString::from(format!("tab-move-win-{i}")),
                    label: target.window_label,
                    hint: None,
                    subtitle: Some(MenuItemSubtitle {
                        text: target.active_tab_title,
                        leading: sub_leading,
                    }),
                    icon: None,
                    image: None,
                    disabled: false,
                    on_click: make_cb(TabContextAction::MoveToWindow(target.host_id)),
                }));
            }
        }

        entries.push(SubmenuEntry::Divider);
        entries.push(SubmenuEntry::Item(SubmenuItemSpec {
            id: "tab-move-new-window".into(),
            label: strings.tab_menu_move_to_new_window.into(),
            hint: move_hints.to_new_window,
            subtitle: None,
            icon: None,
            image: None,
            disabled: !flags.can_move_to_new_window,
            on_click: make_cb(TabContextAction::MoveToNewWindow),
        }));
        entries
    }

    fn attach_tab_move_submenu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<SubmenuPopupView>>>,
        entries_for_measure: Vec<SubmenuEntry>,
        attach: TabSubmenuAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (submenu_hwnd, actual_sf, measured_w) = handle
                    .update(cx, |_, win, _| {
                        let w = measure_submenu_popup_width(&entries_for_measure, 360.0, win);
                        (raw_window_hwnd_usize(win), win.scale_factor(), w)
                    })
                    .unwrap_or((0, attach.sf, attach.approx_w));
                let area = attach.area_px;
                let (final_left_px, final_top_px, _) = clamp_submenu_origin(
                    vetra_core::num::i32_to_f32(attach.p_left),
                    vetra_core::num::i32_to_f32(attach.p_right),
                    attach.row_top_px,
                    measured_w * actual_sf,
                    attach.submenu_h * actual_sf,
                    vetra_core::num::i32_to_f32(area.left),
                    vetra_core::num::i32_to_f32(area.top),
                    vetra_core::num::i32_to_f32(area.right),
                    vetra_core::num::i32_to_f32(area.bottom),
                );
                configure_frameless_popup_menu_hwnd_hidden(
                    submenu_hwnd,
                    vetra_core::num::f32_to_i32(final_left_px.round()),
                    vetra_core::num::f32_to_i32(final_top_px.round()),
                    measured_w,
                    attach.submenu_h,
                    actual_sf,
                    attach.bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                show_noactivate_popup_hwnd(submenu_hwnd, true, attach.bg_test);
                let _ = this.update(cx, |view, cx| {
                    view.tab_context_menu.submenu_opening = false;
                    if !view.is_tab_context_menu_open(cx) {
                        let _ = handle.update(cx, |_, win, _| {
                            remove_gpui_window_cleanly(win);
                        });
                        return;
                    }
                    view.tab_context_menu.submenu_window = Some(handle);
                    view.tab_context_menu.submenu_hwnd = submenu_hwnd;
                    if submenu_hwnd != 0
                        && !view
                            .close_confirm
                            .active_popup_hwnds
                            .contains(&submenu_hwnd)
                    {
                        view.close_confirm.active_popup_hwnds.push(submenu_hwnd);
                    }
                    view.spawn_popup_dismiss_watcher(submenu_hwnd, cx);
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.tab_context_menu.submenu_opening = false;
                    if let Some(parent) = view.tab_context_menu.window {
                        let _ = parent.update(cx, |menu_view, _, cx| {
                            menu_view.set_move_submenu_open(false, cx);
                        });
                    }
                });
                warn!(%err, "Failed to open tab Move submenu popup");
            }
        })
        .detach();
    }

    fn resolve_window_tab_context_menu_flags(&self, tab_id: TabId) -> Option<TabContextMenuFlags> {
        let mut flags = resolve_tab_context_menu_flags(&self.state, tab_id)?;
        let hub = self.window_hub.borrow();
        flags.can_reopen_closed = if self.is_anonymous {
            !hub.anonymous_recently_closed.is_empty()
        } else {
            !hub.recently_closed.is_empty()
        };
        flags.has_other_windows = hub.windows.iter().any(|e| {
            e.host_id != self.host_id && !e.is_popup && e.is_anonymous == self.is_anonymous
        });
        flags.is_vertical_tabs = self.is_tab_strip_vertical();
        Some(flags)
    }

    pub(super) fn open_tab_context_menu(
        &mut self,
        tab_id: TabId,
        cursor_pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(flags) = self.resolve_window_tab_context_menu_flags(tab_id) else {
            return;
        };
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        self.dismiss_all_popup_menus(cx);

        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let language = self.settings.language;
        let hints = resolve_tab_context_menu_hints(&self.settings.shortcuts);
        let customizing_toolbar = self.toolbar.customize_active;
        let popup_w =
            measure_tab_context_menu_width(language, flags, &hints, customizing_toolbar, window);
        let popup_h = tab_context_menu_height(flags.show_mute_tab);
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            f32::from(parent_bounds.origin.x + cursor_pos.x),
            f32::from(parent_bounds.origin.y + cursor_pos.y),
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

        let callbacks = self.build_tab_context_menu_callbacks(tab_id, window, cx);
        let parent_scale = window.scale_factor();
        let area_px = ScreenAreaPx::from_bounds(area_bounds, parent_scale);
        let init_left_px = vetra_core::num::f32_to_i32((clamped_x * parent_scale).round());
        let init_top_px = vetra_core::num::f32_to_i32((clamped_y * parent_scale).round());
        let init_width_px = vetra_core::num::f32_to_i32((popup_w * parent_scale).round().max(1.0));
        let init_height_px = vetra_core::num::f32_to_i32((popup_h * parent_scale).round().max(1.0));

        let animations_enabled = self.settings.animations;
        self.tab_context_menu.open_gen = self.tab_context_menu.open_gen.wrapping_add(1);
        let open_gen = self.tab_context_menu.open_gen;
        self.tab_context_menu.opening = true;
        self.tab_context_menu.target = Some((tab_id, flags));
        self.tab_context_menu.rect_px = Some((
            init_left_px,
            init_top_px,
            init_left_px + init_width_px,
            init_top_px + init_height_px,
            parent_scale,
        ));
        self.tab_context_menu.area_px =
            Some((area_px.left, area_px.top, area_px.right, area_px.bottom));
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-tab-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    TabContextMenuView::new(
                        &palette,
                        language,
                        flags,
                        hints,
                        customizing_toolbar,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        callbacks.action,
                        callbacks.move_submenu,
                        callbacks.dismiss,
                        win,
                        cx,
                    )
                })
            },
        );

        Self::attach_tab_context_menu_window(
            open_task,
            TabContextPopupAttach {
                open_gen,
                popup_w,
                popup_h,
                clamped_x,
                clamped_y,
                parent_scale,
                cursor_screen_px: capture_cursor_screen_pos(),
                area_px,
                animations_enabled,
                bg_test: is_background_test_mode(),
            },
            cx,
        );
    }

    fn build_tab_context_menu_callbacks(
        &self,
        tab_id: TabId,
        window: &Window,
        cx: &Context<Self>,
    ) -> TabContextMenuCallbacks {
        let main_window_handle = self.resolve_main_window_handle(window);
        let weak_self = cx.entity().downgrade();
        let on_action = Rc::new(move |action: TabContextAction, app: &mut App| {
            if let Some(main_handle) = main_window_handle {
                app.spawn(async move |cx| {
                    let _ = main_handle.update(cx, |this, main_win, cx| {
                        this.close_tab_context_menu(false, cx);
                        this.execute_tab_context_action(tab_id, action, Some(main_win), cx);
                    });
                })
                .detach();
            } else {
                let weak = weak_self.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_tab_context_menu(false, cx);
                        this.execute_tab_context_action(tab_id, action, None, cx);
                    });
                })
                .detach();
            }
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_tab_context_menu(false, cx);
                });
            })
            .detach();
        });
        let weak_self_sub = cx.entity().downgrade();
        let on_move_submenu = Rc::new(move |event: TabSubmenuEvent, app: &mut App| {
            let weak = weak_self_sub.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| match event {
                    TabSubmenuEvent::HoverEnter => this.schedule_tab_move_submenu(true, cx),
                    TabSubmenuEvent::HoverLeave => this.schedule_tab_move_submenu(false, cx),
                    TabSubmenuEvent::Click => {
                        this.tab_context_menu.submenu_timer_gen =
                            this.tab_context_menu.submenu_timer_gen.wrapping_add(1);
                        this.open_tab_move_submenu(cx);
                    }
                });
            })
            .detach();
        });
        TabContextMenuCallbacks {
            action: on_action,
            move_submenu: on_move_submenu,
            dismiss: on_dismiss,
        }
    }

    fn attach_tab_context_menu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<TabContextMenuView>>>,
        attach: TabContextPopupAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, attach.parent_scale));
                let w_px = vetra_core::num::f32_to_i32((attach.popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((attach.popup_h * sf).round().max(1.0));
                let area = attach.area_px;
                let (target_left_px, target_top_px) =
                    if let Some((cx_px, cy_px)) = attach.cursor_screen_px {
                        let offset_px = vetra_core::num::f32_to_i32(
                            (NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX * sf).round().max(1.0),
                        );
                        align_popup_hwnd_origin_for_cursor(
                            cx_px,
                            cy_px,
                            w_px,
                            h_px,
                            area.left,
                            area.top,
                            area.right,
                            area.bottom,
                            offset_px,
                        )
                    } else {
                        (
                            vetra_core::num::f32_to_i32((attach.clamped_x * sf).round()),
                            vetra_core::num::f32_to_i32((attach.clamped_y * sf).round()),
                        )
                    };
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.tab_context_menu.open_gen != attach.open_gen {
                        view.tab_context_menu.opening = false;
                        should_close = true;
                        return;
                    }
                    view.tab_context_menu.opening = false;
                    view.tab_context_menu.window = Some(handle);
                    view.tab_context_menu.hwnd = popup_hwnd;
                    view.tab_context_menu.rect_px = Some((
                        target_left_px,
                        target_top_px,
                        target_left_px + w_px,
                        target_top_px + h_px,
                        sf,
                    ));
                    view.tab_context_menu.area_px =
                        Some((area.left, area.top, area.right, area.bottom));
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let initial_ty =
                    initial_popup_slide_y(target_top_px, sf, attach.animations_enabled);
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_left_px,
                    initial_ty,
                    attach.popup_w,
                    attach.popup_h,
                    sf,
                    attach.bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, attach.bg_test);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.tab_context_menu.open_gen == attach.open_gen {
                        view.tab_context_menu.opening = false;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open tab context menu popup");
            }
        })
        .detach();
    }

    pub(super) fn update_pointer_near_top(&mut self, near_top: bool) -> bool {
        if near_top == self.chrome_metrics.pointer_near_top {
            return false;
        }
        self.chrome_metrics.pointer_near_top = near_top;
        let mut changed = false;
        if !self.toolbar.customize_active {
            for panel in &self.settings.panels {
                if panel.edge == PanelEdge::Top && panel.auto_hide {
                    self.state.set_panel_visible(&panel.id, near_top);
                    changed = true;
                }
            }
        }
        if let Some(ref mut se) = self.script_engine
            && let Ok(cmds) = se.emit_event(BrowserEvent::PointerTopEdge(near_top))
        {
            self.apply_script_commands(cmds);
            changed = true;
        }
        changed
    }

    fn compute_main_menu_popup_geometry(
        &self,
        hints: &crate::dialogs::MenuPopupHints,
        fallback_y: Pixels,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> MainMenuPopupGeometry {
        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let show_bookmarks_bar_toggle = self
            .settings
            .contains_toolbar_item(ToolbarItem::BookmarksBar);
        let popup_w = measure_main_menu_width(
            self.settings.language,
            self.toolbar.customize_active,
            show_bookmarks_bar_toggle,
            hints.new_window.as_deref(),
            hints.new_anonymous_window.as_deref(),
            hints.open_file.as_deref(),
            hints.find_in_page.as_deref(),
            hints.close_window.as_deref(),
            hints.bookmarks.as_deref(),
            hints.bookmarks_bar.as_deref(),
            hints.history.as_deref(),
            hints.downloads.as_deref(),
            hints.settings.as_deref(),
            hints.restart.as_deref(),
            hints.exit.as_deref(),
            window,
        );
        let popup_h = crate::dialogs::main_menu_popup_height(show_bookmarks_bar_toggle);
        let (local_x, local_y) = if let Some(btn_bounds) = *self.main_menu.btn_bounds.borrow() {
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
        MainMenuPopupGeometry {
            popup_bounds,
            popup_w,
            popup_h,
            popup_x,
            popup_y,
            parent_scale,
            anchor_screen_px,
            area_px: ScreenAreaPx::from_bounds(area_bounds, parent_scale),
        }
    }

    pub(super) fn toggle_menu_popup(
        &mut self,
        fallback_y: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        let was_open = self.is_menu_popup_open(cx);
        let recently_closed = was_menu_recently_closed(self.main_menu.closed_at, Instant::now());
        self.main_menu.closed_at = None;
        self.close_all_popup_menus_inner(false, cx);
        if was_open || recently_closed {
            cx.notify();
            return;
        }

        let language = self.settings.language;
        let customizing_toolbar = self.toolbar.customize_active;
        let show_bookmarks_bar_toggle = self
            .settings
            .contains_toolbar_item(ToolbarItem::BookmarksBar);
        let bookmarks_bar_visible = self.settings.bookmarks_bar_visible;
        let hints = self.build_main_menu_hints();
        let geom = self.compute_main_menu_popup_geometry(&hints, fallback_y, window, cx);
        let callbacks = self.build_main_menu_callbacks(window, cx);
        let menu_zoom = self.current_menu_zoom_state();
        let can_find_in_page = self.can_find_in_active_tab();
        let animations_enabled = self.settings.animations;
        self.main_menu.open_gen = self.main_menu.open_gen.wrapping_add(1);
        let open_gen = self.main_menu.open_gen;
        self.main_menu.opening = true;
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let open_task = cx.open_window(
            popup_overlay_window_options(geom.popup_bounds, "vetra-menu", false, None),
            move |_win, cx| {
                cx.new(|cx| {
                    MenuPopupView::new(
                        crate::dialogs::MenuPopupProps {
                            palette,
                            language,
                            zoom: menu_zoom,
                            can_find_in_page,
                            hints,
                            customizing_toolbar,
                            show_bookmarks_bar_toggle,
                            bookmarks_bar_visible,
                            animations_enabled,
                            size_logical: (geom.popup_w, geom.popup_h),
                        },
                        callbacks,
                        cx,
                    )
                })
            },
        );

        Self::attach_main_menu_window(
            open_task,
            MainMenuPopupAttach {
                open_gen,
                popup_w: geom.popup_w,
                popup_h: geom.popup_h,
                popup_x: geom.popup_x,
                popup_y: geom.popup_y,
                parent_scale: geom.parent_scale,
                anchor_screen_px: geom.anchor_screen_px,
                area_px: geom.area_px,
                animations_enabled,
                bg_test: is_background_test_mode(),
            },
            cx,
        );
    }

    fn build_main_menu_hints(&self) -> crate::dialogs::MenuPopupHints {
        let hint = |action: ShortcutAction| {
            self.settings
                .shortcuts
                .primary_display(action)
                .map(SharedString::from)
        };
        crate::dialogs::MenuPopupHints {
            new_window: hint(ShortcutAction::NewWindow),
            new_anonymous_window: hint(ShortcutAction::NewAnonymousWindow),
            open_file: hint(ShortcutAction::OpenFile),
            find_in_page: hint(ShortcutAction::FindInPage),
            close_window: hint(ShortcutAction::CloseWindow),
            bookmarks: hint(ShortcutAction::OpenBookmarks),
            bookmarks_bar: hint(ShortcutAction::ToggleBookmarksBar),
            history: hint(ShortcutAction::OpenHistory),
            downloads: hint(ShortcutAction::OpenDownloads),
            settings: hint(ShortcutAction::OpenSettings),
            restart: hint(ShortcutAction::RestartApp),
            exit: hint(ShortcutAction::ExitApp),
        }
    }

    fn build_main_menu_exit_callback(
        main_handle: Option<WindowHandle<VetraWindow>>,
    ) -> Rc<dyn Fn(&mut App)> {
        Rc::new(move |app: &mut App| {
            let Some(h) = main_handle else {
                app.quit();
                return;
            };
            app.spawn(async move |cx| {
                let _ = h.update(cx, |this, win, cx| {
                    this.close_menu_popup(true, cx);
                    this.exit_app(win, cx);
                });
            })
            .detach();
        })
    }

    fn build_main_menu_callbacks(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> crate::dialogs::MenuPopupCallbacks {
        let weak = cx.entity().downgrade();
        let entity_cb =
            |f: fn(&mut VetraWindow, &mut Context<VetraWindow>)| -> Rc<dyn Fn(&mut App)> {
                let weak = weak.clone();
                Rc::new(move |app: &mut App| {
                    let weak = weak.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, f);
                    })
                    .detach();
                })
            };
        let main_handle = self.resolve_main_window_handle(window);
        let window_cb =
            |f: fn(&mut VetraWindow, &mut Window, &mut Context<VetraWindow>)| -> Rc<dyn Fn(&mut App)> {
                Rc::new(move |app: &mut App| {
                    let Some(h) = main_handle else {
                        return;
                    };
                    app.spawn(async move |cx| {
                        let _ = h.update(cx, f);
                    })
                    .detach();
                })
            };

        let on_exit = Self::build_main_menu_exit_callback(main_handle);

        crate::dialogs::MenuPopupCallbacks {
            new_window: window_cb(|this, win, cx| {
                this.close_menu_popup(false, cx);
                this.open_new_window(win, cx);
            }),
            new_anonymous_window: window_cb(|this, win, cx| {
                this.close_menu_popup(false, cx);
                this.open_new_anonymous_window(win, cx);
            }),
            open_file: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.prompt_and_open_files(cx);
            }),
            find_in_page: window_cb(|this, win, cx| {
                this.close_menu_popup(false, cx);
                this.trigger_find_in_page(false, win, cx);
            }),
            zoom_out: entity_cb(|this, cx| {
                this.step_active_tab_zoom(false, cx);
            }),
            zoom_in: entity_cb(|this, cx| {
                this.step_active_tab_zoom(true, cx);
            }),
            zoom_reset: entity_cb(|this, cx| {
                this.reset_active_tab_zoom(cx);
            }),
            close_window: window_cb(|this, _win, cx| {
                this.close_menu_popup(true, cx);
                this.request_close_window(cx);
            }),
            toggle_customize_toolbar: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.set_customize_toolbar_active(!this.toolbar.customize_active, cx);
            }),
            open_bookmarks: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_internal_tab(InternalPage::BOOKMARKS_ROOT, cx);
            }),
            toggle_bookmarks_bar: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.toggle_bookmarks_bar(cx);
            }),
            open_history: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_internal_tab(InternalPage::History, cx);
            }),
            open_downloads: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_internal_tab(InternalPage::Downloads, cx);
            }),
            open_settings: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_settings_tab(None, cx);
            }),
            open_about: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_internal_tab(InternalPage::About, cx);
            }),
            restart: window_cb(|this, win, cx| {
                this.close_menu_popup(true, cx);
                this.restart_app(win, cx);
            }),
            exit: on_exit,
            dismiss: entity_cb(|this, cx| this.close_menu_popup(false, cx)),
        }
    }

    fn attach_main_menu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<MenuPopupView>>>,
        attach: MainMenuPopupAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, attach.parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.main_menu.open_gen != attach.open_gen {
                        view.main_menu.opening = false;
                        should_close = true;
                        return;
                    }
                    view.main_menu.opening = false;
                    view.main_menu.window = Some(handle);
                    view.main_menu.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let w_px = vetra_core::num::f32_to_i32((attach.popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((attach.popup_h * sf).round().max(1.0));
                let area = attach.area_px;
                let (target_left_px, target_top_px) =
                    if let Some((ax_px, ay_px)) = attach.anchor_screen_px {
                        align_popup_hwnd_origin_for_anchor(
                            ax_px,
                            ay_px,
                            w_px,
                            h_px,
                            area.left,
                            area.top,
                            area.right,
                            area.bottom,
                        )
                    } else {
                        (
                            vetra_core::num::f32_to_i32((attach.popup_x * sf).round()),
                            vetra_core::num::f32_to_i32((attach.popup_y * sf).round()),
                        )
                    };
                let initial_ty =
                    initial_popup_slide_y(target_top_px, sf, attach.animations_enabled);
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_left_px,
                    initial_ty,
                    attach.popup_w,
                    attach.popup_h,
                    sf,
                    attach.bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, attach.bg_test);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.main_menu.open_gen == attach.open_gen {
                        view.main_menu.opening = false;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open menu popup");
            }
        })
        .detach();
    }
}

#[derive(Clone, Copy)]
pub(super) struct ScreenAreaPx {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}

impl ScreenAreaPx {
    pub(super) fn from_bounds(bounds: Bounds<Pixels>, scale: f32) -> Self {
        Self {
            left: vetra_core::num::f32_to_i32((f32::from(bounds.origin.x) * scale).round()),
            top: vetra_core::num::f32_to_i32((f32::from(bounds.origin.y) * scale).round()),
            right: vetra_core::num::f32_to_i32(
                (f32::from(bounds.origin.x + bounds.size.width) * scale).round(),
            ),
            bottom: vetra_core::num::f32_to_i32(
                (f32::from(bounds.origin.y + bounds.size.height) * scale).round(),
            ),
        }
    }
}

pub(super) fn initial_popup_slide_y(target_y_px: i32, sf: f32, animations_enabled: bool) -> i32 {
    if animations_enabled {
        target_y_px
            - vetra_core::num::f32_to_i32((crate::dialogs::MENU_POPUP_SLIDE_OFFSET_PX * sf).round())
    } else {
        target_y_px
    }
}

type NavHistoryActionCallback = Rc<dyn Fn(NavHistoryMenuAction, &mut App)>;
type TabContextActionCallback = Rc<dyn Fn(TabContextAction, &mut App)>;
type TabSubmenuEventCallback = Rc<dyn Fn(TabSubmenuEvent, &mut App)>;

struct NavHistoryMenuCallbacks {
    on_action: NavHistoryActionCallback,
    on_dismiss: Rc<dyn Fn(&mut App)>,
}

struct NavHistoryScreenAnchors {
    cursor: Option<(i32, i32)>,
    button: Option<(i32, i32)>,
}

struct TabContextMenuCallbacks {
    action: TabContextActionCallback,
    move_submenu: TabSubmenuEventCallback,
    dismiss: Rc<dyn Fn(&mut App)>,
}

struct MainMenuPopupGeometry {
    popup_bounds: Bounds<Pixels>,
    popup_w: f32,
    popup_h: f32,
    popup_x: f32,
    popup_y: f32,
    parent_scale: f32,
    anchor_screen_px: Option<(i32, i32)>,
    area_px: ScreenAreaPx,
}

#[derive(Clone, Copy)]
struct NavHistoryPopupAttach {
    open_gen: u64,
    language: Language,
    popup_w: f32,
    popup_h: f32,
    clamped_x: f32,
    clamped_y: f32,
    parent_scale: f32,
    cursor_screen_px: Option<(i32, i32)>,
    btn_anchor_screen_px: Option<(i32, i32)>,
    area_px: ScreenAreaPx,
    animations_enabled: bool,
    bg_test: bool,
}

#[derive(Clone, Copy)]
struct TabSubmenuAttach {
    p_left: i32,
    p_right: i32,
    row_top_px: f32,
    submenu_h: f32,
    approx_w: f32,
    sf: f32,
    area_px: ScreenAreaPx,
    bg_test: bool,
}

#[derive(Clone, Copy)]
struct TabContextPopupAttach {
    open_gen: u64,
    popup_w: f32,
    popup_h: f32,
    clamped_x: f32,
    clamped_y: f32,
    parent_scale: f32,
    cursor_screen_px: Option<(i32, i32)>,
    area_px: ScreenAreaPx,
    animations_enabled: bool,
    bg_test: bool,
}

#[derive(Clone, Copy)]
struct MainMenuPopupAttach {
    open_gen: u64,
    popup_w: f32,
    popup_h: f32,
    popup_x: f32,
    popup_y: f32,
    parent_scale: f32,
    anchor_screen_px: Option<(i32, i32)>,
    area_px: ScreenAreaPx,
    animations_enabled: bool,
    bg_test: bool,
}
