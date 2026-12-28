mod tab_strip;
mod window_controls;

pub(super) use window_controls::resolve_frozen_badge_snapshot;
#[cfg(test)]
pub(super) use window_controls::{
    ADDRESS_INLINE_PILL_HEIGHT_PX, WINDOW_CONTROL_PILL_WIDTH_PX, window_control_pill_margins,
};
use window_controls::{
    ADDRESS_INLINE_PILL_LEADING_GAP_PX, measure_address_inline_pill_width,
    render_address_inline_pill,
};

use super::*;

impl VetraWindow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_chrome_panel(
        &self,
        panel: ChromePanel,
        mut tab_strip_el: Option<AnyElement>,
        controls_side: Option<WindowControlsSide>,
        controls_reserve: Option<(WindowControlsSide, f32)>,
        tab_bar_settled: bool,
        scale_factor: f32,
        now: Instant,
        reduce_motion: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let is_tab_bar = panel == ChromePanel::TabBar;
        let selector = if is_tab_bar { "tab-bar" } else { "url-bar" };
        let bar_style = self.resolve_chrome_style(Some(selector), &[]);
        let panel_items = self.panel_items(panel);
        let nav_btn_style = self.resolve_chrome_interactive(None, &["nav-btn"]);
        let (btn_hover_spring, btn_active_spring) = resolve_css_motion_springs(&nav_btn_style.base);
        let input_style = self.resolve_chrome_interactive(Some("address-input"), &[]);
        let (input_hover_spring, input_active_spring) =
            resolve_css_motion_springs(&input_style.base);

        let customizing = self.customize_toolbar_active;
        let elapsed_secs = self
            .customize_toolbar_started_at
            .map(|start| now.saturating_duration_since(start).as_secs_f32())
            .unwrap_or(0.0);
        let active_drag = self.toolbar_drag;
        let customize_border: Hsla = rgba(0x60a5faff).into();
        let customize_drag_border: Hsla = rgba(0x93c5fdff).into();

        let active_tab = self.state.active_tab();
        let active_tab_id = active_tab.map(|t| t.id);
        let active_web_tab_id = active_tab
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .map(|t| t.id);
        let can_go_back = active_tab.is_some_and(|t| t.can_go_back);
        let can_go_forward = active_tab.is_some_and(|t| t.can_go_forward);
        let show_back =
            customizing || should_show_nav_button(can_go_back, self.settings.hide_back_when_empty);
        let show_forward = customizing
            || should_show_nav_button(can_go_forward, self.settings.hide_forward_when_empty);
        let bar_gap_px = bar_style.gap.unwrap_or(6.0).max(0.0);

        let is_stop = active_tab_shows_stop_button(self.state.active_tab());
        if self.reload_btn_was_stop.replace(is_stop) != is_stop {
            let next_nonce = self.reload_btn_swap_nonce.get().wrapping_add(1);
            self.reload_btn_swap_nonce.set(next_nonce);
            self.reload_last_anim.set(if self.settings.animations {
                ReloadIconAnim::Swap {
                    nonce: next_nonce,
                    to_stop: is_stop,
                }
            } else {
                ReloadIconAnim::None
            });
        }
        let reload_anim = if self.settings.animations {
            self.reload_last_anim.get()
        } else {
            ReloadIconAnim::None
        };
        let reload_glyph = if is_stop {
            IconGlyph::Close
        } else {
            IconGlyph::RotateCw
        };
        let strings = self.settings.language.strings();
        let menu_open = !customizing && self.is_menu_popup_open(cx);
        let menu_inactive_style = self.resolve_chrome_interactive(Some("nav-menu"), &["nav-btn"]);
        let menu_active_style =
            self.resolve_chrome_interactive(Some("nav-menu"), &["nav-btn", "active"]);

        let mut bar_items: Vec<AnyElement> = Vec::with_capacity(panel_items.len());
        let mut any_visible_before = false;

        let current_panel = if is_tab_bar {
            ChromePanel::TabBar
        } else {
            ChromePanel::UrlBar
        };
        let panel_keys = self.global_panel_keys(current_panel);
        let toolbar_item_bounds = &self.toolbar_item_bounds;
        let make_bounds_probe =
            |key: ToolbarItemKey,
             applied_offset_x: f32,
             extra_slot: Option<Rc<RefCell<Option<Bounds<Pixels>>>>>| {
                let item_slot = toolbar_item_bounds.get(&key).cloned();
                canvas(
                    move |bounds, _window, _cx| {
                        // Bounds of an element inside the visually-shifted wrapper include the
                        // temporary drag/slide offset. Subtract the exact offset applied on this
                        // frame so `toolbar_item_bounds` always stores the element's true resting
                        // layout slot coordinate — even after transferring across panels or when
                        // flex siblings resize.
                        let resting_x = px(resolve_toolbar_item_resting_x(
                            f32::from(bounds.origin.x),
                            applied_offset_x,
                        ));
                        let resting = Bounds::new(point(resting_x, bounds.origin.y), bounds.size);
                        if let Some(ref slot) = item_slot {
                            *slot.borrow_mut() = Some(resting);
                        }
                        if let Some(ref extra) = extra_slot {
                            *extra.borrow_mut() = Some(bounds);
                        }
                    },
                    |_bounds, (), _window, _cx| {},
                )
                .absolute()
                .inset_0()
            };

        for (item_idx, &key) in panel_keys.iter().enumerate() {
            let item = key.item;
            if self.is_popup_window && item == ToolbarItem::Menu {
                continue;
            }
            let is_dragged = active_drag
                .is_some_and(|d| d.dragging && d.panel == current_panel && d.index == item_idx)
                || self
                    .palette_drag
                    .and_then(|d| d.placed)
                    .is_some_and(|(p, idx)| p == current_panel && idx == item_idx);
            let visual_dx = if is_dragged {
                0.0
            } else {
                self.toolbar_slide_offsets
                    .get(&key)
                    .map(|s| s.x)
                    .unwrap_or(0.0)
            };
            let visual_opacity = if is_dragged {
                1.0
            } else {
                self.toolbar_item_fade_in
                    .get(&key)
                    .map(|&started| toolbar_crossfade_progress(started, now, reduce_motion))
                    .unwrap_or(1.0)
            };
            let customize_pulse = if customizing && !is_dragged {
                toolbar_customize_pulse(elapsed_secs, reduce_motion)
            } else {
                1.0
            };
            let item_customize_border = if is_dragged {
                customize_drag_border.opacity(0.65)
            } else {
                customize_border.opacity(0.42 + 0.44 * customize_pulse)
            };

            let show_downloads = self.should_show_downloads_button(cx);
            let item_visible = match item {
                ToolbarItem::Back => show_back,
                ToolbarItem::Forward => show_forward,
                ToolbarItem::Downloads => show_downloads,
                ToolbarItem::TabStrip
                | ToolbarItem::Reload
                | ToolbarItem::AddressBar
                | ToolbarItem::History
                | ToolbarItem::Menu
                | ToolbarItem::Spacer => true,
            };
            let leading_gap = if any_visible_before { bar_gap_px } else { 0.0 };

            let wrap_item = |el: AnyElement, is_flex_grow: bool| -> AnyElement {
                let mut inner = div().relative().left(px(visual_dx));
                if is_flex_grow {
                    inner = inner.w_full();
                }
                if is_dragged {
                    inner = inner.opacity(0.22).cursor_grabbing();
                } else {
                    if visual_opacity < 0.999 {
                        inner = inner.opacity(visual_opacity);
                    }
                    if customizing {
                        inner = inner.cursor_grab();
                    }
                }
                let mut slot = div();
                if is_flex_grow {
                    slot = slot.flex_1().min_w_0();
                } else {
                    slot = slot.flex_shrink_0();
                }
                slot.child(inner.child(el)).into_any_element()
            };

            match item {
                ToolbarItem::TabStrip => {
                    let Some(strip) = tab_strip_el.take() else {
                        continue;
                    };
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let badge_bg = self.ui_palette().popup_bg.opacity(0.85);
                    let strip_wrap = div()
                        .id("chrome-tab-strip-slot")
                        .relative()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .rounded(px(6.0))
                        .child(bounds_probe)
                        .child(strip)
                        .when(customizing, |el| {
                            el.child(customize_outline_overlay(
                                (0.0, 0.0, 0.0, 0.0),
                                6.0,
                                item_customize_border,
                                !is_dragged,
                                None,
                            ))
                            .child(customize_settings_badge_overlay(
                                (0.0, 0.0, 0.0, 0.0),
                                item_customize_border,
                                badge_bg,
                            ))
                            .child(
                                div()
                                    .id("chrome-tab-strip-drag-shield")
                                    .absolute()
                                    .inset_0()
                                    .occlude()
                                    .cursor_grab()
                                    .when(is_dragged, gpui::Styled::cursor_grabbing)
                                    .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                    .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                    .on_mouse_up(gpui::MouseButton::Right, tb_right_up),
                            )
                        });
                    let strip_slot = div()
                        .w_full()
                        .min_w_0()
                        .pl(px(leading_gap))
                        .child(strip_wrap);
                    bar_items.push(wrap_item(strip_slot.into_any_element(), true));
                }
                ToolbarItem::Back | ToolbarItem::Forward => {
                    let (id, glyph, direction, can_nav, extra_slot) = if item == ToolbarItem::Back {
                        (
                            "nav-back",
                            IconGlyph::ArrowLeft,
                            NavHistoryDirection::Back,
                            can_go_back,
                            self.nav_back_btn_bounds.clone(),
                        )
                    } else {
                        (
                            "nav-forward",
                            IconGlyph::ArrowRight,
                            NavHistoryDirection::Forward,
                            can_go_forward,
                            self.nav_fwd_btn_bounds.clone(),
                        )
                    };
                    let reveal_id = if item == ToolbarItem::Back {
                        "nav-back-reveal"
                    } else {
                        "nav-forward-reveal"
                    };
                    let st = nav_btn_style.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, Some(extra_slot));
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_left_down =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if this.dismiss_open_nav_history_menu(direction, cx) {
                                this.nav_press_state = None;
                                *this.nav_hold_task.borrow_mut() = None;
                                return;
                            }
                            let generation = this.nav_press_generation.wrapping_add(1);
                            this.nav_press_generation = generation;
                            this.nav_press_state = Some(NavButtonPressState {
                                direction,
                                start_pos: event.position,
                                tab_id: active_tab_id,
                                can_nav,
                                menu_opened: false,
                                generation,
                            });
                            if can_nav && let Some(tid) = active_web_tab_id {
                                let _ = this.engine.request_history(tid);
                            }
                            let task = cx.spawn_in(window, async move |this, cx| {
                                cx.background_executor().timer(NAV_HISTORY_HOLD_DELAY).await;
                                let _ = this.update_in(cx, |this, win, cx| {
                                    if let Some(mut press) = this.nav_press_state
                                        && press.generation == generation
                                        && !press.menu_opened
                                    {
                                        press.menu_opened = true;
                                        this.nav_press_state = Some(press);
                                        this.open_nav_history_menu(direction, None, win, cx);
                                    }
                                });
                            });
                            *this.nav_hold_task.borrow_mut() = Some(task);
                        });
                    let on_left_up =
                        cx.listener(move |this, _event: &gpui::MouseUpEvent, _window, cx| {
                            *this.nav_hold_task.borrow_mut() = None;
                            if let Some(press) = this.nav_press_state.take()
                                && press.direction == direction
                                && !press.menu_opened
                                && press.can_nav
                                && let Some(tid) = press.tab_id
                            {
                                let delta = match direction {
                                    NavHistoryDirection::Back => -1,
                                    NavHistoryDirection::Forward => 1,
                                };
                                this.step_tab_history(tid, delta, cx);
                            }
                        });
                    let on_right_down =
                        cx.listener(move |this, _event: &gpui::MouseDownEvent, _window, cx| {
                            if this.dismiss_open_nav_history_menu(direction, cx) {
                                this.right_pressed_nav = None;
                                cx.stop_propagation();
                                return;
                            }
                            this.right_pressed_nav = Some(direction);
                            cx.stop_propagation();
                        });
                    let on_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_nav.take() == Some(direction) {
                                this.open_nav_history_menu(
                                    direction,
                                    Some(event.position),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });

                    let btn_border_insets = style_border_widths(&st.base);
                    let btn_radius = st.base.border_radius.unwrap_or(6.0);
                    let badge_bg = self.ui_palette().popup_bg.opacity(0.85);
                    let nav_tip_bounds = Rc::new(RefCell::new(None));
                    let nav_tip_bounds_probe = nav_tip_bounds.clone();
                    let (nav_tip_label, nav_tip_action) = if item == ToolbarItem::Back {
                        (strings.toolbar_item_back, ShortcutAction::GoBack)
                    } else {
                        (strings.toolbar_item_forward, ShortcutAction::GoForward)
                    };
                    let on_nav_hover = Self::chrome_tooltip_hover_listener(
                        id,
                        nav_tip_label,
                        self.chrome_tooltip_shortcut_hint(nav_tip_action),
                        nav_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new(id, move |frame| {
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id(id)
                                .relative()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &st,
                            None,
                            frame,
                        );
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_nav_hover)
                                .on_mouse_down(gpui::MouseButton::Left, on_left_down)
                                .on_mouse_up(gpui::MouseButton::Left, on_left_up)
                                .on_mouse_down(gpui::MouseButton::Right, on_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, on_right_up);
                            if !can_nav {
                                el = el.opacity(0.38);
                            }
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(glyph))
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    btn_border_insets,
                                    btn_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                                .child(
                                    customize_settings_badge_overlay(
                                        btn_border_insets,
                                        item_customize_border,
                                        badge_bg,
                                    ),
                                )
                            })
                    })
                    .disabled(!customizing && !can_nav)
                    .hover_spring(btn_hover_spring)
                    .on_bounds(move |b| {
                        *nav_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let revealed =
                        AnimatedHorizontalReveal::new(reveal_id, item_visible, move || btn)
                            .leading_gap_px(leading_gap);
                    bar_items.push(wrap_item(revealed.into_any_element(), false));
                }
                ToolbarItem::Reload => {
                    let st = nav_btn_style.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_click =
                        Box::new(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                            if let Some(active_id) = this.state.active_tab {
                                if active_tab_shows_stop_button(this.state.active_tab()) {
                                    this.stop_tab_loading(active_id, cx);
                                } else {
                                    let ignore_cache =
                                        should_reload_button_click_ignore_cache(event);
                                    this.reload_or_load_tab_with_cache_mode(
                                        active_id,
                                        ignore_cache,
                                        cx,
                                    );
                                }
                            }
                        }));
                    let reload_tip_bounds = Rc::new(RefCell::new(None));
                    let reload_tip_bounds_probe = reload_tip_bounds.clone();
                    let (reload_tip_label, reload_tip_sc) = if is_stop {
                        (strings.tooltip_stop_loading, None)
                    } else {
                        (
                            strings.toolbar_item_reload,
                            self.chrome_tooltip_shortcut_hint(ShortcutAction::ReloadTab),
                        )
                    };
                    let on_reload_hover = Self::chrome_tooltip_hover_listener(
                        "nav-reload",
                        reload_tip_label,
                        reload_tip_sc,
                        reload_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new("nav-reload", move |frame| {
                        let icon_slot = if customizing {
                            nav_icon_slot(IconGlyph::RotateCw)
                        } else {
                            match reload_anim {
                                ReloadIconAnim::Spin(nonce) if !is_stop => div()
                                    .w(px(14.0))
                                    .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        VectorIcon::new(reload_glyph).size(14.0).with_animation(
                                            ("nav-reload", nonce),
                                            Animation::new(ICON_SPIN_DURATION)
                                                .with_easing(m3_emphasized_decelerate),
                                            |icon, t| icon.rotate(t * std::f32::consts::TAU),
                                        ),
                                    ),
                                ReloadIconAnim::Swap { nonce, to_stop } => {
                                    let (out_glyph, in_glyph) = if to_stop {
                                        (IconGlyph::RotateCw, IconGlyph::Close)
                                    } else {
                                        (IconGlyph::Close, IconGlyph::RotateCw)
                                    };
                                    div()
                                        .w(px(14.0))
                                        .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                        .flex_shrink_0()
                                        .relative()
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    VectorIcon::new(out_glyph)
                                                        .size(14.0)
                                                        .with_animation(
                                                            ("nav-reload-out", nonce),
                                                            Animation::new(ICON_SWAP_DURATION),
                                                            move |icon, t| {
                                                                let s =
                                                                    sample_icon_swap(t, to_stop);
                                                                icon.opacity(s.out_opacity)
                                                                    .scale(s.out_scale)
                                                                    .rotate(s.out_rotation_rad)
                                                            },
                                                        ),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    VectorIcon::new(in_glyph)
                                                        .size(14.0)
                                                        .with_animation(
                                                            ("nav-reload-in", nonce),
                                                            Animation::new(ICON_SWAP_DURATION),
                                                            move |icon, t| {
                                                                let s =
                                                                    sample_icon_swap(t, to_stop);
                                                                icon.opacity(s.in_opacity)
                                                                    .scale(s.in_scale)
                                                                    .rotate(s.in_rotation_rad)
                                                            },
                                                        ),
                                                ),
                                        )
                                }
                                _ => nav_icon_slot(reload_glyph),
                            }
                        };

                        let btn_border_insets = style_border_widths(&st.base);
                        let btn_radius = st.base.border_radius.unwrap_or(6.0);
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-reload")
                                .relative()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &st,
                            None,
                            frame,
                        );
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_reload_hover)
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(on_click)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        }
                        el.child(bounds_probe)
                            .child(icon_slot)
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    btn_border_insets,
                                    btn_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                            })
                    })
                    .hover_spring(btn_hover_spring)
                    .on_bounds(move |b| {
                        *reload_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::History => {
                    let inactive_st = menu_inactive_style.clone();
                    let active_st = menu_active_style.clone();
                    let is_history_active = !customizing
                        && self
                            .state
                            .active_tab()
                            .and_then(vetra_core::Tab::internal_page)
                            == Some(InternalPage::History);
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_click = Rc::new(cx.listener(|this, _, _, cx| {
                        this.open_internal_tab(InternalPage::History, cx);
                    }));
                    let hist_border_insets = style_border_widths(&inactive_st.base);
                    let hist_radius = inactive_st.base.border_radius.unwrap_or(6.0);
                    let hist_tip_bounds = Rc::new(RefCell::new(None));
                    let hist_tip_bounds_probe = hist_tip_bounds.clone();
                    let on_hist_hover = Self::chrome_tooltip_hover_listener(
                        "nav-history",
                        strings.toolbar_item_history,
                        self.chrome_tooltip_shortcut_hint(ShortcutAction::OpenHistory),
                        hist_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new("nav-history", move |frame| {
                        let on_click_cb = on_click.clone();
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-history")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &inactive_st,
                            Some(&active_st),
                            frame,
                        )
                        .relative();
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_hist_hover)
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up)
                                .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(IconGlyph::History))
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    hist_border_insets,
                                    hist_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                            })
                    })
                    .active(is_history_active)
                    .hover_spring(btn_hover_spring)
                    .active_spring(btn_active_spring)
                    .on_bounds(move |b| {
                        *hist_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::Downloads => {
                    let inactive_st = menu_inactive_style.clone();
                    let active_st = menu_active_style.clone();
                    let is_downloads_active = !customizing
                        && (self.is_downloads_popup_open(cx)
                            || self
                                .state
                                .active_tab()
                                .and_then(vetra_core::Tab::internal_page)
                                == Some(InternalPage::Downloads));
                    let (dl_progress, dl_has_active, dl_has_unack) = self.downloads_button_state();
                    let dl_palette = self.ui_palette();
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_click = Rc::new(cx.listener(|this, _, window, cx| {
                        this.toggle_downloads_popup(window, cx);
                    }));
                    let dl_border_insets = style_border_widths(&inactive_st.base);
                    let dl_radius = inactive_st.base.border_radius.unwrap_or(6.0);
                    let badge_bg = dl_palette.window_bg;
                    let dl_tip_bounds = Rc::new(RefCell::new(None));
                    let dl_tip_bounds_probe = dl_tip_bounds.clone();
                    let on_dl_hover = Self::chrome_tooltip_hover_listener(
                        "nav-downloads",
                        strings.toolbar_item_downloads,
                        self.chrome_tooltip_shortcut_hint(ShortcutAction::OpenDownloads),
                        dl_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new("nav-downloads", move |frame| {
                        let on_click_cb = on_click.clone();
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-downloads")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &inactive_st,
                            Some(&active_st),
                            frame,
                        )
                        .relative();
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_dl_hover)
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up)
                                .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
                        }
                        el.child(bounds_probe)
                            .child(nav_icon_slot(IconGlyph::Download))
                            .when(!customizing && dl_has_active, |el| {
                                let frac = dl_progress.unwrap_or(0.35).clamp(0.08, 1.0);
                                el.child(
                                    div()
                                        .absolute()
                                        .left(px(5.0))
                                        .right(px(5.0))
                                        .bottom(px(3.0))
                                        .h(px(2.0))
                                        .rounded(px(1.0))
                                        .bg(dl_palette.control_bg)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(frac))
                                                .rounded(px(1.0))
                                                .bg(dl_palette.accent_border),
                                        ),
                                )
                            })
                            .when(!customizing && !dl_has_active && dl_has_unack, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top(px(4.0))
                                        .right(px(4.0))
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded(px(3.0))
                                        .bg(dl_palette.accent_border),
                                )
                            })
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    dl_border_insets,
                                    dl_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                                .child(
                                    customize_settings_badge_overlay(
                                        dl_border_insets,
                                        item_customize_border,
                                        badge_bg,
                                    ),
                                )
                            })
                    })
                    .active(is_downloads_active)
                    .hover_spring(btn_hover_spring)
                    .active_spring(btn_active_spring)
                    .on_bounds(move |b| {
                        *dl_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let revealed = AnimatedHorizontalReveal::new(
                        "toolbar-reveal-downloads",
                        item_visible,
                        move || btn,
                    )
                    .leading_gap_px(leading_gap);
                    bar_items.push(wrap_item(revealed.into_any_element(), false));
                }
                ToolbarItem::Menu => {
                    let inactive_st = menu_inactive_style.clone();
                    let active_st = menu_active_style.clone();
                    let bounds_probe =
                        make_bounds_probe(key, visual_dx, Some(self.menu_btn_bounds.clone()));
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let on_menu_down =
                        cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                            this.toggle_menu_popup(event.position.y, window, cx);
                            cx.stop_propagation();
                        });
                    let menu_border_insets = style_border_widths(&inactive_st.base);
                    let menu_radius = inactive_st.base.border_radius.unwrap_or(6.0);
                    let menu_icon_cfg = MenuButtonIconConfig::from_settings(&self.settings);
                    let badge_bg = self.ui_palette().popup_bg.opacity(0.85);
                    let menu_tip_bounds = Rc::new(RefCell::new(None));
                    let menu_tip_bounds_probe = menu_tip_bounds.clone();
                    let on_menu_hover = Self::chrome_tooltip_hover_listener(
                        "nav-menu",
                        strings.toolbar_item_menu,
                        None,
                        menu_tip_bounds,
                        cx,
                    );
                    let btn = InteractiveMotion::new("nav-menu", move |frame| {
                        let mut el = apply_animated_interactive_style(
                            div()
                                .id("nav-menu")
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center(),
                            &inactive_st,
                            Some(&active_st),
                            frame,
                        )
                        .relative();
                        if customizing {
                            el = el.border_color(gpui::transparent_black());
                            if is_dragged {
                                el = el.bg(customize_border.opacity(0.12));
                            }
                            el = el
                                .cursor_grab()
                                .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        } else {
                            el = el
                                .on_hover(on_menu_hover)
                                .on_mouse_down(gpui::MouseButton::Left, on_menu_down)
                                .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                        }
                        el.child(bounds_probe)
                            .child(
                                render_menu_button_content("nav-menu-graphic", menu_icon_cfg, 14.0)
                                    .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                    .flex_shrink_0(),
                            )
                            .when(customizing, |el| {
                                el.child(customize_outline_overlay(
                                    menu_border_insets,
                                    menu_radius,
                                    item_customize_border,
                                    !is_dragged,
                                    None,
                                ))
                                .child(
                                    customize_settings_badge_overlay(
                                        menu_border_insets,
                                        item_customize_border,
                                        badge_bg,
                                    ),
                                )
                            })
                    })
                    .active(menu_open)
                    .hover_spring(btn_hover_spring)
                    .active_spring(btn_active_spring)
                    .on_bounds(move |b| {
                        *menu_tip_bounds_probe.borrow_mut() = Some(b);
                    });

                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(btn);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
                ToolbarItem::AddressBar => {
                    let focused = !customizing && self.address.focused;
                    let caret_active_at = self.address.caret_active_at;
                    let text_value = self.address.input.text().to_string();
                    let is_placeholder = !focused && text_value.is_empty();
                    let display_text: SharedString = if is_placeholder {
                        SharedString::from(strings.address_placeholder)
                    } else {
                        SharedString::from(text_value)
                    };
                    let sel_range = self.address.input.selected_range();
                    let cursor_idx = self.address.input.cursor();
                    let address_line = self.address.shaped_line.clone();
                    let address_origin_x = self.address.text_origin_x.clone();
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let st = input_style.clone();

                    let text_canvas = canvas(
                        |_bounds, _window, _cx| {},
                        move |bounds, (), window, cx| {
                            let text_style = window.text_style();
                            let font_size = text_style.font_size.to_pixels(window.rem_size());
                            let line_height = (font_size * 1.35).max(px(18.0));
                            let text_color = if is_placeholder {
                                rgba(0x9ca3afaa).into()
                            } else {
                                text_style.color
                            };
                            let run = TextRun {
                                len: display_text.len(),
                                font: text_style.font(),
                                color: text_color,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let line = window.text_system().shape_line(
                                display_text.clone(),
                                font_size,
                                &[run],
                                None,
                            );

                            let delta_y = resolve_optical_baseline_delta(
                                line.ascent,
                                line.descent,
                                font_size,
                                line.runs.first().map(|r| r.font_id),
                                window,
                            );
                            let (box_y, glyph_paint_y) = address_text_vertical_positions(
                                bounds.origin.y,
                                bounds.size.height,
                                line_height,
                                delta_y,
                            );
                            let text_origin = point(bounds.origin.x, glyph_paint_y);

                            *address_origin_x.borrow_mut() = f32::from(bounds.origin.x);

                            if focused && sel_range.start != sel_range.end {
                                let start_x = line.x_for_index(sel_range.start);
                                let end_x = line.x_for_index(sel_range.end);
                                let sel_bounds = Bounds::new(
                                    point(bounds.origin.x + start_x, box_y),
                                    size((end_x - start_x).max(px(2.0)), line_height),
                                );
                                window.paint_quad(fill(sel_bounds, rgba(0x3b82f666)));
                            }

                            let _ = line.paint(
                                text_origin,
                                line_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );

                            if focused {
                                let reduce_motion = cx.reduce_motion();
                                let alpha = caret_blink_alpha(
                                    Instant::now().saturating_duration_since(caret_active_at),
                                    reduce_motion,
                                );
                                let caret_x = line.x_for_index(cursor_idx);
                                let caret_bounds = Bounds::new(
                                    point(bounds.origin.x + caret_x, box_y),
                                    size(px(2.0), line_height),
                                );
                                let caret_color = Hsla::from(rgba(0x93c5fdff)).opacity(alpha);
                                window.paint_quad(fill(caret_bounds, caret_color));
                                if !reduce_motion {
                                    window.request_animation_frame();
                                }
                            }

                            if !is_placeholder {
                                *address_line.borrow_mut() = Some(line);
                            } else {
                                *address_line.borrow_mut() = None;
                            }
                        },
                    )
                    .w_full()
                    .h(px(NAV_CONTROL_INNER_HEIGHT_PX));

                    let focus_border_target: Hsla = rgba(0x60a5faff).into();
                    let on_addr_down =
                        cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.cancel_active_shortcut_recording();
                            this.select_state.dismiss();
                            this.blur_active_settings_inputs();
                            this.history_search.blur();
                            this.set_js_dialog_chrome_focus_override(true, cx);
                            this.focus_handle.focus(window, cx);
                            let _ = this.engine.focus_host();
                            let was_focused = this.address.focused;
                            this.address_suggestions.inline_target_url = None;
                            this.address.handle_mouse_down(
                                f32::from(event.position.x),
                                event.click_count,
                                event.modifiers.shift,
                                Instant::now(),
                            );
                            if !was_focused && !this.address.input.text().trim().is_empty() {
                                this.refresh_address_suggestions(true, window, cx);
                            }
                            cx.notify();
                        });

                    let is_anonymous_window = self.is_anonymous;
                    let palette = self.ui_palette();
                    let anon_icon_color = palette.accent_border;
                    let blocked_popups_count = if customizing {
                        0
                    } else {
                        self.active_tab_blocked_popups_count()
                    };
                    let blocked_popups_open = !customizing && self.is_blocked_popups_open(cx);
                    let show_blocked_popups_badge =
                        !customizing && (blocked_popups_count > 0 || blocked_popups_open);
                    let live_blocked_badge_text = if blocked_popups_count > 1 {
                        SharedString::from(format!(
                            "{} ({})",
                            strings.popup_blocked_badge, blocked_popups_count
                        ))
                    } else {
                        SharedString::from(strings.popup_blocked_badge)
                    };
                    let blocked_badge_text = resolve_frozen_badge_snapshot(
                        &self.blocked_popups.badge_snapshot,
                        show_blocked_popups_badge,
                        live_blocked_badge_text,
                    );
                    let blocked_badge_anim_w = if show_blocked_popups_badge
                        || self.blocked_popups.badge_snapshot.borrow().is_some()
                    {
                        let target_w = measure_address_inline_pill_width(
                            &blocked_badge_text,
                            scale_factor,
                            window,
                        );
                        let (w, settled) = self
                            .blocked_popups
                            .badge_width_spring
                            .borrow_mut()
                            .step(target_w, now, reduce_motion);
                        if !settled {
                            window.request_animation_frame();
                        }
                        Some(w)
                    } else {
                        None
                    };
                    let blocked_snapshot_slot = self.blocked_popups.badge_snapshot.clone();
                    let blocked_width_spring_slot = self.blocked_popups.badge_width_spring.clone();
                    let on_blocked_popups_down = Rc::new(cx.listener(
                        |this, _event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.toggle_blocked_popups_popup(window, cx);
                        },
                    ));
                    let (zoom_origin, effective_zoom_pct, default_zoom_pct, has_custom_site_zoom) =
                        self.active_tab_zoom_snapshot();
                    let page_zoom_open = !customizing && self.is_page_zoom_popup_open(cx);
                    let show_zoom_badge = !customizing
                        && zoom_origin.is_some()
                        && (effective_zoom_pct != default_zoom_pct
                            || has_custom_site_zoom
                            || page_zoom_open);
                    let live_zoom_glyph =
                        page_zoom_icon_glyph(effective_zoom_pct, default_zoom_pct);
                    let live_zoom_text =
                        SharedString::from(format_zoom_percent(effective_zoom_pct));
                    let (zoom_badge_glyph, zoom_badge_text) = resolve_frozen_badge_snapshot(
                        &self.page_zoom.badge_snapshot,
                        show_zoom_badge,
                        (live_zoom_glyph, live_zoom_text),
                    );
                    let zoom_badge_anim_w =
                        if show_zoom_badge || self.page_zoom.badge_snapshot.borrow().is_some() {
                            let target_w = measure_address_inline_pill_width(
                                &zoom_badge_text,
                                scale_factor,
                                window,
                            );
                            let (w, settled) = self.page_zoom.badge_width_spring.borrow_mut().step(
                                target_w,
                                now,
                                reduce_motion,
                            );
                            if !settled {
                                window.request_animation_frame();
                            }
                            Some(w)
                        } else {
                            None
                        };
                    let zoom_snapshot_slot = self.page_zoom.badge_snapshot.clone();
                    let zoom_width_spring_slot = self.page_zoom.badge_width_spring.clone();
                    let zoom_btn_bounds_slot = self.page_zoom.btn_bounds.clone();
                    let on_page_zoom_down = Rc::new(cx.listener(
                        |this, _event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.toggle_page_zoom_popup(window, cx);
                        },
                    ));
                    let input_border_insets = style_border_widths(&st.base);
                    let input_radius = st.base.border_radius.unwrap_or(7.0);
                    let addr_box = div().flex_1().min_w_0().pl(px(leading_gap)).child(
                        InteractiveMotion::new("address-input", move |frame| {
                            let mut box_el = apply_animated_interactive_style(
                                div().id("address-input").relative(),
                                &st,
                                None,
                                frame,
                            )
                            .w_full();

                            if customizing {
                                box_el = box_el.border_color(gpui::transparent_black());
                                if is_dragged {
                                    box_el = box_el.bg(customize_border.opacity(0.12));
                                }
                                box_el = box_el
                                    .cursor_grab()
                                    .on_mouse_down(gpui::MouseButton::Left, drag_start)
                                    .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                    .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                            } else {
                                box_el = box_el
                                    .cursor_text()
                                    .on_mouse_down(gpui::MouseButton::Left, on_addr_down)
                                    .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                                    .on_mouse_up(gpui::MouseButton::Right, tb_right_up);
                                if frame.active > 1e-3 {
                                    let rest_bc = st
                                        .base
                                        .border_color
                                        .or_else(|| st.base.border.map(|b| b.color))
                                        .map(crate::style_bridge::to_hsla)
                                        .unwrap_or(focus_border_target);
                                    let hov_bc = st
                                        .hover
                                        .border_color
                                        .or_else(|| st.hover.border.map(|b| b.color))
                                        .map(crate::style_bridge::to_hsla)
                                        .unwrap_or(rest_bc);
                                    let base_bc = lerp_hsla(rest_bc, hov_bc, frame.hover);
                                    box_el = box_el.border_color(lerp_hsla(
                                        base_bc,
                                        focus_border_target,
                                        frame.active,
                                    ));
                                }
                            }
                            let blocked_badge_text_inner = blocked_badge_text.clone();
                            let blocked_snapshot_inner = blocked_snapshot_slot.clone();
                            let blocked_width_spring_inner = blocked_width_spring_slot.clone();
                            let on_blocked_popups_down_inner = on_blocked_popups_down.clone();
                            let zoom_badge_text_inner = zoom_badge_text.clone();
                            let zoom_snapshot_inner = zoom_snapshot_slot.clone();
                            let zoom_width_spring_inner = zoom_width_spring_slot.clone();
                            let zoom_btn_bounds_inner = zoom_btn_bounds_slot.clone();
                            let on_page_zoom_down_inner = on_page_zoom_down.clone();

                            let mut blocked_reveal = AnimatedHorizontalReveal::new(
                                "address-blocked-popups-reveal",
                                show_blocked_popups_badge,
                                move || {
                                    render_address_inline_pill(
                                        "address-blocked-popups-btn",
                                        IconGlyph::PopupBlocked,
                                        blocked_badge_text_inner.clone(),
                                        blocked_badge_anim_w,
                                        blocked_popups_open,
                                        &palette,
                                        on_blocked_popups_down_inner.clone(),
                                    )
                                },
                            )
                            .leading_gap_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX)
                            .on_settled_closed(move || {
                                *blocked_snapshot_inner.borrow_mut() = None;
                                blocked_width_spring_inner.borrow_mut().reset();
                            });
                            if let Some(w) = blocked_badge_anim_w {
                                blocked_reveal = blocked_reveal
                                    .known_width_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX + w);
                            }

                            let mut zoom_reveal = AnimatedHorizontalReveal::new(
                                "address-page-zoom-reveal",
                                show_zoom_badge,
                                move || {
                                    let pill = render_address_inline_pill(
                                        "address-page-zoom-btn",
                                        zoom_badge_glyph,
                                        zoom_badge_text_inner.clone(),
                                        zoom_badge_anim_w,
                                        page_zoom_open,
                                        &palette,
                                        on_page_zoom_down_inner.clone(),
                                    );
                                    BoundsProbe::new(pill, move |b| {
                                        *zoom_btn_bounds_inner.borrow_mut() = Some(b);
                                    })
                                },
                            )
                            .leading_gap_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX)
                            .on_settled_closed(move || {
                                *zoom_snapshot_inner.borrow_mut() = None;
                                zoom_width_spring_inner.borrow_mut().reset();
                            });
                            if let Some(w) = zoom_badge_anim_w {
                                zoom_reveal = zoom_reveal
                                    .known_width_px(ADDRESS_INLINE_PILL_LEADING_GAP_PX + w);
                            }

                            box_el
                                .child(bounds_probe)
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .when(is_anonymous_window, |row| {
                                            row.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .mr(px(6.0))
                                                    .cursor_default()
                                                    .flex()
                                                    .items_center()
                                                    .text_color(anon_icon_color)
                                                    .child(
                                                        VectorIcon::new(IconGlyph::HatGlasses)
                                                            .size(14.0),
                                                    ),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .child(text_canvas),
                                        )
                                        .child(blocked_reveal)
                                        .child(zoom_reveal),
                                )
                                .when(customizing, |el| {
                                    el.child(customize_outline_overlay(
                                        input_border_insets,
                                        input_radius,
                                        item_customize_border,
                                        !is_dragged,
                                        None,
                                    ))
                                })
                        })
                        .active(focused)
                        .hover_spring(input_hover_spring)
                        .active_spring(input_active_spring),
                    );
                    bar_items.push(wrap_item(addr_box.into_any_element(), true));
                }
                ToolbarItem::Spacer => {
                    let bounds_probe = make_bounds_probe(key, visual_dx, None);
                    let drag_start =
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                            this.begin_toolbar_drag(
                                current_panel,
                                item_idx,
                                f32::from(event.position.x),
                                cx,
                            );
                            cx.stop_propagation();
                        });
                    let tb_right_down =
                        cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
                            this.right_pressed_toolbar = true;
                            cx.stop_propagation();
                        });
                    let tb_right_up =
                        cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                            if this.right_pressed_toolbar {
                                this.right_pressed_toolbar = false;
                                this.open_toolbar_context_menu(
                                    event.position,
                                    Some((current_panel, item_idx)),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        });
                    let spacer = div()
                        .id(("nav-spacer", key.occurrence))
                        .relative()
                        .w(px(WINDOW_DRAG_HANDLE_MIN_WIDTH_PX))
                        .h(px(NAV_CONTROL_INNER_HEIGHT_PX + 10.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(gpui::MouseButton::Right, tb_right_down)
                        .on_mouse_up(gpui::MouseButton::Right, tb_right_up)
                        .when(customizing, |el| {
                            el.on_mouse_down(gpui::MouseButton::Left, drag_start).child(
                                customize_outline_overlay(
                                    (0.0, 0.0, 0.0, 0.0),
                                    6.0,
                                    item_customize_border,
                                    !is_dragged,
                                    Some(customize_border.opacity(if is_dragged {
                                        0.14
                                    } else {
                                        0.06
                                    })),
                                ),
                            )
                        })
                        .child(bounds_probe);
                    let slot = div().flex_shrink_0().pl(px(leading_gap)).child(spacer);
                    bar_items.push(wrap_item(slot.into_any_element(), false));
                }
            }

            if item_visible {
                any_visible_before = true;
            }
        }

        let bar_height_slot = if is_tab_bar {
            self.measured_tab_bar_height.clone()
        } else {
            self.measured_url_bar_height.clone()
        };
        let should_measure_height = !is_tab_bar || tab_bar_settled;
        let bar_height_probe = canvas(
            move |bounds, _window, _cx| {
                if should_measure_height {
                    let h = f32::from(bounds.size.height);
                    if h > 4.0 {
                        bar_height_slot.set(h);
                    }
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();

        let bar_right_down = cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
            this.right_pressed_toolbar = true;
            cx.stop_propagation();
        });
        let bar_right_up = cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
            if this.right_pressed_toolbar {
                this.right_pressed_toolbar = false;
                this.open_toolbar_context_menu(event.position, None, window, cx);
                cx.stop_propagation();
            }
        });

        let bar_id = if is_tab_bar { "tab-bar" } else { "url-bar" };
        let mut chrome_bar = apply_style(div().id(bar_id), &bar_style)
            .relative()
            .w_full()
            .gap(px(0.0))
            .items_center()
            .when(is_tab_bar, |el| {
                let url_bar_style = self.resolve_chrome_style(Some("url-bar"), &[]);
                let (tab_pt, tab_pb) = resolve_tab_bar_vertical_padding(
                    bar_style.padding,
                    url_bar_style.padding,
                    self.settings.tab_bar_above_url_bar,
                );
                el.pt(px(tab_pt)).pb(px(tab_pb)).overflow_hidden()
            })
            .when(customizing && panel_items.is_empty(), |el| {
                el.min_h(px(36.0))
            })
            .on_mouse_down(gpui::MouseButton::Right, bar_right_down)
            .on_mouse_up(gpui::MouseButton::Right, bar_right_up)
            .child(bar_height_probe);
        let bar_border_insets = style_border_widths(&bar_style);
        let bar_radius = bar_style.border_radius.unwrap_or(0.0);
        let mut bar_customize_outline = None;
        if customizing {
            let pulse = toolbar_customize_pulse(elapsed_secs, reduce_motion);
            let is_dragging_bar = self
                .chrome_bar_drag
                .is_some_and(|d| d.bar_is_tab_bar == is_tab_bar);
            let bar_outline_color = if is_dragging_bar {
                customize_drag_border
            } else {
                customize_border.opacity(0.32 + 0.36 * pulse)
            };
            bar_customize_outline = Some(customize_outline_overlay(
                bar_border_insets,
                bar_radius,
                bar_outline_color,
                !is_dragging_bar,
                None,
            ));
            chrome_bar = chrome_bar
                .border_color(gpui::transparent_black())
                .when(is_dragging_bar, |el| {
                    el.bg(customize_border.opacity(0.08)).cursor_grabbing()
                })
                .when(!is_dragging_bar, gpui::Styled::cursor_grab)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                        let y = f32::from(event.position.y);
                        this.chrome_bar_drag = Some(ChromeBarDragState {
                            bar_is_tab_bar: is_tab_bar,
                            start_y: y,
                            current_y: y,
                            dirty: false,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
        } else if !self.startup_system_window_frame {
            let controls_side_for_drag = controls_side;
            let controls_h_slot = if is_tab_bar {
                self.measured_tab_bar_height.clone()
            } else {
                self.measured_url_bar_height.clone()
            };
            chrome_bar = chrome_bar.on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.visual_fullscreen() {
                        return;
                    }
                    if let Some(side) = controls_side_for_drag {
                        let vp_w = f32::from(window.viewport_size().width);
                        let ch = controls_h_slot.get().max(24.0);
                        if window_controls_rect_contains_point(
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                            vp_w,
                            ch,
                            side,
                        ) {
                            // Leave event propagating so gpui passes WM_NCLBUTTONDOWN to DefWindowProcW.
                            return;
                        }
                    }
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        request_system_window_move(
                            this.window_hwnd.load(Ordering::Relaxed),
                            window,
                        );
                    }
                    cx.stop_propagation();
                }),
            );
        }
        for el in bar_items {
            chrome_bar = chrome_bar.child(el);
        }
        if let Some((side, reserve_px)) = controls_reserve {
            match side {
                WindowControlsSide::Right => {
                    let orig_pr = bar_style.padding.map(|p| p.right.max(0.0)).unwrap_or(0.0);
                    chrome_bar = chrome_bar.pr(px(orig_pr + reserve_px));
                }
                WindowControlsSide::Left => {
                    let orig_pl = bar_style.padding.map(|p| p.left.max(0.0)).unwrap_or(0.0);
                    chrome_bar = chrome_bar.pl(px(orig_pl + reserve_px));
                }
            }
        }
        if controls_side.is_some() {
            let has_flex_grow_item = panel_items.contains(&ToolbarItem::AddressBar)
                || panel_items.contains(&ToolbarItem::TabStrip);
            if is_tab_bar && !has_flex_grow_item {
                chrome_bar = chrome_bar.child(
                    div()
                        .id("window-drag-area")
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full(),
                );
            }
        }
        if let Some(outline) = bar_customize_outline {
            chrome_bar = chrome_bar.child(outline);
        }
        chrome_bar
    }
}
