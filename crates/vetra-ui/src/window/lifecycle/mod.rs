mod engine_events;
mod fullscreen;
mod persistence;

use super::*;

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
}
