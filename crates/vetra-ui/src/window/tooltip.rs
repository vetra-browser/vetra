use super::*;
use crate::dialogs::{
    CHROME_TOOLTIP_GAP_BELOW_ANCHOR_PX, CHROME_TOOLTIP_HEIGHT_PX, ChromeTooltipPopupView,
    measure_chrome_tooltip_width,
};

const CHROME_TOOLTIP_SHOW_DELAY: Duration = Duration::from_millis(450);
const CHROME_TOOLTIP_WATCH_POLL_INTERVAL: Duration = Duration::from_millis(40);
const CHROME_TOOLTIP_SCREEN_MARGIN_PX: f32 = 6.0;

#[derive(Clone, Debug)]
pub(super) struct ChromeTooltipSpec {
    pub(super) key: SharedString,
    pub(super) label: SharedString,
    pub(super) shortcut: Option<SharedString>,
    pub(super) anchor_bounds: Bounds<Pixels>,
    pub(super) anchor_hwnd: usize,
}

#[derive(Default)]
pub(super) struct ChromeTooltipState {
    pub(super) hovered: Option<ChromeTooltipSpec>,
    pub(super) window: Option<WindowHandle<ChromeTooltipPopupView>>,
    pub(super) hwnd: usize,
    pub(super) closing_window: Option<WindowHandle<ChromeTooltipPopupView>>,
    pub(super) closing_hwnd: usize,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) delay_task: Option<gpui::Task<()>>,
    pub(super) watcher_task: Option<gpui::Task<()>>,
    pub(super) active_anchor_screen_px: Option<(i32, i32, i32, i32)>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "tooltip clamping takes explicit anchor rect, tooltip size, and work-area bounds"
)]
fn clamp_tooltip_origin_px(
    anchor_center_x_px: i32,
    anchor_bottom_y_px: i32,
    width_px: i32,
    height_px: i32,
    gap_px: i32,
    margin_px: i32,
    area_left_px: i32,
    area_top_px: i32,
    area_right_px: i32,
    area_bottom_px: i32,
) -> (i32, i32) {
    let min_x = area_left_px + margin_px;
    let max_x = (area_right_px - width_px - margin_px).max(min_x);
    let x = (anchor_center_x_px - width_px / 2).clamp(min_x, max_x);

    let min_y = area_top_px + margin_px;
    let max_y = (area_bottom_px - height_px - margin_px).max(min_y);
    let y = (anchor_bottom_y_px + gap_px).clamp(min_y, max_y);

    (x, y)
}

impl VetraWindow {
    pub(super) fn chrome_tooltip_shortcut_hint(
        &self,
        action: ShortcutAction,
    ) -> Option<SharedString> {
        self.settings
            .shortcuts
            .primary_display(action)
            .map(SharedString::from)
    }

    pub(super) fn chrome_tooltip_hover_listener(
        key: impl Into<SharedString>,
        label: impl Into<SharedString>,
        shortcut: Option<SharedString>,
        bounds_slot: Rc<RefCell<Option<Bounds<Pixels>>>>,
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let key: SharedString = key.into();
        let label: SharedString = label.into();
        cx.listener(move |this, hovered: &bool, window, cx| {
            let anchor_bounds = *bounds_slot.borrow();
            this.set_chrome_tooltip_hover(
                &key,
                *hovered,
                label.clone(),
                shortcut.clone(),
                anchor_bounds,
                window,
                cx,
            );
        })
    }

    fn should_suppress_chrome_tooltip(&self, cx: &App) -> bool {
        self.toolbar.customize_active
            || self.toolbar.drag.is_some()
            || self.tab_strip.drag.is_some()
            || self.tab_strip.detached_drag.is_some()
            || self.is_any_popup_menu_open(cx)
            || any_mouse_button_down()
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "hover handler receives tooltip identity, text, shortcut, anchor, and GPUI handles"
    )]
    pub(super) fn set_chrome_tooltip_hover(
        &mut self,
        key: &SharedString,
        hovered: bool,
        label: SharedString,
        shortcut: Option<SharedString>,
        anchor_bounds: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor_hwnd = raw_window_hwnd_usize(window);
        self.set_chrome_tooltip_hover_for_hwnd(
            key,
            hovered,
            label,
            shortcut,
            anchor_bounds,
            anchor_hwnd,
            window,
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "hover handler receives tooltip identity, text, shortcut, anchor, HWND, and GPUI handles"
    )]
    pub(super) fn set_chrome_tooltip_hover_for_hwnd(
        &mut self,
        key: &SharedString,
        hovered: bool,
        label: SharedString,
        shortcut: Option<SharedString>,
        anchor_bounds: Option<Bounds<Pixels>>,
        anchor_hwnd: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !hovered {
            if self
                .chrome_tooltip
                .hovered
                .as_ref()
                .is_some_and(|s| &s.key == key)
            {
                self.close_chrome_tooltip(false, cx);
            }
            return;
        }
        if self.should_suppress_chrome_tooltip(cx) {
            self.close_chrome_tooltip(false, cx);
            return;
        }
        let Some(anchor_bounds) = anchor_bounds else {
            return;
        };

        let resolved_anchor_hwnd = if anchor_hwnd != 0 {
            anchor_hwnd
        } else {
            raw_window_hwnd_usize(window)
        };
        let spec = ChromeTooltipSpec {
            key: key.clone(),
            label,
            shortcut,
            anchor_bounds,
            anchor_hwnd: resolved_anchor_hwnd,
        };
        let scale = window.scale_factor();
        self.chrome_tooltip.active_anchor_screen_px = client_point_to_screen_px(
            resolved_anchor_hwnd,
            f32::from(anchor_bounds.origin.x),
            f32::from(anchor_bounds.origin.y),
            scale,
        )
        .zip(client_point_to_screen_px(
            resolved_anchor_hwnd,
            f32::from(anchor_bounds.right()),
            f32::from(anchor_bounds.bottom()),
            scale,
        ))
        .map(|((tl_x, tl_y), (br_x, br_y))| (tl_x, tl_y, br_x, br_y));

        // If the tooltip is already visible, switch immediately to the newly hovered chrome button
        // without waiting another 450ms (standard desktop browser behavior).
        if let Some(existing) = self.chrome_tooltip.window {
            self.chrome_tooltip.hovered = Some(spec.clone());
            self.chrome_tooltip.delay_task = None;
            let (target_left_px, target_top_px, width_logical) =
                Self::compute_chrome_tooltip_geometry(&spec, window, cx);
            let _ = existing.update(cx, |view, _win, cx| {
                view.update_content(
                    spec.label,
                    spec.shortcut,
                    target_left_px,
                    target_top_px,
                    width_logical,
                    scale,
                    cx,
                );
            });
            self.spawn_chrome_tooltip_watcher(cx);
            return;
        }

        if self
            .chrome_tooltip
            .hovered
            .as_ref()
            .is_some_and(|s| s.key == *key)
            && (self.chrome_tooltip.delay_task.is_some() || self.chrome_tooltip.opening)
        {
            return;
        }

        self.chrome_tooltip.hovered = Some(spec.clone());
        let open_gen = self.chrome_tooltip.open_gen.wrapping_add(1);
        self.chrome_tooltip.open_gen = open_gen;

        let task = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(CHROME_TOOLTIP_SHOW_DELAY)
                .await;
            let _ = this.update_in(cx, |this, win, cx| {
                if this.chrome_tooltip.open_gen != open_gen {
                    return;
                }
                if this.should_suppress_chrome_tooltip(cx) {
                    this.close_chrome_tooltip(false, cx);
                    return;
                }
                if let Some((l, t, r, b)) = this.chrome_tooltip.active_anchor_screen_px
                    && let Some((cx_px, cy_px)) = capture_cursor_screen_pos()
                    && (cx_px < l || cx_px > r || cy_px < t || cy_px > b)
                {
                    this.close_chrome_tooltip(false, cx);
                    return;
                }
                this.open_chrome_tooltip_now(spec, win, cx);
            });
        });
        self.chrome_tooltip.delay_task = Some(task);
        self.spawn_chrome_tooltip_watcher(cx);
    }

    fn compute_chrome_tooltip_geometry(
        spec: &ChromeTooltipSpec,
        window: &Window,
        cx: &App,
    ) -> (i32, i32, f32) {
        let anchor_hwnd = if spec.anchor_hwnd != 0 {
            spec.anchor_hwnd
        } else {
            raw_window_hwnd_usize(window)
        };
        let scale = window.scale_factor();
        let width_logical =
            measure_chrome_tooltip_width(spec.label.as_ref(), spec.shortcut.as_deref(), window);
        let width_px = vetra_core::num::f32_to_i32((width_logical * scale).round().max(1.0));
        let height_px =
            vetra_core::num::f32_to_i32((CHROME_TOOLTIP_HEIGHT_PX * scale).round().max(1.0));
        let gap_px =
            vetra_core::num::f32_to_i32((CHROME_TOOLTIP_GAP_BELOW_ANCHOR_PX * scale).round());
        let margin_px =
            vetra_core::num::f32_to_i32((CHROME_TOOLTIP_SCREEN_MARGIN_PX * scale).round());

        let parent_bounds = window.bounds();
        let (anchor_cx_px, anchor_bottom_px) = client_point_to_screen_px(
            anchor_hwnd,
            f32::from(spec.anchor_bounds.center().x),
            f32::from(spec.anchor_bounds.bottom()),
            scale,
        )
        .unwrap_or_else(|| {
            (
                vetra_core::num::f32_to_i32(
                    ((f32::from(parent_bounds.origin.x)
                        + f32::from(spec.anchor_bounds.center().x))
                        * scale)
                        .round(),
                ),
                vetra_core::num::f32_to_i32(
                    ((f32::from(parent_bounds.origin.y) + f32::from(spec.anchor_bounds.bottom()))
                        * scale)
                        .round(),
                ),
            )
        });

        let area_bounds = window
            .display(cx)
            .map_or_else(|| window.bounds(), |d| d.bounds());
        let area_left_px =
            vetra_core::num::f32_to_i32((f32::from(area_bounds.origin.x) * scale).round());
        let area_top_px =
            vetra_core::num::f32_to_i32((f32::from(area_bounds.origin.y) * scale).round());
        let area_right_px = vetra_core::num::f32_to_i32(
            (f32::from(area_bounds.origin.x + area_bounds.size.width) * scale).round(),
        );
        let area_bottom_px = vetra_core::num::f32_to_i32(
            (f32::from(area_bounds.origin.y + area_bounds.size.height) * scale).round(),
        );

        let (x, y) = clamp_tooltip_origin_px(
            anchor_cx_px,
            anchor_bottom_px,
            width_px,
            height_px,
            gap_px,
            margin_px,
            area_left_px,
            area_top_px,
            area_right_px,
            area_bottom_px,
        );
        (x, y, width_logical)
    }

    fn open_chrome_tooltip_now(
        &mut self,
        spec: ChromeTooltipSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_background_test_mode() {
            return;
        }
        let parent_hwnd = raw_window_hwnd_usize(window);
        let scale = window.scale_factor();
        let display_id = window.display(cx).map(|d| d.id());
        let (target_left_px, target_top_px, width_logical) =
            Self::compute_chrome_tooltip_geometry(&spec, window, cx);
        let popup_bounds = gpui::Bounds {
            origin: gpui::point(
                px(vetra_core::num::i32_to_f32(target_left_px) / scale.max(0.01)),
                px(vetra_core::num::i32_to_f32(target_top_px) / scale.max(0.01)),
            ),
            size: gpui::size(px(width_logical), px(CHROME_TOOLTIP_HEIGHT_PX)),
        };

        let open_gen = self.chrome_tooltip.open_gen;
        self.chrome_tooltip.opening = true;
        let palette = self.ui_palette();
        let animations_enabled = self.settings.animations;
        let label = spec.label;
        let shortcut = spec.shortcut;

        cx.spawn(async move |this, cx| {
            let opened = cx.open_window(
                popup_overlay_window_options(
                    popup_bounds,
                    "vetra-chrome-tooltip",
                    false,
                    display_id,
                ),
                move |_window, cx| {
                    cx.new(|_| {
                        ChromeTooltipPopupView::new(
                            &palette,
                            label,
                            shortcut,
                            width_logical,
                            animations_enabled,
                        )
                    })
                },
            );

            let Ok(handle) = opened.await else {
                let _ = this.update(cx, |this, _| {
                    this.chrome_tooltip.opening = false;
                });
                return;
            };

            let mut popup_hwnd = 0usize;
            let _ = handle.update(cx, |_view, win, _| {
                popup_hwnd = raw_window_hwnd_usize(win);
            });

            let still_valid = this
                .update(cx, |this, cx| {
                    this.chrome_tooltip.opening = false;
                    if this.chrome_tooltip.open_gen != open_gen
                        || this.chrome_tooltip.hovered.is_none()
                    {
                        return false;
                    }
                    if let Some(prev) = this.chrome_tooltip.window.take() {
                        let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                    }
                    this.chrome_tooltip.window = Some(handle);
                    this.chrome_tooltip.hwnd = popup_hwnd;
                    true
                })
                .unwrap_or(false);

            if !still_valid {
                let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                return;
            }

            configure_owned_floating_panel_hwnd_hidden(
                popup_hwnd,
                parent_hwnd,
                target_left_px,
                target_top_px,
                width_logical,
                CHROME_TOOLTIP_HEIGHT_PX,
                scale,
                false,
            );
            make_popup_hwnd_clickthrough(popup_hwnd);

            let _ = handle.update(cx, |view, win, cx| {
                view.begin_enter(popup_hwnd, target_left_px, target_top_px, scale, cx);
                win.refresh();
            });
            show_noactivate_popup_hwnd(popup_hwnd, false, false);

            let _ = this.update(cx, |this, cx| {
                this.spawn_chrome_tooltip_watcher(cx);
            });
        })
        .detach();
    }

    fn spawn_chrome_tooltip_watcher(&mut self, cx: &mut Context<Self>) {
        let open_gen = self.chrome_tooltip.open_gen;
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(CHROME_TOOLTIP_WATCH_POLL_INTERVAL)
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if this.chrome_tooltip.open_gen != open_gen {
                            return false;
                        }
                        let active = this.chrome_tooltip.hovered.is_some()
                            || this.chrome_tooltip.window.is_some()
                            || this.chrome_tooltip.opening;
                        if !active {
                            return false;
                        }
                        let should_dismiss = any_mouse_button_down()
                            || this.is_any_popup_menu_open(cx)
                            || this.toolbar.customize_active
                            || this.toolbar.drag.is_some()
                            || this.tab_strip.drag.is_some()
                            || this.tab_strip.detached_drag.is_some()
                            || this.chrome_tooltip.active_anchor_screen_px.is_some_and(
                                |(l, t, r, b)| {
                                    capture_cursor_screen_pos()
                                        .is_none_or(|(x, y)| x < l || x > r || y < t || y > b)
                                },
                            );
                        if should_dismiss {
                            this.close_chrome_tooltip(false, cx);
                            return false;
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        self.chrome_tooltip.watcher_task = Some(task);
    }

    pub(super) fn close_chrome_tooltip(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.chrome_tooltip.open_gen = self.chrome_tooltip.open_gen.wrapping_add(1);
        self.chrome_tooltip.opening = false;
        self.chrome_tooltip.hovered = None;
        self.chrome_tooltip.delay_task = None;
        self.chrome_tooltip.watcher_task = None;
        self.chrome_tooltip.active_anchor_screen_px = None;

        // Tooltips are click-through and do not participate in `active_popup_hwnds` dismissal,
        // so pass a scratch Vec to `advance_popup_close_slots`.
        let mut scratch = Vec::new();
        match advance_popup_close_slots(
            &mut self.chrome_tooltip.window,
            &mut self.chrome_tooltip.hwnd,
            &mut self.chrome_tooltip.closing_window,
            &mut self.chrome_tooltip.closing_hwnd,
            &mut scratch,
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
                let closing_id = closing.window_id();
                let parent_entity = cx.entity().downgrade();
                let on_complete: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
                    let parent = parent_entity.clone();
                    app.spawn(async move |cx| {
                        let _ = parent.update(cx, |this, cx| {
                            if this
                                .chrome_tooltip
                                .closing_window
                                .is_some_and(|h| h.window_id() == closing_id)
                            {
                                let _ = this.chrome_tooltip.closing_window.take();
                                this.chrome_tooltip.closing_hwnd = 0;
                                let _ = closing.update(cx, |_, win, _| {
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
                    let _ = self.chrome_tooltip.closing_window.take();
                    self.chrome_tooltip.closing_hwnd = 0;
                    let _ = closing.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clamp_tooltip_origin_px;

    #[test]
    fn clamp_tooltip_origin_centers_under_anchor_and_clamps_to_screen() {
        // Normal centered case
        let (x, y) = clamp_tooltip_origin_px(500, 76, 120, 28, 6, 6, 0, 0, 1920, 1080);
        assert_eq!((x, y), (440, 82));

        // Near right edge (e.g. Menu button)
        let (x, y) = clamp_tooltip_origin_px(1900, 76, 120, 28, 6, 6, 0, 0, 1920, 1080);
        assert_eq!((x, y), (1794, 82));

        // Near left edge (e.g. Back button)
        let (x, y) = clamp_tooltip_origin_px(20, 76, 120, 28, 6, 6, 0, 0, 1920, 1080);
        assert_eq!((x, y), (6, 82));
    }
}
