use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) struct PopupAreaPx {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}

impl PopupAreaPx {
    pub(super) fn from_logical_bounds(bounds: Bounds<Pixels>, scale: f32) -> Self {
        Self {
            left: vetra_core::num::f32_to_i32((f32::from(bounds.origin.x) * scale).round()),
            top: vetra_core::num::f32_to_i32((f32::from(bounds.origin.y) * scale).round()),
            right: vetra_core::num::f32_to_i32(
                (f32::from(bounds.origin.x + bounds.size.width) * scale).round(),
            ),
            bottom: vetra_core::num::f32_to_i32(
                (f32::from(bounds.origin.y + bounds.size.height) * scale).round(),
            ),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum PopupHwndStyle {
    OwnedFloatingPanel { parent_hwnd_raw: usize },
    FramelessMenu { topmost: bool },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PopupPresentSpec {
    pub(super) popup_hwnd: usize,
    pub(super) style: PopupHwndStyle,
    pub(super) anchor_screen_px: Option<(i32, i32)>,
    pub(super) fallback_logical_origin: (f32, f32),
    pub(super) width_logical: f32,
    pub(super) height_logical: f32,
    pub(super) area_px: PopupAreaPx,
    pub(super) scale_factor: f32,
    pub(super) slide_offset_px: f32,
    pub(super) animations_enabled: bool,
    pub(super) background_test: bool,
}

/// Computes the aligned physical screen origin for an anchor-positioned popup, configures its
/// native Win32 window offscreen/hidden at the initial slide offset, and returns the settled
/// target physical `(x, y)` coordinates to pass into `view.begin_enter(...)`.
pub(super) fn prepare_popup_hwnd_for_enter(spec: &PopupPresentSpec) -> (i32, i32) {
    let sf = spec.scale_factor;
    let fallback_left_px =
        vetra_core::num::f32_to_i32((spec.fallback_logical_origin.0 * sf).round());
    let fallback_top_px =
        vetra_core::num::f32_to_i32((spec.fallback_logical_origin.1 * sf).round());
    if spec.popup_hwnd == 0 {
        return (fallback_left_px, fallback_top_px);
    }
    let w_px = vetra_core::num::f32_to_i32((spec.width_logical * sf).round().max(1.0));
    let h_px = vetra_core::num::f32_to_i32((spec.height_logical * sf).round().max(1.0));
    let (tx, ty) = if let Some((ax, ay)) = spec.anchor_screen_px {
        align_popup_hwnd_origin_for_anchor(
            ax,
            ay,
            w_px,
            h_px,
            spec.area_px.left,
            spec.area_px.top,
            spec.area_px.right,
            spec.area_px.bottom,
        )
    } else {
        (fallback_left_px, fallback_top_px)
    };
    let initial_ty = if spec.animations_enabled {
        ty - vetra_core::num::f32_to_i32((spec.slide_offset_px * sf).round())
    } else {
        ty
    };
    match spec.style {
        PopupHwndStyle::OwnedFloatingPanel { parent_hwnd_raw } => {
            configure_owned_floating_panel_hwnd_hidden(
                spec.popup_hwnd,
                parent_hwnd_raw,
                tx,
                initial_ty,
                spec.width_logical,
                spec.height_logical,
                sf,
                spec.background_test,
            );
        }
        PopupHwndStyle::FramelessMenu { .. } => {
            configure_frameless_popup_menu_hwnd_hidden(
                spec.popup_hwnd,
                tx,
                initial_ty,
                spec.width_logical,
                spec.height_logical,
                sf,
                spec.background_test,
            );
        }
    }
    (tx, ty)
}

/// Reveals a popup HWND prepared by [`prepare_popup_hwnd_for_enter`] without stealing focus.
pub(super) fn present_prepared_popup_hwnd(spec: &PopupPresentSpec) {
    let topmost = matches!(spec.style, PopupHwndStyle::FramelessMenu { topmost: true });
    show_noactivate_popup_hwnd(spec.popup_hwnd, topmost, spec.background_test);
}

impl VetraWindow {
    /// Drives the shared `PopupCloseDisposition` state machine for animated `WindowKind::PopUp`
    /// overlays: flushes superseded closing windows, closes immediately when animations are off,
    /// or starts `begin_exit` with a completion callback that cleans up the closing slot.
    pub(super) fn finish_popup_close_disposition<V: Render + 'static>(
        &mut self,
        disposition: PopupCloseDisposition<WindowHandle<V>>,
        clickthrough_hwnd: Option<usize>,
        notify_on_done: bool,
        clear_closing: impl Fn(&mut Self, WindowHandle<V>) + 'static,
        start_exit: impl FnOnce(&mut V, &mut Window, Rc<dyn Fn(&mut App)>, &mut Context<V>) -> bool,
        cx: &mut Context<Self>,
    ) {
        match disposition {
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
                if let Some(hwnd) = clickthrough_hwnd
                    && hwnd != 0
                {
                    make_popup_hwnd_clickthrough(hwnd);
                }
                self.bump_animation_pacing();
                let clear_closing = Rc::new(clear_closing);
                let clear_for_cb = clear_closing.clone();
                let weak_self = cx.entity().downgrade();
                let on_done: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    let clear = clear_for_cb.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            clear(view, closing);
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                            if notify_on_done {
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                });
                let started = closing
                    .update(cx, |view, win, cx| start_exit(view, win, on_done, cx))
                    .unwrap_or(false);
                if !started {
                    clear_closing(self, closing);
                    let _ = closing.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
        }
    }
}
