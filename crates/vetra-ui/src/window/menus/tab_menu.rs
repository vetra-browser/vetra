use gpui::{
    App, AppContext, Bounds, Context, Pixels, Point, SharedString, Window, WindowHandle, bounds,
    point, px, size,
};
use std::rc::Rc;
use std::time::Duration;
use tracing::warn;
use vetra_core::{InternalPage, SavedWindowSession, TabId};
use vetra_engine::EngineHostId;

use super::{ScreenAreaPx, initial_popup_slide_y};
use crate::dialogs::{
    SubmenuEntry, SubmenuItemSpec, SubmenuPopupView, TabContextAction, TabContextMenuFlags,
    TabContextMenuView, TabMoveWindowTarget, TabSubmenuEvent, clamp_context_menu_origin,
    clamp_submenu_origin, measure_submenu_popup_width, measure_tab_context_menu_width,
    resolve_tab_context_menu_flags, resolve_tab_context_menu_hints, resolve_tab_move_submenu_hints,
    submenu_popup_height, tab_context_menu_height, tab_context_menu_move_row_top_y,
};
use crate::platform::{
    align_popup_hwnd_origin_for_cursor, capture_cursor_screen_pos,
    configure_frameless_popup_menu_hwnd_hidden, is_background_test_mode, raw_window_hwnd_usize,
    remove_gpui_window_cleanly, show_noactivate_popup_hwnd,
};
use crate::widgets::{IconGlyph, MenuItemSubtitle, MenuItemSubtitleLeading};
use crate::window::{
    NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX, VetraWindow, decode_favicon_render_image,
    internal_page_icon, popup_overlay_window_options,
};

type TabContextActionCallback = Rc<dyn Fn(TabContextAction, &mut App)>;
type TabSubmenuEventCallback = Rc<dyn Fn(TabSubmenuEvent, &mut App)>;

struct TabContextMenuCallbacks {
    action: TabContextActionCallback,
    move_submenu: TabSubmenuEventCallback,
    dismiss: Rc<dyn Fn(&mut App)>,
}

#[derive(Clone, Copy)]
struct TabSubmenuAttach {
    p_left: i32,
    p_right: i32,
    row_top_px: f32,
    submenu_h: f32,
    approx_w: f32,
    sf: f32,
    area_px: ScreenAreaPx,
    bg_test: bool,
}

#[derive(Clone, Copy)]
struct TabContextPopupAttach {
    open_gen: u64,
    popup_w: f32,
    popup_h: f32,
    clamped_x: f32,
    clamped_y: f32,
    parent_scale: f32,
    cursor_screen_px: Option<(i32, i32)>,
    area_px: ScreenAreaPx,
    animations_enabled: bool,
    bg_test: bool,
}

impl VetraWindow {
    pub(in crate::window) fn build_tab_move_window_targets(
        &self,
        cx: &App,
    ) -> Vec<TabMoveWindowTarget> {
        let language = self.settings.language;
        let strings = language.strings();
        let entries: Vec<(EngineHostId, WindowHandle<VetraWindow>, SavedWindowSession)> = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .filter(|e| {
                e.host_id != self.host_id && !e.is_popup && e.is_anonymous == self.is_anonymous
            })
            .map(|e| (e.host_id, e.handle, e.snapshot.clone()))
            .collect();

        entries
            .into_iter()
            .map(|(host_id, handle, fallback_snap)| {
                let live = handle
                    .read_with(cx, |view, _| {
                        let count = view.state.tabs.len();
                        let active = view.state.active_tab();
                        let (title, favicon, icon) = if let Some(tab) = active {
                            let icon = tab.internal_page().map(internal_page_icon);
                            let fav = if icon.is_none() {
                                view.favicons
                                    .tab_favicons
                                    .get(&tab.id)
                                    .cloned()
                                    .or_else(|| {
                                        tab.favicon_png.as_deref().and_then(|bytes| {
                                            decode_favicon_render_image(bytes, cx)
                                        })
                                    })
                            } else {
                                None
                            };
                            let raw_title = tab.title.trim();
                            let display_title = if !raw_title.is_empty() {
                                raw_title.to_string()
                            } else if !tab.url.trim().is_empty() {
                                tab.url.clone()
                            } else {
                                strings.new_tab.to_string()
                            };
                            (display_title, fav, icon)
                        } else {
                            (strings.new_tab.to_string(), None, Some(IconGlyph::Globe))
                        };
                        (count, title, favicon, icon)
                    })
                    .ok();

                let (count, title, favicon, icon) = live.unwrap_or_else(|| {
                    let count = fallback_snap.tabs.len();
                    let active = fallback_snap
                        .tabs
                        .get(fallback_snap.active_index)
                        .or_else(|| fallback_snap.tabs.first());
                    if let Some(tab) = active {
                        let page = InternalPage::parse(&tab.url);
                        let icon = page.map(internal_page_icon);
                        let fav = if icon.is_none() {
                            self.resolve_cached_favicon_image(&tab.url, cx)
                        } else {
                            None
                        };
                        let title = if let Some(p) = page {
                            p.title_in(language)
                        } else if !tab.title.trim().is_empty() {
                            tab.title.clone()
                        } else if !tab.url.trim().is_empty() {
                            tab.url.clone()
                        } else {
                            strings.new_tab.to_string()
                        };
                        (count, title, fav, icon)
                    } else {
                        (
                            count,
                            strings.new_tab.to_string(),
                            None,
                            Some(IconGlyph::Globe),
                        )
                    }
                });

                TabMoveWindowTarget {
                    host_id: host_id.0,
                    window_label: SharedString::from(language.format_window_with_tabs(count)),
                    active_tab_title: SharedString::from(title),
                    favicon,
                    icon: icon.or(Some(IconGlyph::Globe)),
                }
            })
            .collect()
    }

    pub(in crate::window) fn schedule_tab_move_submenu(
        &mut self,
        open: bool,
        cx: &mut Context<Self>,
    ) {
        if open
            && self
                .tab_context_menu
                .target
                .is_none_or(|(_, f)| !f.can_move())
        {
            return;
        }
        self.tab_context_menu.submenu_timer_gen =
            self.tab_context_menu.submenu_timer_gen.wrapping_add(1);
        let timer_gen = self.tab_context_menu.submenu_timer_gen;
        let delay = if open {
            if self.is_tab_submenu_open(cx) {
                return;
            }
            Duration::from_millis(140)
        } else {
            if !self.is_tab_submenu_open(cx) {
                return;
            }
            Duration::from_millis(220)
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |view, cx| {
                if view.tab_context_menu.submenu_timer_gen != timer_gen
                    || !view.is_tab_context_menu_open(cx)
                {
                    return;
                }
                if open {
                    view.open_tab_move_submenu(cx);
                } else {
                    view.close_tab_submenu(cx);
                }
            });
        })
        .detach();
    }

    pub(in crate::window) fn open_tab_move_submenu(&mut self, cx: &mut Context<Self>) {
        if self.is_tab_submenu_open(cx) {
            return;
        }
        if let Some(closing) = self.tab_context_menu.closing_submenu_window.take() {
            let _ = closing.update(cx, |_, win, _| {
                remove_gpui_window_cleanly(win);
            });
        }
        let Some((tab_id, flags)) = self.tab_context_menu.target else {
            return;
        };
        if !flags.can_move() {
            return;
        }
        let Some((p_left, p_top, p_right, _p_bottom, sf)) = self.tab_context_menu.rect_px else {
            return;
        };
        let Some((area_left, area_top, area_right, area_bottom)) = self.tab_context_menu.area_px
        else {
            return;
        };
        let Some(main_handle) = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .find_map(|e| (e.host_id == self.host_id).then_some(e.handle))
        else {
            return;
        };

        let entries = self.build_tab_move_submenu_entries(tab_id, flags, main_handle, cx);
        let row_top_px = vetra_core::num::i32_to_f32(p_top)
            + tab_context_menu_move_row_top_y(flags.show_mute_tab, flags.is_pinned) * sf;
        let submenu_h = submenu_popup_height(&entries);
        let approx_w = 240.0_f32;
        let area_px = ScreenAreaPx {
            left: area_left,
            top: area_top,
            right: area_right,
            bottom: area_bottom,
        };
        let (popup_bounds, opened_left) = Self::compute_tab_submenu_initial_bounds(
            p_left, p_right, row_top_px, approx_w, submenu_h, sf, area_px,
        );

        let weak_self = cx.entity().downgrade();
        let on_dismiss_self = Rc::new(move |app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, Self::close_tab_submenu);
            })
            .detach();
        });

        let palette = self.ui_palette();
        self.tab_context_menu.submenu_opening = true;
        if let Some(parent) = self.tab_context_menu.window {
            let _ = parent.update(cx, |menu_view, _, cx| {
                menu_view.set_move_submenu_open(true, cx);
            });
        }

        let entries_for_measure = entries.clone();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-tab-submenu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    SubmenuPopupView::new(
                        &palette,
                        entries,
                        opened_left,
                        Some(on_dismiss_self),
                        win,
                        cx,
                    )
                })
            },
        );

        Self::attach_tab_move_submenu_window(
            open_task,
            entries_for_measure,
            TabSubmenuAttach {
                p_left,
                p_right,
                row_top_px,
                submenu_h,
                approx_w,
                sf,
                area_px,
                bg_test: is_background_test_mode(),
            },
            cx,
        );
    }

    fn compute_tab_submenu_initial_bounds(
        p_left: i32,
        p_right: i32,
        row_top_px: f32,
        approx_w: f32,
        submenu_h: f32,
        sf: f32,
        area_px: ScreenAreaPx,
    ) -> (Bounds<Pixels>, bool) {
        let (init_left_px, init_top_px, opened_left) = clamp_submenu_origin(
            vetra_core::num::i32_to_f32(p_left),
            vetra_core::num::i32_to_f32(p_right),
            row_top_px,
            approx_w * sf,
            submenu_h * sf,
            vetra_core::num::i32_to_f32(area_px.left),
            vetra_core::num::i32_to_f32(area_px.top),
            vetra_core::num::i32_to_f32(area_px.right),
            vetra_core::num::i32_to_f32(area_px.bottom),
        );
        let popup_bounds = bounds(
            point(px(init_left_px / sf), px(init_top_px / sf)),
            size(px(approx_w), px(submenu_h)),
        );
        (popup_bounds, opened_left)
    }

    fn build_tab_move_submenu_entries(
        &self,
        tab_id: TabId,
        flags: TabContextMenuFlags,
        main_handle: WindowHandle<VetraWindow>,
        cx: &App,
    ) -> Vec<SubmenuEntry> {
        let strings = self.settings.language.strings();
        let move_hints = resolve_tab_move_submenu_hints(&self.settings.shortcuts);
        let make_cb = |action: TabContextAction| {
            Rc::new(move |app: &mut App| {
                app.spawn(async move |cx| {
                    let _ = main_handle.update(cx, |this, main_win, cx| {
                        this.dismiss_all_popup_menus(cx);
                        this.execute_tab_context_action(tab_id, action, Some(main_win), cx);
                    });
                })
                .detach();
            })
        };

        let (move_prev_label, move_next_label) = if flags.is_vertical_tabs {
            (strings.tab_menu_move_up, strings.tab_menu_move_down)
        } else {
            (strings.tab_menu_move_left, strings.tab_menu_move_right)
        };
        let mut entries: Vec<SubmenuEntry> = vec![
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-left".into(),
                label: move_prev_label.into(),
                hint: move_hints.left,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_left,
                on_click: make_cb(TabContextAction::MoveLeft),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-right".into(),
                label: move_next_label.into(),
                hint: move_hints.right,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_right,
                on_click: make_cb(TabContextAction::MoveRight),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-beginning".into(),
                label: strings.tab_menu_move_to_beginning.into(),
                hint: move_hints.to_beginning,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_left,
                on_click: make_cb(TabContextAction::MoveToBeginning),
            }),
            SubmenuEntry::Item(SubmenuItemSpec {
                id: "tab-move-end".into(),
                label: strings.tab_menu_move_to_end.into(),
                hint: move_hints.to_end,
                subtitle: None,
                icon: None,
                image: None,
                disabled: !flags.can_move_right,
                on_click: make_cb(TabContextAction::MoveToEnd),
            }),
        ];

        let window_targets = self.build_tab_move_window_targets(cx);
        if !window_targets.is_empty() {
            entries.push(SubmenuEntry::Divider);
            for (i, target) in window_targets.into_iter().enumerate() {
                let sub_leading = if let Some(fav) = target.favicon {
                    Some(MenuItemSubtitleLeading::Image(fav))
                } else {
                    target.icon.map(MenuItemSubtitleLeading::Icon)
                };
                entries.push(SubmenuEntry::Item(SubmenuItemSpec {
                    id: SharedString::from(format!("tab-move-win-{i}")),
                    label: target.window_label,
                    hint: None,
                    subtitle: Some(MenuItemSubtitle {
                        text: target.active_tab_title,
                        leading: sub_leading,
                    }),
                    icon: None,
                    image: None,
                    disabled: false,
                    on_click: make_cb(TabContextAction::MoveToWindow(target.host_id)),
                }));
            }
        }

        entries.push(SubmenuEntry::Divider);
        entries.push(SubmenuEntry::Item(SubmenuItemSpec {
            id: "tab-move-new-window".into(),
            label: strings.tab_menu_move_to_new_window.into(),
            hint: move_hints.to_new_window,
            subtitle: None,
            icon: None,
            image: None,
            disabled: !flags.can_move_to_new_window,
            on_click: make_cb(TabContextAction::MoveToNewWindow),
        }));
        entries
    }

    fn attach_tab_move_submenu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<SubmenuPopupView>>>,
        entries_for_measure: Vec<SubmenuEntry>,
        attach: TabSubmenuAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (submenu_hwnd, actual_sf, measured_w) = handle
                    .update(cx, |_, win, _| {
                        let w = measure_submenu_popup_width(&entries_for_measure, 360.0, win);
                        (raw_window_hwnd_usize(win), win.scale_factor(), w)
                    })
                    .unwrap_or((0, attach.sf, attach.approx_w));
                let area = attach.area_px;
                let (final_left_px, final_top_px, _) = clamp_submenu_origin(
                    vetra_core::num::i32_to_f32(attach.p_left),
                    vetra_core::num::i32_to_f32(attach.p_right),
                    attach.row_top_px,
                    measured_w * actual_sf,
                    attach.submenu_h * actual_sf,
                    vetra_core::num::i32_to_f32(area.left),
                    vetra_core::num::i32_to_f32(area.top),
                    vetra_core::num::i32_to_f32(area.right),
                    vetra_core::num::i32_to_f32(area.bottom),
                );
                configure_frameless_popup_menu_hwnd_hidden(
                    submenu_hwnd,
                    vetra_core::num::f32_to_i32(final_left_px.round()),
                    vetra_core::num::f32_to_i32(final_top_px.round()),
                    measured_w,
                    attach.submenu_h,
                    actual_sf,
                    attach.bg_test,
                );
                let _ = handle.update(cx, |_, win, cx| {
                    win.refresh();
                    cx.notify();
                });
                show_noactivate_popup_hwnd(submenu_hwnd, true, attach.bg_test);
                let _ = this.update(cx, |view, cx| {
                    view.tab_context_menu.submenu_opening = false;
                    if !view.is_tab_context_menu_open(cx) {
                        let _ = handle.update(cx, |_, win, _| {
                            remove_gpui_window_cleanly(win);
                        });
                        return;
                    }
                    view.tab_context_menu.submenu_window = Some(handle);
                    view.tab_context_menu.submenu_hwnd = submenu_hwnd;
                    if submenu_hwnd != 0
                        && !view
                            .close_confirm
                            .active_popup_hwnds
                            .contains(&submenu_hwnd)
                    {
                        view.close_confirm.active_popup_hwnds.push(submenu_hwnd);
                    }
                    view.spawn_popup_dismiss_watcher(submenu_hwnd, cx);
                });
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    view.tab_context_menu.submenu_opening = false;
                    if let Some(parent) = view.tab_context_menu.window {
                        let _ = parent.update(cx, |menu_view, _, cx| {
                            menu_view.set_move_submenu_open(false, cx);
                        });
                    }
                });
                warn!(%err, "Failed to open tab Move submenu popup");
            }
        })
        .detach();
    }

    fn resolve_window_tab_context_menu_flags(&self, tab_id: TabId) -> Option<TabContextMenuFlags> {
        let mut flags = resolve_tab_context_menu_flags(&self.state, tab_id)?;
        let hub = self.window_hub.borrow();
        flags.can_reopen_closed = if self.is_anonymous {
            !hub.anonymous_recently_closed.is_empty()
        } else {
            !hub.recently_closed.is_empty()
        };
        flags.has_other_windows = hub.windows.iter().any(|e| {
            e.host_id != self.host_id && !e.is_popup && e.is_anonymous == self.is_anonymous
        });
        flags.is_vertical_tabs = self.is_tab_strip_vertical();
        Some(flags)
    }

    pub(in crate::window) fn open_tab_context_menu(
        &mut self,
        tab_id: TabId,
        cursor_pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(flags) = self.resolve_window_tab_context_menu_flags(tab_id) else {
            return;
        };
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        self.dismiss_all_popup_menus(cx);

        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let language = self.settings.language;
        let hints = resolve_tab_context_menu_hints(&self.settings.shortcuts);
        let customizing_toolbar = self.toolbar.customize_active;
        let popup_w =
            measure_tab_context_menu_width(language, flags, &hints, customizing_toolbar, window);
        let popup_h = tab_context_menu_height(flags.show_mute_tab, flags.is_pinned);
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            f32::from(parent_bounds.origin.x + cursor_pos.x),
            f32::from(parent_bounds.origin.y + cursor_pos.y),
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

        let callbacks = self.build_tab_context_menu_callbacks(tab_id, window, cx);
        let parent_scale = window.scale_factor();
        let area_px = ScreenAreaPx::from_bounds(area_bounds, parent_scale);
        let init_left_px = vetra_core::num::f32_to_i32((clamped_x * parent_scale).round());
        let init_top_px = vetra_core::num::f32_to_i32((clamped_y * parent_scale).round());
        let init_width_px = vetra_core::num::f32_to_i32((popup_w * parent_scale).round().max(1.0));
        let init_height_px = vetra_core::num::f32_to_i32((popup_h * parent_scale).round().max(1.0));

        let animations_enabled = self.settings.animations;
        self.tab_context_menu.open_gen = self.tab_context_menu.open_gen.wrapping_add(1);
        let open_gen = self.tab_context_menu.open_gen;
        self.tab_context_menu.opening = true;
        self.tab_context_menu.target = Some((tab_id, flags));
        self.tab_context_menu.rect_px = Some((
            init_left_px,
            init_top_px,
            init_left_px + init_width_px,
            init_top_px + init_height_px,
            parent_scale,
        ));
        self.tab_context_menu.area_px =
            Some((area_px.left, area_px.top, area_px.right, area_px.bottom));
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-tab-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    TabContextMenuView::new(
                        &palette,
                        language,
                        flags,
                        hints,
                        customizing_toolbar,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        callbacks.action,
                        callbacks.move_submenu,
                        callbacks.dismiss,
                        win,
                        cx,
                    )
                })
            },
        );

        Self::attach_tab_context_menu_window(
            open_task,
            TabContextPopupAttach {
                open_gen,
                popup_w,
                popup_h,
                clamped_x,
                clamped_y,
                parent_scale,
                cursor_screen_px: capture_cursor_screen_pos(),
                area_px,
                animations_enabled,
                bg_test: is_background_test_mode(),
            },
            cx,
        );
    }

    fn build_tab_context_menu_callbacks(
        &self,
        tab_id: TabId,
        window: &Window,
        cx: &Context<Self>,
    ) -> TabContextMenuCallbacks {
        let main_window_handle = self.resolve_main_window_handle(window);
        let weak_self = cx.entity().downgrade();
        let on_action = Rc::new(move |action: TabContextAction, app: &mut App| {
            if let Some(main_handle) = main_window_handle {
                app.spawn(async move |cx| {
                    let _ = main_handle.update(cx, |this, main_win, cx| {
                        this.close_tab_context_menu(false, cx);
                        this.execute_tab_context_action(tab_id, action, Some(main_win), cx);
                    });
                })
                .detach();
            } else {
                let weak = weak_self.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_tab_context_menu(false, cx);
                        this.execute_tab_context_action(tab_id, action, None, cx);
                    });
                })
                .detach();
            }
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_tab_context_menu(false, cx);
                });
            })
            .detach();
        });
        let weak_self_sub = cx.entity().downgrade();
        let on_move_submenu = Rc::new(move |event: TabSubmenuEvent, app: &mut App| {
            let weak = weak_self_sub.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| match event {
                    TabSubmenuEvent::HoverEnter => this.schedule_tab_move_submenu(true, cx),
                    TabSubmenuEvent::HoverLeave => this.schedule_tab_move_submenu(false, cx),
                    TabSubmenuEvent::Click => {
                        this.tab_context_menu.submenu_timer_gen =
                            this.tab_context_menu.submenu_timer_gen.wrapping_add(1);
                        this.open_tab_move_submenu(cx);
                    }
                });
            })
            .detach();
        });
        TabContextMenuCallbacks {
            action: on_action,
            move_submenu: on_move_submenu,
            dismiss: on_dismiss,
        }
    }

    fn attach_tab_context_menu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<TabContextMenuView>>>,
        attach: TabContextPopupAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, attach.parent_scale));
                let w_px = vetra_core::num::f32_to_i32((attach.popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((attach.popup_h * sf).round().max(1.0));
                let area = attach.area_px;
                let (target_left_px, target_top_px) =
                    if let Some((cx_px, cy_px)) = attach.cursor_screen_px {
                        let offset_px = vetra_core::num::f32_to_i32(
                            (NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX * sf).round().max(1.0),
                        );
                        align_popup_hwnd_origin_for_cursor(
                            cx_px,
                            cy_px,
                            w_px,
                            h_px,
                            area.left,
                            area.top,
                            area.right,
                            area.bottom,
                            offset_px,
                        )
                    } else {
                        (
                            vetra_core::num::f32_to_i32((attach.clamped_x * sf).round()),
                            vetra_core::num::f32_to_i32((attach.clamped_y * sf).round()),
                        )
                    };
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.tab_context_menu.open_gen != attach.open_gen {
                        view.tab_context_menu.opening = false;
                        should_close = true;
                        return;
                    }
                    view.tab_context_menu.opening = false;
                    view.tab_context_menu.window = Some(handle);
                    view.tab_context_menu.hwnd = popup_hwnd;
                    view.tab_context_menu.rect_px = Some((
                        target_left_px,
                        target_top_px,
                        target_left_px + w_px,
                        target_top_px + h_px,
                        sf,
                    ));
                    view.tab_context_menu.area_px =
                        Some((area.left, area.top, area.right, area.bottom));
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let initial_ty =
                    initial_popup_slide_y(target_top_px, sf, attach.animations_enabled);
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_left_px,
                    initial_ty,
                    attach.popup_w,
                    attach.popup_h,
                    sf,
                    attach.bg_test,
                );
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, target_left_px, target_top_px, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, true, attach.bg_test);
            }
            Err(err) => {
                let _ = this.update(cx, |view, cx| {
                    if view.tab_context_menu.open_gen == attach.open_gen {
                        view.tab_context_menu.opening = false;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open tab context menu popup");
            }
        })
        .detach();
    }
}
