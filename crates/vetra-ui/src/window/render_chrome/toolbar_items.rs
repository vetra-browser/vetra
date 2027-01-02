use super::super::*;
use super::{
    ChromeMouseDownHandler, ChromeMouseUpHandler, ChromePanelRenderCtx,
    FLEXIBLE_SPACER_FLEX_WEIGHT, TAB_STRIP_FLEX_WEIGHT, ToolbarItemRenderState, ToolbarSlotFlex,
};

struct NavHistoryListeners {
    left_down: ChromeMouseDownHandler,
    left_up: ChromeMouseUpHandler,
    right_down: ChromeMouseDownHandler,
    right_up: ChromeMouseUpHandler,
}

struct NavHistoryDescriptor {
    id: &'static str,
    reveal_id: &'static str,
    glyph: IconGlyph,
    direction: NavHistoryDirection,
    can_nav: bool,
    extra_slot: Rc<RefCell<Option<Bounds<Pixels>>>>,
    tip_label: &'static str,
    tip_action: ShortcutAction,
}

impl ChromePanelRenderCtx<'_> {
    pub(super) fn render_tab_strip_slot(
        &self,
        item_state: &ToolbarItemRenderState,
        strip: AnyElement,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let badge_bg = self.window_ref.ui_palette().popup_bg.opacity(0.85);
        let is_dragged = item_state.is_dragged;
        let item_customize_border = item_state.item_customize_border;
        let strip_wrap = div()
            .id("chrome-tab-strip-slot")
            .relative()
            .w_full()
            .min_w_0()
            .when(self.is_vertical, |el| {
                el.h_full().min_h_0().flex().flex_col().items_stretch()
            })
            .when(!self.is_vertical, |el| el.flex().flex_row().items_center())
            .rounded(px(6.0))
            .when(!self.customizing, |el| {
                el.on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                    .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
            })
            .child(bounds_probe)
            .child(strip)
            .when(self.customizing, |el| {
                let drag_handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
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
                        .on_mouse_down(gpui::MouseButton::Left, drag_handlers.drag_start)
                        .on_mouse_down(gpui::MouseButton::Right, drag_handlers.right_down)
                        .on_mouse_up(gpui::MouseButton::Right, drag_handlers.right_up),
                )
            });
        if self.is_vertical {
            return div()
                .size_full()
                .min_h_0()
                .when(is_dragged, |el| el.opacity(0.22).cursor_grabbing())
                .child(strip_wrap)
                .into_any_element();
        }
        let strip_slot = div()
            .w_full()
            .min_w_0()
            .pl(px(item_state.leading_gap))
            .child(strip_wrap);
        let min_width_px = self
            .window_ref
            .resolve_tab_strip_min_width_px(self.scale_factor)
            + item_state.leading_gap;
        let flex = if self.has_flexible_spacer {
            ToolbarSlotFlex::Preferred {
                basis_px: self
                    .window_ref
                    .resolve_tab_strip_preferred_width_px(self.scale_factor)
                    + item_state.leading_gap,
                min_width_px,
            }
        } else {
            ToolbarSlotFlex::Grow {
                weight: TAB_STRIP_FLEX_WEIGHT,
                min_width_px,
            }
        };
        self.wrap_toolbar_item(item_state, strip_slot.into_any_element(), flex)
    }

    fn build_nav_history_listeners(
        &self,
        direction: NavHistoryDirection,
        can_nav: bool,
        cx: &mut Context<VetraWindow>,
    ) -> NavHistoryListeners {
        let active_tab_id = self.active_tab_id;
        let active_web_tab_id = self.active_web_tab_id;
        let left_down = Box::new(cx.listener(
            move |this, event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if this.dismiss_open_nav_history_menu(direction, cx) {
                    this.nav_history.press_state = None;
                    *this.nav_history.hold_task.borrow_mut() = None;
                    return;
                }
                let generation = this.nav_history.press_generation.wrapping_add(1);
                this.nav_history.press_generation = generation;
                this.nav_history.press_state = Some(NavButtonPressState {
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
                        if let Some(mut press) = this.nav_history.press_state
                            && press.generation == generation
                            && !press.menu_opened
                        {
                            press.menu_opened = true;
                            this.nav_history.press_state = Some(press);
                            this.open_nav_history_menu(direction, None, win, cx);
                        }
                    });
                });
                *this.nav_history.hold_task.borrow_mut() = Some(task);
            },
        ));
        let left_up = Box::new(cx.listener(
            move |this, _event: &gpui::MouseUpEvent, _window, cx| {
                *this.nav_history.hold_task.borrow_mut() = None;
                if let Some(press) = this.nav_history.press_state.take()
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
            },
        ));
        let right_down = Box::new(cx.listener(
            move |this, _event: &gpui::MouseDownEvent, _window, cx| {
                if this.dismiss_open_nav_history_menu(direction, cx) {
                    this.nav_history.right_pressed_nav = None;
                    cx.stop_propagation();
                    return;
                }
                this.nav_history.right_pressed_nav = Some(direction);
                cx.stop_propagation();
            },
        ));
        let right_up = Box::new(cx.listener(
            move |this, event: &gpui::MouseUpEvent, window, cx| {
                if this.nav_history.right_pressed_nav.take() == Some(direction) {
                    this.open_nav_history_menu(direction, Some(event.position), window, cx);
                    cx.stop_propagation();
                }
            },
        ));
        NavHistoryListeners {
            left_down,
            left_up,
            right_down,
            right_up,
        }
    }

    fn resolve_nav_history_descriptor(&self, is_back: bool) -> NavHistoryDescriptor {
        let strings = self.window_ref.settings.language.strings();
        if is_back {
            NavHistoryDescriptor {
                id: "nav-back",
                reveal_id: "nav-back-reveal",
                glyph: IconGlyph::ArrowLeft,
                direction: NavHistoryDirection::Back,
                can_nav: self.can_go_back,
                extra_slot: self.window_ref.nav_history.back_btn_bounds.clone(),
                tip_label: strings.toolbar_item_back,
                tip_action: ShortcutAction::GoBack,
            }
        } else {
            NavHistoryDescriptor {
                id: "nav-forward",
                reveal_id: "nav-forward-reveal",
                glyph: IconGlyph::ArrowRight,
                direction: NavHistoryDirection::Forward,
                can_nav: self.can_go_forward,
                extra_slot: self.window_ref.nav_history.fwd_btn_bounds.clone(),
                tip_label: strings.toolbar_item_forward,
                tip_action: ShortcutAction::GoForward,
            }
        }
    }

    pub(super) fn render_nav_history_button(
        &self,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let desc = self.resolve_nav_history_descriptor(item_state.key.item == ToolbarItem::Back);
        let st = self.nav_btn_style.clone();
        let bounds_probe =
            self.make_bounds_probe(item_state.key, item_state.visual_dx, Some(desc.extra_slot));
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let nav_listeners = self.build_nav_history_listeners(desc.direction, desc.can_nav, cx);
        let btn_border_insets = style_border_widths(&st.base);
        let btn_radius = st.base.border_radius.unwrap_or(6.0);
        let badge_bg = self.window_ref.ui_palette().popup_bg.opacity(0.85);
        let nav_tip_bounds = Rc::new(RefCell::new(None));
        let nav_tip_bounds_probe = nav_tip_bounds.clone();
        let on_nav_hover = VetraWindow::chrome_tooltip_hover_listener(
            desc.id,
            desc.tip_label,
            self.window_ref
                .chrome_tooltip_shortcut_hint(desc.tip_action),
            nav_tip_bounds,
            cx,
        );
        let customizing = self.customizing;
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;
        let id = desc.id;
        let glyph = desc.glyph;
        let can_nav = desc.can_nav;

        let fill_width = item_state.fill_width;
        let btn = InteractiveMotion::new(id, move |frame| {
            let mut el = apply_animated_interactive_style(
                div()
                    .id(id)
                    .relative()
                    .when(fill_width, gpui::Styled::w_full)
                    .when(!fill_width, gpui::Styled::flex_shrink_0)
                    .flex()
                    .items_center()
                    .justify_center(),
                &st,
                None,
                frame,
            );
            if customizing {
                el = ChromePanelRenderCtx::<'static>::apply_customizing_button_chrome(
                    el,
                    is_dragged,
                    customize_border,
                    handlers,
                );
            } else {
                el = el
                    .on_hover(on_nav_hover)
                    .on_mouse_down(gpui::MouseButton::Left, nav_listeners.left_down)
                    .on_mouse_up(gpui::MouseButton::Left, nav_listeners.left_up)
                    .on_mouse_down(gpui::MouseButton::Right, nav_listeners.right_down)
                    .on_mouse_up(gpui::MouseButton::Right, nav_listeners.right_up);
                if !can_nav {
                    el = el.opacity(0.38);
                }
            }
            el.child(bounds_probe)
                .child(nav_icon_slot(glyph))
                .when(customizing, |el| {
                    ChromePanelRenderCtx::<'static>::apply_customizing_button_overlays(
                        el,
                        btn_border_insets,
                        btn_radius,
                        item_customize_border,
                        is_dragged,
                        Some(badge_bg),
                    )
                })
        })
        .disabled(!customizing && !can_nav)
        .hover_spring(self.btn_hover_spring)
        .on_bounds(move |b| *nav_tip_bounds_probe.borrow_mut() = Some(b));

        if item_state.fill_width {
            let slot = div().w_full().pl(px(item_state.leading_gap)).child(btn);
            return self.wrap_toolbar_item(
                item_state,
                slot.into_any_element(),
                ToolbarSlotFlex::EqualShare,
            );
        }
        let revealed =
            AnimatedHorizontalReveal::new(desc.reveal_id, item_state.item_visible, move || btn)
                .leading_gap_px(item_state.leading_gap);
        self.wrap_toolbar_item(
            item_state,
            revealed.into_any_element(),
            ToolbarSlotFlex::Fixed,
        )
    }

    fn render_reload_icon_slot(
        customizing: bool,
        is_stop: bool,
        reload_anim: ReloadIconAnim,
    ) -> gpui::Div {
        if customizing {
            return nav_icon_slot(IconGlyph::RotateCw);
        }
        let reload_glyph = if is_stop {
            IconGlyph::Close
        } else {
            IconGlyph::RotateCw
        };
        match reload_anim {
            ReloadIconAnim::Spin(nonce) if !is_stop => div()
                .w(px(14.0))
                .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(VectorIcon::new(reload_glyph).size(14.0).with_animation(
                    ("nav-reload", nonce),
                    Animation::new(ICON_SPIN_DURATION).with_easing(m3_emphasized_decelerate),
                    |icon, t| icon.rotate(t * std::f32::consts::TAU),
                )),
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
                            .child(VectorIcon::new(out_glyph).size(14.0).with_animation(
                                ("nav-reload-out", nonce),
                                Animation::new(ICON_SWAP_DURATION),
                                move |icon, t| {
                                    let s = sample_icon_swap(t, to_stop);
                                    icon.opacity(s.out_opacity)
                                        .scale(s.out_scale)
                                        .rotate(s.out_rotation_rad)
                                },
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(VectorIcon::new(in_glyph).size(14.0).with_animation(
                                ("nav-reload-in", nonce),
                                Animation::new(ICON_SWAP_DURATION),
                                move |icon, t| {
                                    let s = sample_icon_swap(t, to_stop);
                                    icon.opacity(s.in_opacity)
                                        .scale(s.in_scale)
                                        .rotate(s.in_rotation_rad)
                                },
                            )),
                    )
            }
            _ => nav_icon_slot(reload_glyph),
        }
    }

    fn build_reload_click_listener(
        cx: &mut Context<VetraWindow>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
            if let Some(active_id) = this.state.active_tab {
                if active_tab_shows_stop_button(this.state.active_tab()) {
                    this.stop_tab_loading(active_id, cx);
                } else {
                    let ignore_cache = should_reload_button_click_ignore_cache(event);
                    this.reload_or_load_tab_with_cache_mode(active_id, ignore_cache, cx);
                }
            }
        })
    }

    pub(super) fn render_reload_button(
        &self,
        item_state: &ToolbarItemRenderState,
        is_stop: bool,
        reload_anim: ReloadIconAnim,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let st = self.nav_btn_style.clone();
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let on_click = Self::build_reload_click_listener(cx);
        let strings = self.window_ref.settings.language.strings();
        let reload_tip_bounds = Rc::new(RefCell::new(None));
        let reload_tip_bounds_probe = reload_tip_bounds.clone();
        let (reload_tip_label, reload_tip_sc) = if is_stop {
            (strings.tooltip_stop_loading, None)
        } else {
            (
                strings.toolbar_item_reload,
                self.window_ref
                    .chrome_tooltip_shortcut_hint(ShortcutAction::ReloadTab),
            )
        };
        let on_reload_hover = VetraWindow::chrome_tooltip_hover_listener(
            "nav-reload",
            reload_tip_label,
            reload_tip_sc,
            reload_tip_bounds,
            cx,
        );
        let customizing = self.customizing;
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;

        let fill_width = item_state.fill_width;
        let btn = InteractiveMotion::new("nav-reload", move |frame| {
            let icon_slot = ChromePanelRenderCtx::<'static>::render_reload_icon_slot(
                customizing,
                is_stop,
                reload_anim,
            );
            let btn_border_insets = style_border_widths(&st.base);
            let btn_radius = st.base.border_radius.unwrap_or(6.0);
            let mut el = apply_animated_interactive_style(
                div()
                    .id("nav-reload")
                    .relative()
                    .when(fill_width, gpui::Styled::w_full)
                    .when(!fill_width, gpui::Styled::flex_shrink_0)
                    .flex()
                    .items_center()
                    .justify_center(),
                &st,
                None,
                frame,
            );
            if customizing {
                el = ChromePanelRenderCtx::<'static>::apply_customizing_button_chrome(
                    el,
                    is_dragged,
                    customize_border,
                    handlers,
                );
            } else {
                el = el
                    .on_hover(on_reload_hover)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(on_click)
                    .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                    .on_mouse_up(gpui::MouseButton::Right, handlers.right_up);
            }
            el.child(bounds_probe)
                .child(icon_slot)
                .when(customizing, |el| {
                    ChromePanelRenderCtx::<'static>::apply_customizing_button_overlays(
                        el,
                        btn_border_insets,
                        btn_radius,
                        item_customize_border,
                        is_dragged,
                        None,
                    )
                })
        })
        .hover_spring(self.btn_hover_spring)
        .on_bounds(move |b| *reload_tip_bounds_probe.borrow_mut() = Some(b));

        let (slot, flex) = if fill_width {
            (
                div().w_full().pl(px(item_state.leading_gap)).child(btn),
                ToolbarSlotFlex::EqualShare,
            )
        } else {
            (
                div()
                    .flex_shrink_0()
                    .pl(px(item_state.leading_gap))
                    .child(btn),
                ToolbarSlotFlex::Fixed,
            )
        };
        self.wrap_toolbar_item(item_state, slot.into_any_element(), flex)
    }

    pub(super) fn render_history_button(
        &self,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let inactive_st = self.menu_inactive_style.clone();
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let on_click = Rc::new(cx.listener(|this, _, _, cx| {
            this.open_internal_tab(InternalPage::History, cx);
        }));
        let hist_border_insets = style_border_widths(&inactive_st.base);
        let hist_radius = inactive_st.base.border_radius.unwrap_or(6.0);
        let hist_tip_bounds = Rc::new(RefCell::new(None));
        let hist_tip_bounds_probe = hist_tip_bounds.clone();
        let strings = self.window_ref.settings.language.strings();
        let on_hist_hover = VetraWindow::chrome_tooltip_hover_listener(
            "nav-history",
            strings.toolbar_item_history,
            self.window_ref
                .chrome_tooltip_shortcut_hint(ShortcutAction::OpenHistory),
            hist_tip_bounds,
            cx,
        );
        let customizing = self.customizing;
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;

        let fill_width = item_state.fill_width;
        let btn = InteractiveMotion::new("nav-history", move |frame| {
            let on_click_cb = on_click.clone();
            let mut el = apply_animated_interactive_style(
                div()
                    .id("nav-history")
                    .when(fill_width, gpui::Styled::w_full)
                    .when(!fill_width, gpui::Styled::flex_shrink_0)
                    .flex()
                    .items_center()
                    .justify_center(),
                &inactive_st,
                None,
                frame,
            )
            .relative();
            if customizing {
                el = ChromePanelRenderCtx::<'static>::apply_customizing_button_chrome(
                    el,
                    is_dragged,
                    customize_border,
                    handlers,
                );
            } else {
                el = el
                    .on_hover(on_hist_hover)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                    .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
                    .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
            }
            el.child(bounds_probe)
                .child(nav_icon_slot(IconGlyph::History))
                .when(customizing, |el| {
                    ChromePanelRenderCtx::<'static>::apply_customizing_button_overlays(
                        el,
                        hist_border_insets,
                        hist_radius,
                        item_customize_border,
                        is_dragged,
                        None,
                    )
                })
        })
        .hover_spring(self.btn_hover_spring)
        .active_spring(self.btn_active_spring)
        .on_bounds(move |b| {
            *hist_tip_bounds_probe.borrow_mut() = Some(b);
        });

        let (slot, flex) = if fill_width {
            (
                div().w_full().pl(px(item_state.leading_gap)).child(btn),
                ToolbarSlotFlex::EqualShare,
            )
        } else {
            (
                div()
                    .flex_shrink_0()
                    .pl(px(item_state.leading_gap))
                    .child(btn),
                ToolbarSlotFlex::Fixed,
            )
        };
        self.wrap_toolbar_item(item_state, slot.into_any_element(), flex)
    }

    fn render_downloads_button_indicator(
        dl_progress: Option<f32>,
        dl_has_active: bool,
        dl_has_unack: bool,
        dl_palette: &UiPalette,
    ) -> Option<gpui::Div> {
        if dl_has_active {
            let frac = dl_progress.unwrap_or(0.35).clamp(0.08, 1.0);
            Some(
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
        } else if dl_has_unack {
            Some(
                div()
                    .absolute()
                    .top(px(4.0))
                    .right(px(4.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded(px(3.0))
                    .bg(dl_palette.accent_border),
            )
        } else {
            None
        }
    }

    fn is_downloads_button_active(&self, cx: &Context<VetraWindow>) -> bool {
        !self.customizing && self.window_ref.is_downloads_popup_open(cx)
    }

    fn wrap_reveal_or_fill_button(
        &self,
        item_state: &ToolbarItemRenderState,
        reveal_id: &'static str,
        btn: InteractiveMotion,
    ) -> AnyElement {
        if item_state.fill_width {
            let slot = div().w_full().pl(px(item_state.leading_gap)).child(btn);
            self.wrap_toolbar_item(
                item_state,
                slot.into_any_element(),
                ToolbarSlotFlex::EqualShare,
            )
        } else {
            let revealed =
                AnimatedHorizontalReveal::new(reveal_id, item_state.item_visible, move || btn)
                    .leading_gap_px(item_state.leading_gap);
            self.wrap_toolbar_item(
                item_state,
                revealed.into_any_element(),
                ToolbarSlotFlex::Fixed,
            )
        }
    }

    fn render_pinned_extension_button(
        &self,
        ext: &vetra_core::ExtensionInfo,
        action: Option<&vetra_core::ExtensionActionState>,
        palette: &UiPalette,
        cx: &mut Context<VetraWindow>,
    ) -> impl IntoElement {
        let ext_id = ext.id.clone();
        let badge_text = action.map_or_default(|a| a.badge_text.trim().to_string());
        let badge_fill = action
            .and_then(|a| a.badge_bg_color)
            .map_or(palette.accent_bg, crate::dialogs::argb_to_hsla);
        let badge_text_color = action
            .and_then(|a| a.badge_text_color)
            .map_or(gpui::white(), crate::dialogs::argb_to_hsla);
        let icon_img = self.window_ref.extensions.icons.get(&ext_id).cloned();
        let ext_inactive = self.menu_inactive_style.clone();
        let ext_active = self.menu_active_style.clone();
        let click_id = ext_id.clone();
        let on_ext_click = Rc::new(cx.listener(move |this, _, _, cx| {
            this.click_extension_action_ui(&click_id, cx);
        }));

        InteractiveMotion::new(
            SharedString::from(format!("nav-ext-btn-{ext_id}")),
            move |frame| {
                let on_click_cb = on_ext_click.clone();
                let icon_img = icon_img.clone();
                let badge_text = badge_text.clone();
                apply_animated_interactive_style(
                    div()
                        .id(SharedString::from(format!("nav-ext-btn-{ext_id}")))
                        .relative()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(move |ev, win, cx| on_click_cb(ev, win, cx))
                        .child(if let Some(render_img) = icon_img {
                            gpui::img(render_img)
                                .w(px(16.0))
                                .h(px(16.0))
                                .into_any_element()
                        } else {
                            nav_icon_slot(IconGlyph::Puzzle).into_any_element()
                        })
                        .when(!badge_text.is_empty(), |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .right(px(1.0))
                                    .bottom(px(1.0))
                                    .px(px(3.0))
                                    .rounded(px(3.0))
                                    .bg(badge_fill)
                                    .text_size(px(9.0))
                                    .line_height(px(11.0))
                                    .text_color(badge_text_color)
                                    .child(SharedString::from(badge_text)),
                            )
                        }),
                    &ext_inactive,
                    Some(&ext_active),
                    frame,
                )
            },
        )
        .hover_spring(self.btn_hover_spring)
        .active_spring(self.btn_active_spring)
    }

    fn render_extensions_puzzle_button(
        &self,
        item_state: &ToolbarItemRenderState,
        palette: &UiPalette,
        cx: &mut Context<VetraWindow>,
    ) -> InteractiveMotion {
        let inactive_st = self.menu_inactive_style.clone();
        let active_st = self.menu_active_style.clone();
        let is_extensions_active =
            !self.customizing && self.window_ref.is_extensions_popup_open(cx);
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let on_puzzle_click = Rc::new(cx.listener(|this, _, window, cx| {
            this.toggle_extensions_popup(window, cx);
        }));
        let border_insets = style_border_widths(&inactive_st.base);
        let radius = inactive_st.base.border_radius.unwrap_or(6.0);
        let badge_bg = palette.window_bg;
        let tip_bounds = Rc::new(RefCell::new(None));
        let tip_bounds_probe = tip_bounds.clone();
        let on_puzzle_hover = VetraWindow::chrome_tooltip_hover_listener(
            "nav-extensions",
            self.window_ref
                .settings
                .language
                .strings()
                .extensions_tooltip,
            None,
            tip_bounds,
            cx,
        );
        let customizing = self.customizing;
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;
        let fill_width = item_state.fill_width;

        InteractiveMotion::new("nav-extensions", move |frame| {
            let on_click_cb = on_puzzle_click.clone();
            let mut el = apply_animated_interactive_style(
                div()
                    .id("nav-extensions")
                    .when(fill_width, gpui::Styled::w_full)
                    .when(!fill_width, gpui::Styled::flex_shrink_0)
                    .flex()
                    .items_center()
                    .justify_center(),
                &inactive_st,
                Some(&active_st),
                frame,
            )
            .relative();
            if customizing {
                el = ChromePanelRenderCtx::<'static>::apply_customizing_button_chrome(
                    el,
                    is_dragged,
                    customize_border,
                    handlers,
                );
            } else {
                el = el
                    .on_hover(on_puzzle_hover)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                    .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
                    .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
            }
            el = el
                .child(bounds_probe)
                .child(nav_icon_slot(IconGlyph::Puzzle));
            el.when(customizing, |el| {
                ChromePanelRenderCtx::<'static>::apply_customizing_button_overlays(
                    el,
                    border_insets,
                    radius,
                    item_customize_border,
                    is_dragged,
                    Some(badge_bg),
                )
            })
        })
        .active(is_extensions_active)
        .hover_spring(self.btn_hover_spring)
        .active_spring(self.btn_active_spring)
        .on_bounds(move |b| *tip_bounds_probe.borrow_mut() = Some(b))
    }

    pub(super) fn render_extensions_widget(
        &self,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let palette = self.window_ref.ui_palette();
        let puzzle_btn = self.render_extensions_puzzle_button(item_state, &palette, cx);

        if self.customizing || item_state.fill_width {
            return self.wrap_reveal_or_fill_button(
                item_state,
                "toolbar-reveal-extensions",
                puzzle_btn,
            );
        }

        let pinned = self.window_ref.pinned_toolbar_extensions();
        if pinned.is_empty() {
            return self.wrap_reveal_or_fill_button(
                item_state,
                "toolbar-reveal-extensions",
                puzzle_btn,
            );
        }

        let actions_map = self.window_ref.actions_map_for_active_tab();
        let mut row = div()
            .id("nav-extensions-strip")
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0));
        for ext in &pinned {
            row = row.child(self.render_pinned_extension_button(
                ext,
                actions_map.get(&ext.id),
                &palette,
                cx,
            ));
        }
        row = row.child(puzzle_btn);
        self.wrap_toolbar_item(item_state, row.into_any_element(), ToolbarSlotFlex::Fixed)
    }

    pub(super) fn render_downloads_button(
        &self,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let inactive_st = self.menu_inactive_style.clone();
        let active_st = self.menu_active_style.clone();
        let is_downloads_active = self.is_downloads_button_active(cx);
        let (dl_progress, dl_has_active, dl_has_unack) = self.window_ref.downloads_button_state();
        let dl_palette = self.window_ref.ui_palette();
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let on_click = Rc::new(cx.listener(|this, _, window, cx| {
            this.toggle_downloads_popup(window, cx);
        }));
        let dl_border_insets = style_border_widths(&inactive_st.base);
        let dl_radius = inactive_st.base.border_radius.unwrap_or(6.0);
        let badge_bg = dl_palette.window_bg;
        let dl_tip_bounds = Rc::new(RefCell::new(None));
        let dl_tip_bounds_probe = dl_tip_bounds.clone();
        let on_dl_hover = VetraWindow::chrome_tooltip_hover_listener(
            "nav-downloads",
            self.window_ref
                .settings
                .language
                .strings()
                .toolbar_item_downloads,
            self.window_ref
                .chrome_tooltip_shortcut_hint(ShortcutAction::OpenDownloads),
            dl_tip_bounds,
            cx,
        );
        let customizing = self.customizing;
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;

        let fill_width = item_state.fill_width;
        let btn = InteractiveMotion::new("nav-downloads", move |frame| {
            let on_click_cb = on_click.clone();
            let mut el = apply_animated_interactive_style(
                div()
                    .id("nav-downloads")
                    .when(fill_width, gpui::Styled::w_full)
                    .when(!fill_width, gpui::Styled::flex_shrink_0)
                    .flex()
                    .items_center()
                    .justify_center(),
                &inactive_st,
                Some(&active_st),
                frame,
            )
            .relative();
            if customizing {
                el = ChromePanelRenderCtx::<'static>::apply_customizing_button_chrome(
                    el,
                    is_dragged,
                    customize_border,
                    handlers,
                );
            } else {
                el = el
                    .on_hover(on_dl_hover)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                    .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
                    .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
            }
            el = el
                .child(bounds_probe)
                .child(nav_icon_slot(IconGlyph::Download));
            if !customizing
                && let Some(indicator) =
                    ChromePanelRenderCtx::<'static>::render_downloads_button_indicator(
                        dl_progress,
                        dl_has_active,
                        dl_has_unack,
                        &dl_palette,
                    )
            {
                el = el.child(indicator);
            }
            el.when(customizing, |el| {
                ChromePanelRenderCtx::<'static>::apply_customizing_button_overlays(
                    el,
                    dl_border_insets,
                    dl_radius,
                    item_customize_border,
                    is_dragged,
                    Some(badge_bg),
                )
            })
        })
        .active(is_downloads_active)
        .hover_spring(self.btn_hover_spring)
        .active_spring(self.btn_active_spring)
        .on_bounds(move |b| *dl_tip_bounds_probe.borrow_mut() = Some(b));

        self.wrap_reveal_or_fill_button(item_state, "toolbar-reveal-downloads", btn)
    }

    pub(super) fn render_menu_button(
        &self,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let inactive_st = self.menu_inactive_style.clone();
        let active_st = self.menu_active_style.clone();
        let menu_open = !self.customizing && self.window_ref.is_menu_popup_open(cx);
        let bounds_probe = self.make_bounds_probe(
            item_state.key,
            item_state.visual_dx,
            Some(self.window_ref.main_menu.btn_bounds.clone()),
        );
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let on_menu_down = cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
            this.toggle_menu_popup(event.position.y, window, cx);
            cx.stop_propagation();
        });
        let menu_border_insets = style_border_widths(&inactive_st.base);
        let menu_radius = inactive_st.base.border_radius.unwrap_or(6.0);
        let menu_icon_cfg = MenuButtonIconConfig::from_settings(&self.window_ref.settings);
        let badge_bg = self.window_ref.ui_palette().popup_bg.opacity(0.85);
        let menu_tip_bounds = Rc::new(RefCell::new(None));
        let menu_tip_bounds_probe = menu_tip_bounds.clone();
        let strings = self.window_ref.settings.language.strings();
        let on_menu_hover = VetraWindow::chrome_tooltip_hover_listener(
            "nav-menu",
            strings.toolbar_item_menu,
            None,
            menu_tip_bounds,
            cx,
        );
        let customizing = self.customizing;
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;

        let fill_width = item_state.fill_width;
        let btn = InteractiveMotion::new("nav-menu", move |frame| {
            let mut el = apply_animated_interactive_style(
                div()
                    .id("nav-menu")
                    .when(fill_width, gpui::Styled::w_full)
                    .when(!fill_width, gpui::Styled::flex_shrink_0)
                    .flex()
                    .items_center()
                    .justify_center(),
                &inactive_st,
                Some(&active_st),
                frame,
            )
            .relative();
            if customizing {
                el = ChromePanelRenderCtx::<'static>::apply_customizing_button_chrome(
                    el,
                    is_dragged,
                    customize_border,
                    handlers,
                );
            } else {
                el = el
                    .on_hover(on_menu_hover)
                    .on_mouse_down(gpui::MouseButton::Left, on_menu_down)
                    .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                    .on_mouse_up(gpui::MouseButton::Right, handlers.right_up);
            }
            el.child(bounds_probe)
                .child(
                    render_menu_button_content("nav-menu-graphic", menu_icon_cfg, 14.0)
                        .h(px(NAV_CONTROL_INNER_HEIGHT_PX))
                        .flex_shrink_0(),
                )
                .when(customizing, |el| {
                    ChromePanelRenderCtx::<'static>::apply_customizing_button_overlays(
                        el,
                        menu_border_insets,
                        menu_radius,
                        item_customize_border,
                        is_dragged,
                        Some(badge_bg),
                    )
                })
        })
        .active(menu_open)
        .hover_spring(self.btn_hover_spring)
        .active_spring(self.btn_active_spring)
        .on_bounds(move |b| {
            *menu_tip_bounds_probe.borrow_mut() = Some(b);
        });

        let (slot, flex) = if fill_width {
            (
                div().w_full().pl(px(item_state.leading_gap)).child(btn),
                ToolbarSlotFlex::EqualShare,
            )
        } else {
            (
                div()
                    .flex_shrink_0()
                    .pl(px(item_state.leading_gap))
                    .child(btn),
                ToolbarSlotFlex::Fixed,
            )
        };
        self.wrap_toolbar_item(item_state, slot.into_any_element(), flex)
    }

    pub(super) fn render_window_controls_item(
        &self,
        item_state: &ToolbarItemRenderState,
        panel_len: usize,
        is_topmost_visible_panel: bool,
        window: &Window,
        cx: &mut Context<VetraWindow>,
    ) -> Option<AnyElement> {
        if self.window_ref.startup_system_window_frame {
            return None;
        }
        let side = if item_state.item_idx == 0 {
            WindowControlsSide::Left
        } else {
            WindowControlsSide::Right
        };
        let is_left_corner = item_state.item_idx == 0
            && !self
                .window_ref
                .settings
                .has_full_height_panel_on_edge(PanelEdge::Left);
        let is_right_corner = item_state.item_idx + 1 == panel_len
            && !self
                .window_ref
                .settings
                .has_full_height_panel_on_edge(PanelEdge::Right);
        let is_top_corner = is_topmost_visible_panel && (is_left_corner || is_right_corner);
        let bounds_probe = self.make_bounds_probe(
            item_state.key,
            item_state.visual_dx,
            Some(
                self.window_ref
                    .chrome_metrics
                    .window_controls_bounds
                    .clone(),
            ),
        );
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let is_dragged = item_state.is_dragged;
        let item_customize_border = item_state.item_customize_border;
        let customize_border = self.customize_border;
        let controls_h = NAV_CONTROL_INNER_HEIGHT_PX + 10.0;
        let controls = self.window_ref.render_window_controls(
            controls_h,
            0.0,
            0.0,
            side,
            is_top_corner,
            self.customizing,
            window,
            cx,
        );
        let wrap = div()
            .id("chrome-window-controls-slot")
            .relative()
            .flex_shrink_0()
            .rounded(px(6.0))
            .child(bounds_probe)
            .child(controls)
            .when(self.customizing, |el| {
                el.child(customize_outline_overlay(
                    (0.0, 0.0, 0.0, 0.0),
                    6.0,
                    item_customize_border,
                    !is_dragged,
                    is_dragged.then(|| customize_border.opacity(0.12)),
                ))
                .child(
                    div()
                        .id("chrome-window-controls-drag-shield")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor_grab()
                        .when(is_dragged, gpui::Styled::cursor_grabbing)
                        .on_mouse_down(gpui::MouseButton::Left, handlers.drag_start)
                        .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                        .on_mouse_up(gpui::MouseButton::Right, handlers.right_up),
                )
            });
        let slot = div()
            .flex_shrink_0()
            .pl(px(item_state.leading_gap))
            .child(wrap);
        Some(self.wrap_toolbar_item(item_state, slot.into_any_element(), ToolbarSlotFlex::Fixed))
    }

    pub(super) fn render_separator_item(
        &self,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;
        let line_color = self.window_ref.ui_palette().text_muted.opacity(0.35);
        let sep = build_separator_box(item_state.key.occurrence, self.scale_factor, line_color)
            .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
            .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
            .when(self.customizing, |el| {
                el.on_mouse_down(gpui::MouseButton::Left, handlers.drag_start)
                    .child(customize_outline_overlay(
                        (0.0, 0.0, 0.0, 0.0),
                        4.0,
                        item_customize_border,
                        !is_dragged,
                        Some(customize_border.opacity(if is_dragged { 0.14 } else { 0.06 })),
                    ))
            })
            .child(bounds_probe);
        let slot = div()
            .flex_shrink_0()
            .pl(px(item_state.leading_gap))
            .child(sep);
        self.wrap_toolbar_item(item_state, slot.into_any_element(), ToolbarSlotFlex::Fixed)
    }

    pub(super) fn render_spacer_item(
        &self,
        item_state: &ToolbarItemRenderState,
        is_flexible: bool,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;
        let icon_color = self.window_ref.ui_palette().text_muted.opacity(0.65);
        let id_prefix = if is_flexible {
            "nav-flexible-spacer"
        } else {
            "nav-spacer"
        };
        let mut spacer = div()
            .id((id_prefix, item_state.key.occurrence))
            .relative()
            .h(px(NAV_CONTROL_INNER_HEIGHT_PX + 10.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
            .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
            .when(self.customizing, |el| {
                el.on_mouse_down(gpui::MouseButton::Left, handlers.drag_start)
                    .child(customize_outline_overlay(
                        (0.0, 0.0, 0.0, 0.0),
                        6.0,
                        item_customize_border,
                        !is_dragged,
                        Some(customize_border.opacity(if is_dragged { 0.14 } else { 0.06 })),
                    ))
                    .when(is_flexible, |el| {
                        el.child(
                            div()
                                .text_color(icon_color)
                                .child(VectorIcon::new(IconGlyph::FlexibleSpacer).size(14.0)),
                        )
                    })
            })
            .child(bounds_probe);
        let (slot, flex) = if is_flexible {
            spacer = spacer.w_full().min_w(px(WINDOW_DRAG_HANDLE_MIN_WIDTH_PX));
            (
                div()
                    .w_full()
                    .min_w_0()
                    .pl(px(item_state.leading_gap))
                    .child(spacer),
                ToolbarSlotFlex::GrowFromMin {
                    weight: FLEXIBLE_SPACER_FLEX_WEIGHT,
                    min_width_px: WINDOW_DRAG_HANDLE_MIN_WIDTH_PX + item_state.leading_gap,
                },
            )
        } else {
            spacer = spacer.w(px(WINDOW_DRAG_HANDLE_MIN_WIDTH_PX));
            (
                div()
                    .flex_shrink_0()
                    .pl(px(item_state.leading_gap))
                    .child(spacer),
                ToolbarSlotFlex::Fixed,
            )
        };
        self.wrap_toolbar_item(item_state, slot.into_any_element(), flex)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::window) struct SeparatorDeviceMetrics {
    pub(in crate::window) box_width: i32,
    pub(in crate::window) box_height: i32,
    pub(in crate::window) line_width: i32,
    pub(in crate::window) line_height: i32,
    pub(in crate::window) horizontal_pad: i32,
    pub(in crate::window) vertical_pad: i32,
}

pub(in crate::window) fn compute_separator_device_metrics(
    control_height_logical: f32,
    scale_factor: f32,
) -> SeparatorDeviceMetrics {
    let sf = sanitize_scale_factor(scale_factor);
    let line_width = vetra_core::num::f32_to_i32(gpui_round_to_device_px(1.0, sf)).max(1);
    let horizontal_pad = vetra_core::num::f32_to_i32(gpui_round_to_device_px(4.0, sf)).max(1);
    let box_width = 2 * horizontal_pad + line_width;
    let control_height_px =
        vetra_core::num::f32_to_i32(gpui_round_to_device_px(control_height_logical, sf)).max(6);
    let vertical_pad = vetra_core::num::f32_to_i32(gpui_round_to_device_px(5.0, sf)).max(1);
    let line_height = (control_height_px - 2 * vertical_pad).max(2);
    let box_height = 2 * vertical_pad + line_height;
    SeparatorDeviceMetrics {
        box_width,
        box_height,
        line_width,
        line_height,
        horizontal_pad,
        vertical_pad,
    }
}

pub(in crate::window) fn build_separator_box(
    occurrence: usize,
    scale_factor: f32,
    line_color: Hsla,
) -> gpui::Stateful<gpui::Div> {
    let sf = sanitize_scale_factor(scale_factor);
    let m = compute_separator_device_metrics(NAV_CONTROL_INNER_HEIGHT_PX + 10.0, sf);
    let to_logical = |dev: i32| px(vetra_core::num::i32_to_f32(dev) / sf);

    let line = div()
        .id(("nav-separator-line", occurrence))
        .w(to_logical(m.line_width))
        .h(to_logical(m.line_height))
        .bg(line_color);
    #[cfg(test)]
    let line = {
        let sel = format!("nav-separator-line-{occurrence}");
        line.debug_selector(move || sel.clone())
    };
    div()
        .id(("nav-separator", occurrence))
        .relative()
        .w(to_logical(m.box_width))
        .h(to_logical(m.box_height))
        .pl(to_logical(m.horizontal_pad))
        .pt(to_logical(m.vertical_pad))
        .rounded(px(4.0))
        .flex()
        .items_start()
        .justify_start()
        .child(line)
}
