use super::*;

#[derive(Debug, PartialEq, Eq)]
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

    pub(super) fn is_widget_popover_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.widget_popover.opening, self.widget_popover.window, cx)
    }

    pub(super) fn is_tab_submenu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.tab_submenu_opening, self.tab_submenu_window, cx)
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
    }

    pub(super) fn close_menu_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.menu_popup_open_gen = self.menu_popup_open_gen.wrapping_add(1);
        self.menu_popup_opening = false;

        match advance_popup_close_slots(
            &mut self.menu_window,
            &mut self.menu_popup_hwnd,
            &mut self.closing_menu_window,
            &mut self.closing_menu_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                self.bump_animation_pacing();
                let weak_self = cx.entity().downgrade();
                let on_done = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.closing_menu_window == Some(closing) {
                                view.closing_menu_window = None;
                                let ch = view.closing_menu_hwnd;
                                view.closing_menu_hwnd = 0;
                                if ch != 0 {
                                    view.active_popup_hwnds.retain(|&h| h != ch);
                                }
                            }
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    })
                    .detach();
                });
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_exit(on_done, cx);
                    win.refresh();
                });
            }
        }
    }

    pub(super) fn close_tab_submenu_immediate(&mut self, cx: &mut Context<Self>) {
        self.tab_submenu_timer_gen = self.tab_submenu_timer_gen.wrapping_add(1);
        let old_hwnd = self.tab_submenu_hwnd;
        self.tab_submenu_hwnd = 0;
        if old_hwnd != 0 {
            self.active_popup_hwnds.retain(|&h| h != old_hwnd);
        }
        if let Some(closing) = self.closing_tab_submenu_window.take() {
            let _ = closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        Self::close_popup_window(
            &mut self.tab_submenu_opening,
            &mut self.tab_submenu_window,
            cx,
        );
        if let Some(parent) = self.tab_context_menu_window {
            let _ = parent.update(cx, |menu_view, _, cx| {
                menu_view.set_move_submenu_open(false, cx);
            });
        }
    }

    pub(super) fn close_tab_submenu(&mut self, cx: &mut Context<Self>) {
        self.tab_submenu_timer_gen = self.tab_submenu_timer_gen.wrapping_add(1);
        let old_hwnd = self.tab_submenu_hwnd;
        self.tab_submenu_hwnd = 0;
        if old_hwnd != 0 {
            self.active_popup_hwnds.retain(|&h| h != old_hwnd);
        }
        self.tab_submenu_opening = false;
        if let Some(parent) = self.tab_context_menu_window {
            let _ = parent.update(cx, |menu_view, _, cx| {
                menu_view.set_move_submenu_open(false, cx);
            });
        }
        let Some(existing) = self.tab_submenu_window.take() else {
            return;
        };
        if !self.settings.animations {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
            return;
        }
        make_popup_hwnd_clickthrough(old_hwnd);
        if let Some(prev_closing) = self.closing_tab_submenu_window.replace(existing) {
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
                if view.closing_tab_submenu_window == Some(existing) {
                    view.closing_tab_submenu_window = None;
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
        self.tab_context_menu_open_gen = self.tab_context_menu_open_gen.wrapping_add(1);
        self.tab_context_menu_opening = false;
        self.tab_context_menu_rect_px = None;
        self.tab_context_menu_area_px = None;
        self.tab_context_menu_target = None;

        match advance_popup_close_slots(
            &mut self.tab_context_menu_window,
            &mut self.tab_context_menu_hwnd,
            &mut self.closing_tab_context_menu_window,
            &mut self.closing_tab_context_menu_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                self.bump_animation_pacing();
                let weak_self = cx.entity().downgrade();
                let on_done = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.closing_tab_context_menu_window == Some(closing) {
                                view.closing_tab_context_menu_window = None;
                                let ch = view.closing_tab_context_menu_hwnd;
                                view.closing_tab_context_menu_hwnd = 0;
                                if ch != 0 {
                                    view.active_popup_hwnds.retain(|&h| h != ch);
                                }
                            }
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    })
                    .detach();
                });
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_exit(on_done, cx);
                    win.refresh();
                });
            }
        }
    }

    pub(super) fn close_nav_history_menu(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.nav_history_menu_open_gen = self.nav_history_menu_open_gen.wrapping_add(1);
        self.nav_history_menu_opening = false;
        self.nav_history_menu_context = None;

        match advance_popup_close_slots(
            &mut self.nav_history_menu_window,
            &mut self.nav_history_menu_hwnd,
            &mut self.closing_nav_history_menu_window,
            &mut self.closing_nav_history_menu_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                self.bump_animation_pacing();
                let weak_self = cx.entity().downgrade();
                let on_done = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.closing_nav_history_menu_window == Some(closing) {
                                view.closing_nav_history_menu_window = None;
                                let ch = view.closing_nav_history_menu_hwnd;
                                view.closing_nav_history_menu_hwnd = 0;
                                if ch != 0 {
                                    view.active_popup_hwnds.retain(|&h| h != ch);
                                }
                            }
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    })
                    .detach();
                });
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_exit(on_done, cx);
                    win.refresh();
                });
            }
        }
    }

    pub(super) fn close_toolbar_context_menu(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.toolbar_context_menu_open_gen = self.toolbar_context_menu_open_gen.wrapping_add(1);
        self.toolbar_context_menu_opening = false;

        match advance_popup_close_slots(
            &mut self.toolbar_context_menu_window,
            &mut self.toolbar_context_menu_hwnd,
            &mut self.closing_toolbar_context_menu_window,
            &mut self.closing_toolbar_context_menu_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                self.bump_animation_pacing();
                let weak_self = cx.entity().downgrade();
                let on_done = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.closing_toolbar_context_menu_window == Some(closing) {
                                view.closing_toolbar_context_menu_window = None;
                                let ch = view.closing_toolbar_context_menu_hwnd;
                                view.closing_toolbar_context_menu_hwnd = 0;
                                if ch != 0 {
                                    view.active_popup_hwnds.retain(|&h| h != ch);
                                }
                            }
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    })
                    .detach();
                });
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_exit(on_done, cx);
                    win.refresh();
                });
            }
        }
    }

    pub(super) fn close_widget_popover(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.widget_popover.open_gen = self.widget_popover.open_gen.wrapping_add(1);
        self.widget_popover.opening = false;
        self.widget_popover.target = None;

        match advance_popup_close_slots(
            &mut self.widget_popover.window,
            &mut self.widget_popover.hwnd,
            &mut self.widget_popover.closing_window,
            &mut self.widget_popover.closing_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                self.bump_animation_pacing();
                let weak_self = cx.entity().downgrade();
                let on_done = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.widget_popover.closing_window == Some(closing) {
                                view.widget_popover.closing_window = None;
                                let ch = view.widget_popover.closing_hwnd;
                                view.widget_popover.closing_hwnd = 0;
                                if ch != 0 {
                                    view.active_popup_hwnds.retain(|&h| h != ch);
                                }
                            }
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    })
                    .detach();
                });
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_exit(on_done, cx);
                    win.refresh();
                });
            }
        }
    }

    pub(super) fn close_all_popup_menus(&mut self, cx: &mut Context<Self>) {
        self.close_all_popup_menus_inner(true, cx);
    }

    pub(super) fn dismiss_all_popup_menus(&mut self, cx: &mut Context<Self>) {
        self.close_all_popup_menus_inner(false, cx);
    }

    fn close_all_popup_menus_inner(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.popup_dismiss_watcher_gen = self.popup_dismiss_watcher_gen.wrapping_add(1);
        self.active_popup_hwnds.clear();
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
        self.close_chrome_tooltip(immediate, cx);
    }

    pub(super) fn dismiss_all_popup_menus_from_outside_click(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.is_menu_popup_open(cx) {
            self.menu_popup_closed_at = Some(now);
        }
        if self.is_downloads_popup_open(cx) {
            self.downloads_popup_closed_at = Some(now);
        }
        if let Some((_, dir)) = self.nav_history_menu_context
            && self.is_nav_history_menu_open(cx)
        {
            self.nav_history_menu_closed_at = Some((dir, now));
        }
        if self.is_blocked_popups_open(cx) {
            self.blocked_popups.closed_at = Some(now);
        }
        if self.is_page_zoom_popup_open(cx) {
            self.page_zoom.closed_at = Some(now);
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
        if !self.active_popup_hwnds.contains(&popup_hwnd) {
            self.active_popup_hwnds.push(popup_hwnd);
        }
        if is_background_test_mode() {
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
                        if let Some((cx_px, cy_px)) = cursor {
                            let inside_any = view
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
            .nav_history_menu_context
            .is_some_and(|(_, d)| d == direction)
            && self.is_nav_history_menu_open(cx);
        if is_open_for_dir {
            self.close_nav_history_menu(false, cx);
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
                    this.nav_history_menu_closed_at = None;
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

        let animations_enabled = self.settings.animations;
        self.nav_history_menu_open_gen = self.nav_history_menu_open_gen.wrapping_add(1);
        let open_gen = self.nav_history_menu_open_gen;
        self.nav_history_menu_opening = true;
        self.nav_history_menu_closed_at = None;
        self.nav_history_menu_context = Some((target_tab_id, direction));
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-nav-history-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    NavHistoryMenuView::new(
                        palette,
                        language,
                        direction,
                        entries,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        on_action,
                        on_dismiss,
                        win,
                        cx,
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
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.nav_history_menu_open_gen != open_gen {
                        view.nav_history_menu_opening = false;
                        should_close = true;
                        return;
                    }
                    view.nav_history_menu_opening = false;
                    view.nav_history_menu_window = Some(handle);
                    view.nav_history_menu_hwnd = popup_hwnd;
                    if let Some((Some(menu_tid), menu_dir)) = view.nav_history_menu_context {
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
                    let mut w = popup_w;
                    let _ = handle.update(cx, |menu_view, win, cx| {
                        w = measure_nav_history_menu_width(language, &latest_entries, win);
                        menu_view.set_logical_size(w, h);
                        menu_view.set_entries(latest_entries, cx);
                        win.refresh();
                    });
                    (w, h)
                } else {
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
                let initial_ty = if animations_enabled {
                    target_y_px - (crate::dialogs::MENU_POPUP_SLIDE_OFFSET_PX * sf).round() as i32
                } else {
                    target_y_px
                };
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_x_px,
                    initial_ty,
                    final_w,
                    final_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_x_px, target_y_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, bg_test);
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
                                view.tab_favicons.get(&tab.id).cloned().or_else(|| {
                                    tab.favicon_png
                                        .as_deref()
                                        .and_then(|bytes| decode_favicon_render_image(bytes, cx))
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
                            self.favicon_cache
                                .get(&tab.url)
                                .and_then(|bytes| decode_favicon_render_image(&bytes, cx))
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
                .tab_context_menu_target
                .is_none_or(|(_, f)| !f.can_move())
        {
            return;
        }
        self.tab_submenu_timer_gen = self.tab_submenu_timer_gen.wrapping_add(1);
        let timer_gen = self.tab_submenu_timer_gen;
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
                if view.tab_submenu_timer_gen != timer_gen || !view.is_tab_context_menu_open(cx) {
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
        if let Some(closing) = self.closing_tab_submenu_window.take() {
            let _ = closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        let Some((tab_id, flags)) = self.tab_context_menu_target else {
            return;
        };
        if !flags.can_move() {
            return;
        }
        let Some((p_left, p_top, p_right, _p_bottom, sf)) = self.tab_context_menu_rect_px else {
            return;
        };
        let Some((area_left, area_top, area_right, area_bottom)) = self.tab_context_menu_area_px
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

        let strings = self.settings.language.strings();
        let move_hints = resolve_tab_move_submenu_hints(&self.settings.shortcuts);
        let make_cb = |action: TabContextAction| {
            let main_h = main_handle;
            Rc::new(move |app: &mut App| {
                app.spawn(async move |cx| {
                    let _ = main_h.update(cx, |this, main_win, cx| {
                        this.dismiss_all_popup_menus(cx);
                        this.execute_tab_context_action(tab_id, action, Some(main_win), cx);
                    });
                })
                .detach();
            })
        };

        let mut entries: Vec<SubmenuEntry> = vec![
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-left".into(),
                label: strings.tab_menu_move_left.into(),
                hint: move_hints.move_left,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_left,
                on_click: make_cb(TabContextAction::MoveLeft),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-right".into(),
                label: strings.tab_menu_move_right.into(),
                hint: move_hints.move_right,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_right,
                on_click: make_cb(TabContextAction::MoveRight),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-beginning".into(),
                label: strings.tab_menu_move_to_beginning.into(),
                hint: move_hints.move_to_beginning,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_left,
                on_click: make_cb(TabContextAction::MoveToBeginning),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-end".into(),
                label: strings.tab_menu_move_to_end.into(),
                hint: move_hints.move_to_end,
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
            hint: move_hints.move_to_new_window,
            subtitle: None,
            icon: None,
            image: None,
            disabled: !flags.can_move_to_new_window,
            on_click: make_cb(TabContextAction::MoveToNewWindow),
        }));

        let row_top_logical = tab_context_menu_move_row_top_y(flags.show_mute_tab);
        let row_top_px = (p_top as f32) + row_top_logical * sf;
        let submenu_h = submenu_popup_height(&entries);
        let approx_w = 240.0_f32;
        let (init_x_px, init_y_px, opened_left) = clamp_submenu_origin(
            p_left as f32,
            p_right as f32,
            row_top_px,
            approx_w * sf,
            submenu_h * sf,
            area_left as f32,
            area_top as f32,
            area_right as f32,
            area_bottom as f32,
        );
        let popup_bounds = bounds(
            point(px(init_x_px / sf), px(init_y_px / sf)),
            size(px(approx_w), px(submenu_h)),
        );

        let weak_self = cx.entity().downgrade();
        let on_dismiss_self = Rc::new(move |app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_tab_submenu(cx);
                });
            })
            .detach();
        });

        let palette = self.ui_palette();
        let bg_test = is_background_test_mode();
        self.tab_submenu_opening = true;
        if let Some(parent) = self.tab_context_menu_window {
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
                        palette,
                        entries,
                        opened_left,
                        Some(on_dismiss_self),
                        win,
                        cx,
                    )
                })
            },
        );

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (submenu_hwnd, actual_sf, measured_w) = handle
                    .update(cx, |_, win, _| {
                        let w = measure_submenu_popup_width(&entries_for_measure, 360.0, win);
                        (raw_window_hwnd_usize(win), win.scale_factor(), w)
                    })
                    .unwrap_or((0, sf, approx_w));
                let (final_x_px, final_y_px, _) = clamp_submenu_origin(
                    p_left as f32,
                    p_right as f32,
                    row_top_px,
                    measured_w * actual_sf,
                    submenu_h * actual_sf,
                    area_left as f32,
                    area_top as f32,
                    area_right as f32,
                    area_bottom as f32,
                );
                configure_frameless_popup_menu_hwnd_hidden(
                    submenu_hwnd,
                    final_x_px.round() as i32,
                    final_y_px.round() as i32,
                    measured_w,
                    submenu_h,
                    actual_sf,
                    bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                show_noactivate_popup_hwnd(submenu_hwnd, true, bg_test);
                let _ = this.update(cx, |view, cx| {
                    view.tab_submenu_opening = false;
                    if !view.is_tab_context_menu_open(cx) {
                        let _ = handle.update(cx, |_, win, _| {
                            remove_gpui_window_cleanly(win);
                        });
                        return;
                    }
                    view.tab_submenu_window = Some(handle);
                    view.tab_submenu_hwnd = submenu_hwnd;
                    if submenu_hwnd != 0 && !view.active_popup_hwnds.contains(&submenu_hwnd) {
                        view.active_popup_hwnds.push(submenu_hwnd);
                    }
                    view.spawn_popup_dismiss_watcher(submenu_hwnd, cx);
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.tab_submenu_opening = false;
                    if let Some(parent) = view.tab_context_menu_window {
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
        {
            let hub = self.window_hub.borrow();
            flags.can_reopen_closed = if self.is_anonymous {
                !hub.anonymous_recently_closed.is_empty()
            } else {
                !hub.recently_closed.is_empty()
            };
            flags.has_other_windows = hub.windows.iter().any(|e| {
                e.host_id != self.host_id && !e.is_popup && e.is_anonymous == self.is_anonymous
            });
        }
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        self.dismiss_all_popup_menus(cx);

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
                        this.tab_submenu_timer_gen = this.tab_submenu_timer_gen.wrapping_add(1);
                        this.open_tab_move_submenu(cx);
                    }
                });
            })
            .detach();
        });

        let parent_scale = window.scale_factor();
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;
        let init_x_px = (clamped_x * parent_scale).round() as i32;
        let init_y_px = (clamped_y * parent_scale).round() as i32;
        let init_w_px = (popup_w * parent_scale).round().max(1.0) as i32;
        let init_h_px = (popup_h * parent_scale).round().max(1.0) as i32;

        let animations_enabled = self.settings.animations;
        self.tab_context_menu_open_gen = self.tab_context_menu_open_gen.wrapping_add(1);
        let open_gen = self.tab_context_menu_open_gen;
        self.tab_context_menu_opening = true;
        self.tab_context_menu_target = Some((tab_id, flags));
        self.tab_context_menu_rect_px = Some((
            init_x_px,
            init_y_px,
            init_x_px + init_w_px,
            init_y_px + init_h_px,
            parent_scale,
        ));
        self.tab_context_menu_area_px =
            Some((area_left_px, area_top_px, area_right_px, area_bottom_px));
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let bg_test = is_background_test_mode();
        let cursor_screen_px = capture_cursor_screen_pos();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-tab-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    TabContextMenuView::new(
                        palette,
                        language,
                        flags,
                        hints,
                        customizing_toolbar,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        on_action,
                        on_move_submenu,
                        on_dismiss,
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
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.tab_context_menu_open_gen != open_gen {
                        view.tab_context_menu_opening = false;
                        should_close = true;
                        return;
                    }
                    view.tab_context_menu_opening = false;
                    view.tab_context_menu_window = Some(handle);
                    view.tab_context_menu_hwnd = popup_hwnd;
                    view.tab_context_menu_rect_px = Some((
                        target_x_px,
                        target_y_px,
                        target_x_px + w_px,
                        target_y_px + h_px,
                        sf,
                    ));
                    view.tab_context_menu_area_px =
                        Some((area_left_px, area_top_px, area_right_px, area_bottom_px));
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let initial_ty = if animations_enabled {
                    target_y_px - (crate::dialogs::MENU_POPUP_SLIDE_OFFSET_PX * sf).round() as i32
                } else {
                    target_y_px
                };
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_x_px,
                    initial_ty,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_x_px, target_y_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, bg_test);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.tab_context_menu_open_gen == open_gen {
                        view.tab_context_menu_opening = false;
                        cx.notify();
                    }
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
        if self.settings.auto_hide_tabs && !self.customize_toolbar_active {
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
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        let was_open = self.is_menu_popup_open(cx);
        let recently_closed = was_menu_recently_closed(self.menu_popup_closed_at, Instant::now());
        self.menu_popup_closed_at = None;
        self.close_all_popup_menus_inner(false, cx);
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
        let new_anonymous_window_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::NewAnonymousWindow)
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
        let downloads_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::OpenDownloads)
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
            new_anonymous_window_hint.as_deref(),
            close_window_hint.as_deref(),
            history_hint.as_deref(),
            downloads_hint.as_deref(),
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
                    this.close_menu_popup(false, cx);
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
                    this.close_menu_popup(false, cx);
                    this.open_internal_tab(InternalPage::History, cx);
                });
            })
            .detach();
        });

        let weak_for_downloads = cx.entity().downgrade();
        let on_open_downloads = Rc::new(move |app: &mut App| {
            let weak = weak_for_downloads.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_menu_popup(false, cx);
                    this.open_internal_tab(InternalPage::Downloads, cx);
                });
            })
            .detach();
        });

        let weak_for_settings = cx.entity().downgrade();
        let on_open_settings = Rc::new(move |app: &mut App| {
            let weak = weak_for_settings.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_menu_popup(false, cx);
                    this.open_settings_tab(None, cx);
                });
            })
            .detach();
        });

        let weak_for_about = cx.entity().downgrade();
        let on_open_about = Rc::new(move |app: &mut App| {
            let weak = weak_for_about.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_menu_popup(false, cx);
                    this.open_internal_tab(InternalPage::About, cx);
                });
            })
            .detach();
        });

        let weak_for_zoom_out = cx.entity().downgrade();
        let on_zoom_out = Rc::new(move |app: &mut App| {
            let weak = weak_for_zoom_out.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.step_active_tab_zoom(false, cx);
                });
            })
            .detach();
        });
        let weak_for_zoom_in = cx.entity().downgrade();
        let on_zoom_in = Rc::new(move |app: &mut App| {
            let weak = weak_for_zoom_in.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.step_active_tab_zoom(true, cx);
                });
            })
            .detach();
        });
        let weak_for_zoom_reset = cx.entity().downgrade();
        let on_zoom_reset = Rc::new(move |app: &mut App| {
            let weak = weak_for_zoom_reset.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.reset_active_tab_zoom(cx);
                });
            })
            .detach();
        });

        let weak_for_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_for_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_menu_popup(false, cx);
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
                    this.close_menu_popup(false, cx);
                    this.open_new_window(main_win, cx);
                });
            })
            .detach();
        });
        let main_handle_for_new_anon = main_window_handle;
        let on_new_anonymous_window = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_handle_for_new_anon else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, main_win, cx| {
                    this.close_menu_popup(false, cx);
                    this.open_new_anonymous_window(main_win, cx);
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
                    this.close_menu_popup(true, cx);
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
                    this.close_menu_popup(true, cx);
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
                    this.close_menu_popup(true, cx);
                    this.exit_app(main_win, cx);
                });
            })
            .detach();
        });

        let menu_zoom = self.current_menu_zoom_state();
        let animations_enabled = self.settings.animations;
        self.menu_popup_open_gen = self.menu_popup_open_gen.wrapping_add(1);
        let open_gen = self.menu_popup_open_gen;
        self.menu_popup_opening = true;
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    MenuPopupView::new(
                        palette,
                        language,
                        menu_zoom,
                        new_window_hint,
                        new_anonymous_window_hint,
                        close_window_hint,
                        history_hint,
                        downloads_hint,
                        settings_hint,
                        restart_hint,
                        exit_hint,
                        customizing_toolbar,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        on_new_window,
                        on_new_anonymous_window,
                        on_zoom_out,
                        on_zoom_in,
                        on_zoom_reset,
                        on_close_window,
                        on_toggle_customize,
                        on_open_history,
                        on_open_downloads,
                        on_open_settings,
                        on_open_about,
                        on_restart,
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
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.menu_popup_open_gen != open_gen {
                        view.menu_popup_opening = false;
                        should_close = true;
                        return;
                    }
                    view.menu_popup_opening = false;
                    view.menu_window = Some(handle);
                    view.menu_popup_hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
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
                let initial_ty = if animations_enabled {
                    target_y_px - (crate::dialogs::MENU_POPUP_SLIDE_OFFSET_PX * sf).round() as i32
                } else {
                    target_y_px
                };
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_x_px,
                    initial_ty,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_x_px, target_y_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, bg_test);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.menu_popup_open_gen == open_gen {
                        view.menu_popup_opening = false;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open menu popup");
            }
        })
        .detach();
    }
}
