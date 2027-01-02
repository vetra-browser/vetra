mod main_menu;
mod nav_history;
mod tab_menu;

use super::{
    App, Bounds, BrowserEvent, Context, Duration, Instant, PanelEdge, Pixels, VetraWindow, Window,
    WindowHandle, any_mouse_button_down, capture_cursor_screen_pos, is_background_test_mode,
    is_point_inside_hwnd_rect, make_popup_hwnd_clickthrough, remove_gpui_window_cleanly,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::window) enum PopupCloseDisposition<W> {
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

pub(in crate::window) fn advance_popup_close_slots<W: Copy>(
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
    pub(in crate::window) fn resolve_main_window_handle(
        &self,
        window: &Window,
    ) -> Option<WindowHandle<Self>> {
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

    pub(in crate::window) fn is_popup_window_open<V: 'static>(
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

    pub(in crate::window) fn close_popup_window<V: 'static>(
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

    pub(in crate::window) fn is_menu_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.main_menu.opening, self.main_menu.window, cx)
    }

    pub(in crate::window) fn is_tab_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.tab_context_menu.opening,
            self.tab_context_menu.window,
            cx,
        )
    }

    pub(in crate::window) fn is_nav_history_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.nav_history.opening, self.nav_history.window, cx)
    }

    pub(in crate::window) fn is_toolbar_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.toolbar.context_menu_opening,
            self.toolbar.context_menu_window,
            cx,
        )
    }

    pub(in crate::window) fn is_widget_popover_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.widget_popover.opening, self.widget_popover.window, cx)
    }

    pub(in crate::window) fn is_tab_submenu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.tab_context_menu.submenu_opening,
            self.tab_context_menu.submenu_window,
            cx,
        )
    }

    pub(in crate::window) fn is_any_popup_menu_open(&self, cx: &App) -> bool {
        self.is_menu_popup_open(cx)
            || self.is_downloads_popup_open(cx)
            || self.is_extensions_popup_open(cx)
            || self.is_extension_action_popup_open(cx)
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

    pub(in crate::window) fn close_menu_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn close_tab_submenu_immediate(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn close_tab_submenu(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::window) fn close_tab_context_menu(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::window) fn close_nav_history_menu(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::window) fn close_toolbar_context_menu(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::window) fn close_widget_popover(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::window) fn close_all_popup_menus(&mut self, cx: &mut Context<Self>) {
        self.close_all_popup_menus_inner(true, cx);
    }

    pub(in crate::window) fn dismiss_all_popup_menus(&mut self, cx: &mut Context<Self>) {
        self.close_all_popup_menus_inner(false, cx);
    }

    pub(in crate::window) fn dismiss_popup_menus_on_owner_deactivation(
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

    pub(in crate::window) fn close_all_popup_menus_inner(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
        self.close_confirm.popup_dismiss_watcher_gen =
            self.close_confirm.popup_dismiss_watcher_gen.wrapping_add(1);
        self.close_confirm.active_popup_hwnds.clear();
        self.close_menu_popup(immediate, cx);
        self.close_downloads_popup(immediate, cx);
        self.close_extensions_popup(immediate, cx);
        self.close_extension_action_popup(immediate, cx);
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

    pub(in crate::window) fn dismiss_all_popup_menus_from_outside_click(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        if self.is_menu_popup_open(cx) {
            self.main_menu.closed_at = Some(now);
        }
        if self.is_downloads_popup_open(cx) {
            self.downloads_popup.closed_at = Some(now);
        }
        if self.is_extensions_popup_open(cx) {
            self.extensions.popup.closed_at = Some(now);
        }
        if self.is_extension_action_popup_open(cx) {
            self.extensions.action_popup.closed_at = Some(now);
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

    pub(in crate::window) fn spawn_popup_dismiss_watcher(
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

    pub(in crate::window) fn update_pointer_near_top(&mut self, near_top: bool) -> bool {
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
}

#[derive(Clone, Copy)]
pub(in crate::window) struct ScreenAreaPx {
    pub(in crate::window) left: i32,
    pub(in crate::window) top: i32,
    pub(in crate::window) right: i32,
    pub(in crate::window) bottom: i32,
}

impl ScreenAreaPx {
    pub(in crate::window) fn from_bounds(bounds: Bounds<Pixels>, scale: f32) -> Self {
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

pub(in crate::window) fn initial_popup_slide_y(
    target_y_px: i32,
    sf: f32,
    animations_enabled: bool,
) -> i32 {
    if animations_enabled {
        target_y_px
            - vetra_core::num::f32_to_i32((crate::dialogs::MENU_POPUP_SLIDE_OFFSET_PX * sf).round())
    } else {
        target_y_px
    }
}
