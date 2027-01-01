mod bookmarks_page;
mod edge_chrome;
mod history_page;
mod pages;
mod panel_animations;
mod settings_page;
mod side_chrome;
mod side_overlay;

#[cfg(test)]
pub(in crate::window) use panel_animations::{
    AutoHidePanelTargetInput, resolve_auto_hide_panel_target_visible,
};
#[cfg(test)]
pub(in crate::window) use side_overlay::side_hover_dwell_ready;
pub(in crate::window) use side_overlay::{
    SidePanelOverlayFrameClip, SidePanelOverlayView, should_use_side_panel_overlay,
};

use super::*;

#[derive(Clone, Copy)]
struct ChromeFrameMetrics {
    viewport_width_px: f32,
    scale_factor: f32,
    now: Instant,
    reduce_motion: bool,
}

#[derive(Clone, Copy)]
struct ChromeFrameAnimState {
    chrome_reveal_phase: f32,
    chrome_reveal_settled: bool,
}

const EMPTY_EDGE_HINT_HEIGHT_PX: f32 = 28.0;

impl VetraWindow {
    pub(super) fn schedule_external_file_drag_hover_raise(&self, cx: &mut Context<Self>) {
        let hwnd = self.window_hwnd.load(Ordering::Relaxed);
        let mut drop_state = self.tab_strip.external_file_drop.borrow_mut();
        if hwnd == 0 || is_window_top_normal_window(hwnd) || !is_cursor_over_window(hwnd) {
            drop_state.raise_task = None;
            return;
        }
        if drop_state.raise_task.is_some() {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(EXTERNAL_FILE_DRAG_HOVER_RAISE_DWELL)
                .await;
            let hwnd_to_raise = this
                .update(cx, |view, _cx| {
                    let mut state = view.tab_strip.external_file_drop.borrow_mut();
                    state.raise_task = None;
                    let hwnd = view.window_hwnd.load(Ordering::Relaxed);
                    (hwnd != 0).then_some(hwnd)
                })
                .ok()
                .flatten();
            if let Some(hwnd) = hwnd_to_raise
                && any_mouse_button_down()
                && is_cursor_over_window(hwnd)
                && !is_window_top_normal_window(hwnd)
            {
                let raised = raise_window_to_top_noactivate(hwnd);
                debug!(
                    hwnd,
                    raised, "Raised background Vetra window during external file drag hover"
                );
            }
        });
        drop_state.raise_task = Some(task);
    }

    pub(super) fn sync_external_file_drag_hover_raise(&self, cx: &mut Context<Self>) {
        if !cx.has_active_drag() {
            let hwnd = self.window_hwnd.load(Ordering::Relaxed);
            if !any_mouse_button_down() || !is_cursor_over_window(hwnd) {
                self.tab_strip.external_file_drop.borrow_mut().raise_task = None;
            }
            return;
        }
        self.schedule_external_file_drag_hover_raise(cx);
    }

    fn sync_pre_render_window_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        sync_window_hover_state(window, cx);
        self.sync_external_file_drag_hover_raise(cx);
        if self.pending_close_window {
            self.pending_close_window = false;
            self.close_confirm.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
        }
        if self.pending_focus_address_bar {
            self.pending_focus_address_bar = false;
            self.focus_address_bar(window, cx);
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_window_fullscreen(window, cx);
        self.sync_permission_prompt_for_active_tab(window, cx);
        self.sync_js_dialog_for_active_tab(window, cx);
        self.sync_find_bar_for_active_tab(window, cx);
        if !self.address.focused && self.is_address_suggestions_open(cx) {
            self.close_address_suggestions(false, cx);
        }
        self.sync_engine_keyboard_focus_claim();
        self.sync_window_title(window);
        if self.window_hwnd.load(Ordering::Relaxed) == 0 {
            let hwnd = raw_window_hwnd_usize(window);
            if hwnd != 0 {
                self.window_hwnd.store(hwnd, Ordering::Relaxed);
            }
        }
        self.window_scale_bits
            .store(window.scale_factor().to_bits(), Ordering::Relaxed);
    }

    fn handle_root_left_mouse_up(&mut self, cx: &mut Context<Self>) {
        if self.stop_all_text_input_drags() {
            cx.notify();
        }
        self.nav_history.press_state = None;
        *self.nav_history.hold_task.borrow_mut() = None;
        *self.tab_strip.scroll_hold_task.borrow_mut() = None;
        self.bookmarks_bar.suppress_next_click_anchor = None;
        self.finish_bookmark_drag(cx);
        self.finish_bookmarks_bar_drag(cx);
        self.finish_toolbar_drag(cx);
    }

    fn build_root_container(&self, visual_fullscreen: bool, cx: &mut Context<Self>) -> gpui::Div {
        let root_style = self.resolve_chrome_style(Some("root"), &[]);
        let mut root = apply_style(div(), &root_style)
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.is_any_popup_menu_open(cx) {
                        this.dismiss_all_popup_menus(cx);
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if this.is_any_popup_menu_open(cx) {
                        this.dismiss_all_popup_menus(cx);
                    }
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Middle,
                cx.listener(|this, _, _, cx| {
                    if this.is_any_popup_menu_open(cx) {
                        this.dismiss_all_popup_menus(cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.handle_root_left_mouse_up(cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.stop_all_text_input_drags() {
                        cx.notify();
                    }
                    this.finish_bookmark_drag(cx);
                    this.finish_bookmarks_bar_drag(cx);
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Middle,
                cx.listener(|this, _, _, _| {
                    this.tab_context_menu.middle_pressed_tab = None;
                    this.bookmarks_bar.middle_pressed_bookmark = None;
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, _| {
                    this.tab_context_menu.right_pressed_tab = None;
                    this.nav_history.right_pressed_nav = None;
                    this.toolbar.right_pressed_toolbar = false;
                    this.bookmarks_bar.right_pressed_target = None;
                }),
            )
            .on_drop(
                cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    this.handle_external_paths_drop(paths.paths(), window, cx);
                }),
            );
        if visual_fullscreen
            && self.active_web_tab_id().is_some()
            && self.engine.backend_name() != "stub"
        {
            root = root.bg(gpui::black());
        }
        root
    }

    fn render_text_drag_capture_overlay(cx: &mut Context<Self>) -> AnyElement {
        let weak_move = cx.entity().downgrade();
        let weak_up = cx.entity().downgrade();
        div()
            .absolute()
            .left_0()
            .top_0()
            .size(px(0.0))
            .child(crate::text_input::text_drag_capture_canvas(
                move |event, _window, cx| {
                    let ex = f32::from(event.position.x);
                    let ey = f32::from(event.position.y);
                    if event.pressed_button.is_none()
                        && ex == crate::widgets::OFF_WINDOW_CURSOR_COORD
                        && ey == crate::widgets::OFF_WINDOW_CURSOR_COORD
                    {
                        return;
                    }
                    let _ = weak_move.update(cx, |this, cx| {
                        if event.pressed_button == Some(gpui::MouseButton::Left) {
                            if this.update_text_input_drag(ex, Instant::now()) {
                                cx.notify();
                            }
                        } else if this.stop_all_text_input_drags() {
                            cx.notify();
                        }
                    });
                },
                move |_event, _window, cx| {
                    let _ = weak_up.update(cx, |this, cx| {
                        if this.stop_all_text_input_drags() {
                            cx.notify();
                        }
                    });
                },
            ))
            .into_any_element()
    }

    fn render_bookmark_drag_capture_overlay(cx: &mut Context<Self>) -> AnyElement {
        let weak_move = cx.entity().downgrade();
        let weak_up = cx.entity().downgrade();
        div()
            .absolute()
            .left_0()
            .top_0()
            .size(px(0.0))
            .child(crate::text_input::text_drag_capture_canvas(
                move |event, _window, cx| {
                    let ex = f32::from(event.position.x);
                    let ey = f32::from(event.position.y);
                    if event.pressed_button.is_none()
                        && ex == crate::widgets::OFF_WINDOW_CURSOR_COORD
                        && ey == crate::widgets::OFF_WINDOW_CURSOR_COORD
                    {
                        return;
                    }
                    let _ = weak_move.update(cx, |this, cx| {
                        if event.pressed_button == Some(gpui::MouseButton::Left) {
                            this.update_bookmark_drag_move(event.position, cx);
                        } else {
                            this.finish_bookmark_drag(cx);
                        }
                    });
                },
                move |_event, _window, cx| {
                    let finished_active = weak_up
                        .update(cx, Self::finish_bookmark_drag)
                        .unwrap_or(false);
                    if finished_active {
                        cx.stop_propagation();
                    }
                },
            ))
            .into_any_element()
    }
}

impl Render for VetraWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_pre_render_window_state(window, cx);
        let visual_fullscreen = self.visual_fullscreen();
        let mut root = self.build_root_container(visual_fullscreen, cx);
        let metrics = ChromeFrameMetrics {
            viewport_width_px: f32::from(window.viewport_size().width),
            scale_factor: window.scale_factor(),
            now: Instant::now(),
            reduce_motion: cx.reduce_motion(),
        };
        let anim =
            self.step_chrome_frame_animations(metrics.now, metrics.reduce_motion, window, cx);
        let mut layout_shell = div().relative().size_full().flex().flex_row();
        if !visual_fullscreen
            && let Some(left_full) =
                self.render_side_chrome_area(PanelEdge::Left, true, metrics, window, cx)
        {
            layout_shell = layout_shell.child(left_full);
        }
        let mut center = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col();
        if !visual_fullscreen {
            center = center.child(self.render_top_chrome_area(anim, metrics, window, cx));
        }
        let mut middle = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_row();
        self.prepare_and_step_customize_scrim(visual_fullscreen, window, cx);
        if !visual_fullscreen
            && let Some(left_chrome) =
                self.render_side_chrome_area(PanelEdge::Left, false, metrics, window, cx)
        {
            middle = middle.child(left_chrome);
        }
        middle = middle.child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.render_viewport_slot(cx)),
        );
        if !visual_fullscreen
            && let Some(right_chrome) =
                self.render_side_chrome_area(PanelEdge::Right, false, metrics, window, cx)
        {
            middle = middle.child(right_chrome);
        }
        center = center.child(middle);
        if !visual_fullscreen
            && let Some(bottom_chrome) = self.render_bottom_chrome_area(metrics, window, cx)
        {
            center = center.child(bottom_chrome);
        }
        layout_shell = layout_shell.child(center);
        if !visual_fullscreen
            && let Some(right_full) =
                self.render_side_chrome_area(PanelEdge::Right, true, metrics, window, cx)
        {
            layout_shell = layout_shell.child(right_full);
        }
        root = root.child(layout_shell);
        if self.is_any_text_input_dragging() {
            root = root.child(Self::render_text_drag_capture_overlay(cx));
        }
        if self.internal_pages.bookmarks.drag.is_some() {
            root = root.child(Self::render_bookmark_drag_capture_overlay(cx));
        }
        if !visual_fullscreen {
            self.sync_customize_toolbar_bar_window(window, cx);
        } else if self.toolbar.bar_window.is_some()
            || self.toolbar.bar_opening
            || self.toolbar.scrim_hwnd != 0
            || self.toolbar.closing_scrim_cell.is_some()
        {
            self.close_customize_toolbar_bar(cx);
        }
        self.sync_side_panel_overlays(visual_fullscreen, window, cx);
        root
    }
}
