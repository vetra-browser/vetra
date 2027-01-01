use super::super::*;

struct DwmTransitionSignals {
    scrim_opaque: Option<std::sync::mpsc::Receiver<()>>,
    apply: std::sync::mpsc::Receiver<()>,
    done: std::sync::mpsc::Receiver<()>,
}

impl VetraWindow {
    pub(in crate::window) fn active_web_tab_id(&self) -> Option<TabId> {
        self.state
            .active_tab()
            .filter(|tab| !tab.is_internal() && tab.lifecycle != TabLifecycle::Unloaded)
            .map(|tab| tab.id)
    }

    pub(in crate::window) fn is_fullscreen(&self) -> bool {
        self.fullscreen_ui.state.is_active(self.active_web_tab_id())
    }

    pub(in crate::window) fn reconcile_content_fullscreen_with_active_tab(&mut self) {
        let active_web = self.active_web_tab_id();
        for (tab_id, will_resize) in self
            .fullscreen_ui
            .state
            .reconcile_active_web_tab(active_web)
        {
            let _ = self.engine.exit_fullscreen(tab_id, will_resize);
        }
    }

    pub(in crate::window) fn pretarget_fullscreen_viewport(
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

    pub(in crate::window) fn apply_window_fullscreen_now(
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
    pub(in crate::window) fn visual_fullscreen(&self) -> bool {
        match self.fullscreen_ui.transition_pending_apply {
            Some(pending_desired) => !pending_desired,
            None => self.is_fullscreen(),
        }
    }

    pub(in crate::window) fn try_start_fullscreen_dwm_transition(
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

    pub(in crate::window) fn sync_window_fullscreen(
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
}
