use super::*;
use crate::dialogs::{
    MenuZoomState, PAGE_ZOOM_GAP_BELOW_BAR_PX, PAGE_ZOOM_POPUP_WIDTH_PX, PAGE_ZOOM_SLIDE_OFFSET_PX,
    PageZoomPopupView, page_zoom_popup_height,
};

#[derive(Default)]
pub(super) struct PageZoomPopupUiState {
    pub(super) displayed_tab: Option<TabId>,
    pub(super) displayed_origin: Option<String>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<PageZoomPopupView>>,
    pub(super) closing_window: Option<WindowHandle<PageZoomPopupView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) closed_at: Option<Instant>,
    pub(super) btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) badge_snapshot: Rc<RefCell<Option<(IconGlyph, SharedString)>>>,
    pub(super) badge_width_spring: Rc<RefCell<InlineWidthSpringState>>,
}

impl VetraWindow {
    /// Resolves `(origin, effective_zoom_pct, default_zoom_pct, has_custom_site_zoom)`
    /// for the currently active live web tab, or `(None, 100, default_zoom_pct, false)`
    /// when viewing an internal `vetra://` page or an unloaded tab placeholder.
    pub(super) fn active_tab_zoom_snapshot(&self) -> (Option<String>, u16, u16, bool) {
        let store = self.current_site_permissions();
        let default_pct = store.default_zoom();
        let origin = self
            .state
            .active_tab()
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .and_then(|t| vetra_core::resolve_zoom_origin(&t.url));
        if let Some(orig) = origin {
            let custom = store.site_zoom_override(&orig);
            let effective = custom.unwrap_or(default_pct);
            (Some(orig), effective, default_pct, custom.is_some())
        } else {
            (
                None,
                vetra_core::DEFAULT_PAGE_ZOOM_PERCENT,
                default_pct,
                false,
            )
        }
    }

    pub(super) fn current_menu_zoom_state(&self) -> MenuZoomState {
        let (origin, zoom_percent, default_zoom_percent, has_custom) =
            self.active_tab_zoom_snapshot();
        let can_zoom = origin.is_some();
        MenuZoomState {
            zoom_percent,
            default_zoom_percent,
            can_zoom,
            can_reset: can_zoom && (has_custom || zoom_percent != default_zoom_percent),
        }
    }

    pub(super) fn sync_live_tabs_zoom_with_engine(&self, snapshot: &SitePermissions) {
        self.engine
            .sync_all_site_permissions(self.is_anonymous, snapshot);
        for tab in &self.state.tabs {
            if !tab.is_internal()
                && tab.lifecycle != TabLifecycle::Unloaded
                && let Some(orig) = vetra_core::resolve_zoom_origin(&tab.url)
            {
                let pct = snapshot.effective_zoom_percent(Some(&orig));
                let _ = self.engine.set_tab_zoom(tab.id, pct);
            }
        }
    }

    pub(super) fn sync_open_zoom_controls(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu_window {
            let menu_zoom = self.current_menu_zoom_state();
            let _ = menu.update(cx, |view, _win, cx| {
                view.set_zoom_state(menu_zoom, cx);
            });
        }

        let has_popup_state = self.page_zoom.displayed_tab.is_some()
            || self.page_zoom.opening
            || self.page_zoom.window.is_some();
        if !has_popup_state {
            return;
        }

        let (origin, zoom_pct, default_pct, has_custom) = self.active_tab_zoom_snapshot();
        let active_web_tab = self.active_web_tab_id();
        if self.is_fullscreen()
            || self.customize_toolbar_active
            || active_web_tab.is_none()
            || origin.is_none()
            || self.page_zoom.displayed_tab != active_web_tab
            || self.page_zoom.displayed_origin != origin
        {
            self.close_page_zoom_popup(true, cx);
            return;
        }

        if let Some(handle) = self.page_zoom.window {
            let _ = handle.update(cx, |view, _win, cx| {
                view.set_zoom_state(zoom_pct, default_pct, has_custom, cx);
            });
        }
    }

    fn commit_zoom_mutation(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.current_site_permissions();
        self.sync_live_tabs_zoom_with_engine(&snapshot);
        self.persist_and_broadcast_site_permissions(cx);
        self.sync_open_zoom_controls(cx);
        cx.notify();
    }

    pub(super) fn step_active_tab_zoom(&mut self, zoom_in: bool, cx: &mut Context<Self>) -> bool {
        let (Some(origin), current_pct, _default_pct, _) = self.active_tab_zoom_snapshot() else {
            return false;
        };
        let next_pct = if zoom_in {
            vetra_core::step_page_zoom_in(current_pct)
        } else {
            vetra_core::step_page_zoom_out(current_pct)
        };
        if next_pct == current_pct {
            return false;
        }
        let has_override_after = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            store.apply_interactive_site_zoom(&origin, next_pct);
            store.site_zoom_override(&origin).is_some()
        };
        if has_override_after {
            for st in self.settings_tabs.values_mut() {
                st.sites_settings_ui
                    .added_empty_sites
                    .retain(|o| o != &origin);
            }
        }
        self.commit_zoom_mutation(cx);
        true
    }

    pub(super) fn reset_active_tab_zoom(&mut self, cx: &mut Context<Self>) -> bool {
        let (Some(origin), current_pct, default_pct, has_custom) = self.active_tab_zoom_snapshot()
        else {
            return false;
        };
        if !has_custom && current_pct == default_pct {
            return false;
        }
        let changed = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            store.clear_site_zoom(&origin)
        };
        if changed {
            self.commit_zoom_mutation(cx);
        } else {
            let snapshot = self.current_site_permissions();
            self.sync_live_tabs_zoom_with_engine(&snapshot);
            self.sync_open_zoom_controls(cx);
            cx.notify();
        }
        true
    }

    pub(super) fn set_site_zoom_from_settings(
        &mut self,
        origin: String,
        zoom: Option<u16>,
        cx: &mut Context<Self>,
    ) {
        let changed = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            store.set_site_zoom_override(&origin, zoom)
        };
        if zoom.is_some() {
            for st in self.settings_tabs.values_mut() {
                st.sites_settings_ui
                    .added_empty_sites
                    .retain(|o| o != &origin);
            }
        }
        if changed {
            self.commit_zoom_mutation(cx);
        }
    }

    pub(super) fn set_default_zoom_from_settings(&mut self, percent: u16, cx: &mut Context<Self>) {
        let changed = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            store.set_default_zoom(percent)
        };
        if changed {
            self.commit_zoom_mutation(cx);
        }
    }

    pub(super) fn handle_engine_zoom_changed(
        &mut self,
        tab_id: TabId,
        zoom_percent: u16,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id && !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .and_then(|t| vetra_core::resolve_zoom_origin(&t.url))
        else {
            return;
        };
        let (changed, has_override_after) = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            let changed = store.apply_interactive_site_zoom(&origin, zoom_percent);
            (changed, store.site_zoom_override(&origin).is_some())
        };
        if has_override_after {
            for st in self.settings_tabs.values_mut() {
                st.sites_settings_ui
                    .added_empty_sites
                    .retain(|o| o != &origin);
            }
        }
        if changed {
            let snapshot = self.current_site_permissions();
            self.engine
                .sync_all_site_permissions(self.is_anonymous, &snapshot);
            self.persist_and_broadcast_site_permissions(cx);
        }
        self.sync_open_zoom_controls(cx);
    }

    pub(super) fn is_page_zoom_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.page_zoom.opening, self.page_zoom.window, cx)
    }

    pub(super) fn toggle_page_zoom_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_page_zoom_popup_open(cx) {
            self.close_page_zoom_popup(false, cx);
            cx.notify();
            return;
        }
        if let Some(closed_at) = self.page_zoom.closed_at
            && closed_at.elapsed() < Duration::from_millis(180)
        {
            self.page_zoom.closed_at = None;
            return;
        }
        self.open_page_zoom_popup(window, cx);
    }

    pub(super) fn open_page_zoom_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_id) = self.active_web_tab_id() else {
            return;
        };
        let (Some(origin), zoom_pct, default_pct, has_custom) = self.active_tab_zoom_snapshot()
        else {
            return;
        };

        self.dismiss_all_popup_menus(cx);

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let bar_bounds = self.address_bar_bounds_logical();
        let btn_bounds = *self.page_zoom.btn_bounds.borrow();
        let popup_w = PAGE_ZOOM_POPUP_WIDTH_PX;
        let popup_h = page_zoom_popup_height(self.is_anonymous);

        let (anchor_x_logical, anchor_y_logical) = match (btn_bounds, bar_bounds) {
            (Some(btn_b), Some(bar_b)) => {
                let right_edge = f32::from(btn_b.origin.x + btn_b.size.width);
                (
                    (right_edge - popup_w).max(f32::from(bar_b.origin.x)),
                    f32::from(bar_b.origin.y + bar_b.size.height) + PAGE_ZOOM_GAP_BELOW_BAR_PX,
                )
            }
            (_, Some(bar_b)) => {
                let right_edge = f32::from(bar_b.origin.x + bar_b.size.width);
                (
                    (right_edge - popup_w).max(f32::from(bar_b.origin.x)),
                    f32::from(bar_b.origin.y + bar_b.size.height) + PAGE_ZOOM_GAP_BELOW_BAR_PX,
                )
            }
            _ => (12.0, DEFAULT_EXPANDED_CHROME_BOTTOM_Y),
        };

        let raw_x = f32::from(parent_bounds.origin.x) + anchor_x_logical;
        let raw_y = f32::from(parent_bounds.origin.y) + anchor_y_logical;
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

        let weak_out = cx.entity().downgrade();
        let on_zoom_out = Rc::new(move |app: &mut App| {
            let weak = weak_out.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.step_active_tab_zoom(false, cx);
                });
            })
            .detach();
        });
        let weak_in = cx.entity().downgrade();
        let on_zoom_in = Rc::new(move |app: &mut App| {
            let weak = weak_in.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.step_active_tab_zoom(true, cx);
                });
            })
            .detach();
        });
        let weak_reset = cx.entity().downgrade();
        let on_reset = Rc::new(move |app: &mut App| {
            let weak = weak_reset.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.reset_active_tab_zoom(cx);
                });
            })
            .detach();
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_page_zoom_popup(false, cx);
                    cx.notify();
                });
            })
            .detach();
        });
        let main_window_handle = Window::window_handle(window).downcast::<VetraWindow>();
        let on_shortcut = Rc::new(move |shortcut: String, app: &mut App| {
            let Some(main_handle) = main_window_handle else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = main_handle.update(cx, |this, main_win, cx| {
                    if this.handle_browser_shortcut(&shortcut, main_win, cx) {
                        cx.notify();
                    }
                });
            })
            .detach();
        });

        self.page_zoom.open_gen = self.page_zoom.open_gen.wrapping_add(1);
        let open_gen = self.page_zoom.open_gen;
        self.page_zoom.opening = true;
        self.page_zoom.displayed_tab = Some(tab_id);
        self.page_zoom.displayed_origin = Some(origin.clone());
        self.bump_animation_pacing();
        cx.notify();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let is_anonymous = self.is_anonymous;
        let animations_enabled = self.settings.animations;
        let bg_test = is_background_test_mode();

        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-page-zoom", false, None),
            move |_win, cx| {
                cx.new(|_cx| {
                    PageZoomPopupView::new(
                        palette,
                        language,
                        zoom_pct,
                        default_pct,
                        has_custom,
                        is_anonymous,
                        animations_enabled,
                        on_zoom_out,
                        on_zoom_in,
                        on_reset,
                        on_dismiss,
                        on_shortcut,
                    )
                })
            },
        );

        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let anchor_screen_px = client_point_to_screen_px(
            parent_hwnd_raw,
            anchor_x_logical,
            anchor_y_logical,
            parent_scale,
        );
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.page_zoom.open_gen != open_gen
                        || view.page_zoom.displayed_tab != Some(tab_id)
                    {
                        view.page_zoom.opening = false;
                        should_close = true;
                        return;
                    }
                    view.page_zoom.opening = false;
                    view.page_zoom.window = Some(handle);
                    view.page_zoom.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    cx.notify();
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let mut final_tx = (clamped_x * sf).round() as i32;
                let mut final_ty = (clamped_y * sf).round() as i32;
                if popup_hwnd != 0 {
                    let win_w_px = (popup_w * sf).round().max(1.0) as i32;
                    let win_h_px = (popup_h * sf).round().max(1.0) as i32;
                    let (ax, ay) = anchor_screen_px.unwrap_or((final_tx, final_ty));
                    let (tx, ty) = align_popup_hwnd_origin_for_anchor(
                        ax,
                        ay,
                        win_w_px,
                        win_h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    );
                    final_tx = tx;
                    final_ty = ty;
                    let initial_ty = if animations_enabled {
                        ty - (PAGE_ZOOM_SLIDE_OFFSET_PX * sf).round() as i32
                    } else {
                        ty
                    };
                    configure_owned_floating_panel_hwnd_hidden(
                        popup_hwnd,
                        parent_hwnd_raw,
                        tx,
                        initial_ty,
                        popup_w,
                        popup_h,
                        sf,
                        bg_test,
                    );
                }
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, final_tx, final_ty, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, false, bg_test);
            }
            Err(_) => {
                let _ = this.update(cx, |view, cx| {
                    if view.page_zoom.open_gen == open_gen {
                        view.page_zoom.opening = false;
                        view.page_zoom.displayed_tab = None;
                        view.page_zoom.displayed_origin = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn close_page_zoom_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.page_zoom.open_gen = self.page_zoom.open_gen.wrapping_add(1);
        self.page_zoom.opening = false;
        self.page_zoom.displayed_tab = None;
        self.page_zoom.displayed_origin = None;

        match advance_popup_close_slots(
            &mut self.page_zoom.window,
            &mut self.page_zoom.hwnd,
            &mut self.page_zoom.closing_window,
            &mut self.page_zoom.closing_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                self.bump_animation_pacing();
                let weak_self = cx.entity().downgrade();
                let on_done = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.page_zoom.closing_window == Some(closing) {
                                view.page_zoom.closing_window = None;
                                let ch = view.page_zoom.closing_hwnd;
                                view.page_zoom.closing_hwnd = 0;
                                if ch != 0 {
                                    view.active_popup_hwnds.retain(|&h| h != ch);
                                }
                            }
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    })
                    .detach();
                });
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_exit(on_done, cx);
                    win.refresh();
                });
            }
        }
    }
}
