use super::*;
use vetra_core::{
    PageContextMenuRequest, PageContextTabSnapshot, PageMenuAction, PageMenuEntrySpec,
    PageMenuRowKind, PageMenuSubmenuKind, PageSaveFormat, build_page_context_menu,
    extract_plain_text_url, is_safe_openable_link_url, is_safe_openable_media_url,
    resolve_effective_page_url, strip_view_source_prefix, suggest_page_save_filename,
};
use vetra_engine::EngineContextCommand;

#[derive(Default)]
pub(super) struct PageContextMenuState {
    pub(super) opening: bool,
    pub(super) window: Option<WindowHandle<PageContextMenuView>>,
    pub(super) closing_window: Option<WindowHandle<PageContextMenuView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) rect_px: Option<(i32, i32, i32, i32, f32)>,
    pub(super) area_px: Option<(i32, i32, i32, i32)>,
    pub(super) context: Option<(TabId, PageContextMenuRequest, Vec<PageMenuEntrySpec>)>,
    pub(super) submenu_opening: bool,
    pub(super) submenu_window: Option<WindowHandle<SubmenuPopupView>>,
    pub(super) closing_submenu_window: Option<WindowHandle<SubmenuPopupView>>,
    pub(super) submenu_hwnd: usize,
    pub(super) closing_submenu_hwnd: usize,
    pub(super) submenu_kind: Option<PageMenuSubmenuKind>,
    pub(super) submenu_timer_gen: u64,
    pub(super) open_gen: u64,
}

fn encode_search_query(raw: &str) -> String {
    let trimmed: String = raw.trim().chars().take(1024).collect();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len() + 16);
    for &byte in trimmed.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            other => {
                use std::fmt::Write;
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

impl VetraWindow {
    pub(super) fn is_page_context_menu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.page_context_menu.opening,
            self.page_context_menu.window,
            cx,
        )
    }

    pub(super) fn is_page_submenu_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.page_context_menu.submenu_opening,
            self.page_context_menu.submenu_window,
            cx,
        )
    }

    fn flush_closing_page_popups(&mut self, cx: &mut Context<Self>) {
        self.page_context_menu.closing_submenu_hwnd = 0;
        if let Some(closing_sub) = self.page_context_menu.closing_submenu_window.take() {
            let _ = closing_sub.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        self.page_context_menu.closing_hwnd = 0;
        if let Some(closing_main) = self.page_context_menu.closing_window.take() {
            let _ = closing_main.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn close_page_submenu(&mut self, animate: bool, cx: &mut Context<Self>) {
        self.page_context_menu.submenu_timer_gen =
            self.page_context_menu.submenu_timer_gen.wrapping_add(1);
        let old_hwnd = self.page_context_menu.submenu_hwnd;
        self.page_context_menu.submenu_hwnd = 0;
        if old_hwnd != 0 {
            self.active_popup_hwnds.retain(|&h| h != old_hwnd);
        }
        self.page_context_menu.submenu_opening = false;
        self.page_context_menu.submenu_kind = None;
        if let Some(parent) = self.page_context_menu.window {
            let _ = parent.update(cx, |menu_view, _, cx| {
                menu_view.set_open_submenu(None, cx);
            });
        }
        let Some(existing) = self.page_context_menu.submenu_window.take() else {
            if !animate {
                self.page_context_menu.closing_submenu_hwnd = 0;
                if let Some(closing_sub) = self.page_context_menu.closing_submenu_window.take() {
                    let _ = closing_sub.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                }
            }
            return;
        };
        if !animate || !self.settings.animations {
            self.page_context_menu.closing_submenu_hwnd = 0;
            if let Some(prev) = self.page_context_menu.closing_submenu_window.take() {
                let _ = prev.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            }
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
            return;
        }
        make_popup_hwnd_clickthrough(old_hwnd);
        if let Some(prev_closing) = self
            .page_context_menu
            .closing_submenu_window
            .replace(existing)
        {
            let _ = prev_closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        self.page_context_menu.closing_submenu_hwnd = old_hwnd;
        let _ = existing.update(cx, |view, _win, cx| {
            view.begin_close(cx);
        });
        self.bump_animation_pacing();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::motion::POPUP_EXIT_DURATION)
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.page_context_menu.closing_submenu_window == Some(existing) {
                    view.page_context_menu.closing_submenu_window = None;
                    view.page_context_menu.closing_submenu_hwnd = 0;
                }
                let _ = existing.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            });
        })
        .detach();
    }

    pub(super) fn close_page_context_menu(&mut self, animate: bool, cx: &mut Context<Self>) {
        self.close_page_submenu(animate, cx);
        self.page_context_menu.open_gen = self.page_context_menu.open_gen.wrapping_add(1);
        self.page_context_menu.opening = false;
        let old_hwnd = self.page_context_menu.hwnd;
        self.page_context_menu.hwnd = 0;
        if old_hwnd != 0 {
            self.active_popup_hwnds.retain(|&h| h != old_hwnd);
        }
        self.page_context_menu.rect_px = None;
        self.page_context_menu.area_px = None;
        if let Some((tab_id, req, _)) = self.page_context_menu.context.take() {
            self.engine.dismiss_context_menu(tab_id, req.menu_id);
        }

        let Some(existing) = self.page_context_menu.window.take() else {
            if !animate {
                self.flush_closing_page_popups(cx);
            }
            return;
        };
        if !animate || !self.settings.animations {
            self.flush_closing_page_popups(cx);
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
            return;
        }
        make_popup_hwnd_clickthrough(old_hwnd);
        if let Some(prev_closing) = self.page_context_menu.closing_window.replace(existing) {
            let _ = prev_closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        self.page_context_menu.closing_hwnd = old_hwnd;
        let _ = existing.update(cx, |view, _win, cx| {
            view.begin_close(cx);
        });
        self.bump_animation_pacing();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::motion::POPUP_EXIT_DURATION)
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.page_context_menu.closing_window == Some(existing) {
                    view.page_context_menu.closing_window = None;
                    view.page_context_menu.closing_hwnd = 0;
                }
                let _ = existing.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            });
        })
        .detach();
    }

    pub(super) fn schedule_page_submenu(
        &mut self,
        target_kind: Option<PageMenuSubmenuKind>,
        cx: &mut Context<Self>,
    ) {
        self.page_context_menu.submenu_timer_gen =
            self.page_context_menu.submenu_timer_gen.wrapping_add(1);
        let timer_gen = self.page_context_menu.submenu_timer_gen;
        let delay = match target_kind {
            Some(kind) => {
                if self.page_context_menu.submenu_kind == Some(kind)
                    && self.is_page_submenu_open(cx)
                {
                    return;
                }
                Duration::from_millis(140)
            }
            None => {
                if !self.is_page_submenu_open(cx) {
                    return;
                }
                Duration::from_millis(220)
            }
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |view, cx| {
                if view.page_context_menu.submenu_timer_gen != timer_gen
                    || !view.is_page_context_menu_open(cx)
                {
                    return;
                }
                match target_kind {
                    Some(kind) => view.open_page_submenu(kind, cx),
                    None => view.close_page_submenu(true, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn open_page_submenu(&mut self, kind: PageMenuSubmenuKind, cx: &mut Context<Self>) {
        if self.page_context_menu.submenu_kind == Some(kind) && self.is_page_submenu_open(cx) {
            return;
        }
        self.close_page_submenu(false, cx);

        let Some((tab_id, ref req, ref parent_entries)) = self.page_context_menu.context else {
            return;
        };
        let req_snapshot = req.clone();
        let Some((p_left, p_top, p_right, _p_bottom, sf)) = self.page_context_menu.rect_px else {
            return;
        };
        let Some((area_left, area_top, area_right, area_bottom)) = self.page_context_menu.area_px
        else {
            return;
        };
        let Some(row_top_unscrolled) = page_context_menu_submenu_row_top_y(parent_entries, kind)
        else {
            return;
        };
        let scroll_y = self
            .page_context_menu
            .window
            .and_then(|h| h.read_with(cx, |v, _| v.scroll_offset_y()).ok())
            .unwrap_or(0.0);
        let row_top_logical = (row_top_unscrolled - scroll_y).max(1.0);
        let Some(submenu_rows) = parent_entries.iter().find_map(|entry| match entry {
            PageMenuEntrySpec::Item(row) => match row.kind {
                PageMenuRowKind::Submenu { kind: k, ref items } if k == kind && row.enabled => {
                    Some(items.clone())
                }
                _ => None,
            },
            PageMenuEntrySpec::Divider => None,
        }) else {
            return;
        };
        if submenu_rows.is_empty() {
            return;
        }

        let main_handle = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .find_map(|e| (e.host_id == self.host_id).then_some(e.handle));
        let weak_self = cx.entity().downgrade();

        let entries: Vec<SubmenuEntry> = submenu_rows
            .into_iter()
            .filter_map(|row| {
                let PageMenuRowKind::Action(action) = row.kind else {
                    return None;
                };
                let req_for_cb = req_snapshot.clone();
                let main_h = main_handle;
                let weak_h = weak_self.clone();
                let cb: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
                    let req_cloned = req_for_cb.clone();
                    if let Some(handle) = main_h {
                        app.spawn(async move |cx| {
                            let _ = handle.update(cx, |this, main_win, cx| {
                                this.dispatch_page_menu_selection(
                                    tab_id,
                                    req_cloned,
                                    action,
                                    Some(main_win),
                                    cx,
                                );
                            });
                        })
                        .detach();
                    } else {
                        let weak = weak_h.clone();
                        app.spawn(async move |cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.dispatch_page_menu_selection(
                                    tab_id, req_cloned, action, None, cx,
                                );
                            });
                        })
                        .detach();
                    }
                });
                Some(SubmenuEntry::Item(SubmenuItemSpec {
                    id: SharedString::from(row.id),
                    label: SharedString::from(row.label),
                    hint: row.hint.map(SharedString::from),
                    subtitle: None,
                    icon: None,
                    image: None,
                    disabled: !row.enabled,
                    on_click: cb,
                }))
            })
            .collect();
        if entries.is_empty() {
            return;
        }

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

        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss_self = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_page_submenu(true, cx);
                });
            })
            .detach();
        });

        let palette = self.ui_palette();
        let bg_test = is_background_test_mode();
        self.page_context_menu.submenu_opening = true;
        self.page_context_menu.submenu_kind = Some(kind);
        if let Some(parent) = self.page_context_menu.window {
            let _ = parent.update(cx, |menu_view, _, cx| {
                menu_view.set_open_submenu(Some(kind), cx);
            });
        }

        let entries_for_measure = entries.clone();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-page-submenu", false, None),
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
                configure_frameless_popup_menu_hwnd(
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
                let _ = this.update(cx, |view, cx| {
                    view.page_context_menu.submenu_opening = false;
                    if !view.is_page_context_menu_open(cx)
                        || view.page_context_menu.submenu_kind != Some(kind)
                    {
                        let _ = handle.update(cx, |_, win, _| {
                            remove_gpui_window_cleanly(win);
                        });
                        return;
                    }
                    view.page_context_menu.submenu_window = Some(handle);
                    view.page_context_menu.submenu_hwnd = submenu_hwnd;
                    if submenu_hwnd != 0 && !view.active_popup_hwnds.contains(&submenu_hwnd) {
                        view.active_popup_hwnds.push(submenu_hwnd);
                    }
                    view.spawn_popup_dismiss_watcher(submenu_hwnd, cx);
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.page_context_menu.submenu_opening = false;
                    view.page_context_menu.submenu_kind = None;
                    if let Some(parent) = view.page_context_menu.window {
                        let _ = parent.update(cx, |menu_view, _, cx| {
                            menu_view.set_open_submenu(None, cx);
                        });
                    }
                });
                warn!(%err, "Failed to open page context submenu popup");
            }
        })
        .detach();
    }

    pub(super) fn open_page_context_menu(
        &mut self,
        tab_id: TabId,
        request: PageContextMenuRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_snap) = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .filter(|t| {
                self.state.active_tab == Some(tab_id)
                    && !t.is_internal()
                    && t.lifecycle != TabLifecycle::Unloaded
            })
            .map(|t| PageContextTabSnapshot {
                is_loading: t.is_loading,
                can_go_back: t.can_go_back,
                can_go_forward: t.can_go_forward,
                is_anonymous: self.is_anonymous,
                tab_url: t.url.clone(),
            })
        else {
            self.engine.dismiss_context_menu(tab_id, request.menu_id);
            return;
        };

        let hints = resolve_page_menu_shortcut_hints(&self.settings.shortcuts);
        let entries = build_page_context_menu(&request, &tab_snap, self.settings.language, &hints);
        if entries.is_empty() {
            self.engine.dismiss_context_menu(tab_id, request.menu_id);
            return;
        }

        if matches!(self.shortcut_edit, ShortcutEditState::Recording { .. }) {
            self.shortcut_edit = ShortcutEditState::Idle;
        }
        self.select_state.dismiss();
        self.close_all_popup_menus(cx);
        self.flush_closing_page_popups(cx);

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let parent_scale = window.scale_factor().max(0.01);
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let vp = *self.last_viewport.borrow();
        let local_x = (vp.x as f32) / parent_scale + (request.x_dip as f32);
        let local_y = (vp.y as f32) / parent_scale + (request.y_dip as f32);
        let raw_x = f32::from(parent_bounds.origin.x) + local_x;
        let raw_y = f32::from(parent_bounds.origin.y) + local_y;

        let max_avail_h = f32::from(area_bounds.size.height) - 8.0;
        let measured_w = measure_page_context_menu_width(&entries, window);
        let (popup_w, popup_h, needs_scroll) = resolve_page_context_menu_box_size(
            &entries,
            measured_w,
            max_avail_h,
            system_prefers_overlay_scrollbars(),
        );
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
        let req_for_action = request.clone();
        let on_action = Rc::new(move |action: PageMenuAction, app: &mut App| {
            let req_cloned = req_for_action.clone();
            if let Some(main_handle) = main_window_handle {
                app.spawn(async move |cx| {
                    let _ = main_handle.update(cx, |this, main_win, cx| {
                        this.dispatch_page_menu_selection(
                            tab_id,
                            req_cloned,
                            action,
                            Some(main_win),
                            cx,
                        );
                    });
                })
                .detach();
            } else {
                let weak = weak_self.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.dispatch_page_menu_selection(tab_id, req_cloned, action, None, cx);
                    });
                })
                .detach();
            }
        });

        let weak_sub = cx.entity().downgrade();
        let on_submenu = Rc::new(move |event: PageSubmenuEvent, app: &mut App| {
            let weak = weak_sub.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| match event {
                    PageSubmenuEvent::HoverEnter(kind) => {
                        this.schedule_page_submenu(Some(kind), cx);
                    }
                    PageSubmenuEvent::HoverLeave => {
                        this.schedule_page_submenu(None, cx);
                    }
                    PageSubmenuEvent::Click(kind) => {
                        this.page_context_menu.submenu_timer_gen =
                            this.page_context_menu.submenu_timer_gen.wrapping_add(1);
                        this.open_page_submenu(kind, cx);
                    }
                });
            })
            .detach();
        });

        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_all_popup_menus(cx);
                });
            })
            .detach();
        });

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
        let target_screen_px =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale);

        self.page_context_menu.open_gen = self.page_context_menu.open_gen.wrapping_add(1);
        let open_gen = self.page_context_menu.open_gen;
        self.page_context_menu.opening = true;
        self.page_context_menu.context = Some((tab_id, request, entries.clone()));
        self.page_context_menu.rect_px = Some((
            init_x_px,
            init_y_px,
            init_x_px + init_w_px,
            init_y_px + init_h_px,
            parent_scale,
        ));
        self.page_context_menu.area_px =
            Some((area_left_px, area_top_px, area_right_px, area_bottom_px));
        cx.notify();

        let palette = self.ui_palette();
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-page-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    PageContextMenuView::new(
                        palette,
                        entries,
                        needs_scroll,
                        on_action,
                        on_submenu,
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
                let (target_x_px, target_y_px) = if let Some((sx_px, sy_px)) = target_screen_px {
                    let offset_px =
                        (NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX * sf).round().max(1.0) as i32;
                    align_popup_hwnd_origin_for_cursor(
                        sx_px,
                        sy_px,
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
                configure_frameless_popup_menu_hwnd(
                    popup_hwnd,
                    target_x_px,
                    target_y_px,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                let _ = this.update(cx, |view, cx| {
                    if view.page_context_menu.open_gen != open_gen {
                        let _ = handle.update(cx, |_, win, _| {
                            remove_gpui_window_cleanly(win);
                        });
                        return;
                    }
                    view.page_context_menu.opening = false;
                    view.page_context_menu.window = Some(handle);
                    view.page_context_menu.hwnd = popup_hwnd;
                    view.page_context_menu.rect_px = Some((
                        target_x_px,
                        target_y_px,
                        target_x_px + w_px,
                        target_y_px + h_px,
                        sf,
                    ));
                    view.page_context_menu.area_px =
                        Some((area_left_px, area_top_px, area_right_px, area_bottom_px));
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.page_context_menu.open_gen == open_gen {
                        view.page_context_menu.opening = false;
                        if let Some((tid, req, _)) = view.page_context_menu.context.take() {
                            view.engine.dismiss_context_menu(tid, req.menu_id);
                        }
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open page context menu popup");
            }
        })
        .detach();
    }

    fn dispatch_page_menu_selection(
        &mut self,
        tab_id: TabId,
        req: PageContextMenuRequest,
        action: PageMenuAction,
        main_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        // Execute engine-backed context-menu commands BEFORE closing the menu so CEF's stored
        // `RunContextMenuCallback` for `req.menu_id` is still active when `cont(command_id)` runs.
        if let Some(cmd) = Self::engine_command_for_page_action(action, &req) {
            let _ = self
                .engine
                .execute_context_menu_command(tab_id, req.menu_id, cmd);
            self.close_all_popup_menus(cx);
            return;
        }

        self.close_all_popup_menus(cx);
        self.execute_browser_page_menu_action(tab_id, &req, action, main_window, cx);
    }

    fn engine_command_for_page_action(
        action: PageMenuAction,
        req: &PageContextMenuRequest,
    ) -> Option<EngineContextCommand> {
        match action {
            PageMenuAction::Print => Some(EngineContextCommand::Print),
            PageMenuAction::InspectElement => Some(EngineContextCommand::InspectElement {
                x_dip: req.x_dip,
                y_dip: req.y_dip,
            }),
            PageMenuAction::ReplaceMisspelling(idx) => req
                .dictionary_suggestions
                .get(idx)
                .cloned()
                .map(|word| EngineContextCommand::ReplaceMisspelling { word }),
            PageMenuAction::AddToDictionary => {
                (!req.misspelled_word.trim().is_empty()).then(|| {
                    EngineContextCommand::AddToDictionary {
                        word: req.misspelled_word.clone(),
                    }
                })
            }
            PageMenuAction::Undo => Some(EngineContextCommand::Undo),
            PageMenuAction::Redo => Some(EngineContextCommand::Redo),
            PageMenuAction::Cut => Some(EngineContextCommand::Cut),
            PageMenuAction::Copy => Some(EngineContextCommand::Copy),
            PageMenuAction::Paste => Some(EngineContextCommand::Paste),
            PageMenuAction::PastePlain => Some(EngineContextCommand::PastePlain),
            PageMenuAction::Delete => Some(EngineContextCommand::Delete),
            PageMenuAction::SelectAll => Some(EngineContextCommand::SelectAll),
            PageMenuAction::CopyLinkToText => Some(EngineContextCommand::CopyLinkToText),
            PageMenuAction::SaveLinkAs => Some(EngineContextCommand::SaveLinkAs {
                url: req.link_url.clone(),
            }),
            PageMenuAction::SaveImageAs => Some(EngineContextCommand::SaveImageAs {
                url: req.source_url.clone(),
            }),
            PageMenuAction::CopyImage => Some(EngineContextCommand::CopyImage {
                url: req.source_url.clone(),
            }),
            PageMenuAction::MediaTogglePlay => Some(EngineContextCommand::MediaTogglePlay),
            PageMenuAction::MediaToggleMute => Some(EngineContextCommand::MediaToggleMute),
            PageMenuAction::MediaToggleLoop => Some(EngineContextCommand::MediaToggleLoop),
            PageMenuAction::MediaToggleControls => Some(EngineContextCommand::MediaToggleControls),
            PageMenuAction::MediaTogglePictureInPicture => {
                Some(EngineContextCommand::MediaTogglePictureInPicture)
            }
            PageMenuAction::CopyVideoFrame => Some(EngineContextCommand::CopyVideoFrame),
            PageMenuAction::SaveVideoFrameAs => Some(EngineContextCommand::SaveVideoFrameAs),
            PageMenuAction::SaveMediaAs => Some(EngineContextCommand::SaveMediaAs {
                url: req.source_url.clone(),
            }),
            PageMenuAction::ReloadFrame => Some(EngineContextCommand::ReloadFrame),
            PageMenuAction::GoBack
            | PageMenuAction::GoForward
            | PageMenuAction::Reload
            | PageMenuAction::Stop
            | PageMenuAction::SavePageAs
            | PageMenuAction::CopyPageUrl
            | PageMenuAction::ViewPageSource
            | PageMenuAction::OpenLinkNewTab
            | PageMenuAction::OpenLinkBackgroundTab
            | PageMenuAction::OpenLinkNewWindow
            | PageMenuAction::OpenLinkAnonymousWindow
            | PageMenuAction::CopyLinkUrl
            | PageMenuAction::CopyLinkText
            | PageMenuAction::SearchSelectionInNewTab
            | PageMenuAction::OpenSelectionUrlInNewTab
            | PageMenuAction::OpenImageInNewTab
            | PageMenuAction::CopyImageUrl
            | PageMenuAction::OpenMediaInNewTab
            | PageMenuAction::CopyMediaUrl
            | PageMenuAction::OpenFrameInNewTab
            | PageMenuAction::CopyFrameUrl
            | PageMenuAction::ViewFrameSource => None,
        }
    }

    fn execute_browser_page_menu_action(
        &mut self,
        tab_id: TabId,
        req: &PageContextMenuRequest,
        action: PageMenuAction,
        main_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let tab_url = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| t.url.clone())
            .unwrap_or_default();

        match action {
            PageMenuAction::GoBack => self.step_tab_history(tab_id, -1, cx),
            PageMenuAction::GoForward => self.step_tab_history(tab_id, 1, cx),
            PageMenuAction::Reload => self.reload_or_load_tab(tab_id, cx),
            PageMenuAction::Stop => self.stop_tab_loading(tab_id, cx),
            PageMenuAction::SavePageAs => self.prompt_and_save_page(tab_id, req, cx),
            PageMenuAction::CopyPageUrl => {
                let effective = resolve_effective_page_url(&req.page_url, &tab_url);
                if !effective.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(effective));
                }
            }
            PageMenuAction::ViewPageSource => {
                let effective = resolve_effective_page_url(&req.page_url, &tab_url);
                if strip_view_source_prefix(&effective).is_none()
                    && is_safe_openable_link_url(&effective)
                {
                    self.open_url_from_link(
                        Some(tab_id),
                        format!("view-source:{effective}"),
                        OpenTabDisposition::ForegroundTab,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::OpenLinkNewTab => {
                if is_safe_openable_link_url(&req.link_url) {
                    self.open_url_from_link(
                        Some(tab_id),
                        req.link_url.clone(),
                        OpenTabDisposition::ForegroundTab,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::OpenLinkBackgroundTab => {
                if is_safe_openable_link_url(&req.link_url) {
                    self.open_url_from_link(
                        Some(tab_id),
                        req.link_url.clone(),
                        OpenTabDisposition::BackgroundTab,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::OpenLinkNewWindow => {
                if !self.is_anonymous && is_safe_openable_link_url(&req.link_url) {
                    self.open_new_regular_window(
                        None,
                        vec![normalize_url(&req.link_url)],
                        true,
                        false,
                        false,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::OpenLinkAnonymousWindow => {
                if is_safe_openable_link_url(&req.link_url) {
                    self.open_new_regular_window(
                        None,
                        vec![normalize_url(&req.link_url)],
                        true,
                        false,
                        true,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::CopyLinkUrl => {
                let url = req.link_url.trim();
                if !url.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()));
                }
            }
            PageMenuAction::CopyLinkText => {
                let text = req.link_text.trim();
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                }
            }
            PageMenuAction::SearchSelectionInNewTab => {
                let query = encode_search_query(&req.selection_text);
                if !query.is_empty() {
                    self.open_url_from_link(
                        Some(tab_id),
                        format!("https://duckduckgo.com/?q={query}"),
                        OpenTabDisposition::ForegroundTab,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::OpenSelectionUrlInNewTab => {
                if let Some(target_url) = extract_plain_text_url(&req.selection_text) {
                    self.open_url_from_link(
                        Some(tab_id),
                        target_url,
                        OpenTabDisposition::ForegroundTab,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::OpenImageInNewTab | PageMenuAction::OpenMediaInNewTab => {
                if is_safe_openable_media_url(&req.source_url) {
                    self.open_url_from_link(
                        Some(tab_id),
                        req.source_url.clone(),
                        OpenTabDisposition::ForegroundTab,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::CopyImageUrl | PageMenuAction::CopyMediaUrl => {
                let src = req.source_url.trim();
                if !src.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(src.to_string()));
                }
            }
            PageMenuAction::OpenFrameInNewTab => {
                if is_safe_openable_link_url(&req.frame_url) {
                    self.open_url_from_link(
                        Some(tab_id),
                        req.frame_url.clone(),
                        OpenTabDisposition::ForegroundTab,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::CopyFrameUrl => {
                let f_url = req.frame_url.trim();
                if !f_url.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(f_url.to_string()));
                }
            }
            PageMenuAction::ViewFrameSource => {
                let f_url = req.frame_url.trim();
                if is_safe_openable_link_url(f_url) {
                    self.open_url_from_link(
                        Some(tab_id),
                        format!("view-source:{f_url}"),
                        OpenTabDisposition::ForegroundTab,
                        main_window,
                        cx,
                    );
                }
            }
            PageMenuAction::Print
            | PageMenuAction::InspectElement
            | PageMenuAction::ReplaceMisspelling(_)
            | PageMenuAction::AddToDictionary
            | PageMenuAction::Undo
            | PageMenuAction::Redo
            | PageMenuAction::Cut
            | PageMenuAction::Copy
            | PageMenuAction::Paste
            | PageMenuAction::PastePlain
            | PageMenuAction::Delete
            | PageMenuAction::SelectAll
            | PageMenuAction::CopyLinkToText
            | PageMenuAction::SaveLinkAs
            | PageMenuAction::SaveImageAs
            | PageMenuAction::CopyImage
            | PageMenuAction::MediaTogglePlay
            | PageMenuAction::MediaToggleMute
            | PageMenuAction::MediaToggleLoop
            | PageMenuAction::MediaToggleControls
            | PageMenuAction::MediaTogglePictureInPicture
            | PageMenuAction::CopyVideoFrame
            | PageMenuAction::SaveVideoFrameAs
            | PageMenuAction::SaveMediaAs
            | PageMenuAction::ReloadFrame => {}
        }
    }

    fn prompt_and_save_page(
        &mut self,
        tab_id: TabId,
        req: &PageContextMenuRequest,
        cx: &mut Context<Self>,
    ) {
        let (title, tab_url) = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| (t.title.clone(), t.url.clone()))
            .unwrap_or_default();
        let effective_url = resolve_effective_page_url(&req.page_url, &tab_url);
        let suggested = suggest_page_save_filename(&title, &effective_url, PageSaveFormat::Mhtml);
        let s = self.settings.language.strings();
        let dialog_strings = SavePageDialogStrings {
            title: s.save_page_dialog_title.to_string(),
            filter_mhtml: s.save_page_filter_mhtml.to_string(),
            filter_html: s.save_page_filter_html.to_string(),
            filter_pdf: s.save_page_filter_pdf.to_string(),
        };
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let pick_task = cx.background_executor().spawn(async move {
            show_save_page_dialog_blocking(owner_hwnd_raw, &suggested, dialog_strings)
        });
        cx.spawn(async move |this, cx| {
            let Some((path, format)) = pick_task.await else {
                return;
            };
            let _ = this.update(cx, |view, _cx| {
                if let Err(err) = view.engine.save_page(tab_id, path.clone(), format) {
                    warn!(
                        ?tab_id,
                        path = %path.display(),
                        ?format,
                        %err,
                        "Failed to start page save"
                    );
                }
            });
        })
        .detach();
    }
}
