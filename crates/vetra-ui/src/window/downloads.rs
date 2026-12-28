use super::*;
use crate::dialogs::{
    DOWNLOADS_POPUP_GAP_BELOW_BAR_PX, DOWNLOADS_POPUP_SLIDE_OFFSET_PX, DOWNLOADS_POPUP_WIDTH_PX,
    DownloadsPopupCallbacks, DownloadsPopupView, downloads_popup_height,
};
use vetra_core::{
    DownloadId, DownloadRecord, DownloadState, ShortcutAction, default_downloads_dir,
};
use vetra_engine::DownloadUpdateEvent;

pub(super) fn downloads_file_path(session_path: &Path) -> PathBuf {
    session_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("downloads.cfg")
}

#[derive(Debug, Default)]
pub(super) struct SharedDownloadsStore {
    pub(super) history: vetra_core::DownloadHistory,
    pub(super) cef_to_id: HashMap<u32, DownloadId>,
    pub(super) id_to_cef: HashMap<DownloadId, u32>,
    pub(super) dirty: bool,
}

impl SharedDownloadsStore {
    pub(super) fn new(history: vetra_core::DownloadHistory) -> Self {
        Self {
            history,
            cef_to_id: HashMap::new(),
            id_to_cef: HashMap::new(),
            dirty: false,
        }
    }

    pub(super) fn apply_engine_update(
        &mut self,
        ev: &DownloadUpdateEvent,
        now_ms: i64,
    ) -> (DownloadId, bool, bool) {
        let (id, is_new) = if let Some(&existing_id) = self.cef_to_id.get(&ev.cef_download_id) {
            (existing_id, false)
        } else {
            let new_id = self.history.alloc_id();
            self.cef_to_id.insert(ev.cef_download_id, new_id);
            self.id_to_cef.insert(new_id, ev.cef_download_id);
            (new_id, true)
        };

        let prev = self.history.get(id).cloned();
        let prev_state = prev.as_ref().map(|r| r.state);
        let started_at_ms = prev.as_ref().map_or(now_ms, |r| r.started_at_ms);
        let finished_at_ms = if ev.state.is_finished() {
            prev.as_ref()
                .and_then(|r| r.finished_at_ms)
                .or(Some(now_ms))
        } else {
            None
        };
        let opened_or_acknowledged = if ev.state == DownloadState::Completed {
            prev.as_ref().is_some_and(|r| r.opened_or_acknowledged)
        } else {
            false
        };

        let filename = if !ev.suggested_name.trim().is_empty() {
            ev.suggested_name.clone()
        } else {
            prev.as_ref()
                .map(|r| r.filename.clone())
                .unwrap_or_else(|| "download".to_string())
        };
        let full_path = if !ev.full_path.as_os_str().is_empty() {
            ev.full_path.clone()
        } else {
            prev.as_ref()
                .map(|r| r.full_path.clone())
                .unwrap_or_default()
        };
        let url = if !ev.url.trim().is_empty() {
            ev.url.clone()
        } else {
            prev.as_ref().map(|r| r.url.clone()).unwrap_or_default()
        };
        let original_url = if !ev.original_url.trim().is_empty() {
            ev.original_url.clone()
        } else {
            prev.as_ref()
                .map(|r| r.original_url.clone())
                .unwrap_or_default()
        };

        self.history.upsert(DownloadRecord {
            id,
            url,
            original_url,
            filename,
            full_path,
            mime_type: ev.mime_type.clone(),
            total_bytes: ev.total_bytes,
            received_bytes: ev.received_bytes.max(0),
            current_speed_bps: ev.current_speed_bps.max(0),
            state: ev.state,
            started_at_ms,
            finished_at_ms,
            opened_or_acknowledged,
            can_resume: ev.can_resume,
        });

        if ev.state.is_finished() && !ev.can_resume {
            self.cef_to_id.remove(&ev.cef_download_id);
            self.id_to_cef.remove(&id);
        }

        let needs_persist = is_new || prev_state != Some(ev.state);
        if needs_persist {
            self.dirty = true;
        }
        (id, is_new || ev.is_new, needs_persist)
    }

    pub(super) fn cef_id_for(&self, id: DownloadId) -> Option<u32> {
        self.id_to_cef.get(&id).copied()
    }

    pub(super) fn mark_opened_or_acknowledged(&mut self, id: DownloadId) -> bool {
        self.history.mark_opened_or_acknowledged(id)
    }

    pub(super) fn remove(&mut self, id: DownloadId) -> (bool, Option<u32>) {
        let cef_id = self.id_to_cef.remove(&id);
        if let Some(cef_id) = cef_id {
            self.cef_to_id.remove(&cef_id);
        }
        if self.history.remove(id).is_some() {
            self.dirty = true;
            (true, cef_id)
        } else {
            (false, cef_id)
        }
    }

    pub(super) fn clear_finished(&mut self) -> (usize, Vec<u32>) {
        let finished_ids: Vec<DownloadId> = self
            .history
            .entries()
            .iter()
            .filter(|e| e.state.is_finished())
            .map(|e| e.id)
            .collect();
        let mut canceled_cef_ids = Vec::new();
        for id in finished_ids {
            if let Some(cef_id) = self.id_to_cef.remove(&id) {
                self.cef_to_id.remove(&cef_id);
                canceled_cef_ids.push(cef_id);
            }
        }
        let removed = self.history.clear_finished();
        if removed > 0 {
            self.dirty = true;
        }
        (removed, canceled_cef_ids)
    }

    pub(super) fn clear_all(&mut self) {
        self.history = vetra_core::DownloadHistory::new();
        self.cef_to_id.clear();
        self.id_to_cef.clear();
        self.dirty = false;
    }

    pub(super) fn flush_if_dirty(&mut self, path: &Path) {
        if !self.dirty {
            return;
        }
        if let Err(err) = self.history.save_to_file(path) {
            warn!(%err, path = %path.display(), "Failed to save download history");
        } else {
            self.dirty = false;
        }
    }
}

pub(super) fn flush_shared_downloads_slot(slot: &Arc<Mutex<SharedDownloadsStore>>, path: &Path) {
    if let Ok(mut guard) = slot.lock() {
        guard.flush_if_dirty(path);
    }
}

impl VetraWindow {
    pub(super) fn active_downloads_store(&self) -> Arc<Mutex<SharedDownloadsStore>> {
        if self.is_anonymous {
            self.window_hub.borrow().anonymous_downloads.clone()
        } else {
            self.window_hub.borrow().shared_downloads.clone()
        }
    }

    pub(super) fn is_downloads_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.downloads_popup_opening, self.downloads_window, cx)
    }

    pub(super) fn downloads_button_state(&self) -> (Option<f32>, bool, bool) {
        let store = self.active_downloads_store();
        let Ok(guard) = store.lock() else {
            return (None, false, false);
        };
        (
            guard.history.aggregate_progress(),
            guard.history.has_active(),
            guard.history.has_unacknowledged_finished(),
        )
    }

    pub(super) fn should_show_downloads_button(&self, cx: &App) -> bool {
        if !self.settings.hide_downloads_when_empty
            || self.customize_toolbar_active
            || self.is_downloads_popup_open(cx)
        {
            return true;
        }
        let (_, has_active, has_unacknowledged) = self.downloads_button_state();
        has_active || has_unacknowledged
    }

    pub(super) fn downloads_entries_snapshot(&self) -> Vec<DownloadRecord> {
        let store = self.active_downloads_store();
        store
            .lock()
            .map(|g| g.history.entries().to_vec())
            .unwrap_or_default()
    }

    pub(super) fn persist_downloads_if_regular(&self) {
        if self.is_anonymous {
            return;
        }
        let path = downloads_file_path(&self.config.session_path);
        let store = self.window_hub.borrow().shared_downloads.clone();
        flush_shared_downloads_slot(&store, &path);
    }

    pub(super) fn sync_downloads_popup_contents(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.downloads_window else {
            return;
        };
        let entries = self.downloads_entries_snapshot();
        let _ = handle.update(cx, |view, _, cx| {
            view.set_entries(entries, cx);
        });
    }

    pub(super) fn broadcast_downloads_updated(&mut self, cx: &mut Context<Self>) {
        self.sync_downloads_popup_contents(cx);
        cx.notify();
        let self_host_id = self.host_id;
        let target_anon = self.is_anonymous;
        let sibling_handles: Vec<WindowHandle<VetraWindow>> = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .filter(|w| w.host_id != self_host_id && w.is_anonymous == target_anon)
            .map(|w| w.handle)
            .collect();
        if sibling_handles.is_empty() {
            return;
        }
        cx.spawn(async move |_this, cx| {
            for handle in sibling_handles {
                let _ = handle.update(cx, |view, _, cx| {
                    view.sync_downloads_popup_contents(cx);
                    view.pending_paint_flush.store(true, Ordering::Release);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn handle_download_updated(
        &mut self,
        ev: DownloadUpdateEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = if ev.is_anonymous {
            self.window_hub.borrow().anonymous_downloads.clone()
        } else {
            self.window_hub.borrow().shared_downloads.clone()
        };
        let now_ms = current_unix_ms();
        let (_id, is_new, needs_persist) = {
            let mut guard = store.lock().expect("downloads store lock");
            guard.apply_engine_update(&ev, now_ms)
        };
        if needs_persist && !ev.is_anonymous {
            self.persist_downloads_if_regular();
        }
        self.broadcast_downloads_updated(cx);

        if is_new && ev.is_anonymous == self.is_anonymous && !self.is_downloads_popup_open(cx) {
            self.open_downloads_popup(window, cx);
        }
    }

    pub(super) fn close_downloads_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.downloads_popup_open_gen = self.downloads_popup_open_gen.wrapping_add(1);
        self.downloads_popup_opening = false;
        let animations = self.settings.animations;
        match advance_popup_close_slots(
            &mut self.downloads_window,
            &mut self.downloads_popup_hwnd,
            &mut self.closing_downloads_window,
            &mut self.closing_downloads_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                }
                let _ = active.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                }
                let closing_hwnd = self.closing_downloads_hwnd;
                if closing_hwnd != 0 {
                    make_popup_hwnd_clickthrough(closing_hwnd);
                }
                self.bump_animation_pacing();
                let parent_entity = cx.entity().downgrade();
                let on_complete: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
                    let parent = parent_entity.clone();
                    app.spawn(async move |cx| {
                        let _ = parent.update(cx, |this, cx| {
                            if let Some(done) = this.closing_downloads_window.take() {
                                let h = this.closing_downloads_hwnd;
                                this.closing_downloads_hwnd = 0;
                                if h != 0 {
                                    this.active_popup_hwnds.retain(|&x| x != h);
                                }
                                let _ = done.update(cx, |_, win, _| {
                                    remove_gpui_window_cleanly(win);
                                });
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                });
                let started = closing
                    .update(cx, |view, _win, cx| view.begin_exit(on_complete, cx))
                    .unwrap_or(false);
                if !started {
                    let _ = self.closing_downloads_window.take();
                    self.closing_downloads_hwnd = 0;
                    let _ = closing.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                }
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_downloads_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_downloads_popup_open(cx) {
            self.close_downloads_popup(false, cx);
            return;
        }
        if was_menu_recently_closed(self.downloads_popup_closed_at, Instant::now()) {
            return;
        }
        self.open_downloads_popup(window, cx);
    }

    pub(super) fn open_downloads_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_all_popup_menus(cx);
        let parent_hwnd = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let entries = self.downloads_entries_snapshot();
        let popup_w = DOWNLOADS_POPUP_WIDTH_PX;
        let popup_h = downloads_popup_height(entries.len());

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        let downloads_bounds = self
            .toolbar_item_bounds
            .get(&ToolbarItemKey {
                item: ToolbarItem::Downloads,
                occurrence: 0,
            })
            .and_then(|slot| *slot.borrow());
        let menu_bounds = self
            .toolbar_item_bounds
            .get(&ToolbarItemKey {
                item: ToolbarItem::Menu,
                occurrence: 0,
            })
            .and_then(|slot| *slot.borrow());
        let (local_x, local_y) = if let Some(b) = downloads_bounds {
            (
                (f32::from(b.right()) - popup_w).max(8.0),
                f32::from(b.bottom()) + DOWNLOADS_POPUP_GAP_BELOW_BAR_PX,
            )
        } else if let Some(b) = menu_bounds {
            (
                (f32::from(b.right()) - popup_w).max(8.0),
                f32::from(b.bottom()) + DOWNLOADS_POPUP_GAP_BELOW_BAR_PX,
            )
        } else {
            let win_size = window.viewport_size();
            let fallback_y = self.last_viewport.borrow().y as f32 / parent_scale.max(0.01);
            (
                (f32::from(win_size.width) - popup_w - 8.0).max(8.0),
                fallback_y.max(76.0) + DOWNLOADS_POPUP_GAP_BELOW_BAR_PX,
            )
        };
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd, local_x, local_y, parent_scale);

        let popup_x = (f32::from(parent_bounds.origin.x) + local_x).max(0.0);
        let popup_y = f32::from(parent_bounds.origin.y) + local_y;
        let popup_bounds = gpui::Bounds {
            origin: gpui::point(px(popup_x), px(popup_y)),
            size: gpui::size(px(popup_w), px(popup_h)),
        };

        let parent_entity = cx.entity().downgrade();
        let make_id_cb = |f: fn(&mut VetraWindow, DownloadId, &mut Context<VetraWindow>)| {
            let parent = parent_entity.clone();
            Rc::new(move |id: DownloadId, app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, |this, cx| f(this, id, cx));
                })
                .detach();
            })
        };

        let on_open_file = {
            let parent = parent_entity.clone();
            Rc::new(move |id: DownloadId, app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, |this, cx| {
                        this.close_downloads_popup(false, cx);
                        this.open_download_file(id, cx);
                    });
                })
                .detach();
            })
        };
        let on_show_in_folder = {
            let parent = parent_entity.clone();
            Rc::new(move |id: DownloadId, app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, |this, cx| {
                        this.close_downloads_popup(false, cx);
                        this.show_download_in_folder(id, cx);
                    });
                })
                .detach();
            })
        };
        let on_clear_finished = {
            let parent = parent_entity.clone();
            Rc::new(move |app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, |this, cx| {
                        this.clear_finished_downloads(cx);
                    });
                })
                .detach();
            })
        };
        let on_open_downloads_folder = {
            let parent = parent_entity.clone();
            Rc::new(move |app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, |this, cx| {
                        this.close_downloads_popup(false, cx);
                        this.open_downloads_folder_in_os();
                    });
                })
                .detach();
            })
        };
        let on_open_all_downloads = {
            let parent = parent_entity.clone();
            Rc::new(move |app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, |this, cx| {
                        this.close_downloads_popup(false, cx);
                        this.open_internal_tab(InternalPage::Downloads, cx);
                    });
                })
                .detach();
            })
        };
        let on_dismiss = {
            let parent = parent_entity.clone();
            Rc::new(move |app: &mut App| {
                let parent = parent.clone();
                app.spawn(async move |cx| {
                    let _ = parent.update(cx, |this, cx| {
                        this.close_downloads_popup(false, cx);
                    });
                })
                .detach();
            })
        };

        let callbacks = DownloadsPopupCallbacks {
            on_open_file,
            on_show_in_folder,
            on_pause: make_id_cb(VetraWindow::pause_download_by_id),
            on_resume: make_id_cb(VetraWindow::resume_download_by_id),
            on_cancel: make_id_cb(VetraWindow::cancel_download_by_id),
            on_retry: make_id_cb(VetraWindow::retry_download_by_id),
            on_remove: make_id_cb(VetraWindow::remove_download_by_id),
            on_clear_finished,
            on_open_downloads_folder,
            on_open_all_downloads,
            on_dismiss,
        };

        let all_downloads_hint = self
            .settings
            .shortcuts
            .primary_display(ShortcutAction::OpenDownloads)
            .map(SharedString::from);
        let palette = self.ui_palette();
        let language = self.settings.language;
        let animations_enabled = self.settings.animations;
        self.downloads_popup_open_gen = self.downloads_popup_open_gen.wrapping_add(1);
        let open_gen = self.downloads_popup_open_gen;
        self.downloads_popup_opening = true;
        self.bump_animation_pacing();
        cx.notify();

        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-downloads-popup", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    DownloadsPopupView::new(
                        palette,
                        language,
                        entries,
                        all_downloads_hint,
                        animations_enabled,
                        callbacks,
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
                    if view.downloads_popup_open_gen != open_gen {
                        view.downloads_popup_opening = false;
                        should_close = true;
                        return;
                    }
                    view.downloads_popup_opening = false;
                    view.downloads_window = Some(handle);
                    view.downloads_popup_hwnd = popup_hwnd;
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
                    target_y_px - (DOWNLOADS_POPUP_SLIDE_OFFSET_PX * sf).round() as i32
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
                warn!(%err, "Failed to open downloads popup window");
                let _ = this.update(cx, |view, cx| {
                    if view.downloads_popup_open_gen == open_gen {
                        view.downloads_popup_opening = false;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn open_download_file(&mut self, id: DownloadId, cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let path = {
            let mut guard = store.lock().expect("downloads store lock");
            guard.mark_opened_or_acknowledged(id);
            guard.history.get(id).map(|r| r.full_path.clone())
        };
        if let Some(p) = path {
            open_path_in_os(&p);
        }
        self.broadcast_downloads_updated(cx);
    }

    pub(super) fn show_download_in_folder(&mut self, id: DownloadId, cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let path = {
            let mut guard = store.lock().expect("downloads store lock");
            guard.mark_opened_or_acknowledged(id);
            guard.history.get(id).map(|r| r.full_path.clone())
        };
        if let Some(p) = path {
            show_file_in_os_folder(&p);
        }
        self.broadcast_downloads_updated(cx);
    }

    pub(super) fn pause_download_by_id(&mut self, id: DownloadId, _cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let cef_id = store.lock().ok().and_then(|g| g.cef_id_for(id));
        if let Some(cef_id) = cef_id {
            self.engine.pause_download(cef_id);
        }
    }

    pub(super) fn resume_download_by_id(&mut self, id: DownloadId, cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let cef_id = store.lock().ok().and_then(|g| g.cef_id_for(id));
        if let Some(cef_id) = cef_id {
            self.engine.resume_download(cef_id);
        } else {
            self.retry_download_by_id(id, cx);
        }
    }

    pub(super) fn cancel_download_by_id(&mut self, id: DownloadId, _cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let cef_id = store.lock().ok().and_then(|g| g.cef_id_for(id));
        if let Some(cef_id) = cef_id {
            self.engine.cancel_download(cef_id);
        }
    }

    pub(super) fn retry_download_by_id(&mut self, id: DownloadId, cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let url = store.lock().ok().and_then(|g| {
            g.history.get(id).map(|r| {
                if !r.url.trim().is_empty() {
                    r.url.clone()
                } else {
                    r.original_url.clone()
                }
            })
        });
        let Some(url) = url.filter(|u| !u.trim().is_empty()) else {
            return;
        };
        if let Some(tab_id) = self.active_web_tab_id().or_else(|| {
            self.state
                .tabs
                .iter()
                .find(|t| t.internal_page().is_none() && t.lifecycle != TabLifecycle::Unloaded)
                .map(|t| t.id)
        }) {
            let _ = self.engine.start_download(tab_id, &url);
        } else {
            self.open_new_tab(url, cx);
        }
    }

    pub(super) fn copy_download_link(&mut self, id: DownloadId, cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let url = store.lock().ok().and_then(|g| {
            g.history.get(id).map(|r| {
                if !r.url.trim().is_empty() {
                    r.url.clone()
                } else {
                    r.original_url.clone()
                }
            })
        });
        if let Some(url) = url.filter(|u| !u.trim().is_empty()) {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
        }
    }

    pub(super) fn remove_download_by_id(&mut self, id: DownloadId, cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let (removed, cef_id) = {
            let mut guard = store.lock().expect("downloads store lock");
            guard.remove(id)
        };
        if let Some(cef_id) = cef_id {
            self.engine.cancel_download(cef_id);
        }
        if removed {
            self.persist_downloads_if_regular();
            self.broadcast_downloads_updated(cx);
        }
    }

    pub(super) fn clear_finished_downloads(&mut self, cx: &mut Context<Self>) {
        let store = self.active_downloads_store();
        let (removed, canceled_cef_ids) = {
            let mut guard = store.lock().expect("downloads store lock");
            guard.clear_finished()
        };
        for cef_id in canceled_cef_ids {
            self.engine.cancel_download(cef_id);
        }
        if removed > 0 {
            self.persist_downloads_if_regular();
            self.broadcast_downloads_updated(cx);
        }
    }

    pub(super) fn open_downloads_folder_in_os(&self) {
        let dir = self
            .settings
            .downloads_dir
            .clone()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(default_downloads_dir);
        let _ = std::fs::create_dir_all(&dir);
        open_path_in_os(&dir);
    }

    pub(super) fn effective_downloads_dir_display(&self) -> String {
        self.settings
            .downloads_dir
            .clone()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(default_downloads_dir)
            .to_string_lossy()
            .into_owned()
    }

    pub(super) fn choose_downloads_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner_hwnd = raw_window_hwnd_usize(window);
        let title = self
            .settings
            .language
            .strings()
            .settings_downloads_folder
            .to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let picked = show_pick_folder_dialog_blocking(owner_hwnd, &title);
            let _ = tx.send(picked);
        });
        cx.spawn(async move |this, cx| {
            let picked = loop {
                match rx.try_recv() {
                    Ok(val) => break val,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break None,
                }
            };
            if let Some(dir) = picked {
                let _ = this.update(cx, |view, cx| {
                    view.settings.downloads_dir = Some(dir);
                    view.engine.set_download_preferences(
                        view.settings.downloads_dir.clone(),
                        view.settings.ask_where_to_save_downloads,
                    );
                    view.persist_and_sync_settings(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn reset_downloads_dir(&mut self, cx: &mut Context<Self>) {
        if self.settings.downloads_dir.is_none() {
            return;
        }
        self.settings.downloads_dir = None;
        self.engine
            .set_download_preferences(None, self.settings.ask_where_to_save_downloads);
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn toggle_ask_where_to_save_downloads(&mut self, cx: &mut Context<Self>) {
        self.settings.ask_where_to_save_downloads = !self.settings.ask_where_to_save_downloads;
        self.engine.set_download_preferences(
            self.settings.downloads_dir.clone(),
            self.settings.ask_where_to_save_downloads,
        );
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(super) fn toggle_hide_downloads_when_empty(&mut self, cx: &mut Context<Self>) {
        self.settings.hide_downloads_when_empty = !self.settings.hide_downloads_when_empty;
        self.persist_and_sync_settings(cx);
        cx.notify();
    }
}
