use gpui::{
    App, AppContext, Bounds, Context, Pixels, Point, SharedString, Window, WindowHandle, bounds,
    point, px, size,
};
use std::rc::Rc;
use std::time::Instant;
use tracing::warn;
use vetra_core::{InternalPage, Language, TabId, TabLifecycle, ToolbarItem};

use super::{ScreenAreaPx, initial_popup_slide_y};
use crate::dialogs::{
    NavHistoryDirection, NavHistoryMenuAction, NavHistoryMenuEntry, NavHistoryMenuView,
    clamp_context_menu_origin, compute_nav_history_menu_height, measure_nav_history_menu_width,
};
use crate::platform::{
    align_popup_hwnd_origin_for_anchor, align_popup_hwnd_origin_for_cursor,
    capture_cursor_screen_pos, client_point_to_screen_px,
    configure_frameless_popup_menu_hwnd_hidden, is_background_test_mode, raw_window_hwnd_usize,
    remove_gpui_window_cleanly, show_noactivate_popup_hwnd,
};
use crate::window::{
    DEFAULT_EXPANDED_CHROME_BOTTOM_Y, NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX, VetraWindow,
    internal_page_icon, popup_overlay_window_options, was_nav_menu_recently_closed,
};

type NavHistoryActionCallback = Rc<dyn Fn(NavHistoryMenuAction, &mut App)>;

struct NavHistoryMenuCallbacks {
    on_action: NavHistoryActionCallback,
    on_dismiss: Rc<dyn Fn(&mut App)>,
}

struct NavHistoryScreenAnchors {
    cursor: Option<(i32, i32)>,
    button: Option<(i32, i32)>,
}

#[derive(Clone, Copy)]
struct NavHistoryPopupAttach {
    open_gen: u64,
    language: Language,
    popup_w: f32,
    popup_h: f32,
    clamped_x: f32,
    clamped_y: f32,
    parent_scale: f32,
    cursor_screen_px: Option<(i32, i32)>,
    btn_anchor_screen_px: Option<(i32, i32)>,
    area_px: ScreenAreaPx,
    animations_enabled: bool,
    bg_test: bool,
}

impl VetraWindow {
    pub(in crate::window) fn dismiss_open_nav_history_menu(
        &mut self,
        direction: NavHistoryDirection,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_open_for_dir = self
            .nav_history
            .context
            .is_some_and(|(_, d)| d == direction)
            && self.is_nav_history_menu_open(cx);
        if is_open_for_dir {
            self.close_nav_history_menu(false, cx);
            self.nav_history.closed_at = Some((direction, Instant::now()));
            cx.notify();
            return true;
        }
        if was_nav_menu_recently_closed(self.nav_history.closed_at, direction, Instant::now()) {
            self.nav_history.closed_at = None;
            return true;
        }
        false
    }

    pub(in crate::window) fn build_nav_history_menu_entries(
        &self,
        tab_id: TabId,
        direction: NavHistoryDirection,
        cx: &App,
    ) -> Vec<NavHistoryMenuEntry> {
        let Some(tab) = self.state.tabs.iter().find(|t| t.id == tab_id) else {
            return Vec::new();
        };
        let source = match direction {
            NavHistoryDirection::Back => tab.back_nav_entries(),
            NavHistoryDirection::Forward => tab.forward_nav_entries(),
        };
        let language = self.settings.language;
        source
            .into_iter()
            .map(|(delta, entry)| {
                if let Some(page) = InternalPage::parse(&entry.url) {
                    NavHistoryMenuEntry {
                        delta,
                        title: SharedString::from(page.title_in(language)),
                        favicon: None,
                        icon: Some(internal_page_icon(page)),
                    }
                } else {
                    let favicon = self.resolve_cached_favicon_image(&entry.url, cx);
                    NavHistoryMenuEntry {
                        delta,
                        title: SharedString::from(entry.title.clone()),
                        favicon,
                        icon: None,
                    }
                }
            })
            .collect()
    }

    pub(in crate::window) fn execute_nav_history_action(
        &mut self,
        tab_id: Option<TabId>,
        direction: NavHistoryDirection,
        action: NavHistoryMenuAction,
        cx: &mut Context<Self>,
    ) {
        match action {
            NavHistoryMenuAction::GoToDelta(delta) => {
                if let Some(id) = tab_id {
                    self.step_tab_history(id, delta, cx);
                }
            }
            NavHistoryMenuAction::CustomizeToolbar => {
                let item = match direction {
                    NavHistoryDirection::Back => ToolbarItem::Back,
                    NavHistoryDirection::Forward => ToolbarItem::Forward,
                };
                self.enter_customize_toolbar_for_item(item, cx);
            }
        }
    }

    pub(in crate::window) fn toggle_hide_nav_when_empty(
        &mut self,
        direction: NavHistoryDirection,
        cx: &mut Context<Self>,
    ) {
        match direction {
            NavHistoryDirection::Back => {
                self.settings.hide_back_when_empty = !self.settings.hide_back_when_empty;
            }
            NavHistoryDirection::Forward => {
                self.settings.hide_forward_when_empty = !self.settings.hide_forward_when_empty;
            }
        }
        self.persist_and_sync_settings(cx);
        cx.notify();
    }

    pub(in crate::window) fn open_nav_history_menu(
        &mut self,
        direction: NavHistoryDirection,
        cursor_pos: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_active_shortcut_recording();
        self.select_state.dismiss();
        self.dismiss_all_popup_menus(cx);

        let active_tab = self.state.active_tab();
        let target_tab_id = active_tab.map(|t| t.id);
        let live_web_id = active_tab
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .map(|t| t.id);
        let can_nav = active_tab.is_some_and(|t| match direction {
            NavHistoryDirection::Back => t.can_go_back,
            NavHistoryDirection::Forward => t.can_go_forward,
        });
        let entries = if can_nav && let Some(tid) = target_tab_id {
            if let Some(live_id) = live_web_id {
                let _ = self.engine.request_history(live_id);
            }
            self.build_nav_history_menu_entries(tid, direction, cx)
        } else {
            Vec::new()
        };
        let popup_h = compute_nav_history_menu_height(entries.len());

        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let (raw_x, raw_y) =
            self.resolve_nav_history_menu_raw_origin(direction, cursor_pos, parent_bounds);
        let language = self.settings.language;
        let popup_w = measure_nav_history_menu_width(language, &entries, window);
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

        let callbacks = Self::build_nav_history_menu_callbacks(target_tab_id, direction, cx);
        let animations_enabled = self.settings.animations;
        self.nav_history.open_gen = self.nav_history.open_gen.wrapping_add(1);
        let open_gen = self.nav_history.open_gen;
        self.nav_history.opening = true;
        self.nav_history.closed_at = None;
        self.nav_history.context = Some((target_tab_id, direction));
        self.bump_animation_pacing();
        cx.notify();
        let palette = self.ui_palette();
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-nav-history-menu", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    NavHistoryMenuView::new(
                        &palette,
                        language,
                        direction,
                        entries,
                        animations_enabled,
                        popup_w,
                        popup_h,
                        callbacks.on_action,
                        callbacks.on_dismiss,
                        win,
                        cx,
                    )
                })
            },
        );

        let parent_scale = window.scale_factor();
        let anchors = self.capture_nav_history_menu_screen_anchors(direction, cursor_pos, window);
        Self::attach_nav_history_menu_window(
            open_task,
            NavHistoryPopupAttach {
                open_gen,
                language,
                popup_w,
                popup_h,
                clamped_x,
                clamped_y,
                parent_scale,
                cursor_screen_px: anchors.cursor,
                btn_anchor_screen_px: anchors.button,
                area_px: ScreenAreaPx::from_bounds(area_bounds, parent_scale),
                animations_enabled,
                bg_test: is_background_test_mode(),
            },
            cx,
        );
    }

    fn resolve_nav_history_menu_raw_origin(
        &self,
        direction: NavHistoryDirection,
        cursor_pos: Option<Point<Pixels>>,
        parent_bounds: Bounds<Pixels>,
    ) -> (f32, f32) {
        if let Some(pos) = cursor_pos {
            return (
                f32::from(parent_bounds.origin.x + pos.x) + NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX,
                f32::from(parent_bounds.origin.y + pos.y) + NAV_HISTORY_CONTEXT_CURSOR_OFFSET_PX,
            );
        }
        let bounds_opt = match direction {
            NavHistoryDirection::Back => *self.nav_history.back_btn_bounds.borrow(),
            NavHistoryDirection::Forward => *self.nav_history.fwd_btn_bounds.borrow(),
        };
        if let Some(b) = bounds_opt {
            (
                f32::from(parent_bounds.origin.x + b.origin.x),
                f32::from(parent_bounds.origin.y + b.origin.y + b.size.height) + 4.0,
            )
        } else {
            (
                f32::from(parent_bounds.origin.x) + 8.0,
                f32::from(parent_bounds.origin.y) + DEFAULT_EXPANDED_CHROME_BOTTOM_Y,
            )
        }
    }

    fn build_nav_history_menu_callbacks(
        target_tab_id: Option<TabId>,
        direction: NavHistoryDirection,
        cx: &Context<Self>,
    ) -> NavHistoryMenuCallbacks {
        let weak_self = cx.entity().downgrade();
        let on_action = Rc::new(move |action: NavHistoryMenuAction, app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.nav_history.closed_at = None;
                    this.close_nav_history_menu(false, cx);
                    this.execute_nav_history_action(target_tab_id, direction, action, cx);
                });
            })
            .detach();
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_nav_history_menu(false, cx);
                });
            })
            .detach();
        });
        NavHistoryMenuCallbacks {
            on_action,
            on_dismiss,
        }
    }

    fn capture_nav_history_menu_screen_anchors(
        &self,
        direction: NavHistoryDirection,
        cursor_pos: Option<Point<Pixels>>,
        window: &Window,
    ) -> NavHistoryScreenAnchors {
        if cursor_pos.is_some() {
            return NavHistoryScreenAnchors {
                cursor: capture_cursor_screen_pos(),
                button: None,
            };
        }
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let bounds_opt = match direction {
            NavHistoryDirection::Back => *self.nav_history.back_btn_bounds.borrow(),
            NavHistoryDirection::Forward => *self.nav_history.fwd_btn_bounds.borrow(),
        };
        let button = bounds_opt.and_then(|b| {
            client_point_to_screen_px(
                parent_hwnd_raw,
                f32::from(b.origin.x),
                f32::from(b.origin.y + b.size.height) + 4.0,
                parent_scale,
            )
        });
        NavHistoryScreenAnchors {
            cursor: None,
            button,
        }
    }

    fn resolve_nav_history_target_origin(
        attach: NavHistoryPopupAttach,
        final_w: f32,
        final_h: f32,
        sf: f32,
    ) -> (i32, i32) {
        let w_px = vetra_core::num::f32_to_i32((final_w * sf).round().max(1.0));
        let h_px = vetra_core::num::f32_to_i32((final_h * sf).round().max(1.0));
        let area = attach.area_px;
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
        } else if let Some((ax_px, ay_px)) = attach.btn_anchor_screen_px {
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
                vetra_core::num::f32_to_i32((attach.clamped_x * sf).round()),
                vetra_core::num::f32_to_i32((attach.clamped_y * sf).round()),
            )
        }
    }

    fn attach_nav_history_menu_window(
        open_task: gpui::Task<gpui::Result<WindowHandle<NavHistoryMenuView>>>,
        attach: NavHistoryPopupAttach,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, attach.parent_scale));
                let mut synced_entries: Option<Vec<NavHistoryMenuEntry>> = None;
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.nav_history.open_gen != attach.open_gen {
                        view.nav_history.opening = false;
                        should_close = true;
                        return;
                    }
                    view.nav_history.opening = false;
                    view.nav_history.window = Some(handle);
                    view.nav_history.hwnd = popup_hwnd;
                    if let Some((Some(menu_tid), menu_dir)) = view.nav_history.context {
                        synced_entries =
                            Some(view.build_nav_history_menu_entries(menu_tid, menu_dir, cx));
                    }
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let (final_w, final_h) = if let Some(latest_entries) = synced_entries {
                    let h = compute_nav_history_menu_height(latest_entries.len());
                    let mut w = attach.popup_w;
                    let _ = handle.update(cx, |menu_view, win, cx| {
                        w = measure_nav_history_menu_width(attach.language, &latest_entries, win);
                        menu_view.set_logical_size(w, h);
                        menu_view.set_entries(latest_entries, cx);
                        win.refresh();
                    });
                    (w, h)
                } else {
                    (attach.popup_w, attach.popup_h)
                };
                let (target_left_px, target_top_px) =
                    Self::resolve_nav_history_target_origin(attach, final_w, final_h, sf);
                let initial_ty =
                    initial_popup_slide_y(target_top_px, sf, attach.animations_enabled);
                configure_frameless_popup_menu_hwnd_hidden(
                    popup_hwnd,
                    target_left_px,
                    initial_ty,
                    final_w,
                    final_h,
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
                    view.nav_history.opening = false;
                    view.nav_history.context = None;
                    cx.notify();
                });
                warn!(%err, "Failed to open navigation history menu popup");
            }
        })
        .detach();
    }
}
