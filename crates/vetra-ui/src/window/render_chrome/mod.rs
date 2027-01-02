mod address_bar;
mod bookmarks_bar;
mod side_panel;
mod tab_strip;
mod toolbar_items;
mod vertical_tab_motion;
mod vertical_tab_strip;
mod window_controls;

pub(in crate::window) use side_panel::{
    SIDE_PANEL_ADDRESS_MIN_WIDTH_PX, SIDE_PANEL_COLLAPSED_WIDTH_PX,
    SIDE_PANEL_RESIZE_HANDLE_WIDTH_PX, SidePanelRow, pack_side_panel_rows,
};
#[cfg(test)]
pub(super) use toolbar_items::{build_separator_box, compute_separator_device_metrics};
pub(in crate::window) use vertical_tab_motion::{
    VerticalTabReflowState, compute_vertical_tab_resting_rects,
};
pub(in crate::window) use vertical_tab_strip::{
    VERTICAL_TAB_ROW_HEIGHT_PX, VerticalTabStripRenderOptions,
};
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
    pub(super) fill_width: bool,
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
    pub(super) is_vertical: bool,
    pub(super) side_collapsed: bool,
    pub(super) side_expand_phase: f32,
    pub(super) side_panel_width_px: f32,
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
    pub(super) has_flexible_spacer: bool,
    pub(super) scale_factor: f32,
    pub(super) now: Instant,
    pub(super) reduce_motion: bool,
}

pub(in crate::window) const fn panel_allows_window_drag_and_zoom(
    edge: PanelEdge,
    is_topmost_visible_panel: bool,
    has_window_controls: bool,
) -> bool {
    !edge.is_vertical() && (is_topmost_visible_panel || has_window_controls)
}

fn point_in_window_controls_top_strip(
    pos: Point<Pixels>,
    controls_bounds: Option<Bounds<Pixels>>,
) -> bool {
    let Some(cb) = controls_bounds else {
        return false;
    };
    let x = f32::from(pos.x);
    let y = f32::from(pos.y);
    let left = f32::from(cb.origin.x);
    let right = f32::from(cb.origin.x + cb.size.width);
    let bottom = f32::from(cb.origin.y + cb.size.height);
    y >= 0.0 && y <= bottom && x >= left && x <= right
}

pub(in crate::window) const FLEXIBLE_SPACER_FLEX_WEIGHT: f32 = 1.0;
pub(in crate::window) const ADDRESS_BAR_FLEX_WEIGHT: f32 = 4.0;
pub(in crate::window) const TAB_STRIP_FLEX_WEIGHT: f32 = 4.0;
pub(in crate::window) const ADDRESS_BAR_MIN_WIDTH_PX: f32 = 200.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::window) enum ToolbarSlotFlex {
    Fixed,
    EqualShare,
    Grow { weight: f32, min_width_px: f32 },
    Preferred { basis_px: f32, min_width_px: f32 },
    GrowFromMin { weight: f32, min_width_px: f32 },
}

impl<'a> ChromePanelRenderCtx<'a> {
    fn new(
        window_ref: &'a VetraWindow,
        panel: ChromePanel,
        options: &ChromePanelRenderOptions,
    ) -> Self {
        let side_panel_width_px = options.side_panel_width_px;
        let side_collapsed = options.side_collapsed;
        let side_expand_phase = options.side_expand_phase;
        let scale_factor = options.scale_factor;
        let now = options.now;
        let reduce_motion = options.reduce_motion;
        let panel_cfg = window_ref.settings.panels.get(panel);
        let panel_id = panel_cfg.map_or("panel", |p| p.id.as_str());
        let edge = panel_cfg.map_or(PanelEdge::Top, |p| p.edge);
        let is_vertical = edge.is_vertical();
        let resolved_side_w = side_panel_width_px.unwrap_or_else(|| {
            panel_cfg.map_or(f32::from(vetra_core::SIDE_PANEL_DEFAULT_WIDTH_PX), |p| {
                f32::from(p.resolved_width_px())
            })
        });
        let bar_style = window_ref.resolve_chrome_style(Some(panel_id), &["panel"]);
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
        let has_flexible_spacer = window_ref
            .settings
            .panels
            .get(panel)
            .is_some_and(|p| p.items.contains(&ToolbarItem::FlexibleSpacer));
        let menu_inactive_style =
            window_ref.resolve_chrome_interactive(Some("nav-menu"), &["nav-btn"]);
        let menu_active_style =
            window_ref.resolve_chrome_interactive(Some("nav-menu"), &["nav-btn", "active"]);

        Self {
            window_ref,
            panel,
            is_vertical,
            side_collapsed,
            side_expand_phase,
            side_panel_width_px: resolved_side_w,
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
            has_flexible_spacer,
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
                        Some((current_panel, Some(item_idx))),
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
        flex: ToolbarSlotFlex,
    ) -> AnyElement {
        let mut inner = div().relative().left(px(item_state.visual_dx));
        let is_grow = !matches!(flex, ToolbarSlotFlex::Fixed);
        if is_grow {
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
        let slot = match flex {
            ToolbarSlotFlex::Fixed => div().flex_shrink_0(),
            ToolbarSlotFlex::EqualShare => div().flex_1().min_w_0(),
            ToolbarSlotFlex::Grow {
                weight,
                min_width_px,
            } => div()
                .flex_grow(weight)
                .flex_shrink_0()
                .flex_basis(px(0.0))
                .min_w(px(min_width_px)),
            ToolbarSlotFlex::Preferred {
                basis_px,
                min_width_px,
            } => div()
                .flex_grow_0()
                .flex_shrink_1()
                .flex_basis(px(basis_px))
                .min_w(px(min_width_px)),
            ToolbarSlotFlex::GrowFromMin {
                weight,
                min_width_px,
            } => div()
                .flex_grow(weight)
                .flex_shrink_0()
                .flex_basis(px(min_width_px))
                .min_w(px(min_width_px)),
        };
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
            ToolbarItem::BookmarksBar => self.window_ref.is_bookmarks_bar_currently_visible(),
            ToolbarItem::WindowControls => !self.window_ref.startup_system_window_frame,
            ToolbarItem::TabStrip
            | ToolbarItem::Reload
            | ToolbarItem::AddressBar
            | ToolbarItem::Extensions
            | ToolbarItem::History
            | ToolbarItem::Menu
            | ToolbarItem::Separator
            | ToolbarItem::Spacer
            | ToolbarItem::FlexibleSpacer => true,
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
            fill_width: false,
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

    pub(in crate::window) const fn should_render_panel_customize_outline(
        customizing: bool,
        is_empty: bool,
    ) -> bool {
        customizing && is_empty
    }

    fn apply_chrome_bar_interaction(
        &self,
        mut chrome_bar: gpui::Stateful<gpui::Div>,
        is_empty: bool,
        allows_drag_and_zoom: bool,
        cx: &mut Context<VetraWindow>,
    ) -> (gpui::Stateful<gpui::Div>, Option<gpui::Div>) {
        let bar_border_insets = style_border_widths(&self.bar_style);
        let bar_radius = self.bar_style.border_radius.unwrap_or(0.0);
        if self.customizing {
            if Self::should_render_panel_customize_outline(true, is_empty) {
                let pulse = toolbar_customize_pulse(self.elapsed_secs, self.reduce_motion);
                let bar_outline_color = self.customize_border.opacity(0.32 + 0.36 * pulse);
                let outline = customize_outline_overlay(
                    bar_border_insets,
                    bar_radius,
                    bar_outline_color,
                    true,
                    None,
                );
                chrome_bar = chrome_bar.border_color(gpui::transparent_black());
                return (chrome_bar, Some(outline));
            }
            return (chrome_bar, None);
        }
        if !self.window_ref.startup_system_window_frame && allows_drag_and_zoom {
            chrome_bar = chrome_bar.on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.is_any_popup_menu_open(cx) {
                        this.dismiss_all_popup_menus(cx);
                        cx.stop_propagation();
                        return;
                    }
                    if this.visual_fullscreen() {
                        return;
                    }
                    if point_in_window_controls_top_strip(
                        event.position,
                        *this.chrome_metrics.window_controls_bounds.borrow(),
                    ) {
                        return;
                    }
                    if event.click_count == 2 {
                        toggle_window_maximized(this.window_hwnd.load(Ordering::Relaxed), window);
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

    fn build_bar_height_probe(
        &self,
        panel_id: &str,
        panel_settled: bool,
        is_empty: bool,
    ) -> impl IntoElement {
        let bar_height_slot = self
            .window_ref
            .chrome_metrics
            .panel_heights
            .get(panel_id)
            .cloned();
        let panel_bounds_slot = self.window_ref.toolbar.panel_bounds.get(panel_id).cloned();
        let legacy_tab_height = (panel_id == "tab-bar").then(|| {
            self.window_ref
                .chrome_metrics
                .measured_tab_bar_height
                .clone()
        });
        let legacy_url_height = (panel_id == "url-bar").then(|| {
            self.window_ref
                .chrome_metrics
                .measured_url_bar_height
                .clone()
        });
        canvas(
            move |bounds, _window, _cx| {
                if let Some(ref b_slot) = panel_bounds_slot {
                    *b_slot.borrow_mut() = Some(bounds);
                }
                if panel_settled && !is_empty {
                    let h = f32::from(bounds.size.height);
                    if h > 4.0 {
                        if let Some(ref slot) = bar_height_slot {
                            slot.set(h);
                        }
                        if let Some(ref slot) = legacy_tab_height {
                            slot.set(h);
                        }
                        if let Some(ref slot) = legacy_url_height {
                            slot.set(h);
                        }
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
        panel_id: &str,
        bar_items: Vec<AnyElement>,
        panel_settled: bool,
        is_topmost_visible_panel: bool,
        cx: &mut Context<VetraWindow>,
    ) -> gpui::Stateful<gpui::Div> {
        let current_panel = self.panel;
        let panel_cfg = self.window_ref.settings.panels.get(self.panel);
        let panel_edge = panel_cfg.map_or(PanelEdge::Top, |p| p.edge);
        let panel_items = self.window_ref.panel_items(self.panel);
        let is_empty = panel_items.is_empty();
        let allows_drag_and_zoom = panel_allows_window_drag_and_zoom(
            panel_edge,
            is_topmost_visible_panel,
            panel_items.contains(&ToolbarItem::WindowControls),
        );
        let empty_min_h = self
            .window_ref
            .chrome_metrics
            .panel_heights
            .get(panel_id)
            .map_or(DEFAULT_URL_BAR_HEIGHT_PX, |c| c.get())
            .max(DEFAULT_URL_BAR_HEIGHT_PX);
        let bar_right_down = cx.listener(|this, _event: &gpui::MouseDownEvent, _window, cx| {
            this.toolbar.right_pressed_toolbar = true;
            cx.stop_propagation();
        });
        let bar_right_up = cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
            if this.toolbar.right_pressed_toolbar {
                this.toolbar.right_pressed_toolbar = false;
                this.open_toolbar_context_menu(
                    event.position,
                    Some((current_panel, None)),
                    window,
                    cx,
                );
                cx.stop_propagation();
            }
        });
        let bar_id = gpui::ElementId::Name(SharedString::from(panel_id.to_string()));
        let mut chrome_bar = apply_style(div().id(bar_id), &self.bar_style).relative();
        if self.is_vertical {
            chrome_bar = chrome_bar
                .flex()
                .flex_col()
                .w(px(self.side_panel_width_px))
                .h_full()
                .gap(px(self.bar_gap_px))
                .items_stretch()
                .overflow_hidden();
        } else {
            chrome_bar = chrome_bar
                .w_full()
                .gap(px(0.0))
                .items_center()
                .overflow_hidden()
                .when(self.customizing && is_empty, |el| el.min_h(px(empty_min_h)));
        }
        chrome_bar = chrome_bar
            .on_mouse_down(gpui::MouseButton::Right, bar_right_down)
            .on_mouse_up(gpui::MouseButton::Right, bar_right_up)
            .child(self.build_bar_height_probe(panel_id, panel_settled, is_empty));
        let (mut chrome_bar, bar_customize_outline) =
            self.apply_chrome_bar_interaction(chrome_bar, is_empty, allows_drag_and_zoom, cx);
        chrome_bar = chrome_bar.children(bar_items);
        if let Some(outline) = bar_customize_outline {
            chrome_bar = chrome_bar.child(outline);
        }
        chrome_bar
    }
}

struct PanelRenderFrame {
    panel_len: usize,
    is_topmost_visible_panel: bool,
    is_stop: bool,
    reload_anim: ReloadIconAnim,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "bundles independent panel render flags and timing parameters"
)]
pub(in crate::window) struct ChromePanelRenderOptions {
    pub(in crate::window) is_topmost_visible_panel: bool,
    pub(in crate::window) panel_settled: bool,
    pub(in crate::window) side_panel_width_px: Option<f32>,
    pub(in crate::window) side_collapsed: bool,
    pub(in crate::window) side_expand_phase: f32,
    pub(in crate::window) scale_factor: f32,
    pub(in crate::window) now: Instant,
    pub(in crate::window) reduce_motion: bool,
}

impl ChromePanelRenderCtx<'_> {
    fn render_single_panel_item(
        &self,
        item_state: &ToolbarItemRenderState,
        frame: &PanelRenderFrame,
        tab_strip_el: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> Option<AnyElement> {
        match item_state.key.item {
            ToolbarItem::TabStrip => tab_strip_el
                .take()
                .map(|strip| self.render_tab_strip_slot(item_state, strip, cx)),
            ToolbarItem::Back | ToolbarItem::Forward => {
                Some(self.render_nav_history_button(item_state, cx))
            }
            ToolbarItem::Reload => {
                Some(self.render_reload_button(item_state, frame.is_stop, frame.reload_anim, cx))
            }
            ToolbarItem::History => Some(self.render_history_button(item_state, cx)),
            ToolbarItem::Extensions => Some(self.render_extensions_widget(item_state, cx)),
            ToolbarItem::Downloads => Some(self.render_downloads_button(item_state, cx)),
            ToolbarItem::Menu => Some(self.render_menu_button(item_state, cx)),
            ToolbarItem::AddressBar => Some(self.render_address_bar_item(item_state, window, cx)),
            ToolbarItem::BookmarksBar => {
                Some(self.render_bookmarks_bar_item(item_state, window, cx))
            }
            ToolbarItem::WindowControls => self.render_window_controls_item(
                item_state,
                frame.panel_len,
                frame.is_topmost_visible_panel,
                window,
                cx,
            ),
            ToolbarItem::Separator => Some(if self.is_vertical {
                self.render_vertical_separator_item(item_state, cx)
            } else {
                self.render_separator_item(item_state, cx)
            }),
            ToolbarItem::Spacer => Some(if self.is_vertical {
                self.render_vertical_spacer_item(item_state, false, cx)
            } else {
                self.render_spacer_item(item_state, false, cx)
            }),
            ToolbarItem::FlexibleSpacer => Some(if self.is_vertical {
                self.render_vertical_spacer_item(item_state, true, cx)
            } else {
                self.render_spacer_item(item_state, true, cx)
            }),
        }
    }

    fn render_vertical_inline_row(
        &self,
        panel_keys: &[ToolbarItemKey],
        indices: Vec<usize>,
        fill_width: bool,
        frame: &PanelRenderFrame,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let mut row_div = div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(0.0));
        let mut no_strip = None;
        for (pos, idx) in indices.into_iter().enumerate() {
            let mut st = self.compute_item_state(idx, panel_keys[idx], pos > 0, cx);
            st.fill_width = fill_width;
            if let Some(el) = self.render_single_panel_item(&st, frame, &mut no_strip, window, cx) {
                row_div = row_div.child(el);
            }
        }
        row_div.into_any_element()
    }

    fn nav_button_row_height_px(&self) -> f32 {
        match self.nav_btn_style.base.height {
            Some(vetra_core::style::Length::Px(h)) => h.max(1.0),
            _ => {
                style_vertical_pad_and_border(&self.nav_btn_style.base)
                    + NAV_CONTROL_INNER_HEIGHT_PX
            }
        }
    }

    fn is_side_panel_mid_expand(&self) -> bool {
        !self.reduce_motion && self.side_expand_phase > 0.001 && self.side_expand_phase < 0.999
    }

    fn side_panel_avail_width_px(&self) -> f32 {
        (self.side_panel_width_px - style_horizontal_pad_and_border(&self.bar_style)).max(24.0)
    }

    fn flush_vertical_button_rows(
        &self,
        pending_rows: &mut Vec<Vec<usize>>,
        panel_keys: &[ToolbarItemKey],
        frame: &PanelRenderFrame,
        out: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) {
        if pending_rows.is_empty() {
            return;
        }
        let total_buttons: usize = pending_rows.iter().map(Vec::len).sum();
        if self.is_side_panel_mid_expand()
            && total_buttons > 1
            && pending_rows.len() < total_buttons
        {
            let row_counts: Vec<usize> = pending_rows.iter().map(Vec::len).collect();
            let row_h = self.nav_button_row_height_px();
            let glide = vertical_tab_motion::compute_vertical_grid_glide_layout(
                vertical_tab_motion::VerticalGridGlideInput {
                    row_counts: &row_counts,
                    avail_w: self.side_panel_avail_width_px(),
                    row_h,
                    gap_px: self.bar_gap_px,
                    expand_phase: self.side_expand_phase,
                    scale_factor: self.scale_factor,
                },
            );
            let mut no_strip = None;
            let mut positioned = Vec::with_capacity(total_buttons);
            for (idx, &slot) in pending_rows
                .iter()
                .flat_map(|row| row.iter().copied())
                .zip(glide.tiles.iter())
            {
                let mut st = self.compute_item_state(idx, panel_keys[idx], false, cx);
                st.fill_width = true;
                if let Some(el) =
                    self.render_single_panel_item(&st, frame, &mut no_strip, window, cx)
                {
                    positioned.push((slot, el));
                }
            }
            out.push(vertical_tab_motion::render_vertical_glide_container(
                glide.container_height_px,
                row_h,
                positioned,
            ));
            pending_rows.clear();
            return;
        }
        for indices in pending_rows.drain(..) {
            out.push(self.render_vertical_inline_row(panel_keys, indices, true, frame, window, cx));
        }
    }

    fn resolve_vertical_panel_rows(
        &self,
        items: &[ToolbarItem],
        visible: &[bool],
    ) -> Vec<SidePanelRow> {
        let pad_x = style_horizontal_pad_and_border(&self.bar_style);
        let current_avail_w = (self.side_panel_width_px - pad_x).max(24.0);
        if self.is_side_panel_mid_expand() {
            let expanded_panel_w = self
                .window_ref
                .settings
                .panels
                .get(self.panel)
                .map_or(self.side_panel_width_px, |p| {
                    f32::from(p.resolved_width_px())
                });
            let expanded_avail_w = (expanded_panel_w - pad_x).max(24.0);
            pack_side_panel_rows(items, visible, expanded_avail_w, self.bar_gap_px, false)
        } else {
            pack_side_panel_rows(
                items,
                visible,
                current_avail_w,
                self.bar_gap_px,
                self.side_collapsed,
            )
        }
    }

    fn render_vertical_address_row(
        &self,
        panel_keys: &[ToolbarItemKey],
        indices: Vec<usize>,
        frame: &PanelRenderFrame,
        out: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) {
        if self.is_side_panel_mid_expand() && self.side_collapsed && indices.len() > 1 {
            for idx in indices {
                out.push(self.render_vertical_inline_row(
                    panel_keys,
                    vec![idx],
                    true,
                    frame,
                    window,
                    cx,
                ));
            }
        } else {
            out.push(
                self.render_vertical_inline_row(panel_keys, indices, false, frame, window, cx),
            );
        }
    }

    fn build_vertical_panel_rows(
        &self,
        panel_keys: &[ToolbarItemKey],
        frame: &PanelRenderFrame,
        tab_strip_el: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<VetraWindow>,
    ) -> Vec<AnyElement> {
        let items: Vec<ToolbarItem> = panel_keys.iter().map(|k| k.item).collect();
        let states: Vec<ToolbarItemRenderState> = panel_keys
            .iter()
            .enumerate()
            .map(|(idx, &key)| {
                let mut st = self.compute_item_state(idx, key, false, cx);
                if self.window_ref.is_popup_window && key.item == ToolbarItem::Menu {
                    st.item_visible = false;
                }
                st
            })
            .collect();
        let visible: Vec<bool> = states.iter().map(|s| s.item_visible).collect();
        let rows = self.resolve_vertical_panel_rows(&items, &visible);
        let mut out = Vec::with_capacity(rows.len());
        let mut pending_button_rows: Vec<Vec<usize>> = Vec::new();

        for row in rows {
            if let SidePanelRow::ButtonRow(indices) = row {
                pending_button_rows.push(indices);
                continue;
            }
            self.flush_vertical_button_rows(
                &mut pending_button_rows,
                panel_keys,
                frame,
                &mut out,
                window,
                cx,
            );
            match row {
                SidePanelRow::TabStrip(idx) => {
                    if let Some(el) =
                        self.render_single_panel_item(&states[idx], frame, tab_strip_el, window, cx)
                    {
                        out.push(
                            div()
                                .w_full()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .child(el)
                                .into_any_element(),
                        );
                    }
                }
                SidePanelRow::BookmarksBar(idx) => {
                    if let Some(el) =
                        self.render_single_panel_item(&states[idx], frame, tab_strip_el, window, cx)
                    {
                        let dedicated = !items.iter().any(|it| {
                            !matches!(
                                it,
                                ToolbarItem::BookmarksBar
                                    | ToolbarItem::Spacer
                                    | ToolbarItem::FlexibleSpacer
                                    | ToolbarItem::Separator
                            )
                        });
                        out.push(
                            div()
                                .w_full()
                                .when(dedicated, |d| d.flex_1().min_h_0())
                                .flex()
                                .flex_col()
                                .child(el)
                                .into_any_element(),
                        );
                    }
                }
                SidePanelRow::Separator(idx) => {
                    out.push(self.render_vertical_separator_item(&states[idx], cx));
                }
                SidePanelRow::Spacer { item_idx, flexible } => {
                    out.push(self.render_vertical_spacer_item(&states[item_idx], flexible, cx));
                }
                SidePanelRow::ButtonRow(_) => unreachable!(),
                SidePanelRow::AddressRow(indices) => {
                    self.render_vertical_address_row(
                        panel_keys, indices, frame, &mut out, window, cx,
                    );
                }
            }
        }
        self.flush_vertical_button_rows(
            &mut pending_button_rows,
            panel_keys,
            frame,
            &mut out,
            window,
            cx,
        );
        out
    }
}

impl VetraWindow {
    pub(super) fn render_chrome_panel(
        &self,
        panel: ChromePanel,
        mut tab_strip_el: Option<AnyElement>,
        options: &ChromePanelRenderOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let panel_id = self
            .settings
            .panels
            .get(panel)
            .map_or("panel", |p| p.id.as_str())
            .to_string();
        let render_ctx = ChromePanelRenderCtx::new(self, panel, options);
        let (is_stop, reload_anim) = render_ctx.resolve_reload_state();
        let panel_keys = self.global_panel_keys(panel);
        let frame = PanelRenderFrame {
            panel_len: panel_keys.len(),
            is_topmost_visible_panel: options.is_topmost_visible_panel,
            is_stop,
            reload_anim,
        };
        let bar_items = if render_ctx.is_vertical {
            render_ctx.build_vertical_panel_rows(&panel_keys, &frame, &mut tab_strip_el, window, cx)
        } else {
            let mut items: Vec<AnyElement> = Vec::with_capacity(panel_keys.len());
            let mut any_visible_before = false;
            for (item_idx, &key) in panel_keys.iter().enumerate() {
                if self.is_popup_window && key.item == ToolbarItem::Menu {
                    continue;
                }
                let item_state =
                    render_ctx.compute_item_state(item_idx, key, any_visible_before, cx);
                if let Some(el) = render_ctx.render_single_panel_item(
                    &item_state,
                    &frame,
                    &mut tab_strip_el,
                    window,
                    cx,
                ) {
                    items.push(el);
                    if item_state.item_visible {
                        any_visible_before = true;
                    }
                }
            }
            items
        };

        render_ctx.assemble_chrome_bar(
            &panel_id,
            bar_items,
            options.panel_settled,
            options.is_topmost_visible_panel,
            cx,
        )
    }
}
