use gpui::{
    App, AppContext, Bounds, Context, Pixels, Point, SharedString, Window, WindowHandle, bounds,
    point, px, size,
};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use tracing::warn;
use vetra_core::{PanelEdge, ShortcutAction, ToolbarItem};

use crate::dialogs::{
    NavHistoryDirection, ToolbarContextMenuKind, ToolbarContextMenuView, ToolbarPanelMenuSpec,
    ToolbarReloadActionSpec, ToolbarWidgetPopoverCallbacks, ToolbarWidgetPopoverView,
    WIDGET_POPOVER_GAP_BELOW_ITEM_PX, clamp_context_menu_origin,
    measure_toolbar_context_menu_width, toolbar_context_menu_height, toolbar_widget_popover_height,
    toolbar_widget_popover_width,
};
use crate::platform::{
    client_point_to_screen_px, configure_frameless_popup_menu_hwnd_hidden, is_background_test_mode,
    raw_window_hwnd_usize, remove_gpui_window_cleanly, show_noactivate_popup_hwnd,
};
use crate::toolbar_drag::ChromePanel;
use crate::window::{
    PopupAreaPx, PopupHwndStyle, PopupPresentSpec, VetraWindow, popup_overlay_window_options,
    prepare_popup_hwnd_for_enter, present_prepared_popup_hwnd,
};

type MenuWidgetCallbacks = (
    Option<Rc<dyn Fn(vetra_core::MenuButtonIcon, &mut App)>>,
    Option<Rc<dyn Fn(bool, &mut App)>>,
    Option<Rc<dyn Fn(bool, &mut App)>>,
);

type TabStripWidgetCallbacks = (
    Option<Rc<dyn Fn(u16, bool, &mut App)>>,
    Option<Rc<dyn Fn(u16, bool, &mut App)>>,
    Option<Rc<dyn Fn(vetra_core::TabAudioIconPosition, &mut App)>>,
    Option<Rc<dyn Fn(&mut App)>>,
);

struct ToolbarContextMenuCallbacks {
    on_toggle: Rc<dyn Fn(&mut App)>,
    reload_ignore_cache: Option<ToolbarReloadActionSpec>,
    on_dismiss: Rc<dyn Fn(&mut App)>,
}

pub(in crate::window) fn compute_widget_popover_origin(
    edge: vetra_core::PanelEdge,
    item_bounds: Bounds<Pixels>,
    popup_w: f32,
    popup_h: f32,
) -> (f32, f32) {
    let left = f32::from(item_bounds.origin.x);
    let top = f32::from(item_bounds.origin.y);
    let width = f32::from(item_bounds.size.width);
    let height = f32::from(item_bounds.size.height);
    match edge {
        vetra_core::PanelEdge::Top => (
            left + width * 0.5 - popup_w * 0.5,
            top + height + WIDGET_POPOVER_GAP_BELOW_ITEM_PX,
        ),
        vetra_core::PanelEdge::Bottom => (
            left + width * 0.5 - popup_w * 0.5,
            top - popup_h - WIDGET_POPOVER_GAP_BELOW_ITEM_PX,
        ),
        vetra_core::PanelEdge::Left => (left + width + WIDGET_POPOVER_GAP_BELOW_ITEM_PX, top),
        vetra_core::PanelEdge::Right => (left - popup_w - WIDGET_POPOVER_GAP_BELOW_ITEM_PX, top),
    }
}

impl VetraWindow {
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
            ToolbarItem::BookmarksBar => {
                Some(make_unit(VetraWindow::toggle_hide_bookmarks_bar_when_empty))
            }
            _ => None,
        };
        let set_bookmarks_bar_folder = (item == ToolbarItem::BookmarksBar).then(|| {
            let w = weak.clone();
            Rc::new(move |folder_id: vetra_core::BookmarkId, app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.set_bookmarks_bar_folder(folder_id, cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(vetra_core::BookmarkId, &mut App)>
        });
        let set_bookmarks_bar_display = (item == ToolbarItem::BookmarksBar).then(|| {
            let w = weak.clone();
            Rc::new(
                move |mode: vetra_core::BookmarksBarDisplayMode, app: &mut App| {
                    let w = w.clone();
                    app.spawn(async move |cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.set_bookmarks_bar_display(mode, cx);
                        });
                    })
                    .detach();
                },
            ) as Rc<dyn Fn(vetra_core::BookmarksBarDisplayMode, &mut App)>
        });
        let (
            on_change_tab_min_width,
            on_change_tab_max_width,
            on_set_tab_audio_icon_position,
            on_toggle_new_tab_show_label,
        ) = Self::build_tab_strip_widget_callbacks(item, &weak);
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
            set_bookmarks_bar_folder,
            set_bookmarks_bar_display,
            change_tab_min_width: on_change_tab_min_width,
            change_tab_max_width: on_change_tab_max_width,
            set_tab_audio_icon_position: on_set_tab_audio_icon_position,
            toggle_new_tab_show_label: on_toggle_new_tab_show_label,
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
        let on_toggle_new_tab_show_label = (item == ToolbarItem::TabStrip).then(|| {
            let w = weak.clone();
            Rc::new(move |app: &mut App| {
                let w = w.clone();
                app.spawn(async move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.toggle_vertical_new_tab_show_label(cx);
                    });
                })
                .detach();
            }) as Rc<dyn Fn(&mut App)>
        });
        (
            on_change_tab_min_width,
            on_change_tab_max_width,
            on_set_tab_audio_icon_position,
            on_toggle_new_tab_show_label,
        )
    }

    pub(in crate::window) fn open_toolbar_widget_popover(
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
        let panel_edge = self
            .settings
            .panels
            .get(panel)
            .map_or(vetra_core::PanelEdge::Top, |p| p.edge);
        let (raw_x, raw_y) = if let Some(b) = item_bounds {
            compute_widget_popover_origin(panel_edge, b, popup_w, popup_h)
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
            8.0,
            f32::from(parent_bounds.size.width) - 8.0,
            f32::from(parent_bounds.size.height) - 8.0,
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
            PanelEdge::Left => Some(PanelEdge::Right),
            PanelEdge::Right => Some(PanelEdge::Left),
        };
        let s = self.settings.language.strings();
        let move_to_other_edge_label = other_edge
            .filter(|&e| self.settings.panel_count_on_edge(e) < vetra_core::MAX_PANELS_PER_EDGE)
            .map(|e| match e {
                PanelEdge::Bottom => s.toolbar_panel_move_to_bottom,
                PanelEdge::Top => s.toolbar_panel_move_to_top,
                PanelEdge::Left => s.toolbar_panel_move_to_left,
                PanelEdge::Right => s.toolbar_panel_move_to_right,
            });
        let target_other_edge = other_edge.unwrap_or(PanelEdge::Bottom);
        Some(ToolbarPanelMenuSpec {
            is_vertical: edge.is_vertical(),
            auto_hide: panel.auto_hide,
            full_height: panel.full_height,
            can_move_up,
            can_move_down,
            move_to_other_edge_label,
            on_toggle_auto_hide: Self::make_panel_menu_action(
                move |this, cx| this.toggle_panel_auto_hide(panel_idx, cx),
                cx,
            ),
            on_toggle_full_height: Self::make_panel_menu_action(
                move |this, cx| this.toggle_panel_full_height(panel_idx, cx),
                cx,
            ),
            on_move_up: Self::make_panel_menu_action(
                move |this, cx| this.move_panel_within_edge(panel_idx, -1, cx),
                cx,
            ),
            on_move_down: Self::make_panel_menu_action(
                move |this, cx| this.move_panel_within_edge(panel_idx, 1, cx),
                cx,
            ),
            on_move_to_other_edge: Self::make_panel_menu_action(
                move |this, cx| this.move_panel_to_edge(panel_idx, target_other_edge, cx),
                cx,
            ),
        })
    }

    fn make_panel_menu_action(
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Rc<dyn Fn(&mut App)> {
        let w = cx.entity().downgrade();
        let action = Rc::new(action);
        Rc::new(move |app: &mut App| {
            let w = w.clone();
            let action = action.clone();
            app.spawn(async move |cx| {
                let _ = w.update(cx, |this, cx| {
                    this.close_toolbar_context_menu(false, cx);
                    action(this, cx);
                });
            })
            .detach();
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
        let menu_kind = if let Some(spec) = panel_actions {
            ToolbarContextMenuKind::Panel {
                has_move_to_other_edge: spec.move_to_other_edge_label.is_some(),
                is_vertical: spec.is_vertical,
            }
        } else if is_reload_button {
            ToolbarContextMenuKind::ReloadIgnoreCache
        } else {
            ToolbarContextMenuKind::Default
        };
        let popup_h = toolbar_context_menu_height(menu_kind);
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

    pub(in crate::window) fn open_toolbar_context_menu(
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
