use gpui::{
    App, AppContext, Bounds, Context, Pixels, SharedString, Window, WindowHandle, bounds, point,
    px, size,
};
use std::rc::Rc;
use std::time::Instant;
use tracing::warn;
use vetra_core::{InternalPage, ShortcutAction, ToolbarItem};

use super::{ScreenAreaPx, initial_popup_slide_y};
use crate::dialogs::{MenuPopupView, clamp_context_menu_origin, measure_main_menu_width};
use crate::platform::{
    align_popup_hwnd_origin_for_anchor, client_point_to_screen_px,
    configure_frameless_popup_menu_hwnd_hidden, is_background_test_mode, raw_window_hwnd_usize,
    remove_gpui_window_cleanly, show_noactivate_popup_hwnd,
};
use crate::window::{VetraWindow, popup_overlay_window_options, was_menu_recently_closed};

struct MainMenuPopupGeometry {
    popup_bounds: Bounds<Pixels>,
    popup_w: f32,
    popup_h: f32,
    popup_x: f32,
    popup_y: f32,
    parent_scale: f32,
    anchor_screen_px: Option<(i32, i32)>,
    area_px: ScreenAreaPx,
}

#[derive(Clone, Copy)]
struct MainMenuPopupAttach {
    open_gen: u64,
    popup_w: f32,
    popup_h: f32,
    popup_x: f32,
    popup_y: f32,
    parent_scale: f32,
    anchor_screen_px: Option<(i32, i32)>,
    area_px: ScreenAreaPx,
    animations_enabled: bool,
    bg_test: bool,
}

impl VetraWindow {
    fn compute_main_menu_popup_geometry(
        &self,
        hints: &crate::dialogs::MenuPopupHints,
        fallback_y: Pixels,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> MainMenuPopupGeometry {
        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let show_bookmarks_bar_toggle = self
            .settings
            .contains_toolbar_item(ToolbarItem::BookmarksBar);
        let popup_w = measure_main_menu_width(
            self.settings.language,
            self.toolbar.customize_active,
            show_bookmarks_bar_toggle,
            hints.new_window.as_deref(),
            hints.new_anonymous_window.as_deref(),
            hints.open_file.as_deref(),
            hints.find_in_page.as_deref(),
            hints.close_window.as_deref(),
            hints.bookmarks.as_deref(),
            hints.bookmarks_bar.as_deref(),
            hints.history.as_deref(),
            hints.downloads.as_deref(),
            hints.settings.as_deref(),
            hints.restart.as_deref(),
            hints.exit.as_deref(),
            window,
        );
        let popup_h = crate::dialogs::main_menu_popup_height(show_bookmarks_bar_toggle);
        let (local_x, local_y) = if let Some(btn_bounds) = *self.main_menu.btn_bounds.borrow() {
            let right_edge = btn_bounds.origin.x + btn_bounds.size.width;
            let x = (right_edge - px(popup_w)).max(px(4.0));
            let y = btn_bounds.origin.y + btn_bounds.size.height + px(4.0);
            (x, y)
        } else {
            (
                parent_bounds.size.width - px(popup_w + 8.0),
                fallback_y + px(20.0),
            )
        };
        let popup_x = f32::from(parent_bounds.origin.x + local_x);
        let popup_y = f32::from(parent_bounds.origin.y + local_y);
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            popup_x,
            popup_y,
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
        let anchor_screen_px = client_point_to_screen_px(
            parent_hwnd_raw,
            f32::from(local_x),
            f32::from(local_y),
            parent_scale,
        );
        MainMenuPopupGeometry {
            popup_bounds,
            popup_w,
            popup_h,
            popup_x,
            popup_y,
            parent_scale,
            anchor_screen_px,
            area_px: ScreenAreaPx::from_bounds(area_bounds, parent_scale),
        }
    }

    pub(in crate::window) fn toggle_menu_popup(
        &mut self,
        fallback_y: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        let was_open = self.is_menu_popup_open(cx);
        let recently_closed = was_menu_recently_closed(self.main_menu.closed_at, Instant::now());
        self.main_menu.closed_at = None;
        self.close_all_popup_menus_inner(false, cx);
        if was_open || recently_closed {
            cx.notify();
            return;
        }

        let language = self.settings.language;
        let customizing_toolbar = self.toolbar.customize_active;
        let show_bookmarks_bar_toggle = self
            .settings
            .contains_toolbar_item(ToolbarItem::BookmarksBar);
        let bookmarks_bar_visible = self.settings.bookmarks_bar_visible;
        let hints = self.build_main_menu_hints();
        let geom = self.compute_main_menu_popup_geometry(&hints, fallback_y, window, cx);
        let callbacks = self.build_main_menu_callbacks(window, cx);
        let menu_zoom = self.current_menu_zoom_state();
        let can_find_in_page = self.can_find_in_active_tab();
        let animations_enabled = self.settings.animations;
        self.main_menu.open_gen = self.main_menu.open_gen.wrapping_add(1);
        let open_gen = self.main_menu.open_gen;
        self.main_menu.opening = true;
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let open_task = cx.open_window(
            popup_overlay_window_options(geom.popup_bounds, "vetra-menu", false, None),
            move |_win, cx| {
                cx.new(|cx| {
                    MenuPopupView::new(
                        crate::dialogs::MenuPopupProps {
                            palette,
                            language,
                            zoom: menu_zoom,
                            can_find_in_page,
                            hints,
                            customizing_toolbar,
                            show_bookmarks_bar_toggle,
                            bookmarks_bar_visible,
                            animations_enabled,
                            size_logical: (geom.popup_w, geom.popup_h),
                        },
                        callbacks,
                        cx,
                    )
                })
            },
        );

        Self::attach_main_menu_window(
            open_task,
            MainMenuPopupAttach {
                open_gen,
                popup_w: geom.popup_w,
                popup_h: geom.popup_h,
                popup_x: geom.popup_x,
                popup_y: geom.popup_y,
                parent_scale: geom.parent_scale,
                anchor_screen_px: geom.anchor_screen_px,
                area_px: geom.area_px,
                animations_enabled,
                bg_test: is_background_test_mode(),
            },
            cx,
        );
    }

    fn build_main_menu_hints(&self) -> crate::dialogs::MenuPopupHints {
        let hint = |action: ShortcutAction| {
            self.settings
                .shortcuts
                .primary_display(action)
                .map(SharedString::from)
        };
        crate::dialogs::MenuPopupHints {
            new_window: hint(ShortcutAction::NewWindow),
            new_anonymous_window: hint(ShortcutAction::NewAnonymousWindow),
            open_file: hint(ShortcutAction::OpenFile),
            find_in_page: hint(ShortcutAction::FindInPage),
            close_window: hint(ShortcutAction::CloseWindow),
            bookmarks: hint(ShortcutAction::OpenBookmarks),
            bookmarks_bar: hint(ShortcutAction::ToggleBookmarksBar),
            history: hint(ShortcutAction::OpenHistory),
            downloads: hint(ShortcutAction::OpenDownloads),
            settings: hint(ShortcutAction::OpenSettings),
            restart: hint(ShortcutAction::RestartApp),
            exit: hint(ShortcutAction::ExitApp),
        }
    }

    fn build_main_menu_exit_callback(
        main_handle: Option<WindowHandle<VetraWindow>>,
    ) -> Rc<dyn Fn(&mut App)> {
        Rc::new(move |app: &mut App| {
            let Some(h) = main_handle else {
                app.quit();
                return;
            };
            app.spawn(async move |cx| {
                let _ = h.update(cx, |this, win, cx| {
                    this.close_menu_popup(true, cx);
                    this.exit_app(win, cx);
                });
            })
            .detach();
        })
    }

    fn build_main_menu_callbacks(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> crate::dialogs::MenuPopupCallbacks {
        let weak = cx.entity().downgrade();
        let entity_cb =
            |f: fn(&mut VetraWindow, &mut Context<VetraWindow>)| -> Rc<dyn Fn(&mut App)> {
                let weak = weak.clone();
                Rc::new(move |app: &mut App| {
                    let weak = weak.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, f);
                    })
                    .detach();
                })
            };
        let main_handle = self.resolve_main_window_handle(window);
        let window_cb =
            |f: fn(&mut VetraWindow, &mut Window, &mut Context<VetraWindow>)| -> Rc<dyn Fn(&mut App)> {
                Rc::new(move |app: &mut App| {
                    let Some(h) = main_handle else {
                        return;
                    };
                    app.spawn(async move |cx| {
                        let _ = h.update(cx, f);
                    })
                    .detach();
                })
            };

        let on_exit = Self::build_main_menu_exit_callback(main_handle);

        crate::dialogs::MenuPopupCallbacks {
            new_window: window_cb(|this, win, cx| {
                this.close_menu_popup(false, cx);
                this.open_new_window(win, cx);
            }),
            new_anonymous_window: window_cb(|this, win, cx| {
                this.close_menu_popup(false, cx);
                this.open_new_anonymous_window(win, cx);
            }),
            open_file: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.prompt_and_open_files(cx);
            }),
            find_in_page: window_cb(|this, win, cx| {
                this.close_menu_popup(false, cx);
                this.trigger_find_in_page(false, win, cx);
            }),
            zoom_out: entity_cb(|this, cx| {
                this.step_active_tab_zoom(false, cx);
            }),
            zoom_in: entity_cb(|this, cx| {
                this.step_active_tab_zoom(true, cx);
            }),
            zoom_reset: entity_cb(|this, cx| {
                this.reset_active_tab_zoom(cx);
            }),
            close_window: window_cb(|this, _win, cx| {
                this.close_menu_popup(true, cx);
                this.request_close_window(cx);
            }),
            toggle_customize_toolbar: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.set_customize_toolbar_active(!this.toolbar.customize_active, cx);
            }),
            open_bookmarks: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_internal_tab(InternalPage::BOOKMARKS_ROOT, cx);
            }),
            toggle_bookmarks_bar: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.toggle_bookmarks_bar(cx);
            }),
            open_history: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_internal_tab(InternalPage::History, cx);
            }),
            open_downloads: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_internal_tab(InternalPage::Downloads, cx);
            }),
            open_settings: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_settings_tab(None, cx);
            }),
            open_about: entity_cb(|this, cx| {
                this.close_menu_popup(false, cx);
                this.open_internal_tab(InternalPage::About, cx);
            }),
            restart: window_cb(|this, win, cx| {
                this.close_menu_popup(true, cx);
                this.restart_app(win, cx);
            }),
            exit: on_exit,
            dismiss: entity_cb(|this, cx| this.close_menu_popup(false, cx)),
        }
    }

    fn attach_main_menu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<MenuPopupView>>>,
        attach: MainMenuPopupAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, attach.parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.main_menu.open_gen != attach.open_gen {
                        view.main_menu.opening = false;
                        should_close = true;
                        return;
                    }
                    view.main_menu.opening = false;
                    view.main_menu.window = Some(handle);
                    view.main_menu.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let w_px = vetra_core::num::f32_to_i32((attach.popup_w * sf).round().max(1.0));
                let h_px = vetra_core::num::f32_to_i32((attach.popup_h * sf).round().max(1.0));
                let area = attach.area_px;
                let (target_left_px, target_top_px) =
                    if let Some((ax_px, ay_px)) = attach.anchor_screen_px {
                        align_popup_hwnd_origin_for_anchor(
                            ax_px,
                            ay_px,
                            w_px,
                            h_px,
                            area.left,
                            area.top,
                            area.right,
                            area.bottom,
                        )
                    } else {
                        (
                            vetra_core::num::f32_to_i32((attach.popup_x * sf).round()),
                            vetra_core::num::f32_to_i32((attach.popup_y * sf).round()),
                        )
                    };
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
                    if view.main_menu.open_gen == attach.open_gen {
                        view.main_menu.opening = false;
                        cx.notify();
                    }
                });
                warn!(%err, "Failed to open menu popup");
            }
        })
        .detach();
    }
}
