mod address_bar;
mod tab_strip;
mod toolbar_items;
mod window_controls;

#[cfg(test)]
pub(super) use window_controls::resolve_frozen_badge_snapshot;
#[cfg(test)]
pub(super) use window_controls::{
    ADDRESS_INLINE_PILL_HEIGHT_PX, WINDOW_CONTROL_PILL_WIDTH_PX, window_control_pill_margins,
};

use super::*;

pub(super) struct ToolbarItemRenderState {
    pub(super) key: ToolbarItemKey,
    pub(super) item_idx: usize,
    pub(super) is_dragged: bool,
    pub(super) visual_dx: f32,
    pub(super) visual_opacity: f32,
    pub(super) item_customize_border: Hsla,
    pub(super) leading_gap: f32,
    pub(super) item_visible: bool,
}

pub(super) type ChromeMouseDownHandler =
    Box<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static>;
pub(super) type ChromeMouseUpHandler =
    Box<dyn Fn(&gpui::MouseUpEvent, &mut Window, &mut App) + 'static>;

pub(super) struct ToolbarCustomizeHandlers {
    pub(super) drag_start: ChromeMouseDownHandler,
    pub(super) right_down: ChromeMouseDownHandler,
    pub(super) right_up: ChromeMouseUpHandler,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "render context aggregates independent navigation, customize, and motion flags"
)]
pub(super) struct ChromePanelRenderCtx<'a> {
    pub(super) window_ref: &'a VetraWindow,
    pub(super) panel: ChromePanel,
    pub(super) bar_style: vetra_core::style::StyleDeclaration,
    pub(super) nav_btn_style: ResolvedInteractiveStyle,
    pub(super) btn_hover_spring: Option<gpui::SpringConfig>,
    pub(super) btn_active_spring: Option<gpui::SpringConfig>,
    pub(super) input_style: ResolvedInteractiveStyle,
    pub(super) input_hover_spring: Option<gpui::SpringConfig>,
    pub(super) input_active_spring: Option<gpui::SpringConfig>,
    pub(super) menu_inactive_style: ResolvedInteractiveStyle,
    pub(super) menu_active_style: ResolvedInteractiveStyle,
    pub(super) customizing: bool,
    pub(super) elapsed_secs: f32,
    pub(super) active_drag: Option<ToolbarDragState>,
    pub(super) customize_border: Hsla,
    pub(super) customize_drag_border: Hsla,
    pub(super) active_tab_id: Option<TabId>,
    pub(super) active_web_tab_id: Option<TabId>,
    pub(super) can_go_back: bool,
    pub(super) can_go_forward: bool,
    pub(super) show_back: bool,
    pub(super) show_forward: bool,
    pub(super) bar_gap_px: f32,
    pub(super) scale_factor: f32,
    pub(super) now: Instant,
    pub(super) reduce_motion: bool,
}

impl<'a> ChromePanelRenderCtx<'a> {
    fn new(
        window_ref: &'a VetraWindow,
        panel: ChromePanel,
        scale_factor: f32,
        now: Instant,
        reduce_motion: bool,
    ) -> Self {
        let selector = if panel == ChromePanel::TabBar {
            "tab-bar"
        } else {
            "url-bar"
        };
        let bar_style = window_ref.resolve_chrome_style(Some(selector), &[]);
        let nav_btn_style = window_ref.resolve_chrome_interactive(None, &["nav-btn"]);
        let (btn_hover_spring, btn_active_spring) = resolve_css_motion_springs(&nav_btn_style.base);
        let input_style = window_ref.resolve_chrome_interactive(Some("address-input"), &[]);
        let (input_hover_spring, input_active_spring) =
            resolve_css_motion_springs(&input_style.base);
        let customizing = window_ref.toolbar.customize_active;
        let elapsed_secs = window_ref
            .toolbar
            .customize_started_at
            .map_or(0.0, |start| {
                now.saturating_duration_since(start).as_secs_f32()
            });
        let active_tab = window_ref.state.active_tab();
        let active_tab_id = active_tab.map(|t| t.id);
        let active_web_tab_id = active_tab
            .filter(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
            .map(|t| t.id);
        let can_go_back = active_tab.is_some_and(|t| t.can_go_back);
        let can_go_forward = active_tab.is_some_and(|t| t.can_go_forward);
        let show_back = customizing
            || should_show_nav_button(can_go_back, window_ref.settings.hide_back_when_empty);
        let show_forward = customizing
            || should_show_nav_button(can_go_forward, window_ref.settings.hide_forward_when_empty);
        let bar_gap_px = bar_style.gap.unwrap_or(6.0).max(0.0);
        let menu_inactive_style =
            window_ref.resolve_chrome_interactive(Some("nav-menu"), &["nav-btn"]);
        let menu_active_style =
            window_ref.resolve_chrome_interactive(Some("nav-menu"), &["nav-btn", "active"]);

        Self {
            window_ref,
            panel,
            bar_style,
            nav_btn_style,
            btn_hover_spring,
            btn_active_spring,
            input_style,
            input_hover_spring,
            input_active_spring,
            menu_inactive_style,
            menu_active_style,
            customizing,
            elapsed_secs,
            active_drag: window_ref.toolbar.drag,
            customize_border: rgba(0x60_a5_fa_ff).into(),
            customize_drag_border: rgba(0x93_c5_fd_ff).into(),
            active_tab_id,
            active_web_tab_id,
            can_go_back,
            can_go_forward,
            show_back,
            show_forward,
            bar_gap_px,
            scale_factor,
            now,
            reduce_motion,
        }
    }

    pub(super) fn make_bounds_probe(
        &self,
        key: ToolbarItemKey,
        applied_offset_x: f32,
        extra_slot: Option<Rc<RefCell<Option<Bounds<Pixels>>>>>,
    ) -> impl IntoElement + use<> {
        let item_slot = self.window_ref.toolbar.item_bounds.get(&key).cloned();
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
    }

    pub(super) fn make_toolbar_drag_handlers(
        &self,
        item_idx: usize,
        cx: &mut Context<VetraWindow>,
    ) -> ToolbarCustomizeHandlers {
        let current_panel = self.panel;
        let drag_start = Box::new(cx.listener(
            move |this, event: &gpui::MouseDownEvent, _window, cx| {
                this.begin_toolbar_drag(current_panel, item_idx, f32::from(event.position.x), cx);
                cx.stop_propagation();
            },
        ));
        let right_down = Box::new(cx.listener(
            |this, _event: &gpui::MouseDownEvent, _window, cx| {
                this.toolbar.right_pressed_toolbar = true;
                cx.stop_propagation();
            },
        ));
        let right_up = Box::new(cx.listener(
            move |this, event: &gpui::MouseUpEvent, window, cx| {
                if this.toolbar.right_pressed_toolbar {
                    this.toolbar.right_pressed_toolbar = false;
                    this.open_toolbar_context_menu(
                        event.position,
                        Some((current_panel, item_idx)),
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                }
            },
        ));
        ToolbarCustomizeHandlers {
            drag_start,
            right_down,
            right_up,
        }
    }

    pub(super) fn wrap_toolbar_item(
        &self,
        item_state: &ToolbarItemRenderState,
        el: AnyElement,
        is_flex_grow: bool,
    ) -> AnyElement {
        let mut inner = div().relative().left(px(item_state.visual_dx));
        if is_flex_grow {
            inner = inner.w_full();
        }
        if item_state.is_dragged {
            inner = inner.opacity(0.22).cursor_grabbing();
        } else {
            if item_state.visual_opacity < 0.999 {
                inner = inner.opacity(item_state.visual_opacity);
            }
            if self.customizing {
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
    }

    fn compute_item_state(
        &self,
        item_idx: usize,
        key: ToolbarItemKey,
        any_visible_before: bool,
        cx: &Context<VetraWindow>,
    ) -> ToolbarItemRenderState {
        let is_dragged = self
            .active_drag
            .is_some_and(|d| d.dragging && d.panel == self.panel && d.index == item_idx)
            || self
                .window_ref
                .toolbar
                .palette_drag
                .and_then(|d| d.placed)
                .is_some_and(|(p, idx)| p == self.panel && idx == item_idx);
        let visual_dx = if is_dragged {
            0.0
        } else {
            self.window_ref
                .toolbar
                .slide_offsets
                .get(&key)
                .map_or(0.0, |s| s.x)
        };
        let visual_opacity = if is_dragged {
            1.0
        } else {
            self.window_ref
                .toolbar
                .item_fade_in
                .get(&key)
                .map_or(1.0, |&started| {
                    toolbar_crossfade_progress(started, self.now, self.reduce_motion)
                })
        };
        let customize_pulse = if self.customizing && !is_dragged {
            toolbar_customize_pulse(self.elapsed_secs, self.reduce_motion)
        } else {
            1.0
        };
        let item_customize_border = if is_dragged {
            self.customize_drag_border.opacity(0.65)
        } else {
            self.customize_border.opacity(0.42 + 0.44 * customize_pulse)
        };
        let item_visible = match key.item {
            ToolbarItem::Back => self.show_back,
            ToolbarItem::Forward => self.show_forward,
            ToolbarItem::Downloads => self.window_ref.should_show_downloads_button(cx),
            ToolbarItem::TabStrip
            | ToolbarItem::Reload
            | ToolbarItem::AddressBar
            | ToolbarItem::History
            | ToolbarItem::Menu
            | ToolbarItem::Spacer => true,
        };
        ToolbarItemRenderState {
            key,
            item_idx,
            is_dragged,
            visual_dx,
            visual_opacity,
            item_customize_border,
            leading_gap: if any_visible_before {
                self.bar_gap_px
            } else {
                0.0
            },
            item_visible,
        }
    }

    fn resolve_reload_state(&self) -> (bool, ReloadIconAnim) {
        let is_stop = active_tab_shows_stop_button(self.window_ref.state.active_tab());
        if self
            .window_ref
            .chrome_metrics
            .reload_btn_was_stop
            .replace(is_stop)
            != is_stop
        {
            let next_nonce = self
                .window_ref
                .chrome_metrics
                .reload_btn_swap_nonce
                .get()
                .wrapping_add(1);
            self.window_ref
                .chrome_metrics
                .reload_btn_swap_nonce
                .set(next_nonce);
            self.window_ref.chrome_metrics.reload_last_anim.set(
                if self.window_ref.settings.animations {
                    ReloadIconAnim::Swap {
                        nonce: next_nonce,
                        to_stop: is_stop,
                    }
                } else {
                    ReloadIconAnim::None
                },
            );
        }
        let reload_anim = if self.window_ref.settings.animations {
            self.window_ref.chrome_metrics.reload_last_anim.get()
        } else {
            ReloadIconAnim::None
        };
        (is_stop, reload_anim)
    }

    fn apply_chrome_bar_interaction(
        &self,
        mut chrome_bar: gpui::Stateful<gpui::Div>,
        controls_side: Option<WindowControlsSide>,
        cx: &mut Context<VetraWindow>,
    ) -> (gpui::Stateful<gpui::Div>, Option<gpui::Div>) {
        let is_tab_bar = self.panel == ChromePanel::TabBar;
        let bar_border_insets = style_border_widths(&self.bar_style);
        let bar_radius = self.bar_style.border_radius.unwrap_or(0.0);
        if self.customizing {
            let pulse = toolbar_customize_pulse(self.elapsed_secs, self.reduce_motion);
            let is_dragging_bar = self
                .window_ref
                .toolbar
                .chrome_bar_drag
                .is_some_and(|d| d.bar_is_tab_bar == is_tab_bar);
            let bar_outline_color = if is_dragging_bar {
                self.customize_drag_border
            } else {
                self.customize_border.opacity(0.32 + 0.36 * pulse)
            };
            let outline = customize_outline_overlay(
                bar_border_insets,
                bar_radius,
                bar_outline_color,
                !is_dragging_bar,
                None,
            );
            chrome_bar = chrome_bar
                .border_color(gpui::transparent_black())
                .when(is_dragging_bar, |el| {
                    el.bg(self.customize_border.opacity(0.08)).cursor_grabbing()
                })
                .when(!is_dragging_bar, gpui::Styled::cursor_grab)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                        let y = f32::from(event.position.y);
                        this.toolbar.chrome_bar_drag = Some(ChromeBarDragState {
                            bar_is_tab_bar: is_tab_bar,
                            start_y: y,
                            current_y: y,
                            dirty: false,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            return (chrome_bar, Some(outline));
        }
        if !self.window_ref.startup_system_window_frame {
            let controls_h_slot = if is_tab_bar {
                self.window_ref
                    .chrome_metrics
                    .measured_tab_bar_height
                    .clone()
            } else {
                self.window_ref
                    .chrome_metrics
                    .measured_url_bar_height
                    .clone()
            };
            chrome_bar = chrome_bar.on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.visual_fullscreen() {
                        return;
                    }
                    if let Some(side) = controls_side {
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
        (chrome_bar, None)
    }

    pub(super) fn apply_customizing_button_chrome(
        el: gpui::Stateful<gpui::Div>,
        is_dragged: bool,
        customize_border: Hsla,
        handlers: ToolbarCustomizeHandlers,
    ) -> gpui::Stateful<gpui::Div> {
        let mut el = el.border_color(gpui::transparent_black());
        if is_dragged {
            el = el.bg(customize_border.opacity(0.12));
        }
        el.cursor_grab()
            .on_mouse_down(gpui::MouseButton::Left, handlers.drag_start)
            .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
            .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
    }

    pub(super) fn apply_customizing_button_overlays(
        el: gpui::Stateful<gpui::Div>,
        border_insets: (f32, f32, f32, f32),
        radius: f32,
        item_customize_border: Hsla,
        is_dragged: bool,
        badge_bg: Option<Hsla>,
    ) -> gpui::Stateful<gpui::Div> {
        let el = el.child(customize_outline_overlay(
            border_insets,
            radius,
            item_customize_border,
            !is_dragged,
            None,
        ));
        if let Some(bg) = badge_bg {
            el.child(customize_settings_badge_overlay(
                border_insets,
                item_customize_border,
                bg,
            ))
        } else {
            el
        }
    }

    fn build_bar_height_probe(&self, tab_bar_settled: bool) -> impl IntoElement {
        let is_tab_bar = self.panel == ChromePanel::TabBar;
        let bar_height_slot = if is_tab_bar {
            self.window_ref
                .chrome_metrics
                .measured_tab_bar_height
                .clone()
        } else {
            self.window_ref
                .chrome_metrics
                .measured_url_bar_height
                .clone()
        };
        let should_measure_height = !is_tab_bar || tab_bar_settled;
        canvas(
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
        .inset_0()
    }

    fn assemble_chrome_bar(
        &self,
        bar_items: Vec<AnyElement>,
        controls_side: Option<WindowControlsSide>,
        controls_reserve: Option<(WindowControlsSide, f32)>,
        tab_bar_settled: bool,
        cx: &mut Context<VetraWindow>,
    ) -> gpui::Stateful<gpui::Div> {
        let is_tab_bar = self.panel == ChromePanel::TabBar;
        let panel_items = self.window_ref.panel_items(self.panel);
        let bar_right_down = cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
            this.toolbar.right_pressed_toolbar = true;
            cx.stop_propagation();
        });
        let bar_right_up = cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
            if this.toolbar.right_pressed_toolbar {
                this.toolbar.right_pressed_toolbar = false;
                this.open_toolbar_context_menu(event.position, None, window, cx);
                cx.stop_propagation();
            }
        });
        let bar_id = if is_tab_bar { "tab-bar" } else { "url-bar" };
        let chrome_bar = apply_style(div().id(bar_id), &self.bar_style)
            .relative()
            .w_full()
            .gap(px(0.0))
            .items_center()
            .when(is_tab_bar, |el| {
                let url_bar_style = self.window_ref.resolve_chrome_style(Some("url-bar"), &[]);
                let (tab_pad_top, tab_pad_bottom) = resolve_tab_bar_vertical_padding(
                    self.bar_style.padding,
                    url_bar_style.padding,
                    self.window_ref.settings.tab_bar_above_url_bar,
                );
                el.pt(px(tab_pad_top))
                    .pb(px(tab_pad_bottom))
                    .overflow_hidden()
            })
            .when(self.customizing && panel_items.is_empty(), |el| {
                el.min_h(px(36.0))
            })
            .on_mouse_down(gpui::MouseButton::Right, bar_right_down)
            .on_mouse_up(gpui::MouseButton::Right, bar_right_up)
            .child(self.build_bar_height_probe(tab_bar_settled));
        let (mut chrome_bar, bar_customize_outline) =
            self.apply_chrome_bar_interaction(chrome_bar, controls_side, cx);
        chrome_bar = chrome_bar.children(bar_items);
        if let Some((side, reserve_px)) = controls_reserve {
            match side {
                WindowControlsSide::Right => {
                    let orig_pr = self.bar_style.padding.map_or(0.0, |p| p.right.max(0.0));
                    chrome_bar = chrome_bar.pr(px(orig_pr + reserve_px));
                }
                WindowControlsSide::Left => {
                    let orig_pl = self.bar_style.padding.map_or(0.0, |p| p.left.max(0.0));
                    chrome_bar = chrome_bar.pl(px(orig_pl + reserve_px));
                }
            }
        }
        if controls_side.is_some()
            && is_tab_bar
            && !panel_items.contains(&ToolbarItem::AddressBar)
            && !panel_items.contains(&ToolbarItem::TabStrip)
        {
            chrome_bar = chrome_bar.child(
                div()
                    .id("window-drag-area")
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full(),
            );
        }
        if let Some(outline) = bar_customize_outline {
            chrome_bar = chrome_bar.child(outline);
        }
        chrome_bar
    }
}

impl VetraWindow {
    #[expect(
        clippy::too_many_arguments,
        reason = "chrome panel renderer threads layout metrics, palette, and theme rules"
    )]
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
        let render_ctx = ChromePanelRenderCtx::new(self, panel, scale_factor, now, reduce_motion);
        let (is_stop, reload_anim) = render_ctx.resolve_reload_state();
        let panel_keys = self.global_panel_keys(panel);
        let mut bar_items: Vec<AnyElement> = Vec::with_capacity(panel_keys.len());
        let mut any_visible_before = false;

        for (item_idx, &key) in panel_keys.iter().enumerate() {
            if self.is_popup_window && key.item == ToolbarItem::Menu {
                continue;
            }
            let item_state = render_ctx.compute_item_state(item_idx, key, any_visible_before, cx);
            let built = match key.item {
                ToolbarItem::TabStrip => tab_strip_el
                    .take()
                    .map(|strip| render_ctx.render_tab_strip_slot(&item_state, strip, cx)),
                ToolbarItem::Back | ToolbarItem::Forward => {
                    Some(render_ctx.render_nav_history_button(&item_state, cx))
                }
                ToolbarItem::Reload => {
                    Some(render_ctx.render_reload_button(&item_state, is_stop, reload_anim, cx))
                }
                ToolbarItem::History => Some(render_ctx.render_history_button(&item_state, cx)),
                ToolbarItem::Downloads => Some(render_ctx.render_downloads_button(&item_state, cx)),
                ToolbarItem::Menu => Some(render_ctx.render_menu_button(&item_state, cx)),
                ToolbarItem::AddressBar => {
                    Some(render_ctx.render_address_bar_item(&item_state, window, cx))
                }
                ToolbarItem::Spacer => Some(render_ctx.render_spacer_item(&item_state, cx)),
            };
            if let Some(el) = built {
                bar_items.push(el);
                if item_state.item_visible {
                    any_visible_before = true;
                }
            }
        }

        render_ctx.assemble_chrome_bar(
            bar_items,
            controls_side,
            controls_reserve,
            tab_bar_settled,
            cx,
        )
    }
}
