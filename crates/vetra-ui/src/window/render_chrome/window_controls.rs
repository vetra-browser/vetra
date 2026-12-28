use super::super::*;

pub(in crate::window) const WINDOW_CONTROL_PILL_WIDTH_PX: f32 = 38.0;
pub(in crate::window) const WINDOW_CONTROL_PILL_RADIUS_PX: f32 = 6.0;
const WINDOW_CONTROL_OUTER_MARGIN_PX: f32 = 8.0;
const WINDOW_CONTROL_PILL_GAP_PX: f32 = 4.0;

/// Returns `(margin_left, margin_right)` for the inset rounded pill inside a
/// full-width (`WINDOW_CONTROL_BTN_WIDTH_PX`) window-control hitbox slot.
///
/// The outer slot stays flush to the window edge so Fitts'-law corner hits and
/// hover highlights still work outside the visible pill, while the three pills
/// share identical width, `WINDOW_CONTROL_PILL_GAP_PX` spacing, and
/// `WINDOW_CONTROL_OUTER_MARGIN_PX` clearance from the window edge.
pub(in crate::window) fn window_control_pill_margins(slot_index: usize) -> (f32, f32) {
    match slot_index {
        0 => (WINDOW_CONTROL_OUTER_MARGIN_PX, 0.0),
        1 => (WINDOW_CONTROL_PILL_GAP_PX, WINDOW_CONTROL_PILL_GAP_PX),
        _ => (0.0, WINDOW_CONTROL_OUTER_MARGIN_PX),
    }
}

impl VetraWindow {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::window) fn render_window_controls(
        &self,
        height_px: f32,
        pad_top: f32,
        pad_bottom: f32,
        side: WindowControlsSide,
        customizing: bool,
        pulse: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.ui_palette();
        let is_light = palette.window_bg.l > 0.5;
        let icon_rest = if is_light {
            rgba(0x1f2328e0).into()
        } else {
            rgba(0xe6e9f2d8).into()
        };
        let icon_hover = if is_light {
            rgba(0x111318ff).into()
        } else {
            rgba(0xffffffff).into()
        };
        let neutral_hover_bg: Hsla = if is_light {
            rgba(0x00000014).into()
        } else {
            rgba(0xffffff1a).into()
        };
        let neutral_press_bg: Hsla = if is_light {
            rgba(0x00000024).into()
        } else {
            rgba(0xffffff28).into()
        };
        let close_hover_bg: Hsla = rgba(0xc42b1cff).into();
        let close_press_bg: Hsla = rgba(0xb02719ff).into();
        let close_icon_hover: Hsla = rgba(0xffffffff).into();
        let transparent_bg: Hsla = rgba(0x00000000).into();
        let hover_spring = crate::motion::effects_fast_spring();
        let is_maximized = window.is_maximized();
        let is_dragging = self.window_controls_drag.is_some();
        let customize_border: Hsla = rgba(0x60a5faff).into();
        let customize_drag_border: Hsla = rgba(0x93c5fdff).into();

        let container_h = height_px.max(24.0);
        let raw_pt = pad_top.max(0.0);
        let raw_pb = pad_bottom.max(0.0);
        let pad_sum = raw_pt + raw_pb;
        let max_pad_sum = (container_h - 20.0).max(0.0);
        let (eff_pt, eff_pb) = if pad_sum > max_pad_sum && pad_sum > 0.0 {
            let scale = max_pad_sum / pad_sum;
            (raw_pt * scale, raw_pb * scale)
        } else {
            (raw_pt, raw_pb)
        };

        let strings = self.settings.language.strings();
        let make_btn = |id: &'static str,
                        glyph: IconGlyph,
                        area: WindowControlArea,
                        is_close: bool,
                        slot_index: usize,
                        tooltip_label: Option<&'static str>,
                        cx: &mut Context<Self>| {
            let (pill_ml, pill_mr) = window_control_pill_margins(slot_index);
            // On Windows, Minimize and Close are handled as regular client-area GPUI buttons
            // (paired with `HTCLIENT` in `hit_test_window_controls_from_client_rect`) so Windows
            // never shows its legacy yellow non-client tooltip. Maximize/Restore keeps
            // `WindowControlArea::Max` (`HTMAXBUTTON`) for Windows 11 Snap Layouts.
            let use_native_control_area = if cfg!(target_os = "windows") {
                matches!(area, WindowControlArea::Max)
            } else {
                true
            };
            let handle_click_in_gpui = !customizing
                && (!cfg!(target_os = "windows") || !matches!(area, WindowControlArea::Max));
            let bounds_slot = Rc::new(RefCell::new(None));
            let bounds_probe = bounds_slot.clone();
            let on_hover = tooltip_label
                .filter(|_| !customizing)
                .map(|label| Self::chrome_tooltip_hover_listener(id, label, None, bounds_slot, cx));
            let on_click = handle_click_in_gpui.then(|| {
                cx.listener(move |this, _, window, cx| {
                    this.close_chrome_tooltip(true, cx);
                    match area {
                        WindowControlArea::Min => window.minimize_window(),
                        WindowControlArea::Max => window.zoom_window(),
                        WindowControlArea::Close => {
                            if this.handle_window_close_requested(window, cx) {
                                remove_gpui_window_cleanly(window);
                            }
                        }
                        WindowControlArea::Drag => {}
                    }
                })
            });

            InteractiveMotion::new(id, move |frame| {
                let target_hover_bg = if is_close {
                    close_hover_bg
                } else {
                    neutral_hover_bg
                };
                let target_press_bg = if is_close {
                    close_press_bg
                } else {
                    neutral_press_bg
                };
                let bg = if customizing {
                    transparent_bg
                } else {
                    lerp_hsla(
                        lerp_hsla(transparent_bg, target_hover_bg, frame.hover),
                        target_press_bg,
                        frame.press,
                    )
                };
                let fg = if customizing {
                    icon_rest
                } else {
                    lerp_hsla(
                        icon_rest,
                        if is_close {
                            close_icon_hover
                        } else {
                            icon_hover
                        },
                        frame.hover.max(frame.press),
                    )
                };
                let mut btn = div()
                    .id(id)
                    .w(px(WINDOW_CONTROL_BTN_WIDTH_PX))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .pt(px(eff_pt))
                    .pb(px(eff_pb))
                    .when(!customizing && use_native_control_area, |el| {
                        el.window_control_area(area)
                    })
                    .child(
                        div()
                            .w(px(WINDOW_CONTROL_PILL_WIDTH_PX))
                            .h_full()
                            .ml(px(pill_ml))
                            .mr(px(pill_mr))
                            .rounded(px(WINDOW_CONTROL_PILL_RADIUS_PX))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(bg)
                            .text_color(fg)
                            .child(VectorIcon::new(glyph).size(12.0)),
                    );
                if let Some(hover_cb) = on_hover {
                    btn = btn.on_hover(hover_cb);
                }
                if let Some(click_cb) = on_click {
                    btn = btn
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(click_cb);
                }
                btn
            })
            .hover_spring(Some(hover_spring))
            .on_bounds(move |bounds| {
                *bounds_probe.borrow_mut() = Some(bounds);
            })
        };

        let (min_slot, max_slot, close_slot) = match side {
            WindowControlsSide::Right => (0, 1, 2),
            WindowControlsSide::Left => (1, 2, 0),
        };
        let btn_min = make_btn(
            "window-btn-min",
            IconGlyph::WindowMinimize,
            WindowControlArea::Min,
            false,
            min_slot,
            Some(strings.tooltip_window_minimize),
            cx,
        );
        let max_tooltip = (!cfg!(target_os = "windows")).then_some(if is_maximized {
            strings.tooltip_window_restore
        } else {
            strings.tooltip_window_maximize
        });
        let btn_max = make_btn(
            "window-btn-max",
            if is_maximized {
                IconGlyph::WindowRestore
            } else {
                IconGlyph::WindowMaximize
            },
            WindowControlArea::Max,
            false,
            max_slot,
            max_tooltip,
            cx,
        );
        let btn_close = make_btn(
            "window-btn-close",
            IconGlyph::WindowClose,
            WindowControlArea::Close,
            true,
            close_slot,
            Some(strings.tooltip_close),
            cx,
        );

        let mut container = div()
            .id("window-controls")
            .relative()
            .h(px(container_h))
            .flex()
            .flex_row()
            .items_center();
        container = match side {
            WindowControlsSide::Right => container.child(btn_min).child(btn_max).child(btn_close),
            WindowControlsSide::Left => container.child(btn_close).child(btn_min).child(btn_max),
        };

        if customizing {
            let wc_border_color = if is_dragging {
                customize_drag_border
            } else {
                customize_border.opacity(0.42 + 0.44 * pulse)
            };
            let wc_fill = if is_dragging {
                Some(customize_border.opacity(0.12))
            } else {
                None
            };
            container = container
                .rounded(px(6.0))
                .when(is_dragging, gpui::Styled::cursor_grabbing)
                .when(!is_dragging, gpui::Styled::cursor_grab)
                .child(customize_outline_overlay(
                    (0.0, 0.0, 0.0, 0.0),
                    6.0,
                    wc_border_color,
                    !is_dragging,
                    wc_fill,
                ))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        let x = f32::from(event.position.x);
                        let vp_w = f32::from(window.viewport_size().width);
                        let side = this.settings.window_controls_side;
                        let anchor_x = match side {
                            WindowControlsSide::Left => 0.0,
                            WindowControlsSide::Right => {
                                (vp_w - WINDOW_CONTROLS_TOTAL_WIDTH_PX).max(0.0)
                            }
                        };
                        let grab_offset_x =
                            (x - anchor_x).clamp(0.0, WINDOW_CONTROLS_TOTAL_WIDTH_PX);
                        this.window_controls_drag = Some(WindowControlsDragState {
                            grab_offset_x,
                            current_x: x,
                            initial_side: side,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            if let Some(drag) = self.window_controls_drag {
                let vp_w = f32::from(window.viewport_size().width);
                let dx =
                    compute_window_controls_drag_dx(side, vp_w, drag.current_x, drag.grab_offset_x);
                container = container.relative().left(px(dx));
                return deferred(container).with_priority(6).into_any_element();
            }
        }
        container.into_any_element()
    }
}

pub(in crate::window) const ADDRESS_INLINE_PILL_HEIGHT_PX: f32 = NAV_CONTROL_INNER_HEIGHT_PX;
const ADDRESS_INLINE_PILL_PAD_X_PX: f32 = 6.0;
const ADDRESS_INLINE_PILL_ICON_PX: f32 = 12.5;
const ADDRESS_INLINE_PILL_GAP_PX: f32 = 4.5;
const ADDRESS_INLINE_PILL_FONT_PX: f32 = 11.5;
pub(super) const ADDRESS_INLINE_PILL_LEADING_GAP_PX: f32 = 6.0;

pub(in crate::window) fn resolve_frozen_badge_snapshot<T: Clone>(
    slot: &RefCell<Option<T>>,
    open: bool,
    live: T,
) -> T {
    if open {
        *slot.borrow_mut() = Some(live.clone());
        live
    } else {
        slot.borrow().clone().unwrap_or(live)
    }
}

pub(super) fn measure_address_inline_pill_width(
    label: &SharedString,
    scale_factor: f32,
    window: &mut Window,
) -> f32 {
    let mut font = window.text_style().font();
    font.weight = gpui::FontWeight::MEDIUM;
    let run = TextRun {
        len: label.len(),
        font,
        color: gpui::white(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        label.clone(),
        px(ADDRESS_INLINE_PILL_FONT_PX),
        &[run],
        None,
    );
    let raw_w = ADDRESS_INLINE_PILL_PAD_X_PX * 2.0
        + ADDRESS_INLINE_PILL_ICON_PX
        + ADDRESS_INLINE_PILL_GAP_PX
        + f32::from(line.width);
    let sf = scale_factor.max(1.0);
    ((raw_w * sf).ceil() + 1.0) / sf
}

type AddressPillDownHandler = Rc<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App)>;

pub(super) fn render_address_inline_pill(
    id: &'static str,
    icon: IconGlyph,
    label: SharedString,
    explicit_width_px: Option<f32>,
    is_active: bool,
    palette: &UiPalette,
    on_mouse_down: AddressPillDownHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    InteractiveMotion::new(id, move |frame| {
        let hover_bg = lerp_hsla(
            palette.control_bg,
            palette.popup_item_hover_bg,
            frame.hover.max(frame.active),
        );
        let badge_bg = apply_press_tint(hover_bg, frame.press);
        let down = on_mouse_down.clone();
        let mut pill = div()
            .id(id)
            .flex_shrink_0()
            .h(px(ADDRESS_INLINE_PILL_HEIGHT_PX))
            .px(px(ADDRESS_INLINE_PILL_PAD_X_PX))
            .rounded(px(4.5))
            .bg(badge_bg)
            .cursor_default()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(ADDRESS_INLINE_PILL_GAP_PX))
            .overflow_hidden()
            .on_mouse_down(gpui::MouseButton::Left, move |ev, win, cx| {
                down(ev, win, cx);
            })
            .child(
                VectorIcon::new(icon)
                    .size(ADDRESS_INLINE_PILL_ICON_PX)
                    .color(palette.accent_border),
            )
            .child(
                div()
                    .text_size(px(ADDRESS_INLINE_PILL_FONT_PX))
                    .line_height(px(14.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(palette.text_secondary)
                    .whitespace_nowrap()
                    .child(label.clone()),
            );
        if let Some(w_px) = explicit_width_px {
            pill = pill.w(px(w_px));
        }
        pill
    })
    .active(is_active)
}
