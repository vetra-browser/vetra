use super::*;
use crate::dialogs::{
    FIND_BAR_HEIGHT_PX, FIND_BAR_LEFT_MARGIN_PX, FIND_BAR_RIGHT_MARGIN_PX,
    FIND_BAR_SLIDE_OFFSET_PX, FIND_BAR_TOP_MARGIN_PX, FIND_BAR_WIDTH_PX, FindBarCallbacks,
    FindBarMatchState, FindBarOpenProps, FindBarPopupView, FindBarShortcutHints,
    FindBarTabSnapshot, FindBarTooltipHover,
};
use vetra_core::TextInputState;

#[derive(Debug, Clone, Default)]
pub(super) struct FindBarTabState {
    pub(super) is_open: bool,
    pub(super) query: String,
    pub(super) matches: FindBarMatchState,
    pub(super) last_selection_rect: Option<(i32, i32, i32, i32)>,
    pub(super) input_snapshot: Option<TextInputState>,
}

#[derive(Clone, Copy)]
struct PendingFindBarAttach {
    tab_id: TabId,
    open_gen: u64,
    parent_hwnd_raw: usize,
    geom: FindBarGeometry,
    focus_on_open: bool,
    animations_enabled: bool,
    bg_test: bool,
}

#[derive(Default)]
pub(super) struct FindBarUiState {
    pub(super) by_tab: HashMap<TabId, FindBarTabState>,
    pub(super) last_query: String,
    pub(super) displayed_tab: Option<TabId>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<FindBarPopupView>>,
    pub(super) hwnd: usize,
    pub(super) pending_paint_flush: Arc<AtomicBool>,
    pub(super) last_anchor: Option<(i32, i32, f32)>,
    pub(super) closing_window: Option<WindowHandle<FindBarPopupView>>,
    pub(super) closing_hwnd: usize,
}

#[derive(Debug, Clone, Copy)]
struct FindBarGeometry {
    local_x: f32,
    local_y: f32,
    target_x_px: i32,
    target_y_px: i32,
    scale_factor: f32,
}

/// Checks whether a floating find bar placed at `bar_local_x` overlaps `selection_rect`
/// (in viewport-relative DIPs) with an `8px` breathing margin.
fn find_bar_overlaps_selection(
    bar_local_x: f32,
    clamped_left: f32,
    selection_rect: (i32, i32, i32, i32),
) -> bool {
    let (rx, ry, rw, rh) = selection_rect;
    let bar_vp_left = (bar_local_x - clamped_left).max(0.0);
    let bar_vp_right = bar_vp_left + FIND_BAR_WIDTH_PX;
    let bar_vp_top = FIND_BAR_TOP_MARGIN_PX;
    let bar_vp_bottom = bar_vp_top + FIND_BAR_HEIGHT_PX;

    let sel_left = vetra_core::num::i32_to_f32(rx);
    let sel_top = vetra_core::num::i32_to_f32(ry);
    let sel_right = sel_left + vetra_core::num::i32_to_f32(rw);
    let sel_bottom = sel_top + vetra_core::num::i32_to_f32(rh);

    sel_right > bar_vp_left - 8.0
        && sel_left < bar_vp_right + 8.0
        && sel_bottom > bar_vp_top - 8.0
        && sel_top < bar_vp_bottom + 8.0
}

/// Computes the logical `(x, y)` origin of the floating find bar inside the browser window's
/// client area according to `position`, keeping clear of Chromium's right-edge Fluent scrollbar
/// and horizontally dodging aside when the active match `selection_rect` (viewport DIPs) would be
/// covered.
pub(super) fn compute_find_bar_local_origin(
    vp_w: f32,
    chrome_bottom: f32,
    left_edge: f32,
    right_edge: f32,
    position: vetra_core::FindBarPosition,
    selection_rect: Option<(i32, i32, i32, i32)>,
) -> (f32, f32) {
    let clamped_left = left_edge.max(0.0);
    let clamped_right = right_edge.min(vp_w).max(clamped_left + 1.0);
    let local_y = chrome_bottom.max(0.0) + FIND_BAR_TOP_MARGIN_PX;
    let right_x =
        (clamped_right - FIND_BAR_WIDTH_PX - FIND_BAR_RIGHT_MARGIN_PX).max(clamped_left + 8.0);
    let left_x = (clamped_left + FIND_BAR_LEFT_MARGIN_PX).min(right_x);
    let center_x = (clamped_left + ((clamped_right - clamped_left - FIND_BAR_WIDTH_PX) * 0.5))
        .clamp(clamped_left + 8.0, right_x);

    let primary_x = match position {
        vetra_core::FindBarPosition::TopLeft => left_x,
        vetra_core::FindBarPosition::TopCenter => center_x,
        vetra_core::FindBarPosition::TopRight => right_x,
    };

    if let Some(sel) = selection_rect
        && find_bar_overlaps_selection(primary_x, clamped_left, sel)
    {
        let has_opposite_room = left_x + FIND_BAR_WIDTH_PX + 16.0 < right_x;
        let fallbacks: &[f32] = match position {
            vetra_core::FindBarPosition::TopRight if has_opposite_room => &[left_x],
            vetra_core::FindBarPosition::TopLeft if has_opposite_room => &[right_x],
            vetra_core::FindBarPosition::TopCenter => &[right_x, left_x],
            _ => &[],
        };
        for &candidate in fallbacks {
            if (candidate - primary_x).abs() >= 16.0
                && !find_bar_overlaps_selection(candidate, clamped_left, sel)
            {
                return (candidate, local_y);
            }
        }
    }

    (primary_x, local_y)
}

/// Returns `true` when triggering find-in-page while the bar is already open should close it
/// instead of focusing and selecting the existing query.
const fn should_close_open_find_bar_on_trigger(
    from_shortcut: bool,
    toggle_on_shortcut: bool,
) -> bool {
    from_shortcut && toggle_on_shortcut
}

impl VetraWindow {
    pub(super) fn can_find_in_active_tab(&self) -> bool {
        if self.active_web_tab_id().is_some() {
            return true;
        }
        self.state
            .active_tab()
            .and_then(vetra_core::Tab::internal_page)
            .is_some_and(|page| {
                matches!(
                    page,
                    InternalPage::Settings(_)
                        | InternalPage::Bookmarks(_)
                        | InternalPage::History
                        | InternalPage::Downloads
                        | InternalPage::Extensions
                )
            })
    }

    pub(super) fn find_bar_shortcut_hints(&self) -> FindBarShortcutHints {
        FindBarShortcutHints {
            prev: self.chrome_tooltip_shortcut_hint(ShortcutAction::FindPrevious),
            next: self.chrome_tooltip_shortcut_hint(ShortcutAction::FindNext),
        }
    }

    pub(super) fn is_find_bar_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.find_bar.opening, self.find_bar.window, cx)
    }

    pub(super) fn trigger_find_in_page(
        &mut self,
        from_shortcut: bool,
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
            self.focus_active_internal_page_search(window, cx);
            return;
        }

        let Some(tab_id) = self.active_web_tab_id() else {
            return;
        };

        self.dismiss_all_popup_menus(cx);
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        if self.address.focused {
            self.address.blur();
            self.close_address_suggestions(false, cx);
        }
        self.sync_engine_keyboard_focus_claim();

        let already_open_and_displayed =
            self.find_bar.by_tab.get(&tab_id).is_some_and(|s| s.is_open)
                && self.find_bar.displayed_tab == Some(tab_id)
                && (self.find_bar.window.is_some() || self.find_bar.opening);

        if already_open_and_displayed {
            if should_close_open_find_bar_on_trigger(
                from_shortcut,
                self.settings.find_in_page_toggle_on_shortcut,
            ) {
                self.close_active_find_bar(true, cx);
                return;
            }
            if self.find_bar.window.is_some() {
                self.focus_open_find_bar(cx);
            }
            return;
        }

        let mut query_to_search: Option<String> = None;
        let entry = self.find_bar.by_tab.entry(tab_id).or_default();
        if !entry.is_open {
            entry.is_open = true;
            if entry.query.is_empty() && !self.find_bar.last_query.is_empty() {
                entry.query.clone_from(&self.find_bar.last_query);
            }
            entry.input_snapshot = None;
            entry.matches = FindBarMatchState::default();
            entry.last_selection_rect = None;
            if !entry.query.is_empty() {
                query_to_search = Some(entry.query.clone());
            }
        }
        if let Some(q) = query_to_search {
            let _ = self.engine.find_in_page(tab_id, &q, true, false, false);
        }

        self.sync_find_bar_for_active_tab_inner(true, true, window, cx);
        cx.notify();
    }

    pub(super) fn step_find_in_page(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_id) = self.active_web_tab_id() else {
            return;
        };

        let existing_open_query = self
            .find_bar
            .by_tab
            .get(&tab_id)
            .filter(|s| s.is_open && !s.query.is_empty())
            .map(|s| s.query.clone());

        if let Some(query) = existing_open_query {
            let _ = self
                .engine
                .find_in_page(tab_id, &query, forward, false, true);
            if self.find_bar.displayed_tab != Some(tab_id) || self.find_bar.window.is_none() {
                self.sync_find_bar_for_active_tab_inner(false, false, window, cx);
            }
            return;
        }

        if !self.find_bar.last_query.is_empty() {
            let query = self.find_bar.last_query.clone();
            let entry = self.find_bar.by_tab.entry(tab_id).or_default();
            entry.is_open = true;
            entry.query.clone_from(&query);
            entry.input_snapshot = None;
            entry.matches = FindBarMatchState::default();
            entry.last_selection_rect = None;
            let _ = self
                .engine
                .find_in_page(tab_id, &query, forward, false, false);
            self.sync_find_bar_for_active_tab_inner(true, true, window, cx);
            cx.notify();
            return;
        }

        self.trigger_find_in_page(false, window, cx);
    }

    pub(super) fn handle_find_bar_query_changed(
        &mut self,
        tab_id: TabId,
        query: &str,
        cx: &mut Context<Self>,
    ) {
        if self.active_web_tab_id() != Some(tab_id) {
            return;
        }
        let entry = self.find_bar.by_tab.entry(tab_id).or_default();
        if !entry.is_open {
            return;
        }
        entry.query = query.to_string();
        entry.input_snapshot = None;
        if query.is_empty() {
            entry.matches = FindBarMatchState::default();
            entry.last_selection_rect = None;
            let _ = self.engine.stop_finding(tab_id, true);
        } else {
            self.find_bar.last_query = query.to_string();
            let _ = self.engine.find_in_page(tab_id, query, true, false, false);
        }
        cx.notify();
    }

    pub(super) fn close_active_find_bar(
        &mut self,
        return_focus_to_owner: bool,
        cx: &mut Context<Self>,
    ) {
        let target_tab = self
            .find_bar
            .displayed_tab
            .or_else(|| self.active_web_tab_id());
        if let Some(tab_id) = target_tab {
            if let Some(entry) = self.find_bar.by_tab.get_mut(&tab_id) {
                entry.is_open = false;
                entry.matches = FindBarMatchState::default();
                entry.last_selection_rect = None;
                entry.input_snapshot = None;
            }
            if self.is_live_attached_web_tab(tab_id) {
                let _ = self.engine.stop_finding(tab_id, false);
            }
        }
        self.dismiss_find_bar_popup(false, false, return_focus_to_owner, cx);
        cx.notify();
    }

    pub(super) fn clear_find_bar_for_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let was_open = self
            .find_bar
            .by_tab
            .remove(&tab_id)
            .is_some_and(|s| s.is_open);
        if was_open && self.is_live_attached_web_tab(tab_id) {
            let _ = self.engine.stop_finding(tab_id, true);
        }
        if self.find_bar.displayed_tab == Some(tab_id) {
            self.dismiss_find_bar_popup(false, false, false, cx);
        }
    }

    pub(super) fn handle_engine_find_result(
        &mut self,
        tab_id: TabId,
        matches: FindBarMatchState,
        selection_rect: Option<(i32, i32, i32, i32)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let should_sync_anchor = {
            let Some(entry) = self.find_bar.by_tab.get_mut(&tab_id) else {
                return false;
            };
            if !entry.is_open || entry.query.is_empty() {
                return false;
            }
            entry.matches = matches;
            let rect_changed = entry.last_selection_rect != selection_rect;
            entry.last_selection_rect = selection_rect;
            rect_changed && matches.final_update
        };

        if self.find_bar.displayed_tab == Some(tab_id)
            && let Some(handle) = self.find_bar.window
        {
            let _ = handle.update(cx, |view, win, cx| {
                view.set_match_state(matches, cx);
                win.refresh();
            });
            self.find_bar
                .pending_paint_flush
                .store(true, Ordering::Release);
            if should_sync_anchor {
                self.sync_open_find_bar_geometry(selection_rect, window, cx);
            }
        }
        false
    }

    pub(super) fn focus_open_find_bar(&self, cx: &mut Context<Self>) {
        let Some(handle) = self.find_bar.window else {
            return;
        };
        let popup_hwnd = self.find_bar.hwnd;
        let bg_test = is_background_test_mode();
        let alive = handle
            .update(cx, |view, win, cx| {
                view.focus_and_select_all(win, cx);
                win.refresh();
            })
            .is_ok();
        if alive && popup_hwnd != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    focus_owned_modal_dialog_hwnd(popup_hwnd, bg_test);
                })
                .detach();
        }
    }

    fn save_displayed_find_bar_snapshot(&mut self, cx: &App) {
        let Some(tab_id) = self.find_bar.displayed_tab else {
            return;
        };
        let Some(handle) = self.find_bar.window else {
            return;
        };
        let Ok(snapshot) = handle.read_with(cx, |view, _| view.snapshot_input_state()) else {
            return;
        };
        if let Some(entry) = self.find_bar.by_tab.get_mut(&tab_id) {
            entry.query = snapshot.text().to_string();
            entry.input_snapshot = Some(snapshot);
        }
    }

    fn compute_find_bar_geometry(
        &self,
        selection_rect: Option<(i32, i32, i32, i32)>,
        window: &Window,
    ) -> FindBarGeometry {
        let parent_hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                raw_window_hwnd_usize(window)
            }
        };
        let scale_factor = window.scale_factor();
        let safe_scale = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        let parent_bounds = window.bounds();
        let vp_w = f32::from(
            query_hwnd_client_logical_size(parent_hwnd_raw, safe_scale)
                .unwrap_or_else(|| window.viewport_size())
                .width,
        );
        let is_fs = self.is_fullscreen() || window.is_fullscreen();
        let chrome_bottom = if is_fs {
            0.0
        } else {
            (*self.chrome_metrics.expanded_chrome_bottom_y.borrow()).max(0.0)
        };
        let left_edge = if is_fs {
            0.0
        } else {
            (*self.chrome_metrics.left_chrome_right_x.borrow()).unwrap_or(0.0)
        };
        let right_edge = if is_fs {
            vp_w
        } else {
            (*self.chrome_metrics.right_chrome_left_x.borrow()).unwrap_or(vp_w)
        };
        let (local_x, local_y) = compute_find_bar_local_origin(
            vp_w,
            chrome_bottom,
            left_edge,
            right_edge,
            self.settings.find_bar_position,
            selection_rect,
        );
        let (target_left_px, target_top_px) =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, safe_scale).unwrap_or((
                vetra_core::num::f32_to_i32(
                    (f32::from(parent_bounds.origin.x + px(local_x)) * safe_scale).round(),
                ),
                vetra_core::num::f32_to_i32(
                    (f32::from(parent_bounds.origin.y + px(local_y)) * safe_scale).round(),
                ),
            ));
        FindBarGeometry {
            local_x,
            local_y,
            target_x_px: target_left_px,
            target_y_px: target_top_px,
            scale_factor: safe_scale,
        }
    }

    fn sync_open_find_bar_geometry(
        &mut self,
        selection_rect: Option<(i32, i32, i32, i32)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.find_bar.window else {
            return;
        };
        let geom = self.compute_find_bar_geometry(selection_rect, window);
        let anchor = (geom.target_x_px, geom.target_y_px, geom.scale_factor);
        let anchor_changed = self.find_bar.last_anchor.is_none_or(|prev| {
            prev.0 != anchor.0 || prev.1 != anchor.1 || (prev.2 - anchor.2).abs() > 0.001
        });
        if !anchor_changed {
            return;
        }
        self.find_bar.last_anchor = Some(anchor);
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let popup_hwnd = self.find_bar.hwnd;
        if owner_hwnd_raw != 0 && popup_hwnd != 0 && !self.toolbar.customize_active {
            let w_px = vetra_core::num::f32_to_i32(
                (FIND_BAR_WIDTH_PX * geom.scale_factor).round().max(1.0),
            );
            let h_px = vetra_core::num::f32_to_i32(
                (FIND_BAR_HEIGHT_PX * geom.scale_factor).round().max(1.0),
            );
            stage_customize_overlay_sync(StagedCustomizeOverlaySync {
                owner_hwnd_raw,
                bar_hwnd_raw: popup_hwnd,
                bar_rect_px: Some((geom.target_x_px, geom.target_y_px, w_px, h_px)),
                scrim_hwnd_raw: 0,
                scrim_update: None,
                background_test: is_background_test_mode(),
            });
        }
        let _ = handle.update(cx, |view, win, cx| {
            view.sync_anchor(geom.target_x_px, geom.target_y_px, geom.scale_factor, cx);
            win.refresh();
        });
    }

    pub(super) fn sync_find_bar_for_active_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_find_bar_for_active_tab_inner(false, false, window, cx);
    }

    fn sync_find_bar_for_active_tab_inner(
        &mut self,
        select_all: bool,
        focus_on_open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find_bar.by_tab.retain(|tab_id, _| {
            self.state.tabs.iter().any(|t| {
                t.id == *tab_id && !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded
            })
        });

        let window_minimized = is_hwnd_minimized(self.window_hwnd.load(Ordering::Relaxed));
        let blocked_by_window_mode = window_minimized
            || self.toolbar.customize_active
            || self.close_confirm.opening
            || self.close_confirm.window.is_some()
            || self.js_dialogs.opening
            || self.js_dialogs.window.is_some();

        let desired = if blocked_by_window_mode {
            None
        } else {
            self.active_web_tab_id().and_then(|tab_id| {
                self.find_bar
                    .by_tab
                    .get(&tab_id)
                    .filter(|s| s.is_open)
                    .map(|s| (tab_id, s.clone()))
            })
        };

        match desired {
            Some((tab_id, state)) => {
                if self.find_bar.displayed_tab == Some(tab_id) {
                    if self.find_bar.opening {
                        return;
                    }
                    if self.find_bar.window.is_some() {
                        self.sync_open_find_bar_geometry(state.last_selection_rect, window, cx);
                        return;
                    }
                }
                if let Some(existing) = self.find_bar.window {
                    self.save_displayed_find_bar_snapshot(cx);
                    self.find_bar.displayed_tab = Some(tab_id);
                    let geom = self.compute_find_bar_geometry(state.last_selection_rect, window);
                    self.find_bar.last_anchor =
                        Some((geom.target_x_px, geom.target_y_px, geom.scale_factor));
                    let popup_hwnd = self.find_bar.hwnd;
                    let bg_test = is_background_test_mode();
                    let _ = existing.update(cx, |view, win, cx| {
                        view.replace_tab_state(
                            FindBarTabSnapshot {
                                query: state.query,
                                saved_input: state.input_snapshot,
                                matches: state.matches,
                            },
                            select_all,
                            focus_on_open,
                            win,
                            cx,
                        );
                        view.sync_anchor(geom.target_x_px, geom.target_y_px, geom.scale_factor, cx);
                        win.refresh();
                    });
                    if focus_on_open && popup_hwnd != 0 {
                        cx.foreground_executor()
                            .spawn(async move {
                                focus_owned_modal_dialog_hwnd(popup_hwnd, bg_test);
                            })
                            .detach();
                    }
                    return;
                }
                self.open_find_bar_popup(tab_id, state, select_all, focus_on_open, window, cx);
            }
            None => {
                if self.find_bar.displayed_tab.is_some()
                    || self.find_bar.opening
                    || self.find_bar.window.is_some()
                {
                    self.dismiss_find_bar_popup(window_minimized, true, false, cx);
                }
            }
        }
    }

    fn build_find_bar_callbacks(window: &Window, cx: &Context<Self>) -> FindBarCallbacks {
        let weak_query = cx.entity().downgrade();
        let on_query_changed = Rc::new(move |query: String, app: &mut App| {
            let _ = weak_query.update(app, |this, cx| {
                if let Some(tab_id) = this.find_bar.displayed_tab {
                    this.handle_find_bar_query_changed(tab_id, &query, cx);
                }
            });
        });

        let main_handle_step = Window::window_handle(window).downcast::<VetraWindow>();
        let on_step = Rc::new(move |forward: bool, app: &mut App| {
            let Some(handle) = main_handle_step else {
                return;
            };
            let _ = handle.update(app, |this, main_win, cx| {
                this.step_find_in_page(forward, main_win, cx);
            });
        });

        let weak_close = cx.entity().downgrade();
        let on_close = Rc::new(move |app: &mut App| {
            let weak = weak_close.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_active_find_bar(true, cx);
                });
            })
            .detach();
        });

        let main_handle_sc = Window::window_handle(window).downcast::<VetraWindow>();
        let on_shortcut = Rc::new(move |shortcut: String, app: &mut App| {
            let Some(handle) = main_handle_sc else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = handle.update(cx, |this, main_win, cx| {
                    if this.handle_browser_shortcut(&shortcut, main_win, cx) {
                        cx.notify();
                    }
                });
            })
            .detach();
        });

        let main_handle_close_win = Window::window_handle(window).downcast::<VetraWindow>();
        let on_close_window = Rc::new(move |app: &mut App| {
            let Some(handle) = main_handle_close_win else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = handle.update(cx, |this, main_win, cx| {
                    if this.handle_window_close_requested(main_win, cx) {
                        remove_gpui_window_cleanly(main_win);
                    }
                });
            })
            .detach();
        });

        let main_handle_tip = Window::window_handle(window).downcast::<VetraWindow>();
        let on_tooltip_hover = Rc::new(move |hover: FindBarTooltipHover, app: &mut App| {
            let Some(handle) = main_handle_tip else {
                return;
            };
            let _ = handle.update(app, |this, main_win, cx| {
                this.set_chrome_tooltip_hover_for_hwnd(
                    &hover.key,
                    hover.hovered,
                    hover.label,
                    hover.shortcut,
                    hover.anchor_bounds,
                    hover.anchor_hwnd,
                    main_win,
                    cx,
                );
            });
        });

        FindBarCallbacks {
            query_changed: on_query_changed,
            step: on_step,
            close: on_close,
            shortcut: on_shortcut,
            close_window: on_close_window,
            tooltip_hover: on_tooltip_hover,
        }
    }

    fn attach_find_bar_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<FindBarPopupView>>>,
        pending: PendingFindBarAttach,
        cx: &mut Context<Self>,
    ) {
        let PendingFindBarAttach {
            tab_id,
            open_gen,
            parent_hwnd_raw,
            geom,
            focus_on_open,
            animations_enabled,
            bg_test,
        } = pending;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, geom.scale_factor));
                let mut should_close = false;
                let mut latest_matches = None;
                let _ = this.update(cx, |view, cx| {
                    if view.find_bar.open_gen != open_gen
                        || view.find_bar.displayed_tab != Some(tab_id)
                    {
                        view.find_bar.opening = false;
                        should_close = true;
                        return;
                    }
                    view.find_bar.opening = false;
                    view.find_bar.window = Some(handle);
                    view.find_bar.hwnd = popup_hwnd;
                    latest_matches = view.find_bar.by_tab.get(&tab_id).map(|s| s.matches);
                    cx.notify();
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let initial_y = if animations_enabled {
                    geom.target_y_px
                        - vetra_core::num::f32_to_i32((FIND_BAR_SLIDE_OFFSET_PX * sf).round())
                } else {
                    geom.target_y_px
                };
                configure_owned_modal_dialog_hwnd(
                    popup_hwnd,
                    parent_hwnd_raw,
                    geom.target_x_px,
                    initial_y,
                    FIND_BAR_WIDTH_PX,
                    FIND_BAR_HEIGHT_PX,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    if let Some(m) = latest_matches {
                        view.set_match_state(m, cx);
                    }
                    view.begin_enter(popup_hwnd, geom.target_x_px, geom.target_y_px, sf, cx);
                    win.refresh();
                });
                let should_focus = focus_on_open && is_app_foreground_on_current_thread();
                show_owned_tab_modal_dialog_hwnd(popup_hwnd, should_focus, bg_test);
            }
            Err(err) => {
                warn!(%err, "Failed to open find bar popup");
                let _ = this.update(cx, |view, cx| {
                    if view.find_bar.open_gen == open_gen {
                        view.find_bar.opening = false;
                        view.find_bar.displayed_tab = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn open_find_bar_popup(
        &mut self,
        tab_id: TabId,
        state: FindBarTabState,
        select_all: bool,
        focus_on_open: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let geom = self.compute_find_bar_geometry(state.last_selection_rect, window);
        let parent_bounds = window.bounds();
        let popup_bounds = bounds(
            point(
                parent_bounds.origin.x + px(geom.local_x),
                parent_bounds.origin.y + px(geom.local_y),
            ),
            size(px(FIND_BAR_WIDTH_PX), px(FIND_BAR_HEIGHT_PX)),
        );
        let display_id = window.display(cx).map(|d| d.id());
        let parent_hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                raw_window_hwnd_usize(window)
            }
        };

        let callbacks = Self::build_find_bar_callbacks(window, cx);
        let animations_enabled = self.settings.animations;
        let bg_test = is_background_test_mode();
        let open_props = FindBarOpenProps {
            palette: self.ui_palette(),
            language: self.settings.language,
            shortcut_hints: self.find_bar_shortcut_hints(),
            snapshot: FindBarTabSnapshot {
                query: state.query,
                saved_input: state.input_snapshot,
                matches: state.matches,
            },
            select_all,
            animations_enabled,
        };

        self.find_bar.open_gen = self.find_bar.open_gen.wrapping_add(1);
        let open_gen = self.find_bar.open_gen;
        self.find_bar.opening = true;
        self.find_bar.displayed_tab = Some(tab_id);
        self.find_bar.last_anchor = Some((geom.target_x_px, geom.target_y_px, geom.scale_factor));
        self.bump_animation_pacing();

        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-find-bar", false, display_id),
            move |win, cx| cx.new(|cx| FindBarPopupView::new(open_props, callbacks, win, cx)),
        );

        Self::attach_find_bar_window(
            open_task,
            PendingFindBarAttach {
                tab_id,
                open_gen,
                parent_hwnd_raw,
                geom,
                focus_on_open,
                animations_enabled,
                bg_test,
            },
            cx,
        );
    }

    pub(super) fn dismiss_find_bar_popup(
        &mut self,
        immediate: bool,
        save_snapshot: bool,
        return_focus_to_owner: bool,
        cx: &mut Context<Self>,
    ) {
        if save_snapshot {
            self.save_displayed_find_bar_snapshot(cx);
        }
        self.find_bar.open_gen = self.find_bar.open_gen.wrapping_add(1);
        self.find_bar.opening = false;
        self.find_bar.displayed_tab = None;
        self.find_bar.last_anchor = None;

        let closing_hwnd = self.find_bar.hwnd;
        if self
            .chrome_tooltip
            .hovered
            .as_ref()
            .is_some_and(|spec| spec.key.starts_with("find-bar-"))
        {
            self.close_chrome_tooltip(immediate, cx);
        }
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        if parent_hwnd_raw != 0 && !self.toolbar.customize_active {
            clear_staged_customize_overlay_sync(parent_hwnd_raw);
        }
        let bg_test = is_background_test_mode();

        let disposition = advance_popup_close_slots(
            &mut self.find_bar.window,
            &mut self.find_bar.hwnd,
            &mut self.find_bar.closing_window,
            &mut self.find_bar.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations,
        );
        if return_focus_to_owner && parent_hwnd_raw != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    prepare_tab_modal_exit_hwnds(parent_hwnd_raw, 0, closing_hwnd, true, bg_test);
                })
                .detach();
        }
        self.finish_popup_close_disposition(
            disposition,
            Some(closing_hwnd),
            false,
            |view, closing| {
                if view.find_bar.closing_window == Some(closing) {
                    view.find_bar.closing_window = None;
                    view.find_bar.closing_hwnd = 0;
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

    pub(super) fn close_find_bar_immediately(&mut self, cx: &mut Context<Self>) {
        self.dismiss_find_bar_popup(true, false, false, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_bar_origin_anchors_top_left_center_and_right_clearing_side_panels() {
        use vetra_core::FindBarPosition;

        let (x_right, y) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopRight,
            None,
        );
        assert_eq!(
            x_right,
            1280.0 - FIND_BAR_WIDTH_PX - FIND_BAR_RIGHT_MARGIN_PX
        );
        assert_eq!(y, 76.0 + FIND_BAR_TOP_MARGIN_PX);

        let (x_left, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopLeft,
            None,
        );
        assert_eq!(x_left, FIND_BAR_LEFT_MARGIN_PX);

        let (x_center, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopCenter,
            None,
        );
        assert_eq!(x_center, (1280.0 - FIND_BAR_WIDTH_PX) * 0.5);

        let (x_side_right, y_side) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1020.0,
            FindBarPosition::TopRight,
            None,
        );
        assert_eq!(
            x_side_right,
            1020.0 - FIND_BAR_WIDTH_PX - FIND_BAR_RIGHT_MARGIN_PX
        );
        assert_eq!(y_side, 76.0 + FIND_BAR_TOP_MARGIN_PX);

        let (x_side_center, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            240.0,
            1280.0,
            FindBarPosition::TopCenter,
            None,
        );
        assert_eq!(x_side_center, 240.0 + (1040.0 - FIND_BAR_WIDTH_PX) * 0.5);

        let (x_side_left, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            240.0,
            1280.0,
            FindBarPosition::TopLeft,
            None,
        );
        assert_eq!(x_side_left, 240.0 + FIND_BAR_LEFT_MARGIN_PX);
    }

    #[test]
    fn find_bar_origin_dodges_horizontally_when_active_match_overlaps_bar() {
        use vetra_core::FindBarPosition;

        let right_x = 1280.0 - FIND_BAR_WIDTH_PX - FIND_BAR_RIGHT_MARGIN_PX;
        let center_x = (1280.0 - FIND_BAR_WIDTH_PX) * 0.5;

        // TopRight overlaps match at X=950 -> dodges left.
        let (x_dodge_left, y_dodge) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopRight,
            Some((950, 20, 60, 18)),
        );
        assert_eq!(x_dodge_left, FIND_BAR_LEFT_MARGIN_PX);
        assert_eq!(y_dodge, 76.0 + FIND_BAR_TOP_MARGIN_PX);

        // TopRight match lower on page does not overlap -> stays on the right.
        let (x_stay_right, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopRight,
            Some((950, 200, 60, 18)),
        );
        assert_eq!(x_stay_right, right_x);

        // TopLeft overlaps match at X=40 -> dodges right.
        let (x_dodge_right, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopLeft,
            Some((40, 20, 60, 18)),
        );
        assert_eq!(x_dodge_right, right_x);

        // TopCenter overlaps match at X=500 -> dodges right; if wide match also hits right, dodges left.
        let (x_center_to_right, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopCenter,
            Some((500, 20, 60, 18)),
        );
        assert_eq!(x_center_to_right, right_x);

        let (x_center_to_left, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopCenter,
            Some((500, 20, 450, 18)),
        );
        assert_eq!(x_center_to_left, FIND_BAR_LEFT_MARGIN_PX);

        // TopCenter match lower on page does not overlap -> stays centered.
        let (x_stay_center, _) = compute_find_bar_local_origin(
            1280.0,
            76.0,
            0.0,
            1280.0,
            FindBarPosition::TopCenter,
            Some((500, 200, 60, 18)),
        );
        assert_eq!(x_stay_center, center_x);
    }

    #[test]
    fn repeat_trigger_only_closes_open_find_bar_when_shortcut_and_setting_enabled() {
        assert!(!should_close_open_find_bar_on_trigger(true, false));
        assert!(!should_close_open_find_bar_on_trigger(false, false));
        assert!(!should_close_open_find_bar_on_trigger(false, true));
        assert!(should_close_open_find_bar_on_trigger(true, true));
    }
}
