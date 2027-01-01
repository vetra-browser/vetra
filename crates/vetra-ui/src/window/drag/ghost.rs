use super::super::*;

impl VetraWindow {
    pub(in crate::window) fn hide_drag_ghost(&mut self, cx: &mut Context<Self>) {
        self.toolbar.drag_ghost_item = None;
        self.toolbar.drag_ghost_last_screen_pos = None;
        let hwnd = self.toolbar.drag_ghost_hwnd;
        if hwnd != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    hide_drag_ghost_hwnd(hwnd);
                })
                .detach();
        }
    }

    pub(in crate::window) fn close_drag_ghost(&mut self, cx: &mut Context<Self>) {
        self.toolbar.drag_ghost_opening = false;
        self.toolbar.drag_ghost_hwnd = 0;
        self.toolbar.drag_ghost_item = None;
        self.toolbar.drag_ghost_last_screen_pos = None;
        if let Some(existing) = self.toolbar.drag_ghost_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(in crate::window) fn move_drag_ghost(
        &mut self,
        screen_left_px: i32,
        screen_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        let pos = (screen_left_px, screen_top_px, scale_factor);
        if self.toolbar.drag_ghost_last_screen_pos == Some(pos) {
            return;
        }
        self.toolbar.drag_ghost_last_screen_pos = Some(pos);
        let hwnd = self.toolbar.drag_ghost_hwnd;
        let Some(item) = self.toolbar.drag_ghost_item else {
            return;
        };
        if hwnd == 0 {
            return;
        }
        let (ghost_w, ghost_h) =
            toolbar_drag_ghost_size_for(item, MenuButtonIconConfig::from_settings(&self.settings));
        let bg_test = is_background_test_mode();
        cx.foreground_executor()
            .spawn(async move {
                move_drag_ghost_hwnd(
                    hwnd,
                    screen_left_px,
                    screen_top_px,
                    ghost_w,
                    ghost_h,
                    scale_factor,
                    bg_test,
                );
            })
            .detach();
    }

    pub(in crate::window) fn show_drag_ghost(
        &mut self,
        item: ToolbarItem,
        screen_left_px: i32,
        screen_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.toolbar.drag_ghost_item = Some(item);
        self.toolbar.drag_ghost_last_screen_pos =
            Some((screen_left_px, screen_top_px, scale_factor));
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let palette = self.ui_palette();
        let language = self.settings.language;
        let bg_test = is_background_test_mode();

        let menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
        let (ghost_w, ghost_h) = toolbar_drag_ghost_size_for(item, menu_icon);
        if let Some(existing) = self.toolbar.drag_ghost_window {
            let _ = existing.update(cx, |view, win, cx| {
                view.set_state(&palette, language, item, menu_icon, cx);
                win.refresh();
                cx.notify();
            });
            let hwnd = self.toolbar.drag_ghost_hwnd;
            cx.foreground_executor()
                .spawn(async move {
                    configure_drag_ghost_hwnd(
                        hwnd,
                        owner_hwnd_raw,
                        screen_left_px,
                        screen_top_px,
                        ghost_w,
                        ghost_h,
                        scale_factor,
                        bg_test,
                    );
                })
                .detach();
            return;
        }
        if self.toolbar.drag_ghost_opening {
            return;
        }
        self.spawn_drag_ghost_window(
            item,
            menu_icon,
            (ghost_w, ghost_h),
            owner_hwnd_raw,
            screen_left_px,
            screen_top_px,
            scale_factor,
            cx,
        );
    }

    fn compute_drag_ghost_bounds(
        ghost_w: f32,
        ghost_h: f32,
        screen_left_px: i32,
        screen_top_px: i32,
        scale_factor: f32,
    ) -> Bounds<Pixels> {
        let s = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        bounds(
            point(
                px(vetra_core::num::i32_to_f32(screen_left_px) / s - ghost_w * 0.5),
                px(vetra_core::num::i32_to_f32(screen_top_px) / s - ghost_h * 0.5),
            ),
            size(px(ghost_w), px(ghost_h)),
        )
    }

    fn attach_opened_drag_ghost(
        &mut self,
        handle: WindowHandle<ToolbarDragGhostView>,
        ghost_hwnd: usize,
        fallback_pos: (i32, i32, f32),
        cx: &mut Context<Self>,
    ) -> Option<(i32, i32, f32, ToolbarItem, MenuButtonIconConfig)> {
        self.toolbar.drag_ghost_opening = false;
        self.toolbar.drag_ghost_hwnd = ghost_hwnd;
        self.toolbar.drag_ghost_window = Some(handle);
        let active_item = self.toolbar.drag_ghost_item?;
        let (cursor_left_px, cursor_top_px, cur_sf) = self
            .toolbar
            .drag_ghost_last_screen_pos
            .unwrap_or(fallback_pos);
        let active_menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
        let _ = handle.update(cx, |ghost, win, cx| {
            ghost.set_state(
                &self.ui_palette(),
                self.settings.language,
                active_item,
                active_menu_icon,
                cx,
            );
            win.refresh();
        });
        Some((
            cursor_left_px,
            cursor_top_px,
            cur_sf,
            active_item,
            active_menu_icon,
        ))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "spawns drag ghost overlay with precomputed size, owner HWND, and screen cursor"
    )]
    fn spawn_drag_ghost_window(
        &mut self,
        item: ToolbarItem,
        menu_icon: MenuButtonIconConfig,
        ghost_size: (f32, f32),
        owner_hwnd_raw: usize,
        screen_left_px: i32,
        screen_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        let (ghost_w, ghost_h) = ghost_size;
        let palette = self.ui_palette();
        let language = self.settings.language;
        let bg_test = is_background_test_mode();
        self.toolbar.drag_ghost_opening = true;
        let ghost_bounds = Self::compute_drag_ghost_bounds(
            ghost_w,
            ghost_h,
            screen_left_px,
            screen_top_px,
            scale_factor,
        );
        let weak_this = cx.entity().downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = open_task_cx.update(|app| {
                app.open_window(
                    popup_overlay_window_options(
                        ghost_bounds,
                        "vetra-toolbar-drag-ghost",
                        false,
                        None,
                    ),
                    move |_win, cx| {
                        cx.new(|_| ToolbarDragGhostView::new(&palette, language, item, menu_icon))
                    },
                )
            });
            match opened.await {
                Ok(handle) => {
                    let (ghost_hwnd, sf) = open_task_cx.update(|app| {
                        handle
                            .update(app, |_, win, _| {
                                (raw_window_hwnd_usize(win), win.scale_factor())
                            })
                            .unwrap_or((0, scale_factor))
                    });
                    let show_target = weak_this
                        .update(&mut open_task_cx.clone(), |view, cx| {
                            view.attach_opened_drag_ghost(
                                handle,
                                ghost_hwnd,
                                (screen_left_px, screen_top_px, sf),
                                cx,
                            )
                        })
                        .ok()
                        .flatten();
                    if let Some((
                        cursor_left_px,
                        cursor_top_px,
                        cur_sf,
                        active_item,
                        active_menu_icon,
                    )) = show_target
                    {
                        let (gw, gh) = toolbar_drag_ghost_size_for(active_item, active_menu_icon);
                        configure_drag_ghost_hwnd(
                            ghost_hwnd,
                            owner_hwnd_raw,
                            cursor_left_px,
                            cursor_top_px,
                            gw,
                            gh,
                            cur_sf,
                            bg_test,
                        );
                        open_task_cx.update(|app| {
                            let _ = handle.update(app, |_, win, cx| {
                                win.refresh();
                                cx.notify();
                            });
                        });
                    } else {
                        hide_drag_ghost_hwnd(ghost_hwnd);
                    }
                }
                Err(err) => {
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                        view.toolbar.drag_ghost_opening = false;
                        view.toolbar.drag_ghost_hwnd = 0;
                    });
                    warn!(%err, "Failed to open toolbar drag ghost window");
                }
            }
        })
        .detach();
    }
}
