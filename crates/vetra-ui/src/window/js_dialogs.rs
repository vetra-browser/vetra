use super::*;
use crate::dialogs::{
    JsDialogActivatedHandler, JsDialogDraft, JsDialogHostCallbacks, JsDialogResponseHandler,
    JsDialogShortcutHandler, JsDialogView, JsDialogWindowCloseHandler,
    resolve_js_dialog_metrics_for_window,
};
use vetra_core::{
    JsDialogLayoutMetrics, JsDialogRequest, JsDialogResponse, compute_js_dialog_local_y,
    is_system_close_window_shortcut,
};

#[derive(Debug, Clone)]
pub(super) struct PendingTabJsDialog {
    pub(super) request: JsDialogRequest,
    pub(super) draft: JsDialogDraft,
}

#[derive(Default)]
pub(super) struct JsDialogUiState {
    pub(super) pending_by_tab: HashMap<TabId, PendingTabJsDialog>,
    pub(super) displayed: Option<(TabId, u64)>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<JsDialogView>>,
    pub(super) hwnd: usize,
    pub(super) scrim_hwnd: usize,
    pub(super) last_scrim_geom: Option<ModalScrimGeometry>,
    pub(super) last_anchor: Option<(i32, i32, i32, i32, f32)>,
    pub(super) closing_window: Option<WindowHandle<JsDialogView>>,
    pub(super) closing_hwnd: usize,
    pub(super) closing_scrim_cell: Option<Rc<Cell<usize>>>,
}

struct TabJsDialogGeometry {
    scrim_geom: ModalScrimGeometry,
    metrics: JsDialogLayoutMetrics,
    local_x: f32,
    local_y: f32,
    target_x_px: i32,
    target_y_px: i32,
    scale_factor: f32,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent Win32 HWND reuse and positioning flags for JS dialog sync"
)]
struct ReusedJsDialogHwndSync<'a> {
    popup_hwnd: usize,
    scrim_hwnd: usize,
    geom: &'a TabJsDialogGeometry,
    y_px: i32,
    scrim_factor: u8,
    reclaimed_closing: bool,
    scrim_moved: bool,
    pos_changed: bool,
    size_changed: bool,
    should_focus_hwnd: bool,
}

impl VetraWindow {
    pub(super) fn has_pending_js_dialog(&self, tab_id: TabId) -> bool {
        self.js_dialogs.pending_by_tab.contains_key(&tab_id)
    }

    pub(super) fn set_js_dialog_chrome_focus_override(&self, active: bool, cx: &mut Context<Self>) {
        if let Some(dlg_win) = self.js_dialogs.window {
            let _ = dlg_win.update(cx, |view, _win, cx| {
                view.set_chrome_focus_override(active, cx);
            });
        }
    }

    pub(super) fn focus_active_js_dialog_if_open(&self, cx: &mut Context<Self>) {
        let Some(dlg_win) = self.js_dialogs.window else {
            return;
        };
        let popup_hwnd = self.js_dialogs.hwnd;
        let bg_test = is_background_test_mode();
        let should_focus_hwnd = is_app_foreground_on_current_thread();
        let alive = dlg_win
            .update(cx, |view, win, cx| {
                view.focus_dialog(win, cx);
                win.refresh();
                cx.notify();
            })
            .is_ok();
        if alive && should_focus_hwnd && popup_hwnd != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    focus_owned_modal_dialog_hwnd(popup_hwnd, bg_test);
                })
                .detach();
        }
    }

    pub(super) fn stash_js_dialog_for_tab_transfer(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) {
        if self
            .js_dialogs
            .displayed
            .is_some_and(|(tid, _)| tid == tab_id)
        {
            self.save_displayed_js_dialog_draft(cx);
            self.dismiss_js_dialog_popup(true, false, false, cx);
        }
        if let Some(entry) = self.js_dialogs.pending_by_tab.remove(&tab_id) {
            self.window_hub
                .borrow_mut()
                .transferred_js_dialogs
                .insert(tab_id, entry);
        }
    }

    fn save_displayed_js_dialog_draft(&mut self, cx: &App) {
        let Some((tab_id, req_id)) = self.js_dialogs.displayed else {
            return;
        };
        let Some(handle) = self.js_dialogs.window else {
            return;
        };
        let Ok(draft) = handle.read_with(cx, |view, _| view.snapshot_draft()) else {
            return;
        };
        if let Some(pending) = self.js_dialogs.pending_by_tab.get_mut(&tab_id)
            && pending.request.request_id == req_id
        {
            pending.draft = draft;
        }
    }

    fn take_closing_js_dialog_parts(
        &mut self,
    ) -> (Option<WindowHandle<JsDialogView>>, usize, usize) {
        let win = self.js_dialogs.closing_window.take();
        let hwnd = std::mem::replace(&mut self.js_dialogs.closing_hwnd, 0);
        let scrim = self
            .js_dialogs
            .closing_scrim_cell
            .take()
            .map_or(0, |c| c.replace(0));
        (win, hwnd, scrim)
    }

    pub(super) fn close_js_dialog_immediately(&mut self, cx: &mut Context<Self>) {
        self.js_dialogs.open_gen = self.js_dialogs.open_gen.wrapping_add(1);
        self.js_dialogs.opening = false;
        self.js_dialogs.displayed = None;
        self.js_dialogs.hwnd = 0;
        self.js_dialogs.last_scrim_geom = None;
        self.js_dialogs.last_anchor = None;
        let active_scrim = std::mem::replace(&mut self.js_dialogs.scrim_hwnd, 0);
        let active_win = self.js_dialogs.window.take();
        let (closing_win, _closing_hwnd, closing_scrim) = self.take_closing_js_dialog_parts();

        if active_scrim != 0 {
            destroy_dimming_scrim_hwnd(active_scrim);
        }
        if closing_scrim != 0 {
            destroy_dimming_scrim_hwnd(closing_scrim);
        }
        if let Some(existing) = active_win {
            let _ = existing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
        if let Some(closing) = closing_win {
            let _ = closing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn dismiss_js_dialog_popup(
        &mut self,
        immediate: bool,
        save_draft: bool,
        force_owner_focus: bool,
        cx: &mut Context<Self>,
    ) {
        if save_draft {
            self.save_displayed_js_dialog_draft(cx);
        }
        self.js_dialogs.open_gen = self.js_dialogs.open_gen.wrapping_add(1);
        self.js_dialogs.opening = false;
        self.js_dialogs.displayed = None;
        self.js_dialogs.last_scrim_geom = None;
        self.js_dialogs.last_anchor = None;

        let closing_hwnd = std::mem::replace(&mut self.js_dialogs.hwnd, 0);
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scrim_hwnd = std::mem::replace(&mut self.js_dialogs.scrim_hwnd, 0);
        let Some(modal_handle) = self.js_dialogs.window.take() else {
            if scrim_hwnd != 0 {
                cx.foreground_executor()
                    .spawn(async move {
                        destroy_dimming_scrim_hwnd(scrim_hwnd);
                    })
                    .detach();
            }
            return;
        };

        let bg_test = is_background_test_mode();
        let should_animate = !immediate && self.settings.animations && !bg_test;
        let (prev_closing_win, _prev_closing_hwnd, prev_closing_scrim) =
            self.take_closing_js_dialog_parts();
        if let Some(prev) = prev_closing_win {
            let _ = prev.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }

        if !should_animate {
            cx.spawn(async move |_, cx| {
                if prev_closing_scrim != 0 {
                    destroy_dimming_scrim_hwnd(prev_closing_scrim);
                }
                if scrim_hwnd != 0 {
                    destroy_dimming_scrim_hwnd(scrim_hwnd);
                }
                prepare_tab_modal_exit_hwnds(
                    parent_hwnd_raw,
                    0,
                    closing_hwnd,
                    force_owner_focus,
                    bg_test,
                );
                let _ = modal_handle.update(cx, |view, win, _| {
                    view.disarm_exit_callback();
                    remove_gpui_window_cleanly(win);
                });
            })
            .detach();
            return;
        }

        self.spawn_js_dialog_exit(
            modal_handle,
            closing_hwnd,
            parent_hwnd_raw,
            scrim_hwnd,
            prev_closing_scrim,
            force_owner_focus,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "exit helper owns HWND handles needed to animate and tear down tab-modal dialog"
    )]
    fn spawn_js_dialog_exit(
        &mut self,
        modal_handle: WindowHandle<JsDialogView>,
        closing_hwnd: usize,
        parent_hwnd_raw: usize,
        scrim_hwnd: usize,
        prev_closing_scrim: usize,
        force_owner_focus: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let scrim_cell = Rc::new(Cell::new(scrim_hwnd));
        let scrim_cell_for_done = scrim_cell.clone();
        let weak_this = cx.entity().downgrade();
        let on_done: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
            let finished_scrim = scrim_cell_for_done.replace(0);
            let weak = weak_this.clone();
            app.spawn(async move |cx| {
                if finished_scrim != 0 {
                    destroy_dimming_scrim_hwnd(finished_scrim);
                }
                let _ = weak.update(cx, |this, _| {
                    if this
                        .js_dialogs
                        .closing_scrim_cell
                        .as_ref()
                        .is_some_and(|c| c.get() == 0)
                    {
                        this.js_dialogs.closing_scrim_cell = None;
                        this.js_dialogs.closing_window = None;
                        this.js_dialogs.closing_hwnd = 0;
                    }
                });
            })
            .detach();
        });

        let dismiss_gen = self.js_dialogs.open_gen;
        self.js_dialogs.closing_window = Some(modal_handle);
        self.js_dialogs.closing_hwnd = closing_hwnd;
        self.js_dialogs.closing_scrim_cell = Some(scrim_cell.clone());
        self.bump_animation_pacing();

        cx.spawn(async move |this, cx| {
            if prev_closing_scrim != 0 {
                destroy_dimming_scrim_hwnd(prev_closing_scrim);
            }
            let still_closing = this
                .read_with(cx, |view, _| {
                    view.js_dialogs.open_gen == dismiss_gen
                        && view.js_dialogs.closing_window == Some(modal_handle)
                })
                .unwrap_or(false);
            if !still_closing {
                return;
            }
            let (started, popup_hwnd) = modal_handle
                .update(cx, |view, win, cx| {
                    view.begin_exit_animation(scrim_hwnd, on_done, win, cx)
                })
                .unwrap_or((false, 0));

            if started {
                prepare_tab_modal_exit_hwnds(
                    parent_hwnd_raw,
                    scrim_hwnd,
                    popup_hwnd,
                    force_owner_focus,
                    bg_test,
                );
            } else {
                prepare_tab_modal_exit_hwnds(
                    parent_hwnd_raw,
                    0,
                    popup_hwnd,
                    force_owner_focus,
                    bg_test,
                );
                let leftover = scrim_cell.replace(0);
                if leftover != 0 {
                    destroy_dimming_scrim_hwnd(leftover);
                }
                let _ = modal_handle.update(cx, |view, win, _| {
                    view.disarm_exit_callback();
                    remove_gpui_window_cleanly(win);
                });
                let _ = this.update(cx, |view, _| {
                    if view
                        .js_dialogs
                        .closing_scrim_cell
                        .as_ref()
                        .is_some_and(|c| c.get() == 0)
                    {
                        view.js_dialogs.closing_scrim_cell = None;
                        view.js_dialogs.closing_window = None;
                        view.js_dialogs.closing_hwnd = 0;
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn handle_js_dialog_requested(
        &mut self,
        tab_id: TabId,
        request: JsDialogRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.js_dialogs.pending_by_tab.insert(
            tab_id,
            PendingTabJsDialog {
                request,
                draft: JsDialogDraft::default(),
            },
        );
        if self.active_web_tab_id() == Some(tab_id) && self.is_fullscreen() {
            for (tid, will_resize) in self.fullscreen_ui.state.exit_all_for_ui_reveal() {
                let _ = self.engine.exit_fullscreen(tid, will_resize);
            }
            self.sync_window_fullscreen(window, cx);
        }
        self.sync_js_dialog_for_active_tab(window, cx);
    }

    pub(super) fn handle_js_dialog_dismissed(
        &mut self,
        tab_id: TabId,
        request_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .js_dialogs
            .pending_by_tab
            .get(&tab_id)
            .is_some_and(|p| p.request.request_id == request_id)
        {
            self.js_dialogs.pending_by_tab.remove(&tab_id);
        }
        if self.js_dialogs.displayed == Some((tab_id, request_id)) {
            self.dismiss_js_dialog_popup(false, false, false, cx);
        }
        self.sync_js_dialog_for_active_tab(window, cx);
    }

    fn compute_tab_js_dialog_geometry(
        &self,
        request: &JsDialogRequest,
        window: &Window,
    ) -> TabJsDialogGeometry {
        let parent_bounds = window.bounds();
        let parent_vp = window.viewport_size();
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let safe_scale = if parent_scale.is_finite() && parent_scale > 0.01 {
            parent_scale
        } else {
            1.0
        };
        let vp_w = f32::from(parent_vp.width);
        let vp_h = f32::from(parent_vp.height);
        let is_fs = self.is_fullscreen() || window.is_fullscreen();
        let chrome_bottom = if is_fs {
            0.0
        } else {
            (*self.chrome_metrics.expanded_chrome_bottom_y.borrow()).max(0.0)
        };
        let avail_h = (vp_h - chrome_bottom).max(140.0);
        let metrics = resolve_js_dialog_metrics_for_window(
            window,
            request,
            vp_w,
            avail_h,
            self.prefers_overlay_scrollbars,
        );

        let (client_left_px, client_top_px) =
            client_point_to_screen_px(parent_hwnd_raw, 0.0, 0.0, safe_scale).unwrap_or((
                vetra_core::num::f32_to_i32(
                    (f32::from(parent_bounds.origin.x) * safe_scale).round(),
                ),
                vetra_core::num::f32_to_i32(
                    (f32::from(parent_bounds.origin.y) * safe_scale).round(),
                ),
            ));
        let (_, scrim_y_px) =
            client_point_to_screen_px(parent_hwnd_raw, 0.0, chrome_bottom, safe_scale).unwrap_or((
                client_left_px,
                vetra_core::num::f32_to_i32(
                    (f32::from(parent_bounds.origin.y + px(chrome_bottom)) * safe_scale).round(),
                ),
            ));
        let fallback_full_rect = fullscreen_anim::PhysicalRect {
            left: client_left_px,
            top: client_top_px,
            width: vetra_core::num::f32_to_i32((vp_w * safe_scale).round().max(1.0)),
            height: vetra_core::num::f32_to_i32((vp_h * safe_scale).round().max(1.0)),
        };
        let full_scrim_geom = query_modal_scrim_geometry(
            parent_hwnd_raw,
            fallback_full_rect,
            safe_scale,
            self.startup_system_window_frame,
            is_fs,
        );
        let scrim_geom = compute_customize_scrim_geometry(full_scrim_geom, scrim_y_px, None);

        let local_x = ((vp_w - metrics.width_px) * 0.5).max(8.0);
        let local_y = compute_js_dialog_local_y(chrome_bottom, avail_h, metrics.height_px);
        let (target_left_px, target_top_px) =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, safe_scale).unwrap_or((
                vetra_core::num::f32_to_i32(
                    (f32::from(parent_bounds.origin.x + px(local_x)) * safe_scale).round(),
                ),
                vetra_core::num::f32_to_i32(
                    (f32::from(parent_bounds.origin.y + px(local_y)) * safe_scale).round(),
                ),
            ));

        TabJsDialogGeometry {
            scrim_geom,
            metrics,
            local_x,
            local_y,
            target_x_px: target_left_px,
            target_y_px: target_top_px,
            scale_factor: safe_scale,
        }
    }

    fn sync_open_js_dialog_geometry(
        &mut self,
        request: &JsDialogRequest,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(existing) = self.js_dialogs.window else {
            return;
        };
        let geom = self.compute_tab_js_dialog_geometry(request, window);
        let bg_test = is_background_test_mode();
        let scrim_hwnd = self.js_dialogs.scrim_hwnd;
        let scrim_moved = self.js_dialogs.last_scrim_geom != Some(geom.scrim_geom);
        if scrim_moved && scrim_hwnd != 0 {
            self.js_dialogs.last_scrim_geom = Some(geom.scrim_geom);
            let popup_hwnd = self.js_dialogs.hwnd;
            cx.foreground_executor()
                .spawn(async move {
                    present_dimming_scrim_hwnd_below(
                        scrim_hwnd,
                        popup_hwnd,
                        geom.scrim_geom,
                        MODAL_SCRIM_ALPHA,
                        255,
                        bg_test,
                    );
                })
                .detach();
        }
        let anchor = (
            geom.target_x_px,
            geom.target_y_px,
            vetra_core::num::f32_to_i32(geom.metrics.width_px.round()),
            vetra_core::num::f32_to_i32(geom.metrics.height_px.round()),
            geom.scale_factor,
        );
        if scrim_moved || self.js_dialogs.last_anchor != Some(anchor) {
            let size_changed = self.js_dialogs.last_anchor.is_none_or(|prev| {
                prev.2 != anchor.2 || prev.3 != anchor.3 || (prev.4 - anchor.4).abs() > 0.001
            });
            self.js_dialogs.last_anchor = Some(anchor);
            let popup_hwnd = self.js_dialogs.hwnd;
            let metrics = geom.metrics;
            let tx = geom.target_x_px;
            let ty = geom.target_y_px;
            let sf = geom.scale_factor;
            let _ = existing.update(cx, |view, win, cx| {
                view.sync_host_anchor(tx, ty, sf, true, false, metrics, cx);
                win.refresh();
            });
            if size_changed && popup_hwnd != 0 {
                let w_px = vetra_core::num::f32_to_i32((metrics.width_px * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((metrics.height_px * sf).round().max(1.0));
                cx.foreground_executor()
                    .spawn(async move {
                        sync_popup_hwnd_rect(popup_hwnd, tx, ty, w_px, h_px, !bg_test, true);
                    })
                    .detach();
            }
        }
    }

    pub(super) fn sync_js_dialog_for_active_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        {
            let mut hub = self.window_hub.borrow_mut();
            if !hub.transferred_js_dialogs.is_empty() {
                for tab in &self.state.tabs {
                    if let Some(entry) = hub.transferred_js_dialogs.remove(&tab.id) {
                        self.js_dialogs
                            .pending_by_tab
                            .entry(tab.id)
                            .or_insert(entry);
                    }
                }
            }
        }

        self.js_dialogs
            .pending_by_tab
            .retain(|tab_id, _| self.state.tabs.iter().any(|t| t.id == *tab_id));

        let window_minimized = is_hwnd_minimized(self.window_hwnd.load(Ordering::Relaxed));
        let blocked_by_window_mode = window_minimized
            || self.toolbar.customize_active
            || self.close_confirm.opening
            || self.close_confirm.window.is_some();

        let desired = if blocked_by_window_mode {
            None
        } else {
            self.active_web_tab_id().and_then(|tab_id| {
                self.js_dialogs
                    .pending_by_tab
                    .get(&tab_id)
                    .map(|p| (tab_id, p.request.clone(), p.draft.clone()))
            })
        };

        match desired {
            Some((tab_id, req, draft)) => {
                if self.js_dialogs.displayed == Some((tab_id, req.request_id)) {
                    if self.js_dialogs.opening {
                        return;
                    }
                    if self.js_dialogs.window.is_some() {
                        self.sync_open_js_dialog_geometry(&req, window, cx);
                        return;
                    }
                }
                if self.try_reuse_js_dialog_popup(tab_id, req.clone(), draft.clone(), window, cx) {
                    return;
                }
                if self.js_dialogs.displayed.is_some()
                    || self.js_dialogs.opening
                    || self.js_dialogs.window.is_some()
                {
                    self.dismiss_js_dialog_popup(true, true, false, cx);
                }
                self.open_js_dialog_popup(tab_id, req, draft, window, cx);
            }
            None => {
                if self.js_dialogs.displayed.is_some()
                    || self.js_dialogs.opening
                    || self.js_dialogs.window.is_some()
                {
                    self.dismiss_js_dialog_popup(window_minimized, true, false, cx);
                }
            }
        }
    }

    fn build_js_dialog_respond_handler(
        tab_id: TabId,
        request_id: u64,
        cx: &Context<Self>,
    ) -> JsDialogResponseHandler {
        let weak_resp = cx.entity().downgrade();
        Rc::new(move |response: JsDialogResponse, app: &mut App| {
            let weak = weak_resp.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this
                        .js_dialogs
                        .pending_by_tab
                        .get(&tab_id)
                        .is_some_and(|p| p.request.request_id == request_id)
                    {
                        this.js_dialogs.pending_by_tab.remove(&tab_id);
                    }
                    if this.js_dialogs.displayed == Some((tab_id, request_id)) {
                        this.dismiss_js_dialog_popup(false, false, true, cx);
                    }
                    let _ = this.engine.respond_js_dialog(tab_id, request_id, response);
                    cx.notify();
                });
            })
            .detach();
        })
    }

    fn build_js_dialog_host_callbacks(
        tab_id: TabId,
        request_id: u64,
        window: &Window,
        cx: &Context<Self>,
    ) -> JsDialogHostCallbacks {
        let on_respond = Self::build_js_dialog_respond_handler(tab_id, request_id, cx);
        let main_window_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let on_shortcut: JsDialogShortcutHandler =
            Rc::new(move |shortcut: String, app: &mut App| {
                let Some(main_handle) = main_window_handle else {
                    return;
                };
                app.spawn(async move |cx| {
                    let mut focus_owner_hwnd: Option<(usize, usize, bool)> = None;
                    let _ = main_handle.update(cx, |this, win, cx| {
                        if this.handle_browser_shortcut(&shortcut, win, cx) {
                            this.sync_js_dialog_for_active_tab(win, cx);
                            if this.js_dialogs.window.is_none() && !this.js_dialogs.opening {
                                this.focus_handle.focus(win, cx);
                            } else if this.address.focused && this.js_dialogs.window.is_some() {
                                this.set_js_dialog_chrome_focus_override(true, cx);
                                focus_owner_hwnd = Some((
                                    this.window_hwnd.load(Ordering::Relaxed),
                                    this.js_dialogs.hwnd,
                                    is_background_test_mode(),
                                ));
                            }
                            win.refresh();
                            cx.notify();
                        } else if is_system_close_window_shortcut(&shortcut)
                            && this.handle_window_close_requested(win, cx)
                        {
                            remove_gpui_window_cleanly(win);
                        }
                    });
                    if let Some((owner_raw, popup_raw, bg_test)) = focus_owner_hwnd {
                        focus_owner_from_modal_popup_hwnd(owner_raw, popup_raw, bg_test);
                    }
                })
                .detach();
            });
        let on_close_window: JsDialogWindowCloseHandler = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_window_handle else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, win, cx| {
                    if this.handle_window_close_requested(win, cx) {
                        remove_gpui_window_cleanly(win);
                    }
                });
            })
            .detach();
        });
        let weak_act = cx.entity().downgrade();
        let on_activated: JsDialogActivatedHandler = Rc::new(move |app: &mut App| {
            let weak = weak_act.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    let mut changed = false;
                    if this.address.focused {
                        this.address.blur();
                        this.close_address_suggestions(false, cx);
                        changed = true;
                    }
                    if this.select_state.dismiss() {
                        changed = true;
                    }
                    if this.is_any_popup_menu_open(cx) {
                        this.dismiss_all_popup_menus(cx);
                        changed = true;
                    }
                    if changed {
                        this.sync_engine_keyboard_focus_claim();
                        cx.notify();
                    }
                });
            })
            .detach();
        });
        JsDialogHostCallbacks {
            respond: on_respond,
            shortcut: on_shortcut,
            activated: on_activated,
            close_window: on_close_window,
        }
    }

    fn acquire_reusable_js_dialog_window(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(WindowHandle<JsDialogView>, usize, usize, bool)> {
        if let Some(existing) = self.js_dialogs.window {
            self.save_displayed_js_dialog_draft(cx);
            return Some((
                existing,
                self.js_dialogs.hwnd,
                self.js_dialogs.scrim_hwnd,
                false,
            ));
        }
        if self.js_dialogs.opening {
            return None;
        }
        let (closing_opt, closing_hwnd, closing_scrim) = self.take_closing_js_dialog_parts();
        let Some(closing) = closing_opt else {
            if closing_scrim != 0 {
                cx.foreground_executor()
                    .spawn(async move { destroy_dimming_scrim_hwnd(closing_scrim) })
                    .detach();
            }
            return None;
        };
        if closing_scrim == 0 && !is_background_test_mode() {
            let _ = closing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
            return None;
        }
        Some((closing, closing_hwnd, closing_scrim, true))
    }

    fn try_reuse_js_dialog_popup(
        &mut self,
        tab_id: TabId,
        request: JsDialogRequest,
        draft: JsDialogDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((handle, popup_hwnd, scrim_hwnd, reclaimed_closing)) =
            self.acquire_reusable_js_dialog_window(cx)
        else {
            return false;
        };

        let geom = self.compute_tab_js_dialog_geometry(&request, window);
        let palette = self.ui_palette();
        let language = self.settings.language;
        let prefers_overlay_scrollbars = self.prefers_overlay_scrollbars;
        let request_id = request.request_id;
        let on_respond = Self::build_js_dialog_respond_handler(tab_id, request_id, cx);

        let replaced = handle
            .update(cx, |view, win, cx| {
                view.replace_dialog(
                    &palette,
                    language,
                    request,
                    draft,
                    geom.metrics,
                    prefers_overlay_scrollbars,
                    on_respond,
                    geom.target_x_px,
                    geom.target_y_px,
                    geom.scale_factor,
                    true,
                    win,
                    cx,
                )
            })
            .ok()
            .flatten();

        let Some((y_px, scrim_factor)) = replaced else {
            let leftover = if reclaimed_closing {
                scrim_hwnd
            } else {
                self.js_dialogs.window = None;
                self.js_dialogs.hwnd = 0;
                std::mem::replace(&mut self.js_dialogs.scrim_hwnd, 0)
            };
            if leftover != 0 {
                cx.foreground_executor()
                    .spawn(async move { destroy_dimming_scrim_hwnd(leftover) })
                    .detach();
            }
            return false;
        };

        self.dismiss_all_popup_menus(cx);
        self.select_state.dismiss();

        let new_anchor = (
            geom.target_x_px,
            geom.target_y_px,
            vetra_core::num::f32_to_i32(geom.metrics.width_px.round()),
            vetra_core::num::f32_to_i32(geom.metrics.height_px.round()),
            geom.scale_factor,
        );
        let scrim_moved =
            reclaimed_closing || self.js_dialogs.last_scrim_geom != Some(geom.scrim_geom);
        let pos_changed = reclaimed_closing
            || self
                .js_dialogs
                .last_anchor
                .is_none_or(|prev| prev.0 != new_anchor.0 || prev.1 != new_anchor.1);
        let size_changed = reclaimed_closing
            || self.js_dialogs.last_anchor.is_none_or(|prev| {
                prev.2 != new_anchor.2
                    || prev.3 != new_anchor.3
                    || (prev.4 - new_anchor.4).abs() > 0.001
            });

        self.js_dialogs.open_gen = self.js_dialogs.open_gen.wrapping_add(1);
        self.js_dialogs.opening = false;
        self.js_dialogs.displayed = Some((tab_id, request_id));
        self.js_dialogs.window = Some(handle);
        self.js_dialogs.hwnd = popup_hwnd;
        self.js_dialogs.scrim_hwnd = scrim_hwnd;
        self.js_dialogs.last_scrim_geom = Some(geom.scrim_geom);
        self.js_dialogs.last_anchor = Some(new_anchor);

        let should_focus_hwnd = is_app_foreground_on_current_thread();
        if should_focus_hwnd && self.address.focused {
            self.address.blur();
        }
        self.bump_animation_pacing();

        Self::spawn_reused_js_dialog_hwnd_sync(
            &ReusedJsDialogHwndSync {
                popup_hwnd,
                scrim_hwnd,
                geom: &geom,
                y_px,
                scrim_factor,
                reclaimed_closing,
                scrim_moved,
                pos_changed,
                size_changed,
                should_focus_hwnd,
            },
            cx,
        );
        true
    }

    fn open_js_dialog_popup(
        &mut self,
        tab_id: TabId,
        request: JsDialogRequest,
        draft: JsDialogDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_all_popup_menus(cx);
        self.select_state.dismiss();

        let reduce_motion = !self.settings.animations;
        let slide_from_top = true;
        let geom = self.compute_tab_js_dialog_geometry(&request, window);
        let parent_bounds = window.bounds();
        let parent_display_id = window.display(cx).map(|d| d.id());
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let y_slide_logical =
            ModalOverlayDriver::initial_y_offset_for_direction(reduce_motion, slide_from_top);
        let popup_x = vetra_core::num::i32_to_f32(geom.target_x_px) / geom.scale_factor;
        let popup_y =
            vetra_core::num::i32_to_f32(geom.target_y_px) / geom.scale_factor + y_slide_logical;
        let popup_bounds = bounds(
            point(
                px(if popup_x.is_finite() {
                    popup_x
                } else {
                    f32::from(parent_bounds.origin.x) + geom.local_x
                }),
                px(if popup_y.is_finite() {
                    popup_y
                } else {
                    f32::from(parent_bounds.origin.y) + geom.local_y + y_slide_logical
                }),
            ),
            size(px(geom.metrics.width_px), px(geom.metrics.height_px)),
        );

        let request_id = request.request_id;
        let callbacks = Self::build_js_dialog_host_callbacks(tab_id, request_id, window, cx);

        self.js_dialogs.open_gen = self.js_dialogs.open_gen.wrapping_add(1);
        let open_gen = self.js_dialogs.open_gen;
        self.js_dialogs.opening = true;
        self.js_dialogs.displayed = Some((tab_id, request_id));
        self.js_dialogs.last_scrim_geom = Some(geom.scrim_geom);
        self.js_dialogs.last_anchor = Some((
            geom.target_x_px,
            geom.target_y_px,
            vetra_core::num::f32_to_i32(geom.metrics.width_px.round()),
            vetra_core::num::f32_to_i32(geom.metrics.height_px.round()),
            geom.scale_factor,
        ));
        self.bump_animation_pacing();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let prefers_overlay_scrollbars = self.prefers_overlay_scrollbars;
        let metrics = geom.metrics;
        let should_focus_hwnd = is_app_foreground_on_current_thread();
        if should_focus_hwnd && self.address.focused {
            self.address.blur();
        }

        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-js-dialog", false, parent_display_id),
            move |win, cx| {
                cx.new(|cx| {
                    JsDialogView::new(
                        &palette,
                        language,
                        request,
                        draft,
                        metrics,
                        slide_from_top,
                        prefers_overlay_scrollbars,
                        callbacks,
                        win,
                        cx,
                    )
                })
            },
        );
        Self::spawn_js_dialog_present(
            open_task,
            tab_id,
            request_id,
            open_gen,
            parent_hwnd_raw,
            &geom,
            reduce_motion,
            y_slide_logical,
            should_focus_hwnd,
            cx,
        );
    }

    fn spawn_reused_js_dialog_hwnd_sync(sync: &ReusedJsDialogHwndSync<'_>, cx: &mut Context<Self>) {
        let popup_hwnd = sync.popup_hwnd;
        let scrim_hwnd = sync.scrim_hwnd;
        let y_px = sync.y_px;
        let scrim_factor = sync.scrim_factor;
        let reclaimed_closing = sync.reclaimed_closing;
        let scrim_moved = sync.scrim_moved;
        let pos_changed = sync.pos_changed;
        let size_changed = sync.size_changed;
        let should_focus_hwnd = sync.should_focus_hwnd;
        let bg_test = is_background_test_mode();
        let scrim_geom = sync.geom.scrim_geom;
        let tx = sync.geom.target_x_px;
        let w_px = vetra_core::num::f32_to_i32(
            (sync.geom.metrics.width_px * sync.geom.scale_factor)
                .round()
                .max(1.0),
        );
        let h_px = vetra_core::num::f32_to_i32(
            (sync.geom.metrics.height_px * sync.geom.scale_factor)
                .round()
                .max(1.0),
        );
        cx.foreground_executor()
            .spawn(async move {
                if reclaimed_closing {
                    restore_interactive_popup_hwnd_raw(popup_hwnd);
                    set_dimming_scrim_blocking(scrim_hwnd);
                }
                if scrim_moved && scrim_hwnd != 0 {
                    present_dimming_scrim_hwnd_below(
                        scrim_hwnd,
                        popup_hwnd,
                        scrim_geom,
                        MODAL_SCRIM_ALPHA,
                        scrim_factor,
                        bg_test,
                    );
                } else if reclaimed_closing && scrim_hwnd != 0 {
                    let _ = set_dimming_scrim_opacity_factor(scrim_hwnd, scrim_factor, bg_test);
                }
                if popup_hwnd != 0 && (pos_changed || size_changed) {
                    sync_popup_hwnd_rect(
                        popup_hwnd,
                        tx,
                        y_px,
                        w_px,
                        h_px,
                        !bg_test && pos_changed,
                        size_changed,
                    );
                }
                show_owned_tab_modal_dialog_hwnd(popup_hwnd, should_focus_hwnd, bg_test);
            })
            .detach();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "async presentation helper forwards computed JS dialog geometry and open task"
    )]
    fn spawn_js_dialog_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<JsDialogView>>>,
        tab_id: TabId,
        request_id: u64,
        open_gen: u64,
        parent_hwnd_raw: usize,
        geom: &TabJsDialogGeometry,
        reduce_motion: bool,
        y_slide_logical: f32,
        should_focus_hwnd: bool,
        cx: &mut Context<Self>,
    ) {
        let bg_test = is_background_test_mode();
        let metrics = geom.metrics;
        let scrim_geom = geom.scrim_geom;
        let target_left_px = geom.target_x_px;
        let target_top_px = geom.target_y_px;
        let parent_scale = geom.scale_factor;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));

                let still_wanted = this
                    .read_with(cx, |view, _| {
                        view.js_dialogs.open_gen == open_gen
                            && view.js_dialogs.displayed == Some((tab_id, request_id))
                    })
                    .unwrap_or(false);
                if !still_wanted {
                    let _ = handle.update(cx, |view, win, _| {
                        view.disarm_exit_callback();
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }

                let initial_y_px =
                    target_top_px + vetra_core::num::f32_to_i32((y_slide_logical * sf).round());
                // Demote `popup_hwnd` from `WS_EX_TOPMOST` and attach `GWLP_HWNDPARENT` BEFORE
                // presenting the dimming scrim beneath it so the scrim never promotes to topmost.
                configure_owned_modal_dialog_hwnd(
                    popup_hwnd,
                    parent_hwnd_raw,
                    target_left_px,
                    initial_y_px,
                    metrics.width_px,
                    metrics.height_px,
                    sf,
                    bg_test,
                );
                let scrim_hwnd =
                    ensure_dimming_scrim_hwnd(0, parent_hwnd_raw, DimmingScrimInput::Block);
                set_dimming_scrim_focus_target(scrim_hwnd, popup_hwnd);
                let initial_scrim_factor = if reduce_motion { 255 } else { 0 };
                present_dimming_scrim_hwnd_below(
                    scrim_hwnd,
                    popup_hwnd,
                    scrim_geom,
                    MODAL_SCRIM_ALPHA,
                    initial_scrim_factor,
                    bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.attach_host_overlay(
                        popup_hwnd,
                        scrim_hwnd,
                        target_left_px,
                        target_top_px,
                        sf,
                        bg_test,
                        cx,
                    );
                    view.focus_dialog(win, cx);
                    win.refresh();
                    cx.notify();
                });
                show_owned_tab_modal_dialog_hwnd(popup_hwnd, should_focus_hwnd, bg_test);

                let attached = this
                    .update(cx, |view, _| {
                        if view.js_dialogs.open_gen != open_gen
                            || view.js_dialogs.displayed != Some((tab_id, request_id))
                        {
                            return false;
                        }
                        view.js_dialogs.opening = false;
                        view.js_dialogs.hwnd = popup_hwnd;
                        view.js_dialogs.scrim_hwnd = scrim_hwnd;
                        view.js_dialogs.window = Some(handle);
                        view.bump_animation_pacing();
                        true
                    })
                    .unwrap_or(false);
                if !attached {
                    destroy_dimming_scrim_hwnd(scrim_hwnd);
                    let _ = handle.update(cx, |view, win, _| {
                        view.disarm_exit_callback();
                        remove_gpui_window_cleanly(win);
                    });
                }
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.js_dialogs.open_gen == open_gen {
                        view.js_dialogs.opening = false;
                        view.js_dialogs.displayed = None;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open JS dialog");
            }
        })
        .detach();
    }
}
