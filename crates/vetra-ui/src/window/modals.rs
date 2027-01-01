use super::*;

#[derive(Clone, Copy)]
struct ModalConfirmPresentParams {
    parent_bounds: Bounds<Pixels>,
    parent_hwnd_raw: usize,
    parent_scale: f32,
    customize_bar_hwnd: usize,
    system_window_frame: bool,
    is_fullscreen: bool,
    reduce_motion: bool,
    anchor_screen_px: Option<(i32, i32)>,
    client_origin_px: Option<(i32, i32)>,
    client_size_px: (i32, i32),
    popup_origin_logical: (f32, f32),
    y_slide_logical: f32,
}

impl VetraWindow {
    pub(super) fn take_closing_confirm_modal_parts(
        &mut self,
    ) -> (Option<WindowHandle<CloseConfirmDialogView>>, usize) {
        let win = self.close_confirm.closing_window.take();
        self.close_confirm.closing_hwnd = 0;
        let scrim = self
            .close_confirm
            .closing_scrim_cell
            .take()
            .map_or(0, |c| c.replace(0));
        (win, scrim)
    }

    pub(super) fn finish_closing_confirm_modal_immediately(&mut self, cx: &mut Context<Self>) {
        let (closing_win, closing_scrim) = self.take_closing_confirm_modal_parts();
        if let Some(handle) = closing_win {
            let _ = handle.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
        if closing_scrim != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    destroy_dimming_scrim_hwnd(closing_scrim);
                })
                .detach();
        }
    }

    pub(super) fn close_close_confirm_dialog(&mut self, cx: &mut Context<Self>) {
        self.close_confirm.opening = false;
        self.close_confirm.hwnd = 0;
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let customize_bar_hwnd = self.toolbar.bar_hwnd;
        let active_scrim = std::mem::replace(&mut self.close_confirm.scrim_hwnd, 0);
        let active_win = self.close_confirm.window.take();
        let (closing_win, closing_scrim) = self.take_closing_confirm_modal_parts();

        set_window_enabled(parent_hwnd_raw, true);
        if customize_bar_hwnd != 0 {
            set_window_enabled(customize_bar_hwnd, true);
        }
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

    fn reenable_modal_owners_and_destroy_scrim(
        parent_hwnd_raw: usize,
        customize_bar_hwnd: usize,
        scrim_hwnd: usize,
    ) {
        set_window_enabled(parent_hwnd_raw, true);
        if customize_bar_hwnd != 0 {
            set_window_enabled(customize_bar_hwnd, true);
        }
        if scrim_hwnd != 0 {
            destroy_dimming_scrim_hwnd(scrim_hwnd);
        }
    }

    pub(super) fn dismiss_modal_confirm_dialog(&mut self, cx: &mut Context<Self>) {
        self.close_confirm.opening = false;
        let closing_hwnd = std::mem::replace(&mut self.close_confirm.hwnd, 0);
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let customize_bar_hwnd = self.toolbar.bar_hwnd;
        let scrim_hwnd = std::mem::replace(&mut self.close_confirm.scrim_hwnd, 0);
        let Some(modal_handle) = self.close_confirm.window.take() else {
            cx.foreground_executor()
                .spawn(async move {
                    Self::reenable_modal_owners_and_destroy_scrim(
                        parent_hwnd_raw,
                        customize_bar_hwnd,
                        scrim_hwnd,
                    );
                })
                .detach();
            return;
        };

        let bg_test = is_background_test_mode();
        let should_animate = self.settings.animations && !bg_test;
        let (prev_closing_win, prev_closing_scrim) = self.take_closing_confirm_modal_parts();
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
                Self::reenable_modal_owners_and_destroy_scrim(
                    parent_hwnd_raw,
                    customize_bar_hwnd,
                    scrim_hwnd,
                );
                let _ = modal_handle.update(cx, |view, win, _| {
                    view.disarm_exit_callback();
                    remove_gpui_window_cleanly(win);
                });
            })
            .detach();
            return;
        }

        self.spawn_modal_confirm_exit(
            modal_handle,
            closing_hwnd,
            parent_hwnd_raw,
            customize_bar_hwnd,
            scrim_hwnd,
            prev_closing_scrim,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "exit helper owns HWND handles needed to tear down modal and scrim asynchronously"
    )]
    fn spawn_modal_confirm_exit(
        &mut self,
        modal_handle: WindowHandle<CloseConfirmDialogView>,
        closing_hwnd: usize,
        parent_hwnd_raw: usize,
        customize_bar_hwnd: usize,
        scrim_hwnd: usize,
        prev_closing_scrim: usize,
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
                        .close_confirm
                        .closing_scrim_cell
                        .as_ref()
                        .is_some_and(|c| c.get() == 0)
                    {
                        this.close_confirm.closing_scrim_cell = None;
                        this.close_confirm.closing_window = None;
                        this.close_confirm.closing_hwnd = 0;
                    }
                });
            })
            .detach();
        });

        self.close_confirm.closing_window = Some(modal_handle);
        self.close_confirm.closing_hwnd = closing_hwnd;
        self.close_confirm.closing_scrim_cell = Some(scrim_cell.clone());
        self.bump_animation_pacing();

        cx.spawn(async move |this, cx| {
            if prev_closing_scrim != 0 {
                destroy_dimming_scrim_hwnd(prev_closing_scrim);
            }
            let (started, popup_hwnd) = modal_handle
                .update(cx, |view, win, cx| {
                    view.begin_exit_animation(scrim_hwnd, on_done, win, cx)
                })
                .unwrap_or((false, 0));

            if started {
                prepare_modal_exit_hwnds(parent_hwnd_raw, scrim_hwnd, popup_hwnd, bg_test);
                if customize_bar_hwnd != 0 {
                    set_window_enabled(customize_bar_hwnd, true);
                }
            } else {
                Self::reenable_modal_owners_and_destroy_scrim(
                    parent_hwnd_raw,
                    customize_bar_hwnd,
                    scrim_cell.replace(0),
                );
                let _ = modal_handle.update(cx, |view, win, _| {
                    view.disarm_exit_callback();
                    remove_gpui_window_cleanly(win);
                });
                let _ = this.update(cx, |view, _| {
                    if view
                        .close_confirm
                        .closing_scrim_cell
                        .as_ref()
                        .is_some_and(|c| c.get() == 0)
                    {
                        view.close_confirm.closing_scrim_cell = None;
                        view.close_confirm.closing_window = None;
                        view.close_confirm.closing_hwnd = 0;
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn open_modal_confirm_dialog(
        &mut self,
        spec: ModalConfirmSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm.opening {
            return;
        }
        if let Some(existing) = self.close_confirm.window {
            let existing_hwnd = self.close_confirm.hwnd;
            let bg_test = is_background_test_mode();
            let alive = existing
                .update(cx, |view, win, cx| view.focus_dialog(win, cx))
                .is_ok();
            if alive {
                focus_owned_modal_dialog_hwnd(existing_hwnd, bg_test);
                return;
            }
            self.close_confirm.window = None;
            self.close_confirm.hwnd = 0;
        }
        self.dismiss_all_popup_menus(cx);
        self.select_state.dismiss();
        self.finish_closing_confirm_modal_immediately(cx);

        let reduce_motion = !self.settings.animations;
        let parent_bounds = window.bounds();
        let parent_vp = window.viewport_size();
        let parent_display_id = window.display(cx).map(|d| d.id());
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let parent_w = f32::from(parent_vp.width);
        let parent_h = f32::from(parent_vp.height);
        let dlg_w = CLOSE_CONFIRM_DIALOG_WIDTH;
        let dlg_h = CLOSE_CONFIRM_DIALOG_HEIGHT;
        let is_fullscreen = self.is_fullscreen() || window.is_fullscreen();
        let chrome_bottom = if is_fullscreen {
            0.0
        } else {
            (*self.chrome_metrics.expanded_chrome_bottom_y.borrow()).max(0.0)
        };
        let (local_x, local_y, slide_from_top) = compute_modal_confirm_layout(
            spec.placement,
            parent_w,
            parent_h,
            chrome_bottom,
            dlg_w,
            dlg_h,
        );
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale);
        let y_slide_logical =
            ModalOverlayDriver::initial_y_offset_for_direction(reduce_motion, slide_from_top);
        let safe_scale = if parent_scale.is_finite() && parent_scale > 0.01 {
            parent_scale
        } else {
            1.0
        };
        let (popup_x, popup_y) = if let Some((ax_px, ay_px)) = anchor_screen_px {
            (
                vetra_core::num::i32_to_f32(ax_px) / safe_scale,
                vetra_core::num::i32_to_f32(ay_px) / safe_scale + y_slide_logical,
            )
        } else {
            (
                f32::from(parent_bounds.origin.x) + local_x,
                f32::from(parent_bounds.origin.y) + local_y + y_slide_logical,
            )
        };
        let popup_bounds = bounds(point(px(popup_x), px(popup_y)), size(px(dlg_w), px(dlg_h)));
        let client_origin_px = client_point_to_screen_px(parent_hwnd_raw, 0.0, 0.0, parent_scale);
        let client_width_px =
            vetra_core::num::f32_to_i32((parent_w * parent_scale).round().max(1.0));
        let client_height_px =
            vetra_core::num::f32_to_i32((parent_h * parent_scale).round().max(1.0));

        self.close_confirm.opening = true;
        self.sync_js_dialog_for_active_tab(window, cx);
        self.bump_animation_pacing();
        let palette = self.ui_palette();
        // Always pass `focus: false` for `show: false` `WindowKind::PopUp` modals and never call
        // `Window::activate_window()`.
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-dialog", false, parent_display_id),
            move |win, cx| {
                cx.new(|cx| CloseConfirmDialogView::new(&palette, spec, slide_from_top, win, cx))
            },
        );
        Self::spawn_modal_confirm_present(
            open_task,
            ModalConfirmPresentParams {
                parent_bounds,
                parent_hwnd_raw,
                parent_scale,
                customize_bar_hwnd: self.toolbar.bar_hwnd,
                system_window_frame: self.startup_system_window_frame,
                is_fullscreen,
                reduce_motion,
                anchor_screen_px,
                client_origin_px,
                client_size_px: (client_width_px, client_height_px),
                popup_origin_logical: (popup_x, popup_y),
                y_slide_logical,
            },
            cx,
        );
    }

    fn present_modal_confirm_scrim_and_dialog(
        popup_hwnd: usize,
        sf: f32,
        p: ModalConfirmPresentParams,
        bg_test: bool,
    ) -> (usize, i32, i32) {
        let (scrim_left_px, scrim_top_px) = p.client_origin_px.unwrap_or((
            vetra_core::num::f32_to_i32((f32::from(p.parent_bounds.origin.x) * sf).round()),
            vetra_core::num::f32_to_i32((f32::from(p.parent_bounds.origin.y) * sf).round()),
        ));
        let fallback_scrim_rect = fullscreen_anim::PhysicalRect {
            left: scrim_left_px,
            top: scrim_top_px,
            width: p.client_size_px.0,
            height: p.client_size_px.1,
        };
        let scrim_geom = query_modal_scrim_geometry(
            p.parent_hwnd_raw,
            fallback_scrim_rect,
            sf,
            p.system_window_frame,
            p.is_fullscreen,
        );
        let (target_left_px, target_top_px) = p.anchor_screen_px.unwrap_or((
            vetra_core::num::f32_to_i32((p.popup_origin_logical.0 * sf).round()),
            vetra_core::num::f32_to_i32(
                ((p.popup_origin_logical.1 - p.y_slide_logical) * sf).round(),
            ),
        ));
        let initial_y_px =
            target_top_px + vetra_core::num::f32_to_i32((p.y_slide_logical * sf).round());
        // Demote `popup_hwnd` from `WS_EX_TOPMOST` and attach `GWLP_HWNDPARENT` BEFORE presenting
        // the dimming scrim beneath it so `SetWindowPos(scrim, popup)` never promotes the scrim
        // into the topmost band.
        configure_owned_modal_dialog_hwnd(
            popup_hwnd,
            p.parent_hwnd_raw,
            target_left_px,
            initial_y_px,
            CLOSE_CONFIRM_DIALOG_WIDTH,
            CLOSE_CONFIRM_DIALOG_HEIGHT,
            sf,
            bg_test,
        );
        let scrim_hwnd = ensure_dimming_scrim_hwnd(0, p.parent_hwnd_raw, DimmingScrimInput::Block);
        set_dimming_scrim_focus_target(scrim_hwnd, popup_hwnd);
        let initial_scrim_factor = if p.reduce_motion { 255 } else { 0 };
        present_dimming_scrim_hwnd_below(
            scrim_hwnd,
            popup_hwnd,
            scrim_geom,
            MODAL_SCRIM_ALPHA,
            initial_scrim_factor,
            bg_test,
        );
        (scrim_hwnd, target_left_px, target_top_px)
    }

    fn spawn_modal_confirm_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<CloseConfirmDialogView>>>,
        p: ModalConfirmPresentParams,
        cx: &mut Context<Self>,
    ) {
        let bg_test = is_background_test_mode();
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, p.parent_scale));
                let (scrim_hwnd, target_left_px, target_top_px) =
                    Self::present_modal_confirm_scrim_and_dialog(popup_hwnd, sf, p, bg_test);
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
                show_and_focus_owned_modal_dialog_hwnd(popup_hwnd, bg_test);
                if !bg_test {
                    set_window_enabled(p.parent_hwnd_raw, false);
                    if p.customize_bar_hwnd != 0 {
                        set_window_enabled(p.customize_bar_hwnd, false);
                    }
                }
                let attached = this
                    .update(cx, |view, _| {
                        view.close_confirm.opening = false;
                        view.close_confirm.hwnd = popup_hwnd;
                        view.close_confirm.scrim_hwnd = scrim_hwnd;
                        view.close_confirm.window = Some(handle);
                        view.bump_animation_pacing();
                    })
                    .is_ok();
                if !attached {
                    Self::reenable_modal_owners_and_destroy_scrim(
                        p.parent_hwnd_raw,
                        p.customize_bar_hwnd,
                        scrim_hwnd,
                    );
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                }
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.close_confirm.opening = false;
                    cx.notify();
                });
                warn!(%err, "Failed to open confirmation dialog");
            }
        })
        .detach();
    }

    pub(super) fn open_before_unload_dialog(
        &mut self,
        tab_id: TabId,
        is_reload: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_confirm.active_before_unload_tab = Some(tab_id);
        let weak_proceed = cx.entity().downgrade();
        let on_proceed = Rc::new(move |app: &mut App| {
            let weak = weak_proceed.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.close_confirm.active_before_unload_tab == Some(tab_id) {
                        this.close_confirm.active_before_unload_tab = None;
                    }
                    this.dismiss_modal_confirm_dialog(cx);
                    // Inside a batch close (multiple tabs / window close / multi-window exit),
                    // release Chromium immediately with `proceed = false` so:
                    // 1. A renderer process shared across tabs or cross-origin iframes (like MDN's
                    //    live-sample iframe) is never frozen while waiting for the next tab's
                    //    prompt (which otherwise hits Chromium's 500ms beforeunload hang timeout
                    //    and silently skips the dialog).
                    // 2. Chromium never marks this tab as already confirmed, so cancelling any
                    //    later prompt guarantees every tab asks again on the next close attempt.
                    let in_batch = !is_reload
                        && this
                            .close_confirm
                            .active_close_batch
                            .as_ref()
                            .is_some_and(|b| b.waiting_tab == Some(tab_id));
                    if in_batch {
                        let _ = this.engine.respond_before_unload(tab_id, false);
                        if let Some(batch) = this.close_confirm.active_close_batch.as_mut() {
                            batch.waiting_tab = None;
                            batch.approved.push(tab_id);
                        }
                        this.advance_close_batch(cx);
                    } else {
                        let _ = this.engine.respond_before_unload(tab_id, true);
                    }
                    cx.notify();
                });
            })
            .detach();
        });

        let weak_cancel = cx.entity().downgrade();
        let on_cancel = Rc::new(move |app: &mut App| {
            let weak = weak_cancel.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.close_confirm.active_before_unload_tab == Some(tab_id) {
                        this.close_confirm.active_before_unload_tab = None;
                    }
                    this.dismiss_modal_confirm_dialog(cx);
                    let _ = this.engine.respond_before_unload(tab_id, false);
                    this.cancel_close_batch(cx);
                    cx.notify();
                });
            })
            .detach();
        });

        let spec = ModalConfirmSpec::before_unload(
            self.settings.language,
            is_reload,
            on_proceed,
            on_cancel,
        );
        self.open_modal_confirm_dialog(spec, window, cx);
    }

    pub(super) fn request_settings_before_unload(
        &mut self,
        tab_id: TabId,
        action: PendingSettingsLeaveAction,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm.active_before_unload_tab.is_some() {
            return;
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
        self.close_confirm.active_before_unload_tab = Some(tab_id);
        let own_handle = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .find(|entry| entry.host_id == self.host_id)
            .map(|entry| entry.handle);
        let Some(handle) = own_handle else {
            self.close_confirm.active_before_unload_tab = None;
            return;
        };
        cx.spawn(async move |_, cx| {
            let _ = handle.update(cx, |this, win, cx| {
                this.open_settings_before_unload_dialog(tab_id, action, win, cx);
            });
        })
        .detach();
    }

    pub(super) fn apply_settings_leave_proceed(
        &mut self,
        tab_id: TabId,
        action: PendingSettingsLeaveAction,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm.active_before_unload_tab == Some(tab_id) {
            self.close_confirm.active_before_unload_tab = None;
        }
        self.dismiss_modal_confirm_dialog(cx);
        match action {
            PendingSettingsLeaveAction::CloseTab => self.finalize_close_tab(tab_id, cx),
            PendingSettingsLeaveAction::NavigateUrl { url, clear_search } => {
                let catalog = &self.settings.search_engines;
                let language = self.settings.language;
                if let Some(st) = self.internal_pages.settings_tabs.get_mut(&tab_id) {
                    st.discard_unsaved_changes(catalog, language);
                    if clear_search && !st.settings_search.input.is_empty() {
                        st.settings_search.input.set_text("");
                    }
                    st.reset_scroll();
                }
                if self.has_unsaved_bookmarks_changes(tab_id)
                    || self.internal_pages.bookmarks.editor_tab_id == Some(tab_id)
                {
                    self.internal_pages.bookmarks.discard_inline_editor();
                    if clear_search && !self.internal_pages.bookmarks.search.input.is_empty() {
                        self.internal_pages.bookmarks.search.input.set_text("");
                    }
                    self.internal_pages.bookmarks.clear_row_slides();
                }
                self.navigate_tab_normalized(tab_id, &url, Some(cx));
                if let Some(page) = self
                    .state
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .and_then(vetra_core::Tab::internal_page)
                    && self.state.active_tab == Some(tab_id)
                {
                    match page {
                        vetra_core::InternalPage::Settings(section) => {
                            self.sync_active_settings_view(section);
                        }
                        vetra_core::InternalPage::Bookmarks(folder_id) => {
                            self.sync_bookmarks_page_folder_from_url(folder_id);
                        }
                        _ => {}
                    }
                }
                self.sync_session_persistence(Instant::now(), false);
            }
            PendingSettingsLeaveAction::StepHistory { delta } => {
                let catalog = &self.settings.search_engines;
                let language = self.settings.language;
                if let Some(st) = self.internal_pages.settings_tabs.get_mut(&tab_id) {
                    st.discard_unsaved_changes(catalog, language);
                }
                if self.has_unsaved_bookmarks_changes(tab_id)
                    || self.internal_pages.bookmarks.editor_tab_id == Some(tab_id)
                {
                    self.internal_pages.bookmarks.discard_inline_editor();
                }
                self.step_tab_history_unchecked(tab_id, delta, cx);
            }
            PendingSettingsLeaveAction::Reload => {
                let catalog = &self.settings.search_engines;
                let language = self.settings.language;
                if let Some(st) = self.internal_pages.settings_tabs.get_mut(&tab_id) {
                    st.discard_unsaved_changes(catalog, language);
                    if !st.settings_search.input.is_empty() {
                        st.settings_search.input.set_text("");
                    }
                    st.reset_scroll();
                }
                if self.has_unsaved_bookmarks_changes(tab_id)
                    || self.internal_pages.bookmarks.editor_tab_id == Some(tab_id)
                {
                    self.internal_pages.bookmarks.discard_inline_editor();
                    if !self.internal_pages.bookmarks.search.input.is_empty() {
                        self.internal_pages.bookmarks.search.input.set_text("");
                    }
                    self.internal_pages.bookmarks.clear_row_slides();
                }
                self.select_state.dismiss();
            }
            PendingSettingsLeaveAction::CloseBatch => {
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
                }
            }
        }
        cx.notify();
    }

    pub(super) fn apply_settings_leave_cancel(
        &mut self,
        tab_id: TabId,
        action: &PendingSettingsLeaveAction,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm.active_before_unload_tab == Some(tab_id) {
            self.close_confirm.active_before_unload_tab = None;
        }
        self.dismiss_modal_confirm_dialog(cx);
        match action {
            PendingSettingsLeaveAction::CloseBatch => self.cancel_close_batch(cx),
            PendingSettingsLeaveAction::NavigateUrl { .. } => {
                if self.state.active_tab == Some(tab_id)
                    && !self.address.focused
                    && let Some(tab) = self.state.active_tab()
                {
                    self.address.input.set_text(address_bar_text_for_tab(tab));
                }
            }
            PendingSettingsLeaveAction::CloseTab
            | PendingSettingsLeaveAction::StepHistory { .. }
            | PendingSettingsLeaveAction::Reload => {}
        }
        cx.notify();
    }

    pub(super) fn open_settings_before_unload_dialog(
        &mut self,
        tab_id: TabId,
        action: PendingSettingsLeaveAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_reload = matches!(action, PendingSettingsLeaveAction::Reload);
        self.close_confirm.active_before_unload_tab = Some(tab_id);

        let proceed_action = action.clone();
        let weak_proceed = cx.entity().downgrade();
        let on_proceed = Rc::new(move |app: &mut App| {
            let weak = weak_proceed.clone();
            let action = proceed_action.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.apply_settings_leave_proceed(tab_id, action, cx);
                });
            })
            .detach();
        });

        let cancel_action = action;
        let weak_cancel = cx.entity().downgrade();
        let on_cancel = Rc::new(move |app: &mut App| {
            let weak = weak_cancel.clone();
            let action = cancel_action.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.apply_settings_leave_cancel(tab_id, &action, cx);
                });
            })
            .detach();
        });

        let spec = ModalConfirmSpec::before_unload(
            self.settings.language,
            is_reload,
            on_proceed,
            on_cancel,
        );
        self.open_modal_confirm_dialog(spec, window, cx);
    }

    pub(super) fn open_close_confirm_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak_close_win = cx.entity().downgrade();
        let on_close_window = Rc::new(move |app: &mut App| {
            let weak = weak_close_win.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_close_confirm_dialog(cx);
                    this.request_close_window(cx);
                });
            })
            .detach();
        });

        let weak_exit = cx.entity().downgrade();
        let parent_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let on_exit_browser = Rc::new(move |app: &mut App| {
            let weak = weak_exit.clone();
            let handle = parent_handle;
            app.spawn(async move |cx| {
                if let Some(handle) = handle {
                    let _ = handle.update(cx, |this, win, cx| {
                        this.close_close_confirm_dialog(cx);
                        this.exit_all_windows(false, win, cx);
                    });
                } else {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_close_confirm_dialog(cx);
                    });
                }
            })
            .detach();
        });

        let weak_cancel = cx.entity().downgrade();
        let on_cancel = Rc::new(move |app: &mut App| {
            let weak = weak_cancel.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.dismiss_modal_confirm_dialog(cx);
                    cx.notify();
                });
            })
            .detach();
        });

        let spec = ModalConfirmSpec::close_multiple_windows(
            self.settings.language,
            on_close_window,
            on_exit_browser,
            on_cancel,
        );
        self.open_modal_confirm_dialog(spec, window, cx);
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "danger confirmation helper forwards dialog copy, styling, and confirm/cancel callbacks"
    )]
    pub(super) fn open_single_danger_confirm_dialog(
        &mut self,
        dialog_id: &'static str,
        title: impl Into<SharedString>,
        message: impl Into<SharedString>,
        cancel_id: &'static str,
        ok_id: &'static str,
        ok_label: impl Into<SharedString>,
        on_confirmed: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cancel_label =
            SharedString::from(self.settings.language.strings().close_confirm_cancel);
        let on_confirmed = Rc::new(on_confirmed);
        let weak_confirm = cx.entity().downgrade();
        let on_confirm = Rc::new(move |app: &mut App| {
            let weak = weak_confirm.clone();
            let cb = on_confirmed.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.dismiss_modal_confirm_dialog(cx);
                    cb(this, cx);
                });
            })
            .detach();
        });

        let weak_cancel = cx.entity().downgrade();
        let on_cancel = Rc::new(move |app: &mut App| {
            let weak = weak_cancel.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.dismiss_modal_confirm_dialog(cx);
                    cx.notify();
                });
            })
            .detach();
        });

        let spec = ModalConfirmSpec {
            dialog_id,
            title: title.into(),
            message: message.into(),
            cancel_id,
            cancel_label,
            on_cancel,
            actions: vec![ModalConfirmActionSpec {
                id: ok_id,
                label: ok_label.into(),
                variant: ButtonVariant::Danger,
                on_confirm,
            }],
            initial_focus: 1,
            placement: ModalConfirmPlacement::WindowCenter,
        };
        self.open_modal_confirm_dialog(spec, window, cx);
    }

    pub(super) fn matching_selected_history_ids(&self) -> HashSet<HistoryEntryId> {
        if self.internal_pages.history_selected_ids.is_empty() {
            return HashSet::new();
        }
        let now_ms = current_unix_ms();
        let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
        let query = self.internal_pages.history_search.input.text();
        self.shared_history.lock().map_or_default(|guard| {
            guard
                .history
                .query_grouped(query, now_ms, offset_min, self.settings.language)
                .into_iter()
                .flat_map(|grp| grp.entries.into_iter().map(|e| e.id))
                .filter(|id| self.internal_pages.history_selected_ids.contains(id))
                .collect()
        })
    }

    pub(super) fn request_delete_selected_history_entries(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target_ids = self.matching_selected_history_ids();
        if target_ids.is_empty() {
            return;
        }
        let lang = self.settings.language;
        let strings = lang.strings();
        let message = lang.format_history_delete_selected_confirm_message(target_ids.len());

        self.open_single_danger_confirm_dialog(
            "history-delete-selected-confirm-dialog",
            strings.history_delete_confirm_title,
            message,
            "history-delete-selected-confirm-cancel",
            "history-delete-selected-confirm-ok",
            strings.history_delete_selected,
            move |this, cx| {
                let now_inst = Instant::now();
                if let Ok(mut guard) = this.shared_history.lock()
                    && guard.history.remove_many(&target_ids) > 0
                {
                    this.internal_pages
                        .history_selected_ids
                        .retain(|id| !target_ids.contains(id));
                    this.internal_pages.history_selection_anchor = None;
                    guard.mark_dirty(now_inst);
                    guard.flush_if_due(&this.history_path, now_inst, true);
                    this.observed_history_revision = guard.revision;
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    pub(super) fn request_clear_history_range(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.internal_pages.history_clear_range;
        let now_ms = current_unix_ms();
        let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
        let count = self.shared_history.lock().map_or(0, |g| {
            g.history.count_in_clear_range(range, now_ms, offset_min)
        });
        if count == 0 {
            return;
        }
        let lang = self.settings.language;
        let strings = lang.strings();
        let range_label = history_clear_range_label(range, lang);
        let message = lang.format_history_clear_confirm_message(range_label, count);

        self.open_single_danger_confirm_dialog(
            "history-clear-confirm-dialog",
            strings.history_clear_confirm_title,
            message,
            "history-clear-confirm-cancel",
            "history-clear-confirm-ok",
            strings.history_clear_confirm_action,
            move |this, cx| {
                let now_ms = current_unix_ms();
                let offset_min = local_utc_offset_minutes_for_unix_ms(now_ms);
                let now_inst = Instant::now();
                if let Ok(mut guard) = this.shared_history.lock()
                    && guard.history.clear_range(range, now_ms, offset_min) > 0
                {
                    let live_ids: HashSet<HistoryEntryId> =
                        guard.history.entries().iter().map(|e| e.id).collect();
                    this.internal_pages
                        .history_selected_ids
                        .retain(|id| live_ids.contains(id));
                    guard.mark_dirty(now_inst);
                    guard.flush_if_due(&this.history_path, now_inst, true);
                    this.observed_history_revision = guard.revision;
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    pub(super) fn apply_history_retention_now(
        &mut self,
        retention: HistoryRetention,
        cx: &mut Context<Self>,
    ) {
        self.settings.history_retention = retention;
        self.persist_and_sync_settings(cx);
        let now_ms = current_unix_ms();
        let now_inst = Instant::now();
        if let Ok(mut guard) = self.shared_history.lock()
            && guard.history.apply_retention(retention, now_ms) > 0
        {
            let live_ids: HashSet<HistoryEntryId> =
                guard.history.entries().iter().map(|e| e.id).collect();
            self.internal_pages
                .history_selected_ids
                .retain(|id| live_ids.contains(id));
            guard.mark_dirty(now_inst);
            guard.flush_if_due(&self.history_path, now_inst, true);
            self.observed_history_revision = guard.revision;
        }
        let persist_tab_history = retention != HistoryRetention::Never;
        if !persist_tab_history {
            self.internal_pages.tab_active_visit.clear();
        }
        self.window_hub
            .borrow_mut()
            .set_persist_tab_history(persist_tab_history);
        self.sync_session_persistence(now_inst, true);
        cx.notify();
    }

    pub(super) fn request_set_history_retention(
        &mut self,
        new_retention: HistoryRetention,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.history_retention == new_retention {
            return;
        }
        let now_ms = current_unix_ms();
        let affected = self.shared_history.lock().map_or(0, |g| {
            g.history.count_affected_by_retention(new_retention, now_ms)
        });
        if affected == 0 {
            self.apply_history_retention_now(new_retention, cx);
            return;
        }

        let lang = self.settings.language;
        let strings = lang.strings();
        let is_never = new_retention == HistoryRetention::Never;
        let title = if is_never {
            strings.history_retention_never_confirm_title
        } else {
            strings.history_retention_confirm_title
        };
        let message = lang.format_history_retention_confirm_message(is_never, affected);

        self.open_single_danger_confirm_dialog(
            "history-retention-confirm-dialog",
            title,
            message,
            "history-retention-confirm-cancel",
            "history-retention-confirm-ok",
            strings.history_retention_confirm_action,
            move |this, cx| {
                this.apply_history_retention_now(new_retention, cx);
            },
            window,
            cx,
        );
    }
}
