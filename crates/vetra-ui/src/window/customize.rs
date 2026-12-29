use super::*;

impl VetraWindow {
    pub(super) fn close_customize_toolbar_bar(&mut self, cx: &mut Context<Self>) {
        self.toolbar.bar_opening = false;
        self.toolbar.bar_hwnd = 0;
        self.toolbar.bar_last_anchor = None;
        self.toolbar.last_parent_geom = None;
        self.toolbar.scrim_last_rect = None;
        self.close_drag_ghost(cx);
        let scrim = std::mem::take(&mut self.toolbar.scrim_hwnd);
        destroy_dimming_scrim_hwnd(scrim);
        if let Some(existing) = self.toolbar.bar_window.take() {
            let _ = existing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "scrim sync helper receives parent bounds, viewport, scale, and fullscreen state"
    )]
    fn sync_customize_toolbar_scrim(
        &mut self,
        parent_hwnd_raw: usize,
        parent_bounds: Bounds<Pixels>,
        parent_vp: gpui::Size<Pixels>,
        parent_scale: f32,
        top_chrome_bottom: f32,
        bottom_chrome_top: Option<f32>,
        is_fs: bool,
        bg_test: bool,
    ) -> bool {
        let vp_w = f32::from(parent_vp.width);
        let vp_h = f32::from(parent_vp.height);
        let (client_left_px, client_top_px) =
            client_point_to_screen_px(parent_hwnd_raw, 0.0, 0.0, parent_scale).unwrap_or_else(
                || {
                    (
                        vetra_core::num::f32_to_i32(
                            (f32::from(parent_bounds.origin.x) * parent_scale).round(),
                        ),
                        vetra_core::num::f32_to_i32(
                            (f32::from(parent_bounds.origin.y) * parent_scale).round(),
                        ),
                    )
                },
            );
        let (_, scrim_top_y_px) =
            client_point_to_screen_px(parent_hwnd_raw, 0.0, top_chrome_bottom, parent_scale)
                .unwrap_or_else(|| {
                    (
                        client_left_px,
                        vetra_core::num::f32_to_i32(
                            (f32::from(parent_bounds.origin.y + px(top_chrome_bottom))
                                * parent_scale)
                                .round(),
                        ),
                    )
                });
        let scrim_bottom_y_px = bottom_chrome_top.map(|bottom_top| {
            client_point_to_screen_px(parent_hwnd_raw, 0.0, bottom_top, parent_scale).map_or_else(
                || {
                    vetra_core::num::f32_to_i32(
                        (f32::from(parent_bounds.origin.y + px(bottom_top)) * parent_scale).round(),
                    )
                },
                |(_, y)| y,
            )
        });
        let fallback_full_rect = fullscreen_anim::PhysicalRect {
            left: client_left_px,
            top: client_top_px,
            width: vetra_core::num::f32_to_i32((vp_w * parent_scale).round().max(1.0)),
            height: vetra_core::num::f32_to_i32((vp_h * parent_scale).round().max(1.0)),
        };
        let full_scrim_geom = query_modal_scrim_geometry(
            parent_hwnd_raw,
            fallback_full_rect,
            parent_scale,
            self.startup_system_window_frame,
            is_fs,
        );
        let scrim_geom =
            compute_customize_scrim_geometry(full_scrim_geom, scrim_top_y_px, scrim_bottom_y_px);
        let scrim_created = self.toolbar.scrim_hwnd == 0;
        let scrim_hwnd = ensure_dimming_scrim_hwnd(
            self.toolbar.scrim_hwnd,
            parent_hwnd_raw,
            DimmingScrimInput::Block,
        );
        self.toolbar.scrim_hwnd = scrim_hwnd;
        let scrim_moved = scrim_created || self.toolbar.scrim_last_rect != Some(scrim_geom);
        if scrim_moved {
            self.toolbar.scrim_last_rect = Some(scrim_geom);
            present_dimming_scrim_hwnd(scrim_hwnd, scrim_geom, CUSTOMIZE_SCRIM_ALPHA, bg_test);
        }
        scrim_moved
    }

    fn cached_or_raw_window_hwnd(&self, window: &Window) -> usize {
        let cached = self.window_hwnd.load(Ordering::Relaxed);
        if cached != 0 {
            cached
        } else {
            raw_window_hwnd_usize(window)
        }
    }

    fn effective_chrome_bottom_y(&self) -> f32 {
        let measured = *self.chrome_metrics.expanded_chrome_bottom_y.borrow();
        if measured > 1.0 {
            measured
        } else {
            self.chrome_metrics.measured_tab_bar_height.get()
                + self.chrome_metrics.measured_url_bar_height.get()
        }
    }

    pub(super) fn sync_customize_toolbar_bar_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.toolbar.customize_active {
            if self.toolbar.bar_window.is_some()
                || self.toolbar.bar_opening
                || self.toolbar.scrim_hwnd != 0
            {
                self.close_customize_toolbar_bar(cx);
            }
            return;
        }

        let parent_bounds = window.bounds();
        let parent_scale = window.scale_factor();
        let parent_hwnd_raw = self.cached_or_raw_window_hwnd(window);
        let chrome_bottom = self.effective_chrome_bottom_y();
        let bottom_chrome_top = *self.chrome_metrics.bottom_chrome_top_y.borrow();
        let available_items =
            available_palette_items(&self.settings.panels, !self.startup_system_window_frame);
        let menu_icon = MenuButtonIconConfig::from_settings(&self.settings);
        let bar_width = CUSTOMIZE_TOOLBAR_PALETTE_WIDTH;
        let bar_height = compute_customize_palette_height(available_items.len(), menu_icon);
        let parent_vp = window.viewport_size();
        let is_fs = self.is_fullscreen() || window.is_fullscreen();
        let geom_key = CustomizeParentGeometryKey::new(
            parent_bounds,
            parent_vp,
            parent_scale,
            chrome_bottom,
            bottom_chrome_top.unwrap_or(-1.0),
            bar_height,
            is_fs,
        );
        if self.toolbar.bar_window.is_some()
            && self.toolbar.scrim_hwnd != 0
            && self.toolbar.last_parent_geom == Some(geom_key)
        {
            return;
        }
        self.toolbar.last_parent_geom = Some(geom_key);
        let bg_test = is_background_test_mode();
        let scrim_moved = self.sync_customize_toolbar_scrim(
            parent_hwnd_raw,
            parent_bounds,
            parent_vp,
            parent_scale,
            chrome_bottom,
            bottom_chrome_top,
            is_fs,
            bg_test,
        );

        let bar_anchor = Self::compute_customize_bar_anchor(
            parent_hwnd_raw,
            parent_bounds,
            parent_vp,
            parent_scale,
            chrome_bottom,
            bottom_chrome_top,
            bar_width,
            bar_height,
        );
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        self.widget_popover.last_parent_context = Some((parent_bounds, area_bounds, parent_scale));
        if let Some((panel, index)) = self.widget_popover.pending_open_target.take() {
            self.open_toolbar_widget_popover(panel, index, Some(window), cx);
        }

        if let Some(existing) = self.toolbar.bar_window {
            self.reposition_existing_customize_bar(
                existing,
                parent_hwnd_raw,
                parent_scale,
                bar_anchor.target_px,
                (bar_width, bar_height),
                bar_anchor.anchor,
                scrim_moved,
                bg_test,
                cx,
            );
            return;
        }
        if self.toolbar.bar_opening {
            return;
        }
        self.spawn_customize_toolbar_bar_window(
            parent_bounds,
            parent_hwnd_raw,
            parent_scale,
            bar_anchor.local_origin,
            bar_anchor.target_px,
            (bar_width, bar_height),
            bar_anchor.anchor,
            available_items,
            menu_icon,
            window,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "computes centered floating palette anchor between top and bottom chrome bands"
    )]
    fn compute_customize_bar_anchor(
        parent_hwnd_raw: usize,
        parent_bounds: Bounds<Pixels>,
        parent_vp: gpui::Size<Pixels>,
        parent_scale: f32,
        chrome_bottom: f32,
        bottom_chrome_top: Option<f32>,
        bar_width: f32,
        bar_height: f32,
    ) -> CustomizeBarAnchor {
        let vp_w = f32::from(parent_vp.width);
        let vp_h = f32::from(parent_vp.height);
        let local_x = ((vp_w - bar_width) * 0.5).max(8.0);
        let band_bottom = bottom_chrome_top.unwrap_or(vp_h).clamp(chrome_bottom, vp_h);
        let avail_h = (band_bottom - chrome_bottom).max(bar_height);
        let local_y = (chrome_bottom + (avail_h - bar_height) * 0.5).max(chrome_bottom + 8.0);
        let (target_left_px, target_top_px) =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale)
                .unwrap_or_else(|| {
                    (
                        vetra_core::num::f32_to_i32(
                            (f32::from(parent_bounds.origin.x + px(local_x)) * parent_scale)
                                .round(),
                        ),
                        vetra_core::num::f32_to_i32(
                            (f32::from(parent_bounds.origin.y + px(local_y)) * parent_scale)
                                .round(),
                        ),
                    )
                });
        let anchor = (
            target_left_px,
            target_top_px,
            vetra_core::num::f32_to_i32(bar_width.round()),
            vetra_core::num::f32_to_i32(bar_height.round()),
            parent_scale,
        );
        CustomizeBarAnchor {
            local_origin: (local_x, local_y),
            target_px: (target_left_px, target_top_px),
            anchor,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed parent HWND, geometry, and anchor tuple for floating panel reposition"
    )]
    fn reposition_existing_customize_bar(
        &mut self,
        existing: WindowHandle<CustomizeToolbarBarView>,
        parent_hwnd_raw: usize,
        parent_scale: f32,
        target_px: (i32, i32),
        bar_size: (f32, f32),
        anchor: (i32, i32, i32, i32, f32),
        scrim_moved: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm.window.is_some() || self.close_confirm.opening {
            return;
        }
        if scrim_moved || self.toolbar.bar_last_anchor != Some(anchor) {
            self.toolbar.bar_last_anchor = Some(anchor);
            let (target_left_px, target_top_px) = target_px;
            let (bar_width, bar_height) = bar_size;
            cx.spawn(async move |_this, cx| {
                let (popup_hwnd, sf) = existing
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                configure_owned_floating_panel_hwnd(
                    popup_hwnd,
                    parent_hwnd_raw,
                    target_left_px,
                    target_top_px,
                    bar_width,
                    bar_height,
                    sf,
                    bg_test,
                );
                let _ = existing.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn build_customize_toolbar_bar_callbacks(
        window: &Window,
        cx: &Context<Self>,
    ) -> CustomizeToolbarBarCallbacks {
        let main_window_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let weak_drag = cx.entity().downgrade();
        let on_start_drag = Rc::new(move |item: ToolbarItem, app: &mut App| {
            let weak = weak_drag.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| this.begin_palette_item_drag(item, cx));
            })
            .detach();
        });
        let on_reset = Rc::new(move |app: &mut App| {
            let Some(main_handle) = main_window_handle else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, win, cx| {
                    this.request_reset_toolbar_items(win, cx);
                });
            })
            .detach();
        });
        let weak_cancel = cx.entity().downgrade();
        let on_cancel = Rc::new(move |app: &mut App| {
            let weak = weak_cancel.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, Self::cancel_customize_toolbar);
            })
            .detach();
        });
        let weak_undo = cx.entity().downgrade();
        let on_undo = Rc::new(move |app: &mut App| {
            let weak = weak_undo.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, Self::undo_customize_toolbar);
            })
            .detach();
        });
        let weak_redo = cx.entity().downgrade();
        let on_redo = Rc::new(move |app: &mut App| {
            let weak = weak_redo.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, Self::redo_customize_toolbar);
            })
            .detach();
        });
        let weak_done = cx.entity().downgrade();
        let on_done = Rc::new(move |app: &mut App| {
            let weak = weak_done.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.set_customize_toolbar_active(false, cx);
                });
            })
            .detach();
        });
        CustomizeToolbarBarCallbacks {
            start_drag: on_start_drag,
            undo: on_undo,
            redo: on_redo,
            reset: on_reset,
            cancel: on_cancel,
            done: on_done,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "spawns customize toolbar palette window with precomputed geometry and items"
    )]
    fn spawn_customize_toolbar_bar_window(
        &mut self,
        parent_bounds: Bounds<Pixels>,
        parent_hwnd_raw: usize,
        parent_scale: f32,
        local_origin: (f32, f32),
        target_px: (i32, i32),
        bar_size: (f32, f32),
        anchor: (i32, i32, i32, i32, f32),
        available_items: Vec<ToolbarItem>,
        menu_icon: MenuButtonIconConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (local_x, local_y) = local_origin;
        let (target_left_px, target_top_px) = target_px;
        let (bar_width, bar_height) = bar_size;
        let bg_test = is_background_test_mode();
        self.focus_handle.focus(window, cx);
        self.toolbar.bar_opening = true;
        self.toolbar.bar_last_anchor = Some(anchor);

        let popup_bounds = bounds(
            point(
                parent_bounds.origin.x + px(local_x),
                parent_bounds.origin.y + px(local_y),
            ),
            size(px(bar_width), px(bar_height)),
        );
        let palette = self.ui_palette();
        let language = self.settings.language;
        let is_default_order = is_toolbar_layout_default(&self.settings);
        let callbacks = Self::build_customize_toolbar_bar_callbacks(window, cx);

        let weak_this = cx.entity().downgrade();
        let open_task_cx = cx.to_async();
        cx.spawn(async move |_, _| {
            let opened = open_task_cx.update(|app| {
                app.open_window(
                    popup_overlay_window_options(
                        popup_bounds,
                        "vetra-customize-toolbar-bar",
                        false,
                        None,
                    ),
                    move |win, cx| {
                        cx.new(|cx| {
                            CustomizeToolbarBarView::new(
                                &palette,
                                language,
                                is_default_order,
                                available_items,
                                menu_icon,
                                callbacks.start_drag,
                                callbacks.undo,
                                callbacks.redo,
                                callbacks.reset,
                                callbacks.cancel,
                                callbacks.done,
                                win,
                                cx,
                            )
                        })
                    },
                )
            });
            match opened.await {
                Ok(handle) => {
                    let (popup_hwnd, sf) = open_task_cx.update(|app| {
                        handle
                            .update(app, |_, win, _| {
                                (raw_window_hwnd_usize(win), win.scale_factor())
                            })
                            .unwrap_or((0, parent_scale))
                    });
                    configure_owned_floating_panel_hwnd(
                        popup_hwnd,
                        parent_hwnd_raw,
                        target_left_px,
                        target_top_px,
                        bar_width,
                        bar_height,
                        sf,
                        bg_test,
                    );
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, cx| {
                        view.toolbar.bar_opening = false;
                        if view.toolbar.customize_active {
                            view.toolbar.bar_hwnd = popup_hwnd;
                            view.toolbar.bar_window = Some(handle);
                            let _ = handle.update(cx, |_, win, cx| {
                                win.refresh();
                                cx.notify();
                            });
                        } else {
                            let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                        }
                    });
                }
                Err(err) => {
                    let _ = weak_this.update(&mut open_task_cx.clone(), |view, _| {
                        view.toolbar.bar_opening = false;
                        view.toolbar.bar_hwnd = 0;
                        view.toolbar.bar_last_anchor = None;
                        view.toolbar.last_parent_geom = None;
                    });
                    warn!(%err, "Failed to open customize toolbar palette");
                }
            }
        })
        .detach();
    }

    pub(super) fn cancel_customize_toolbar(&mut self, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.toolbar.customize_snapshot.take() {
            let mut next = self.settings.clone();
            if snapshot.apply_to(&mut next) {
                self.apply_loaded_settings(next, cx);
                self.broadcast_settings_to_sibling_windows(cx);
            }
        }
        self.set_customize_toolbar_active(false, cx);
    }

    pub(super) fn request_reset_toolbar_items(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_toolbar_layout_default(&self.settings) {
            return;
        }
        let s = self.settings.language.strings();
        self.open_single_danger_confirm_dialog(
            "reset-toolbar-confirm-dialog",
            s.toolbar_customize_reset_confirm_title,
            s.toolbar_customize_reset_confirm_message,
            "reset-toolbar-confirm-cancel",
            "reset-toolbar-confirm-ok",
            s.toolbar_customize_reset_confirm_action,
            super::VetraWindow::reset_toolbar_items,
            window,
            cx,
        );
    }

    pub(super) fn reset_toolbar_items(&mut self, cx: &mut Context<Self>) {
        self.push_customize_undo();
        let mut next = self.settings.clone();
        next.panels = vetra_core::ChromePanelConfig::default_panels();
        next.menu_button_icon = vetra_core::MenuButtonIcon::default();
        next.menu_button_logo_color = false;
        next.menu_button_logo_chevron = true;
        self.apply_loaded_settings(next, cx);
        self.persist_and_sync_settings(cx);
        self.sync_customize_palette_state(cx);
        self.sync_widget_popover_settings(cx);
        cx.notify();
    }

    fn build_widget_popover_callbacks(
        panel: ChromePanel,
        index: usize,
        item: ToolbarItem,
        cx: &Context<Self>,
    ) -> ToolbarWidgetPopoverCallbacks {
        let weak = cx.entity().downgrade();
        let make_unit =
            |f: fn(&mut VetraWindow, &mut Context<VetraWindow>)| -> Rc<dyn Fn(&mut App)> {
                let w = weak.clone();
                Rc::new(move |app: &mut App| {
                    let w = w.clone();
                    app.spawn(async move |cx| {
                        let _ = w.update(cx, f);
                    })
                    .detach();
                })
            };
        let (on_set_menu_icon, on_set_menu_logo_color, on_set_menu_logo_chevron) =
            Self::build_menu_widget_callbacks(item, &weak);
        let on_toggle_hide_when_empty = match item {
            ToolbarItem::Back => Some(make_unit(|this, cx| {
                this.toggle_hide_nav_when_empty(NavHistoryDirection::Back, cx);
            })),
            ToolbarItem::Forward => Some(make_unit(|this, cx| {
                this.toggle_hide_nav_when_empty(NavHistoryDirection::Forward, cx);
            })),
            ToolbarItem::Downloads => {
                Some(make_unit(VetraWindow::toggle_hide_downloads_when_empty))
            }
            _ => None,
        };
        let (on_change_tab_min_width, on_change_tab_max_width, on_set_tab_audio_icon_position) =
            Self::build_tab_strip_widget_callbacks(item, &weak);
        let on_remove = {
            let w = weak.clone();
            Rc::new(move |app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.close_widget_popover(false, cx);
                        this.remove_toolbar_item_at(panel, index, cx);
                    });
                })
                .detach();
            })
        };
        let on_dismiss = make_unit(|this, cx| this.close_widget_popover(false, cx));
        ToolbarWidgetPopoverCallbacks {
            set_menu_icon: on_set_menu_icon,
            set_menu_logo_color: on_set_menu_logo_color,
            set_menu_logo_chevron: on_set_menu_logo_chevron,
            toggle_hide_when_empty: on_toggle_hide_when_empty,
            change_tab_min_width: on_change_tab_min_width,
            change_tab_max_width: on_change_tab_max_width,
            set_tab_audio_icon_position: on_set_tab_audio_icon_position,
            remove: on_remove,
            dismiss: on_dismiss,
        }
    }

    fn build_menu_widget_callbacks(
        item: ToolbarItem,
        weak: &gpui::WeakEntity<Self>,
    ) -> MenuWidgetCallbacks {
        let on_set_menu_icon = (item == ToolbarItem::Menu).then(|| {
            let w = weak.clone();
            Rc::new(move |icon: vetra_core::MenuButtonIcon, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| this.set_menu_button_icon(icon, cx));
                })
                .detach();
            }) as Rc<dyn Fn(vetra_core::MenuButtonIcon, &mut App)>
        });
        let on_set_menu_logo_color = (item == ToolbarItem::Menu).then(|| {
            let w = weak.clone();
            Rc::new(move |color: bool, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| this.set_menu_button_logo_color(color, cx));
                })
                .detach();
            }) as Rc<dyn Fn(bool, &mut App)>
        });
        let on_set_menu_logo_chevron = (item == ToolbarItem::Menu).then(|| {
            let w = weak.clone();
            Rc::new(move |chevron: bool, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.set_menu_button_logo_chevron(chevron, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(bool, &mut App)>
        });
        (
            on_set_menu_icon,
            on_set_menu_logo_color,
            on_set_menu_logo_chevron,
        )
    }

    fn build_tab_strip_widget_callbacks(
        item: ToolbarItem,
        weak: &gpui::WeakEntity<Self>,
    ) -> TabStripWidgetCallbacks {
        let on_change_tab_min_width = (item == ToolbarItem::TabStrip).then(|| {
            let w = weak.clone();
            Rc::new(move |value: u16, is_dragging: bool, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.set_tab_min_width(value, is_dragging, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(u16, bool, &mut App)>
        });
        let on_change_tab_max_width = (item == ToolbarItem::TabStrip).then(|| {
            let w = weak.clone();
            Rc::new(move |value: u16, is_dragging: bool, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.set_tab_max_width(value, is_dragging, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(u16, bool, &mut App)>
        });
        let on_set_tab_audio_icon_position = (item == ToolbarItem::TabStrip).then(|| {
            let w = weak.clone();
            Rc::new(
                move |position: vetra_core::TabAudioIconPosition, app: &mut App| {
                    let w = w.clone();
                    app.spawn(async move |cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.set_tab_audio_icon_position(position, cx);
                        });
                    })
                    .detach();
                },
            ) as Rc<dyn Fn(vetra_core::TabAudioIconPosition, &mut App)>
        });
        (
            on_change_tab_min_width,
            on_change_tab_max_width,
            on_set_tab_audio_icon_position,
        )
    }

    pub(super) fn open_toolbar_widget_popover(
        &mut self,
        panel: ChromePanel,
        index: usize,
        window_opt: Option<&Window>,
        cx: &mut Context<Self>,
    ) {
        if self.is_popup_window || !self.toolbar.customize_active {
            return;
        }
        let Some(&item) = self.panel_items(panel).get(index) else {
            return;
        };
        let parent_context = window_opt
            .map(|w| {
                let pb = w.bounds();
                let ab = w.display(cx).map_or(pb, |d| d.bounds());
                (pb, ab, w.scale_factor())
            })
            .or(self.widget_popover.last_parent_context);
        let Some((parent_bounds, area_bounds, parent_scale)) = parent_context else {
            return;
        };

        self.dismiss_all_popup_menus(cx);

        let settings_state = self.widget_settings_state_for(item);
        let popup_w = toolbar_widget_popover_width(item);
        let popup_h = toolbar_widget_popover_height(item, &settings_state);
        let item_bounds = self
            .key_for_panel_index(panel, index)
            .and_then(|k| self.toolbar.item_bounds.get(&k))
            .and_then(|slot| *slot.borrow());
        let (raw_x, raw_y) = if let Some(b) = item_bounds {
            let center_x = f32::from(b.origin.x) + f32::from(b.size.width) * 0.5;
            let bottom_y = f32::from(b.origin.y + b.size.height);
            (
                center_x - popup_w * 0.5,
                bottom_y + WIDGET_POPOVER_GAP_BELOW_ITEM_PX,
            )
        } else {
            (
                (f32::from(parent_bounds.size.width) - popup_w) * 0.5,
                self.chrome_metrics.measured_tab_bar_height.get()
                    + self.chrome_metrics.measured_url_bar_height.get()
                    + WIDGET_POPOVER_GAP_BELOW_ITEM_PX,
            )
        };
        let (local_x, local_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
            popup_w,
            popup_h,
            8.0,
            0.0,
            f32::from(parent_bounds.size.width) - 8.0,
            f32::from(parent_bounds.size.height),
        );
        let popup_x = parent_bounds.origin.x + px(local_x);
        let popup_y = parent_bounds.origin.y + px(local_y);
        let popup_bounds = bounds(point(popup_x, popup_y), size(px(popup_w), px(popup_h)));
        let parent_hwnd_raw = window_opt.map_or_else(
            || self.window_hwnd.load(Ordering::Relaxed),
            raw_window_hwnd_usize,
        );
        let anchor_screen_px =
            client_point_to_screen_px(parent_hwnd_raw, local_x, local_y, parent_scale);
        let area_px = PopupAreaPx::from_logical_bounds(area_bounds, parent_scale);
        let callbacks = Self::build_widget_popover_callbacks(panel, index, item, cx);

        let animations_enabled = self.settings.animations;
        self.widget_popover.open_gen = self.widget_popover.open_gen.wrapping_add(1);
        let open_gen = self.widget_popover.open_gen;
        self.widget_popover.opening = true;
        self.widget_popover.target = Some((panel, index, item));
        self.bump_animation_pacing();
        cx.notify();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let bg_test = is_background_test_mode();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-widget-popover", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    ToolbarWidgetPopoverView::new(
                        &palette,
                        language,
                        item,
                        settings_state,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        callbacks,
                        win,
                        cx,
                    )
                })
            },
        );

        Self::spawn_widget_popover_present(
            open_task,
            open_gen,
            parent_scale,
            anchor_screen_px,
            (popup_x, popup_y),
            (popup_w, popup_h),
            area_px,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed popup geometry, anchor, and open task to async presenter"
    )]
    fn spawn_widget_popover_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<ToolbarWidgetPopoverView>>>,
        open_gen: u64,
        parent_scale: f32,
        anchor_screen_px: Option<(i32, i32)>,
        fallback_origin: (Pixels, Pixels),
        popup_size: (f32, f32),
        area_px: PopupAreaPx,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let (popup_x, popup_y) = fallback_origin;
        let (popup_w, popup_h) = popup_size;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.widget_popover.open_gen != open_gen {
                        view.widget_popover.opening = false;
                        should_close = true;
                        return;
                    }
                    view.widget_popover.opening = false;
                    view.widget_popover.window = Some(handle);
                    view.widget_popover.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                    return;
                }
                let w_px = vetra_core::num::f32_to_i32((popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((popup_h * sf).round().max(1.0));
                let (target_left_px, target_top_px) = if let Some((ax_px, ay_px)) = anchor_screen_px
                {
                    let min_x = area_px.left;
                    let max_x = (area_px.right - w_px).max(min_x);
                    let min_y = area_px.top;
                    let max_y = (area_px.bottom - h_px).max(min_y);
                    (ax_px.clamp(min_x, max_x), ay_px.clamp(min_y, max_y))
                } else {
                    (
                        vetra_core::num::f32_to_i32((f32::from(popup_x) * sf).round()),
                        vetra_core::num::f32_to_i32((f32::from(popup_y) * sf).round()),
                    )
                };
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_left_px,
                    target_top_px,
                    popup_w,
                    popup_h,
                    sf,
                    bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, bg_test);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.widget_popover.open_gen == open_gen {
                        view.widget_popover.opening = false;
                        view.widget_popover.target = None;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open toolbar widget popover");
            }
        })
        .detach();
    }

    fn build_toolbar_context_menu_callbacks(
        clicked_item: Option<ToolbarItem>,
        is_reload_button: bool,
        can_reload_active: bool,
        reload_no_cache_hint: Option<SharedString>,
        cx: &Context<Self>,
    ) -> ToolbarContextMenuCallbacks {
        let weak_toggle = cx.entity().downgrade();
        let on_toggle = Rc::new(move |app: &mut App| {
            let weak = weak_toggle.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_toolbar_context_menu(false, cx);
                    if let Some(item) = clicked_item {
                        this.enter_customize_toolbar_for_item(item, cx);
                    } else {
                        this.set_customize_toolbar_active(!this.toolbar.customize_active, cx);
                    }
                });
            })
            .detach();
        });
        let reload_ignore_cache = is_reload_button.then(|| {
            let weak_reload = cx.entity().downgrade();
            let on_trigger = Rc::new(move |app: &mut App| {
                let weak = weak_reload.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_toolbar_context_menu(false, cx);
                        if let Some(active_id) = this.state.active_tab {
                            this.reload_or_load_tab_with_cache_mode(active_id, true, cx);
                        }
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>;
            ToolbarReloadActionSpec {
                enabled: can_reload_active,
                hint: reload_no_cache_hint,
                on_trigger,
            }
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| this.close_toolbar_context_menu(false, cx));
            })
            .detach();
        });
        ToolbarContextMenuCallbacks {
            on_toggle,
            reload_ignore_cache,
            on_dismiss,
        }
    }

    fn build_toolbar_panel_menu_spec(
        &self,
        panel_idx: ChromePanel,
        cx: &Context<Self>,
    ) -> Option<ToolbarPanelMenuSpec> {
        let panel = self.settings.panels.get(panel_idx)?;
        let edge = panel.edge;
        let edge_indices: Vec<usize> = self
            .settings
            .panels_on_edge(edge)
            .map(|(idx, _)| idx)
            .collect();
        let pos_in_edge = edge_indices.iter().position(|&idx| idx == panel_idx)?;
        let can_move_up = pos_in_edge > 0;
        let can_move_down = pos_in_edge + 1 < edge_indices.len();
        let other_edge = match edge {
            PanelEdge::Top => Some(PanelEdge::Bottom),
            PanelEdge::Bottom => Some(PanelEdge::Top),
            PanelEdge::Left | PanelEdge::Right => None,
        };
        let s = self.settings.language.strings();
        let move_to_other_edge_label = other_edge
            .filter(|&e| self.settings.panel_count_on_edge(e) < vetra_core::MAX_PANELS_PER_EDGE)
            .map(|e| match e {
                PanelEdge::Bottom => s.toolbar_panel_move_to_bottom,
                _ => s.toolbar_panel_move_to_top,
            });
        let weak = cx.entity().downgrade();
        let on_toggle_auto_hide = {
            let w = weak.clone();
            Rc::new(move |app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.close_toolbar_context_menu(false, cx);
                        this.toggle_panel_auto_hide(panel_idx, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>
        };
        let on_move_up = {
            let w = weak.clone();
            Rc::new(move |app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.close_toolbar_context_menu(false, cx);
                        this.move_panel_within_edge(panel_idx, -1, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>
        };
        let on_move_down = {
            let w = weak.clone();
            Rc::new(move |app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.close_toolbar_context_menu(false, cx);
                        this.move_panel_within_edge(panel_idx, 1, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>
        };
        let target_other_edge = other_edge.unwrap_or(PanelEdge::Bottom);
        let on_move_to_other_edge = {
            let w = weak;
            Rc::new(move |app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.close_toolbar_context_menu(false, cx);
                        this.move_panel_to_edge(panel_idx, target_other_edge, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>
        };
        Some(ToolbarPanelMenuSpec {
            auto_hide: panel.auto_hide,
            can_move_up,
            can_move_down,
            move_to_other_edge_label,
            on_toggle_auto_hide,
            on_move_up,
            on_move_down,
            on_move_to_other_edge,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "computes context menu bounds from cursor, reload state, and panel menu flags"
    )]
    fn compute_toolbar_context_menu_geometry(
        &self,
        cursor_local: Point<Pixels>,
        customizing: bool,
        is_reload_button: bool,
        reload_no_cache_hint: Option<&str>,
        panel_actions: Option<&ToolbarPanelMenuSpec>,
        window: &Window,
        cx: &App,
    ) -> (f32, f32, Bounds<Pixels>, Option<(i32, i32)>, PopupAreaPx) {
        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let parent_scale = window.scale_factor();
        let has_panel_actions = panel_actions.is_some();
        let panel_other_edge_label = panel_actions.and_then(|spec| spec.move_to_other_edge_label);
        let popup_w = measure_toolbar_context_menu_width(
            self.settings.language,
            customizing,
            is_reload_button,
            reload_no_cache_hint,
            panel_other_edge_label,
            has_panel_actions,
            window,
        );
        let popup_h = toolbar_context_menu_height(
            is_reload_button,
            has_panel_actions,
            panel_other_edge_label.is_some(),
        );
        let (local_x, local_y) = clamp_context_menu_origin(
            f32::from(cursor_local.x),
            f32::from(cursor_local.y),
            popup_w,
            popup_h,
            0.0,
            0.0,
            f32::from(parent_bounds.size.width),
            f32::from(parent_bounds.size.height),
        );
        let popup_x = parent_bounds.origin.x + px(local_x);
        let popup_y = parent_bounds.origin.y + px(local_y);
        let popup_bounds = bounds(point(popup_x, popup_y), size(px(popup_w), px(popup_h)));
        let anchor_screen_px = client_point_to_screen_px(
            raw_window_hwnd_usize(window),
            local_x,
            local_y,
            parent_scale,
        );
        let area_px = PopupAreaPx::from_logical_bounds(area_bounds, parent_scale);
        (popup_w, popup_h, popup_bounds, anchor_screen_px, area_px)
    }

    pub(super) fn open_toolbar_context_menu(
        &mut self,
        cursor_local: Point<Pixels>,
        target: Option<(ChromePanel, Option<usize>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_popup_window {
            return;
        }
        if self.toolbar.customize_active
            && let Some((panel, Some(index))) = target
        {
            if self.consume_same_widget_popover_toggle(panel, index, cx) {
                self.dismiss_all_popup_menus(cx);
                return;
            }
            self.open_toolbar_widget_popover(panel, index, Some(window), cx);
            return;
        }
        self.dismiss_all_popup_menus(cx);

        let customizing = self.toolbar.customize_active;
        let clicked_item = target.and_then(|(panel, opt_idx)| {
            opt_idx.and_then(|index| self.panel_items(panel).get(index).copied())
        });
        let panel_actions = if customizing {
            target.and_then(|(panel, _)| self.build_toolbar_panel_menu_spec(panel, cx))
        } else {
            None
        };
        let is_reload_button = !customizing && clicked_item == Some(ToolbarItem::Reload);
        let reload_no_cache_hint = is_reload_button
            .then(|| {
                self.settings
                    .shortcuts
                    .primary_display(ShortcutAction::ReloadTabIgnoreCache)
                    .map(SharedString::from)
            })
            .flatten();
        let can_reload_active = self.state.active_tab().is_some_and(|t| !t.is_internal());
        let (popup_w, popup_h, popup_bounds, anchor_screen_px, area_px) = self
            .compute_toolbar_context_menu_geometry(
                cursor_local,
                customizing,
                is_reload_button,
                reload_no_cache_hint.as_deref(),
                panel_actions.as_ref(),
                window,
                cx,
            );
        let (popup_x, popup_y) = (popup_bounds.origin.x, popup_bounds.origin.y);
        let parent_scale = window.scale_factor();
        let callbacks = Self::build_toolbar_context_menu_callbacks(
            clicked_item,
            is_reload_button,
            can_reload_active,
            reload_no_cache_hint,
            cx,
        );

        let animations_enabled = self.settings.animations;
        self.toolbar.context_menu_open_gen = self.toolbar.context_menu_open_gen.wrapping_add(1);
        let open_gen = self.toolbar.context_menu_open_gen;
        self.toolbar.context_menu_opening = true;
        self.bump_animation_pacing();
        cx.notify();
        let (palette, language, bg_test) = (
            self.ui_palette(),
            self.settings.language,
            is_background_test_mode(),
        );
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-toolbar-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    ToolbarContextMenuView::new(
                        &palette,
                        language,
                        customizing,
                        callbacks.reload_ignore_cache,
                        panel_actions,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        callbacks.on_toggle,
                        callbacks.on_dismiss,
                        win,
                        cx,
                    )
                })
            },
        );

        Self::spawn_toolbar_context_menu_present(
            open_task,
            open_gen,
            parent_scale,
            anchor_screen_px,
            (f32::from(popup_x), f32::from(popup_y)),
            (popup_w, popup_h),
            area_px,
            animations_enabled,
            bg_test,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "forwards precomputed popup geometry, anchor, and open task to async presenter"
    )]
    fn spawn_toolbar_context_menu_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<ToolbarContextMenuView>>>,
        open_gen: u64,
        parent_scale: f32,
        anchor_screen_px: Option<(i32, i32)>,
        fallback_logical_origin: (f32, f32),
        popup_size: (f32, f32),
        area_px: PopupAreaPx,
        animations_enabled: bool,
        bg_test: bool,
        cx: &mut Context<Self>,
    ) {
        let (popup_w, popup_h) = popup_size;
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.toolbar.context_menu_open_gen != open_gen {
                        view.toolbar.context_menu_opening = false;
                        should_close = true;
                        return;
                    }
                    view.toolbar.context_menu_opening = false;
                    view.toolbar.context_menu_window = Some(handle);
                    view.toolbar.context_menu_hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                    return;
                }
                let spec = PopupPresentSpec {
                    popup_hwnd,
                    style: PopupHwndStyle::FramelessMenu { topmost: true },
                    anchor_screen_px,
                    fallback_logical_origin,
                    width_logical: popup_w,
                    height_logical: popup_h,
                    area_px,
                    scale_factor: sf,
                    slide_offset_px: crate::dialogs::MENU_POPUP_SLIDE_OFFSET_PX,
                    animations_enabled,
                    background_test: bg_test,
                };
                let (target_left_px, target_top_px) = prepare_popup_hwnd_for_enter(&spec);
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                present_prepared_popup_hwnd(&spec);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.toolbar.context_menu_open_gen == open_gen {
                        view.toolbar.context_menu_opening = false;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open toolbar context menu");
            }
        })
        .detach();
    }
}

type MenuWidgetCallbacks = (
    Option<Rc<dyn Fn(vetra_core::MenuButtonIcon, &mut App)>>,
    Option<Rc<dyn Fn(bool, &mut App)>>,
    Option<Rc<dyn Fn(bool, &mut App)>>,
);

type TabStripWidgetCallbacks = (
    Option<Rc<dyn Fn(u16, bool, &mut App)>>,
    Option<Rc<dyn Fn(u16, bool, &mut App)>>,
    Option<Rc<dyn Fn(vetra_core::TabAudioIconPosition, &mut App)>>,
);

struct CustomizeBarAnchor {
    local_origin: (f32, f32),
    target_px: (i32, i32),
    anchor: (i32, i32, i32, i32, f32),
}

type PaletteStartDragCallback = Rc<dyn Fn(ToolbarItem, &mut App)>;

struct CustomizeToolbarBarCallbacks {
    start_drag: PaletteStartDragCallback,
    undo: Rc<dyn Fn(&mut App)>,
    redo: Rc<dyn Fn(&mut App)>,
    reset: Rc<dyn Fn(&mut App)>,
    cancel: Rc<dyn Fn(&mut App)>,
    done: Rc<dyn Fn(&mut App)>,
}

struct ToolbarContextMenuCallbacks {
    on_toggle: Rc<dyn Fn(&mut App)>,
    reload_ignore_cache: Option<ToolbarReloadActionSpec>,
    on_dismiss: Rc<dyn Fn(&mut App)>,
}
