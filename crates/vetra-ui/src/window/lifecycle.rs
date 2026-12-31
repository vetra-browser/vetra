use super::*;

struct DwmTransitionSignals {
    scrim_opaque: Option<std::sync::mpsc::Receiver<()>>,
    apply: std::sync::mpsc::Receiver<()>,
    done: std::sync::mpsc::Receiver<()>,
}

struct PopupCreatedPayload {
    source_tab_id: TabId,
    tab_id: TabId,
    url: String,
    activate: bool,
    gesture: Option<vetra_core::LinkClickGesture>,
    popup_window: Option<vetra_engine::PopupWindowSpec>,
}

impl VetraWindow {
    pub(super) fn active_web_tab_id(&self) -> Option<TabId> {
        self.state
            .active_tab()
            .filter(|tab| !tab.is_internal() && tab.lifecycle != TabLifecycle::Unloaded)
            .map(|tab| tab.id)
    }

    pub(super) fn is_fullscreen(&self) -> bool {
        self.fullscreen_ui.state.is_active(self.active_web_tab_id())
    }

    pub(super) fn reconcile_content_fullscreen_with_active_tab(&mut self) {
        let active_web = self.active_web_tab_id();
        for (tab_id, will_resize) in self
            .fullscreen_ui
            .state
            .reconcile_active_web_tab(active_web)
        {
            let _ = self.engine.exit_fullscreen(tab_id, will_resize);
        }
    }

    pub(super) fn pretarget_fullscreen_viewport(
        &mut self,
        desired: bool,
        window: &Window,
        cx: &App,
    ) {
        let now = Instant::now();
        let current_win_phys = window_physical_size(window);
        let pretargeted_viewport = if desired {
            let current_vp = *self.last_viewport.borrow();
            window_monitor_physical_size(window, cx).and_then(|monitor_phys| {
                self.viewport_guard.borrow_mut().begin_enter_fullscreen(
                    current_win_phys,
                    current_vp,
                    monitor_phys,
                    now,
                )
            })
        } else {
            self.viewport_guard
                .borrow_mut()
                .begin_exit_fullscreen(current_win_phys, now)
        };
        if let Some(target_rect) = pretargeted_viewport
            && *self.host_attached.borrow()
            && *self.last_viewport.borrow() != target_rect
        {
            tracing::debug!(desired, ?target_rect, "fs_anim ui pretarget_viewport");
            *self.last_viewport.borrow_mut() = target_rect;
            let _ = self.engine.set_viewport(target_rect);
        }
    }

    pub(super) fn apply_window_fullscreen_now(
        &mut self,
        desired: bool,
        open_toast_now: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                let fresh = raw_window_hwnd_usize(window);
                if fresh != 0 {
                    self.window_hwnd.store(fresh, Ordering::Relaxed);
                }
                fresh
            }
        };

        if is_background_test_mode() {
            let saved_slot = self.session.background_test_saved_window.clone();
            cx.foreground_executor()
                .spawn(async move {
                    apply_background_test_window_fullscreen(hwnd_raw, desired, &saved_slot);
                })
                .detach();
        } else {
            let notify_taskbar = !desired || open_toast_now;
            tracing::debug!(
                desired,
                open_toast_now,
                notify_taskbar,
                "fs_anim ui apply_window_fullscreen_now"
            );
            window.toggle_fullscreen();
            cx.foreground_executor()
                .spawn(async move {
                    finalize_win32_fullscreen_transition(hwnd_raw, desired, notify_taskbar);
                })
                .detach();
        }

        // Pre-target the post-transition viewport right behind the foreground window-resize task
        // so parent and child HWNDs resize in lockstep without intermediate pre-WM_SIZE layouts.
        // Skip if already pre-targeted when the opaque HTML5 scrim covered the windowed frame.
        if !desired || !self.fullscreen_ui.viewport_pretargeted {
            self.pretarget_fullscreen_viewport(desired, window, cx);
        }
        self.fullscreen_ui.viewport_pretargeted = false;
        if !desired {
            self.close_fullscreen_toast(cx);
        } else if open_toast_now {
            let is_content_fs = self
                .fullscreen_ui
                .state
                .is_tab_content_fullscreen(self.active_web_tab_id());
            self.open_fullscreen_toast(is_content_fs, false, window, cx);
        }
        cx.notify();
    }

    /// Fullscreen state used for GPUI chrome layout/rendering. While a DWM transition is waiting
    /// for `freeze_hwnd` to cover the monitor before applying the Win32 toggle, keep rendering the
    /// previous chrome state so tabs/URL bar do not flash in front of the freeze capture.
    pub(super) fn visual_fullscreen(&self) -> bool {
        match self.fullscreen_ui.transition_pending_apply {
            Some(pending_desired) => !pending_desired,
            None => self.is_fullscreen(),
        }
    }

    pub(super) fn try_start_fullscreen_dwm_transition(
        &mut self,
        desired: bool,
        style: DwmTransitionStyle,
        hwnd_raw: usize,
        generation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if cx.reduce_motion() || is_background_test_mode() {
            return false;
        }
        let Some(main_window_handle) = Window::window_handle(window).downcast::<VetraWindow>()
        else {
            return false;
        };
        let Some(geom) = query_window_visual_geometry(hwnd_raw) else {
            return false;
        };
        let mon_rect = geom.monitor;
        let full_rel = mon_rect.relative_to(mon_rect);

        let (from_rect, to_rect, source_rect) = if desired {
            self.fullscreen_ui.saved_pre_geometry = Some(PreFullscreenGeometry {
                client_rect: geom.visible,
                monitor_rect: mon_rect,
            });
            (geom.visible.relative_to(mon_rect), full_rel, geom.source)
        } else {
            let target_rel = self
                .fullscreen_ui
                .saved_pre_geometry
                .filter(|saved| saved.monitor_rect == mon_rect)
                .map_or(full_rel, |saved| saved.client_rect.relative_to(mon_rect));
            (full_rel, target_rel, None)
        };

        let (scrim_opaque_tx, scrim_opaque_rx) =
            if desired && style == DwmTransitionStyle::ScrimZoom {
                let (tx, rx) = std::sync::mpsc::sync_channel::<()>(1);
                (Some(tx), Some(rx))
            } else {
                (None, None)
            };
        let (apply_tx, apply_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);

        let theme_bg: gpui::Rgba = self.ui_palette().window_bg.into();
        let scrim_color_rgb = (
            vetra_core::num::f32_to_u8((theme_bg.r.clamp(0.0, 1.0) * 255.0).round()),
            vetra_core::num::f32_to_u8((theme_bg.g.clamp(0.0, 1.0) * 255.0).round()),
            vetra_core::num::f32_to_u8((theme_bg.b.clamp(0.0, 1.0) * 255.0).round()),
        );

        let started = self.fullscreen_ui.dwm_animator.start(DwmTransitionRequest {
            generation,
            main_hwnd_raw: hwnd_raw,
            monitor_rect: mon_rect,
            from_rect,
            to_rect,
            source_rect,
            entering: desired,
            style,
            scrim_color_rgb,
            on_scrim_opaque: scrim_opaque_tx.map(|tx| {
                Box::new(move || {
                    let _ = tx.try_send(());
                }) as Box<dyn FnOnce() + Send + 'static>
            }),
            on_apply_fullscreen: Box::new(move || {
                let _ = apply_tx.try_send(());
            }),
            on_complete: Box::new(move || {
                let _ = done_tx.try_send(());
            }),
        });
        if !started {
            return false;
        }

        self.fullscreen_ui.transition_pending_apply = Some(desired);
        self.fullscreen_ui.viewport_pretargeted = false;

        Self::spawn_fullscreen_transition_driver(
            main_window_handle,
            hwnd_raw,
            generation,
            desired,
            DwmTransitionSignals {
                scrim_opaque: scrim_opaque_rx,
                apply: apply_rx,
                done: done_rx,
            },
            cx,
        );

        true
    }

    pub(super) fn sync_window_fullscreen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let desired = self.is_fullscreen();
        if desired == self.fullscreen_ui.applied_window_fullscreen {
            return false;
        }

        // If an earlier transition is still in flight, cancel it and flush any deferred Win32
        // toggle before starting the opposite transition.
        self.fullscreen_ui.dwm_animator.cancel();
        if let Some(pending_desired) = self.fullscreen_ui.transition_pending_apply.take() {
            self.apply_window_fullscreen_now(pending_desired, false, window, cx);
        }

        self.fullscreen_ui.applied_window_fullscreen = desired;
        let use_scrim_zoom = if desired {
            let is_html5 = self
                .fullscreen_ui
                .state
                .is_tab_content_fullscreen(self.active_web_tab_id());
            self.fullscreen_ui.applied_was_html5 = is_html5;
            is_html5
        } else {
            let was_html5 = self.fullscreen_ui.applied_was_html5;
            self.fullscreen_ui.applied_was_html5 = false;
            was_html5
        };
        let transition_style = if use_scrim_zoom {
            DwmTransitionStyle::ScrimZoom
        } else {
            DwmTransitionStyle::Morph
        };
        let generation = self.fullscreen_ui.dwm_animator.next_generation();
        self.fullscreen_ui.transition_generation = generation;

        if desired {
            self.fullscreen_ui.chrome_reveal_started_at = None;
            self.select_state.dismiss();
            self.address.blur();
            self.close_all_popup_menus(cx);
            if self.chrome_metrics.pointer_near_top {
                self.chrome_metrics.pointer_near_top = false;
                if self
                    .settings
                    .panels
                    .iter()
                    .any(|p| p.edge == PanelEdge::Top && p.auto_hide)
                    && !self.toolbar.customize_active
                {
                    self.state.set_panel_visible("tab-bar", false);
                }
            }
            self.chrome_metrics.pointer_near_bottom = false;
            self.chrome_metrics.pointer_near_left = false;
            self.chrome_metrics.pointer_near_right = false;
        } else {
            self.fullscreen_ui.chrome_reveal_started_at = None;
        }

        let hwnd_raw = {
            let cached = self.window_hwnd.load(Ordering::Relaxed);
            if cached != 0 {
                cached
            } else {
                let fresh = raw_window_hwnd_usize(window);
                if fresh != 0 {
                    self.window_hwnd.store(fresh, Ordering::Relaxed);
                }
                fresh
            }
        };

        if !self.try_start_fullscreen_dwm_transition(
            desired,
            transition_style,
            hwnd_raw,
            generation,
            window,
            cx,
        ) {
            if !desired {
                self.fullscreen_ui.chrome_reveal_started_at =
                    (!cx.reduce_motion()).then(Instant::now);
            }
            self.apply_window_fullscreen_now(desired, true, window, cx);
        }
        true
    }

    pub(super) fn sync_window_title(&mut self, window: &mut Window) {
        let desired = if self.is_anonymous {
            format_anonymous_window_title(self.settings.language)
        } else {
            format_window_title(self.state.active_tab().map(|t| t.title.as_str()))
        };
        if self.last_window_title != desired {
            window.set_window_title(&desired);
            self.last_window_title = desired;
        }
    }

    fn spawn_fullscreen_transition_driver(
        main_window_handle: WindowHandle<VetraWindow>,
        hwnd_raw: usize,
        generation: u64,
        desired: bool,
        signals: DwmTransitionSignals,
        cx: &mut Context<Self>,
    ) {
        let DwmTransitionSignals {
            scrim_opaque: scrim_opaque_rx,
            apply: apply_rx,
            done: done_rx,
        } = signals;
        cx.spawn(async move |_, cx| {
            if let Some(scrim_opaque_rx) = scrim_opaque_rx {
                let opaque_res = cx
                    .background_executor()
                    .spawn(async move { scrim_opaque_rx.recv() })
                    .await;
                if opaque_res.is_ok() {
                    cx.update(|app| {
                        let _ = main_window_handle.update(app, |this, win, cx| {
                            if this.fullscreen_ui.transition_generation != generation
                                || this.fullscreen_ui.viewport_pretargeted
                            {
                                return;
                            }
                            this.pretarget_fullscreen_viewport(true, win, cx);
                            this.fullscreen_ui.viewport_pretargeted = true;
                        });
                    });
                }
            }

            let apply_res = cx
                .background_executor()
                .spawn(async move { apply_rx.recv() })
                .await;
            if apply_res.is_ok() {
                cx.update(|app| {
                    let _ = main_window_handle.update(app, |this, win, cx| {
                        if this.fullscreen_ui.transition_generation != generation {
                            return;
                        }
                        if let Some(pending) = this.fullscreen_ui.transition_pending_apply.take() {
                            this.apply_window_fullscreen_now(pending, false, win, cx);
                        }
                    });
                });
            }

            let done_res = cx
                .background_executor()
                .spawn(async move { done_rx.recv() })
                .await;
            if done_res.is_ok() {
                cx.update(|app| {
                    let _ = main_window_handle.update(app, |this, win, cx| {
                        if this.fullscreen_ui.transition_generation != generation {
                            return;
                        }
                        if let Some(pending) = this.fullscreen_ui.transition_pending_apply.take() {
                            this.apply_window_fullscreen_now(pending, false, win, cx);
                        }
                        if desired && this.is_fullscreen() {
                            cx.foreground_executor()
                                .spawn(async move {
                                    notify_windows_taskbar_fullscreen(hwnd_raw, true);
                                })
                                .detach();
                            let is_content_fs = this
                                .fullscreen_ui
                                .state
                                .is_tab_content_fullscreen(this.active_web_tab_id());
                            this.open_fullscreen_toast(is_content_fs, false, win, cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    pub(super) fn on_tick(
        &mut self,
        leave_poll: Option<ClientCursorPoll>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut needs_redraw = self.prune_closed_aux_windows(cx);
        if self.sync_fullscreen_toast_and_top_edge(leave_poll, window, cx) {
            needs_redraw = true;
        }

        // 1. Drain engine events (tick already ran outside App borrow).
        let events = self.engine.drain_events();
        let had_engine_events = !events.is_empty();
        for ev in events {
            if self.handle_engine_event(ev, window, cx) {
                needs_redraw = true;
            }
        }

        // 2-3. Hot-reload theme.css, init.js, and settings.cfg.
        if self.handle_hot_reloads(cx) {
            needs_redraw = true;
        }

        // 4. Advance active awake clock (excluding OS sleep/hibernation gaps) and run periodic
        //    idle tab unload sweeps once per awake minute through the shared beforeunload pipeline.
        let now = Instant::now();
        self.advance_startup_load_queue(now);
        let awake_now = self.session.awake_clock.tick(now);
        self.state.set_awake_elapsed(awake_now);
        if self.run_idle_unload_sweep(awake_now, cx) {
            needs_redraw = true;
        }

        if self.fullscreen_ui.state.expire_pending_exits(now) {
            needs_redraw = true;
        }
        self.tab_strip.opening_tabs.retain(|_, opened_at| {
            opened_at.is_none_or(|t| now.saturating_duration_since(t) < TAB_OPEN_PRUNE_AFTER)
        });
        self.reconcile_content_fullscreen_with_active_tab();
        if self.sync_window_fullscreen(window, cx) {
            needs_redraw = true;
        }
        self.sync_window_title(window);
        self.sync_periodic_session_persistence(now, had_engine_events || needs_redraw);
        self.sync_favicons_persistence(now, false);
        if self.sync_history_persistence(now, false) {
            needs_redraw = true;
        }

        if needs_redraw {
            if !is_hwnd_minimized(self.window_hwnd.load(Ordering::Relaxed)) {
                self.pending_paint_flush.store(true, Ordering::Release);
            }
            cx.notify();
        }
    }

    fn prune_closed_aux_windows(&mut self, cx: &App) -> bool {
        let mut needs_redraw = false;
        if let Some(existing) = self.main_menu.window
            && !cx
                .windows()
                .iter()
                .any(|win| win.window_id() == existing.window_id())
        {
            self.main_menu.window = None;
            needs_redraw = true;
        }
        if let Some(existing) = self.fullscreen_ui.toast_window
            && !cx
                .windows()
                .iter()
                .any(|win| win.window_id() == existing.window_id())
        {
            self.fullscreen_ui.toast_window = None;
        }
        needs_redraw
    }

    fn sync_fullscreen_toast_and_top_edge(
        &mut self,
        leave_poll: Option<ClientCursorPoll>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.fullscreen_ui.applied_window_fullscreen {
            let is_content_fs = self
                .fullscreen_ui
                .state
                .is_tab_content_fullscreen(self.active_web_tab_id());
            if let Some(toast) = self.fullscreen_ui.toast_window {
                let mut updated_width = None;
                let _ = toast.update(cx, |view, win, cx| {
                    updated_width = view.set_content_fullscreen(is_content_fs, win, cx);
                });
                if let Some(new_w) = updated_width {
                    self.fullscreen_ui.toast_width_px = new_w;
                }
                let toast_w = self.fullscreen_ui.toast_width_px;
                let in_keep_zone = leave_poll.is_some_and(|p| {
                    p.app_foreground
                        && is_fullscreen_toast_keep_zone(
                            p.x,
                            p.y,
                            p.client_width,
                            p.client_height,
                            toast_w,
                        )
                });
                let _ = toast.update(cx, |view, win, cx| {
                    view.set_cursor_in_keep_zone(in_keep_zone, win, cx);
                });
            } else if !self.fullscreen_ui.toast_opening
                && let Some(p) = leave_poll
                && p.app_foreground
            {
                let fs_key = self
                    .settings
                    .shortcuts
                    .primary_display(ShortcutAction::ToggleFullscreen);
                let copy =
                    fullscreen_toast_copy(self.settings.language, is_content_fs, fs_key.as_deref());
                let toast_w = measure_fullscreen_toast_width(&copy, window);
                let in_trigger = is_fullscreen_top_center_trigger(
                    p.x,
                    p.y,
                    p.client_width,
                    p.client_height,
                    toast_w,
                );
                if !in_trigger {
                    self.fullscreen_ui.toast_dismissed_in_trigger = false;
                } else if !self.fullscreen_ui.toast_dismissed_in_trigger {
                    self.open_fullscreen_toast(is_content_fs, true, window, cx);
                }
            }
            return false;
        }

        if !window.is_window_hovered() {
            return self.sync_unhovered_auto_hide_edges(leave_poll, window, cx);
        }
        false
    }
}

pub(in crate::window) fn resolve_unhovered_edge_cursor_sample(
    leave_poll: Option<ClientCursorPoll>,
) -> Option<(f32, f32)> {
    leave_poll.and_then(|p| {
        let in_client = p.cursor_over_window
            && p.x >= -2.0
            && p.x <= p.client_width + 2.0
            && p.y >= -2.0
            && p.y <= p.client_height + 2.0;
        in_client.then_some((p.x, p.y))
    })
}

impl VetraWindow {
    fn sync_unhovered_auto_hide_edges(
        &mut self,
        leave_poll: Option<ClientCursorPoll>,
        window: &Window,
        cx: &App,
    ) -> bool {
        let menu_open = self.is_any_popup_menu_open(cx);
        let mut changed = false;
        if self.chrome_metrics.pointer_near_top {
            let near_top = if let Some(p) = leave_poll.filter(|p| p.cursor_over_window) {
                next_top_edge_state(
                    self.chrome_metrics.pointer_near_top,
                    TopEdgePointerSample::LeavePoll {
                        x: p.x,
                        y: p.y,
                        client_width: p.client_width,
                    },
                    *self.chrome_metrics.expanded_chrome_bottom_y.borrow(),
                    menu_open,
                )
            } else {
                menu_open
            };
            if self.update_pointer_near_top(near_top) {
                changed = true;
            }
        }
        if self.chrome_metrics.pointer_near_left
            || self.chrome_metrics.pointer_near_right
            || self.chrome_metrics.pointer_near_bottom
        {
            let vp_size = window.viewport_size();
            let sample = resolve_unhovered_edge_cursor_sample(leave_poll);
            let next = compute_side_and_bottom_edge_hover(
                EdgeHoverState {
                    near_left: self.chrome_metrics.pointer_near_left,
                    near_right: self.chrome_metrics.pointer_near_right,
                    near_bottom: self.chrome_metrics.pointer_near_bottom,
                },
                sample,
                self.build_side_and_bottom_edge_geometry(
                    f32::from(vp_size.width),
                    f32::from(vp_size.height),
                ),
                menu_open,
            );
            if self.chrome_metrics.pointer_near_left != next.near_left {
                self.chrome_metrics.pointer_near_left = next.near_left;
                changed = true;
            }
            if self.chrome_metrics.pointer_near_right != next.near_right {
                self.chrome_metrics.pointer_near_right = next.near_right;
                changed = true;
            }
            if self.chrome_metrics.pointer_near_bottom != next.near_bottom {
                self.chrome_metrics.pointer_near_bottom = next.near_bottom;
                changed = true;
            }
        }
        changed
    }

    fn handle_engine_event(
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
                && !self.address_suggestions.search_items.is_empty()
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

    fn handle_hot_reloads(&mut self, cx: &mut Context<Self>) -> bool {
        let mut needs_redraw = false;

        // 2. Hot-reload theme.css
        if self.theme_dirty.swap(false, Ordering::AcqRel) {
            self.stylesheet = load_stylesheet_file(&self.config.theme_path);
            self.chrome_metrics.tab_bar_width_sample.set((0.0, 0.0));
            self.chrome_metrics.measured_new_tab_btn_width.set(0.0);
            self.sync_dialog_palettes(cx);
            info!("Hot-reloaded theme.css");
            needs_redraw = true;
        }

        // 3. Hot-reload init.js (deduplicate duplicate Win32 file-watcher notifications for the
        //    same write so `init.js` does not execute twice in a row).
        if self.script_dirty.swap(false, Ordering::AcqRel)
            && let Ok(src) = std::fs::read_to_string(&self.config.script_path)
            && src != self.last_script_source
            && let Some(ref mut se) = self.script_engine
        {
            self.last_script_source.clone_from(&src);
            match se.load_script(&src) {
                Ok(cmds) => {
                    self.apply_script_commands(cmds);
                    self.sync_intercepted_shortcuts();
                    info!("Hot-reloaded init.js");
                }
                Err(err) => {
                    warn!(%err, "Failed to hot-reload init.js");
                }
            }
            needs_redraw = true;
        }

        // 3b. Hot-reload settings.cfg (e.g. edited externally after revealing via Settings link)
        if !self.internal_pages.settings_slider_dragging
            && self.settings_dirty.swap(false, Ordering::AcqRel)
            && let Ok(raw) = std::fs::read_to_string(&self.config.settings_path)
        {
            let persistence = self.window_hub.borrow().settings_persistence.clone();
            if let Some(loaded) = persistence.parse_if_external_change(&raw)
                && loaded != self.settings
            {
                self.apply_loaded_settings(loaded, cx);
                info!("Hot-reloaded settings.cfg");
                needs_redraw = true;
            }
        }
        needs_redraw
    }

    fn run_idle_unload_sweep(&mut self, awake_now: Duration, cx: &mut Context<Self>) -> bool {
        let sweep_interval = idle_unload_sweep_interval();
        if self.state.unload_policy.enabled
            && self.close_confirm.active_close_batch.is_none()
            && self.close_confirm.active_before_unload_tab.is_none()
            && awake_now.saturating_sub(self.session.last_sweep_awake) >= sweep_interval
        {
            self.session.last_sweep_awake = awake_now;
            let mut candidates = self.state.collect_idle_unload_candidates();
            candidates.retain(|&id| !self.has_pending_js_dialog(id));
            if !candidates.is_empty() {
                self.begin_close_batch(candidates, CloseBatchKind::AutoUnloadIdleTabs, cx);
                return true;
            }
        }
        false
    }

    pub(super) fn refresh_tracked_window_placement(&mut self, window: &Window, cx: &App) {
        if !should_persist_window_bounds() {
            return;
        }
        let in_fullscreen = self.is_fullscreen()
            || self.fullscreen_ui.applied_window_fullscreen
            || self.fullscreen_ui.transition_pending_apply.is_some();
        let sampled = sample_window_placement_state(window, in_fullscreen);
        let display_uuid = window
            .display(cx)
            .and_then(|d| d.uuid().ok())
            .map(|u| u.to_string());
        if let Some(next) = next_tracked_window_placement(
            self.session.tracked_window_placement.as_ref(),
            sampled,
            display_uuid.as_deref(),
        ) {
            self.session.tracked_window_placement = Some(next);
        }
    }

    pub(super) fn current_window_session(&self) -> SavedWindowSession {
        build_persisted_window_session(
            &self.state,
            self.session.tracked_window_placement.clone(),
            &self.settings,
        )
    }

    pub(super) fn stage_unsaved_session_snapshot(&mut self, now: Instant) {
        if self.is_popup_window {
            return;
        }
        self.session.last_periodic_stage_at = Some(now);
        let mine = self.current_window_session();
        if self.is_anonymous {
            let mut hub = self.window_hub.borrow_mut();
            hub.update_window_snapshot(self.host_id, mine);
            return;
        }
        let current = {
            let mut hub = self.window_hub.borrow_mut();
            if hub.exiting_all {
                return;
            }
            hub.update_window_snapshot(self.host_id, mine.clone());
            let agg = if hub.windows.is_empty() {
                SavedSession::from_windows(vec![mine])
            } else {
                hub.aggregate_session()
            };
            hub.stage_aggregate_unsaved(agg.clone());
            agg
        };
        if current != self.session.pending_session {
            self.session.pending_session = current.clone();
            if current == self.window_hub.borrow().last_saved_session {
                self.session.dirty_since = None;
            } else {
                self.session.dirty_since.get_or_insert(now);
            }
        }
    }

    pub(super) fn sync_periodic_session_persistence(
        &mut self,
        now: Instant,
        had_session_events: bool,
    ) {
        if should_stage_periodic_session_snapshot(
            self.session.last_periodic_stage_at,
            now,
            had_session_events,
        ) {
            self.stage_unsaved_session_snapshot(now);
        }
        self.flush_due_session_persistence(now, false);
    }

    pub(super) fn sync_session_persistence(&mut self, now: Instant, force: bool) {
        self.stage_unsaved_session_snapshot(now);
        self.flush_due_session_persistence(now, force);
    }

    fn flush_due_session_persistence(&mut self, now: Instant, force: bool) {
        if self.is_popup_window || self.is_anonymous {
            return;
        }
        let exiting_all = self.window_hub.borrow().exiting_all;
        if exiting_all {
            return;
        }
        if let Some(since) = self.session.dirty_since
            && (force || now.saturating_duration_since(since) >= SESSION_SAVE_DEBOUNCE)
        {
            self.session.dirty_since = None;
            let mut hub = self.window_hub.borrow_mut();
            let agg = hub.aggregate_session();
            if force {
                hub.save_session_now(agg.clone());
            } else {
                hub.stage_session_background_write(agg.clone());
            }
            self.session.last_saved_session = agg;
        }
    }

    pub(super) fn stage_unsaved_favicons_snapshot(&mut self, now: Instant) {
        if self.is_anonymous {
            return;
        }
        self.favicons.dirty_since.get_or_insert(now);
        if let Ok(mut guard) = self.favicons.unsaved.lock() {
            *guard = Some(self.favicons.cache.clone());
        }
    }

    pub(super) fn sync_favicons_persistence(&mut self, now: Instant, force: bool) {
        if self.is_anonymous {
            return;
        }
        if let Some(since) = self.favicons.dirty_since
            && (force || now.saturating_duration_since(since) >= SESSION_SAVE_DEBOUNCE)
        {
            self.favicons.dirty_since = None;
            if let Ok(mut guard) = self.favicons.unsaved.lock() {
                *guard = None;
            }
            let (writer, bg) = {
                let hub = self.window_hub.borrow();
                (hub.favicons_writer.clone(), hub.background_executor.clone())
            };
            let snapshot = self.favicons.cache.clone();
            if force {
                writer.flush_now(Some(snapshot));
            } else {
                writer.spawn_background_write(snapshot, &bg);
            }
        }
    }

    pub(super) fn sync_history_persistence(&mut self, now: Instant, force: bool) -> bool {
        let mut rev_changed = false;
        let due_snapshot = if let Ok(mut guard) = self.shared_history.lock() {
            if guard.revision != self.observed_history_revision {
                self.observed_history_revision = guard.revision;
                rev_changed = true;
            }
            guard.take_due_snapshot(now, force)
        } else {
            None
        };
        if let Some(snapshot) = due_snapshot {
            let (writer, bg) = {
                let hub = self.window_hub.borrow();
                (hub.history_writer.clone(), hub.background_executor.clone())
            };
            if force {
                writer.flush_now(Some(snapshot));
            } else {
                writer.spawn_background_write(snapshot, &bg);
            }
        }
        rev_changed
            && self
                .state
                .active_tab()
                .and_then(vetra_core::Tab::internal_page)
                == Some(InternalPage::History)
    }

    pub(super) fn refresh_tab_cached_favicon(&mut self, tab_id: TabId, cx: Option<&mut App>) {
        let url_opt = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id && !t.is_internal())
            .map(|t| (t.url.clone(), t.lifecycle == TabLifecycle::Unloaded));
        let Some((url, is_unloaded)) = url_opt else {
            self.favicons.tab_favicons.remove(&tab_id);
            self.favicons
                .tab_favicon_opacity
                .borrow_mut()
                .remove(&tab_id);
            return;
        };
        if let Some(bytes) = self.favicons.cache.get(&url) {
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.favicon_png = Some(bytes.clone());
            }
            if let Some(app_cx) = cx
                && let Some(render_img) = decode_favicon_render_image(&bytes, app_cx)
            {
                self.favicons.tab_favicons.insert(tab_id, render_img);
                self.favicons.tab_favicon_opacity.borrow_mut().insert(
                    tab_id,
                    TabFaviconOpacityState::new_settled(is_unloaded, Instant::now()),
                );
                return;
            }
        }
        self.favicons.tab_favicons.remove(&tab_id);
        self.favicons
            .tab_favicon_opacity
            .borrow_mut()
            .remove(&tab_id);
    }

    pub(super) fn record_or_redirect_tab_visit(
        &mut self,
        tab_id: TabId,
        url: &str,
        now_instant: Instant,
    ) {
        if self.is_anonymous
            || self.settings.history_retention == HistoryRetention::Never
            || !is_recordable_history_url(url)
        {
            return;
        }
        let (nav_idx, title) =
            self.state
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .map_or((0, String::new()), |t| {
                    let known_title = t
                        .nav_entries
                        .get(t.nav_index)
                        .filter(|entry| entry.url == url && entry.title != url)
                        .map(|entry| entry.title.clone())
                        .or_else(|| (t.url == url && t.title != url).then(|| t.title.clone()))
                        .unwrap_or_default();
                    (t.nav_index, known_title)
                });
        let now_ms = current_unix_ms();
        let existing_in_flight = self
            .internal_pages
            .tab_active_visit
            .get(&tab_id)
            .copied()
            .filter(|&(prev_nav_idx, _, finished)| prev_nav_idx == nav_idx && !finished);

        let mut recorded_id = None;
        if let Ok(mut guard) = self.shared_history.lock() {
            if let Some((_, prev_entry_id, _)) = existing_in_flight {
                recorded_id = guard
                    .history
                    .update_entry_redirect_url(prev_entry_id, url, now_ms);
            }
            if recorded_id.is_none() {
                recorded_id = guard.history.record_visit(
                    url,
                    &title,
                    now_ms,
                    self.settings.history_retention,
                );
            }
            if recorded_id.is_some() {
                guard.mark_dirty(now_instant);
                self.observed_history_revision = guard.revision;
            }
        }
        if let Some(id) = recorded_id {
            self.internal_pages
                .tab_active_visit
                .insert(tab_id, (nav_idx, id, false));
        }
    }

    pub(super) fn update_recorded_tab_visit_title(
        &mut self,
        tab_id: TabId,
        url: &str,
        title: &str,
        now_instant: Instant,
    ) {
        if self.is_anonymous {
            return;
        }
        let Some(&(_, entry_id, _)) = self.internal_pages.tab_active_visit.get(&tab_id) else {
            return;
        };
        if let Ok(mut guard) = self.shared_history.lock()
            && guard.history.update_entry_title(entry_id, url, title)
        {
            guard.mark_dirty(now_instant);
            self.observed_history_revision = guard.revision;
        }
    }
}
