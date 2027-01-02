use super::*;
use crate::widgets::{FLUENT_SCROLLBAR_THICKNESS_PX, VerticalScrollbar};

const VERTICAL_TAB_ROW_HEIGHT_PX: f32 = 34.0;

pub(in crate::window) struct VerticalTabStripRenderOptions<'a> {
    pub(in crate::window) panel_id: &'a str,
    pub(in crate::window) collapsed: bool,
    pub(in crate::window) expand_phase: f32,
    pub(in crate::window) scale_factor: f32,
    pub(in crate::window) now: Instant,
    pub(in crate::window) reduce_motion: bool,
}

/// Computes a single constant left padding for vertical tab rows so the favicon is centered
/// inside the collapsed rail (`SIDE_PANEL_COLLAPSED_WIDTH_PX`) and never shifts horizontally
/// while the panel expands or collapses.
fn vertical_tab_leading_pad_left_px(
    panel_horizontal_pad_px: f32,
    tab_border_horizontal_px: f32,
    scale_factor: f32,
) -> f32 {
    let collapsed_tab_inner_w =
        (super::SIDE_PANEL_COLLAPSED_WIDTH_PX - panel_horizontal_pad_px - tab_border_horizontal_px)
            .max(TAB_FAVICON_SIZE_PX);
    let centered = ((collapsed_tab_inner_w - TAB_FAVICON_SIZE_PX) * 0.5).max(0.0);
    snap_to_device_px(centered, sanitize_scale_factor(scale_factor))
}

fn style_vertical_tab_row(
    row: gpui::Stateful<gpui::Div>,
    collapsed: bool,
    leading_pad_left_px: f32,
) -> gpui::Stateful<gpui::Div> {
    row.pl(px(leading_pad_left_px))
        .when(collapsed, |el| el.pr(px(0.0)))
}

struct VerticalTabRenderCtx<'a> {
    window_ref: &'a VetraWindow,
    collapsed: bool,
    expand_phase: f32,
    panel_horizontal_pad_px: f32,
    scale_factor: f32,
    now: Instant,
    reduce_motion: bool,
}

impl VerticalTabRenderCtx<'_> {
    fn step_favicon_opacity(
        &self,
        tab_id: TabId,
        is_unloaded: bool,
        active_spring: Option<gpui::SpringConfig>,
        any_animating: &mut bool,
    ) -> f32 {
        if !self.window_ref.favicons.tab_favicons.contains_key(&tab_id) {
            return 1.0;
        }
        let mut map = self.window_ref.favicons.tab_favicon_opacity.borrow_mut();
        let entry = map
            .entry(tab_id)
            .or_insert_with(|| TabFaviconOpacityState::new_settled(is_unloaded, self.now));
        let (op, settled) = entry.step(is_unloaded, active_spring, self.now, self.reduce_motion);
        if !settled {
            *any_animating = true;
        }
        op
    }

    fn resolve_visual_dy(&self, tab_id: TabId) -> (bool, f32) {
        let is_dragged = self
            .window_ref
            .tab_strip
            .drag
            .is_some_and(|d| d.dragging && d.tab_id == tab_id);
        let visual_dy = if let Some(drag) = self.window_ref.tab_strip.drag.filter(|_| is_dragged) {
            let resting_top = self
                .window_ref
                .tab_strip
                .bounds
                .borrow()
                .get(&tab_id)
                .map_or(0.0, |b| f32::from(b.origin.y));
            (drag.current_x - drag.grab_offset_x) - resting_top
        } else {
            self.window_ref
                .tab_strip
                .slide_offsets
                .get(&tab_id)
                .map_or(0.0, |s| s.x)
        };
        (is_dragged, visual_dy)
    }

    fn render_close_button(
        &self,
        tab_id: TabId,
        close_state: (f32, f32, bool),
        cx: &mut Context<VetraWindow>,
    ) -> Option<gpui::Div> {
        let (close_phase, close_opacity, show_close) = close_state;
        if self.collapsed || !show_close {
            return None;
        }
        let close_palette = self.window_ref.ui_palette();
        let on_close = cx.listener(move |this, _, _, cx| this.close_tab(tab_id, cx));
        let close_tip_bounds = Rc::new(RefCell::new(None));
        let close_tip_bounds_probe = close_tip_bounds.clone();
        let on_close_hover = VetraWindow::chrome_tooltip_hover_listener(
            SharedString::from(format!("tab-close-btn-{}", tab_id.0)),
            self.window_ref.settings.language.strings().tab_menu_close,
            self.window_ref
                .chrome_tooltip_shortcut_hint(ShortcutAction::CloseTab),
            close_tip_bounds,
            cx,
        );
        let close_btn = InteractiveMotion::new(("tab-close-btn", tab_id.0), move |frame| {
            let mut btn = div()
                .id(("tab-close-btn", tab_id.0))
                .debug_selector(move || format!("vtab-close-{}", tab_id.0))
                .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .flex_shrink_0()
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .on_hover(on_close_hover)
                .on_click(on_close)
                .child(VectorIcon::new(IconGlyph::Close).size(12.0));
            if frame.hover > 1e-3 {
                let bg = apply_press_tint(
                    close_palette.danger_bg.opacity(0.85 * frame.hover),
                    frame.press,
                );
                btn = btn.bg(bg).text_color(crate::motion::lerp_hsla(
                    close_palette.text_muted,
                    close_palette.text_strong,
                    frame.hover,
                ));
            }
            btn
        })
        .on_bounds(move |b| *close_tip_bounds_probe.borrow_mut() = Some(b));

        let mut wrap = div()
            .flex_shrink_0()
            .opacity(self.expand_phase * close_opacity)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation());
        if close_phase < 0.999 {
            let clip_w = snap_to_device_px(
                (TAB_CONTROL_INNER_HEIGHT_PX * close_phase).max(0.0),
                self.scale_factor,
            );
            wrap = wrap.w(px(clip_w)).overflow_hidden();
        }
        Some(wrap.child(close_btn))
    }

    fn render_audio_button(
        &self,
        tab_id: TabId,
        is_muted: bool,
        audio_state: (f32, f32, bool),
        cx: &mut Context<VetraWindow>,
    ) -> Option<gpui::Div> {
        let (audio_phase, audio_opacity, show_audio) = audio_state;
        if self.collapsed || !show_audio {
            return None;
        }
        let on_mute = cx.listener(move |this, _, _, cx| this.toggle_tab_mute(tab_id, cx));
        let audio_w = (TAB_CONTROL_INNER_HEIGHT_PX * audio_phase).max(0.0);
        let glyph = if is_muted {
            IconGlyph::VolumeOff
        } else {
            IconGlyph::Volume2
        };
        let audio_btn = InteractiveMotion::new(("tab-audio-btn", tab_id.0), move |frame| {
            let mut btn = div()
                .id(("tab-audio-btn", tab_id.0))
                .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .flex_shrink_0()
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .on_click(on_mute)
                .child(VectorIcon::new(glyph).size(13.0));
            if frame.hover > 1e-3 {
                let bg = apply_press_tint(gpui::white().opacity(0.12 * frame.hover), frame.press);
                btn = btn.bg(bg);
            }
            btn
        });
        Some(
            div()
                .w(px(audio_w))
                .flex_shrink_0()
                .overflow_hidden()
                .opacity(audio_opacity * self.expand_phase)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(audio_btn),
        )
    }

    fn wrap_tab_motion(
        &self,
        tab_id: TabId,
        open_factor: f32,
        is_dragged: bool,
        visual_dy: f32,
        motion: InteractiveMotion,
    ) -> AnyElement {
        let rendered_h = if open_factor >= 0.999 {
            VERTICAL_TAB_ROW_HEIGHT_PX
        } else {
            snap_to_device_px(
                (VERTICAL_TAB_ROW_HEIGHT_PX * open_factor).max(0.0),
                self.scale_factor,
            )
        };
        let fade_in = self
            .window_ref
            .tab_strip
            .item_fade_in
            .get(&tab_id)
            .map_or(1.0, |&started| {
                toolbar_crossfade_progress(started, self.now, self.reduce_motion)
            });
        let opacity = (open_factor * fade_in).clamp(0.0, 1.0);
        let mut wrapper = div()
            .w_full()
            .h(px(rendered_h))
            .flex_shrink_0()
            .relative()
            .top(px(visual_dy))
            .overflow_hidden()
            .opacity(opacity)
            .child(motion);
        if is_dragged {
            wrapper = wrapper.cursor_grabbing();
            return gpui::deferred(wrapper).with_priority(10).into_any_element();
        }
        wrapper.into_any_element()
    }

    fn make_tab_bounds_probe(&self, tab_id: TabId, visual_dy: f32) -> gpui::Canvas<()> {
        let bounds_map = self.window_ref.tab_strip.bounds.clone();
        canvas(
            move |bounds, _window, _cx| {
                let resting_y = px(f32::from(bounds.origin.y) - visual_dy);
                let resting = Bounds::new(point(bounds.origin.x, resting_y), bounds.size);
                bounds_map.borrow_mut().insert(tab_id, resting);
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0()
    }

    fn render_tab_row(
        &self,
        tab: &vetra_core::Tab,
        open_factor: f32,
        audio_state: (f32, f32, bool),
        close_state: (f32, f32, bool),
        any_favicon_animating: &mut bool,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let is_active = self.window_ref.state.active_tab == Some(tab.id);
        let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
        let inactive_classes = tab_css_classes(tab, false, self.window_ref.is_anonymous);
        let active_classes = tab_css_classes(tab, true, self.window_ref.is_anonymous);
        let inactive_style =
            resolve_interactive_style(&self.window_ref.stylesheet, None, &inactive_classes);
        let active_style =
            resolve_interactive_style(&self.window_ref.stylesheet, None, &active_classes);
        let (hover_spring, active_spring) = resolve_css_motion_springs(&inactive_style.base);
        let tab_id = tab.id;
        let tab_gap_px = inactive_style
            .base
            .gap
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);
        let favicon_opacity =
            self.step_favicon_opacity(tab_id, is_unloaded, active_spring, any_favicon_animating);
        let leading_el = self.window_ref.render_tab_favicon(tab, favicon_opacity);
        let (is_dragged, visual_dy) = self.resolve_visual_dy(tab_id);
        let close_wrapper = self.render_close_button(tab_id, close_state, cx);
        let mut audio_wrapper =
            self.render_audio_button(tab_id, tab.is_audio_muted, audio_state, cx);
        let handlers = super::tab_strip::build_tab_mouse_handlers_for(tab_id, cx);
        let tab_title = SharedString::from(tab.title.clone());
        let audio_icon_pos = self.window_ref.settings.tab_audio_icon_position;
        let collapsed = self.collapsed;
        let expand_phase = self.expand_phase;
        let tab_bounds_probe = self.make_tab_bounds_probe(tab_id, visual_dy);

        let (_, border_right, _, border_left) = style_border_widths(&inactive_style.base);
        let leading_pad_left = vertical_tab_leading_pad_left_px(
            self.panel_horizontal_pad_px,
            border_left + border_right,
            self.scale_factor,
        );
        let motion = InteractiveMotion::new(("vtab", tab_id.0), move |frame| {
            let mut row = style_vertical_tab_row(
                apply_animated_interactive_style(
                    div()
                        .id(("vtab", tab_id.0))
                        .debug_selector(move || format!("vtab-{}", tab_id.0))
                        .relative()
                        .w_full()
                        .h(px(VERTICAL_TAB_ROW_HEIGHT_PX))
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(tab_gap_px))
                        .overflow_hidden(),
                    &inactive_style,
                    Some(&active_style),
                    frame,
                ),
                collapsed,
                leading_pad_left,
            )
            .on_mouse_down(gpui::MouseButton::Left, handlers.activate)
            .on_mouse_down(gpui::MouseButton::Middle, handlers.middle_down)
            .on_mouse_up(gpui::MouseButton::Middle, handlers.middle_up)
            .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
            .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
            .child(tab_bounds_probe)
            .child(leading_el);

            if !collapsed {
                if audio_icon_pos == TabAudioIconPosition::RightOfSiteIcon
                    && let Some(audio) = audio_wrapper.take()
                {
                    row = row.child(audio);
                }
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .opacity(expand_phase)
                        .child(tab_title),
                );
                if audio_icon_pos == TabAudioIconPosition::LeftOfCloseButton
                    && let Some(audio) = audio_wrapper.take()
                {
                    row = row.child(audio);
                }
                if let Some(close) = close_wrapper {
                    row = row.child(close);
                }
            }
            row
        })
        .active(is_active)
        .pressable(false)
        .hover_spring(hover_spring)
        .active_spring(active_spring);

        self.wrap_tab_motion(tab_id, open_factor, is_dragged, visual_dy, motion)
    }

    fn insert_closing_ghosts(&self, tab_rows: &mut Vec<AnyElement>) {
        let card_bg = self.window_ref.ui_palette().card_bg;
        for ghost_vis in &self.window_ref.tab_strip.closing_tabs {
            let (raw_w, _, opacity) = ghost_vis.ghost.metrics(self.now, self.reduce_motion);
            if opacity <= 0.01 {
                continue;
            }
            let frac = (raw_w / ghost_vis.ghost.initial_width_px.max(1.0)).clamp(0.0, 1.0);
            let h = snap_to_device_px(VERTICAL_TAB_ROW_HEIGHT_PX * frac, self.scale_factor);
            if h <= 0.5 {
                continue;
            }
            let insert_ix = ghost_vis.ghost.visual_index.min(tab_rows.len());
            let ghost_el = div()
                .w_full()
                .h(px(h))
                .flex_shrink_0()
                .rounded(px(6.0))
                .bg(card_bg.opacity(0.6 * opacity))
                .opacity(opacity)
                .into_any_element();
            tab_rows.insert(insert_ix, ghost_el);
        }
    }
}

impl VetraWindow {
    pub(in crate::window) fn is_tab_strip_vertical(&self) -> bool {
        self.settings
            .find_toolbar_item(ToolbarItem::TabStrip)
            .and_then(|(panel_idx, _)| self.settings.panels.get(panel_idx))
            .is_some_and(|panel| panel.edge.is_vertical())
    }

    fn render_vertical_new_tab_button(
        &self,
        new_tab_style: &ResolvedInteractiveStyle,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on_new_tab = cx.listener(|this, _, _, cx| {
            this.open_new_tab(InternalPage::NewTab.url().to_string(), cx);
        });
        let (nt_hover_spring, _) = resolve_css_motion_springs(&new_tab_style.base);
        let new_tab_tip_bounds = Rc::new(RefCell::new(None));
        let new_tab_tip_bounds_probe = new_tab_tip_bounds.clone();
        let on_new_tab_hover = Self::chrome_tooltip_hover_listener(
            "new-tab-btn",
            self.settings.language.strings().new_tab,
            self.chrome_tooltip_shortcut_hint(ShortcutAction::NewTab),
            new_tab_tip_bounds,
            cx,
        );
        let st = new_tab_style.clone();
        let label = self.settings.language.strings().new_tab;
        let show_label = !collapsed && self.settings.vertical_new_tab_show_label;

        InteractiveMotion::new("new-tab-btn", move |frame| {
            apply_animated_interactive_style(
                div()
                    .id("new-tab-btn")
                    .w_full()
                    .h(px(VERTICAL_TAB_ROW_HEIGHT_PX))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center(),
                &st,
                None,
                frame,
            )
            .on_hover(on_new_tab_hover)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(on_new_tab)
            .child(
                div()
                    .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(VectorIcon::new(IconGlyph::Plus).size(14.0)),
            )
            .child(
                crate::widgets::AnimatedHorizontalReveal::new(
                    "vertical-new-tab-label",
                    show_label,
                    move || {
                        div()
                            .text_size(px(13.0))
                            .line_height(px(16.0))
                            .truncate()
                            .child(crate::widgets::UiLabel::new(label))
                    },
                )
                .leading_gap_px(6.0),
            )
        })
        .hover_spring(nt_hover_spring)
        .on_bounds(move |b| *new_tab_tip_bounds_probe.borrow_mut() = Some(b))
        .into_any_element()
    }

    fn render_vertical_pinned_separator(
        &self,
        pinned_sep: super::tab_strip::PinnedSeparatorStepResult,
        sep_full_h: f32,
        gap_px: f32,
        scale_factor: f32,
    ) -> AnyElement {
        let sf = sanitize_scale_factor(scale_factor);
        let line_h = snap_stroke_to_device_px(1.0, sf);
        let live_slot_h = snap_to_device_px((sep_full_h + gap_px) * pinned_sep.phase, sf);
        let box_h = live_slot_h.min(sep_full_h);
        let neg_mb = (live_slot_h - gap_px - box_h).min(0.0);
        let line_color = self.ui_palette().text_muted.opacity(0.35);
        div()
            .id("vtab-pinned-separator")
            .debug_selector(|| "vtab-pinned-separator".to_string())
            .w_full()
            .h(px(box_h))
            .mb(px(neg_mb))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(4.0))
            .overflow_hidden()
            .opacity(pinned_sep.opacity)
            .child(div().w_full().h(px(line_h)).rounded_full().bg(line_color))
            .into_any_element()
    }

    fn wrap_vertical_tab_scroll_host(
        &self,
        tab_rows: Vec<AnyElement>,
        gap_px: f32,
        collapsed: bool,
    ) -> gpui::Div {
        let scroll_handle = self.tab_strip.vertical_scroll.clone();
        let smooth_scroll = self.tab_strip.vertical_smooth_scroll.clone();
        let has_overflow = f32::from(scroll_handle.max_offset().y) > 0.5;
        let gutter_px = if has_overflow && !collapsed {
            FLUENT_SCROLLBAR_THICKNESS_PX
        } else {
            0.0
        };
        let scroll_list = div()
            .id("vertical-tab-strip-scroll")
            .w_full()
            .min_h_0()
            .flex_shrink_1()
            .overflow_y_scroll()
            .track_scroll(&scroll_handle)
            .pr(px(gutter_px))
            .flex()
            .flex_col()
            .gap(px(gap_px))
            .children(tab_rows);
        let mut list_host = div()
            .relative()
            .w_full()
            .min_h_0()
            .flex_shrink_1()
            .flex()
            .flex_col()
            .child(scroll_list);
        if !collapsed {
            list_host = list_host.child(
                VerticalScrollbar::new("vertical-tab-strip-scrollbar", scroll_handle)
                    .palette(self.ui_palette())
                    .smooth_scroll(smooth_scroll),
            );
        }
        list_host
    }

    pub(in crate::window) fn render_vertical_tab_strip_widget(
        &self,
        options: &VerticalTabStripRenderOptions<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let collapsed = options.collapsed;
        let expand_phase = options.expand_phase;
        let scale_factor = options.scale_factor;
        let now = options.now;
        let reduce_motion = options.reduce_motion;
        let panel_style = self.resolve_chrome_style(Some(options.panel_id), &["panel"]);
        let panel_horizontal_pad_px = style_horizontal_pad_and_border(&panel_style);
        let bar_style = self.resolve_chrome_style(Some("tab-bar"), &[]);
        let gap_px = bar_style.gap.unwrap_or(4.0).max(2.0);
        let new_tab_style = resolve_new_tab_btn_style(&self.stylesheet, self.is_anonymous);
        let live_tab_factors = self.compute_live_tab_open_factors(now, reduce_motion);
        let audio_step = self.step_tab_audio_indicators(0.0, now, reduce_motion);
        let close_step = self.step_tab_close_reveals(now, reduce_motion);
        let sep_full_h = 9.0_f32;
        let pinned_sep = self.step_pinned_separator_reveal(sep_full_h + gap_px, now, reduce_motion);
        let render_ctx = VerticalTabRenderCtx {
            window_ref: self,
            collapsed,
            expand_phase,
            panel_horizontal_pad_px,
            scale_factor,
            now,
            reduce_motion,
        };
        let mut any_favicon_animating = false;
        let mut tab_rows: Vec<AnyElement> = self
            .state
            .tabs
            .iter()
            .enumerate()
            .map(|(idx, tab)| {
                render_ctx.render_tab_row(
                    tab,
                    live_tab_factors[idx],
                    audio_step.states[idx],
                    close_step.states[idx],
                    &mut any_favicon_animating,
                    cx,
                )
            })
            .collect();
        if pinned_sep.should_render && !tab_rows.is_empty() {
            let sep_el =
                self.render_vertical_pinned_separator(pinned_sep, sep_full_h, gap_px, scale_factor);
            let sep_idx = pinned_sep.insert_index.min(tab_rows.len());
            tab_rows.insert(sep_idx, sep_el);
        }
        render_ctx.insert_closing_ghosts(&mut tab_rows);

        if any_favicon_animating
            || audio_step.any_animating
            || close_step.any_animating
            || pinned_sep.any_animating
        {
            window.request_animation_frame();
        }

        let bar_bounds_slot = self.tab_strip.bar_bounds.clone();
        let vp_bounds_slot = self.tab_strip.viewport_bounds.clone();
        let bounds_probe = canvas(
            move |bounds, _window, _cx| {
                bar_bounds_slot.set(Some(bounds));
                *vp_bounds_slot.borrow_mut() = Some(bounds);
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();

        let list_host = self.wrap_vertical_tab_scroll_host(tab_rows, gap_px, collapsed);

        div()
            .id("tab-strip")
            .relative()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(gap_px))
            .child(bounds_probe)
            .child(list_host)
            .child(self.render_vertical_new_tab_button(&new_tab_style, collapsed, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::render_chrome::SIDE_PANEL_COLLAPSED_WIDTH_PX;

    struct VerticalTabFaviconProbeView {
        panel_style: vetra_core::style::StyleDeclaration,
        tab_style: ResolvedInteractiveStyle,
        tab_gap_px: f32,
        panel_width_px: f32,
        collapsed: bool,
        leading_pad_left_px: f32,
        favicon_x: Rc<RefCell<Option<f32>>>,
        row_bounds: Rc<RefCell<Option<(f32, f32)>>>,
    }

    impl gpui::Render for VerticalTabFaviconProbeView {
        fn render(
            &mut self,
            _window: &mut gpui::Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            let favicon_x_slot = self.favicon_x.clone();
            let row_bounds_slot = self.row_bounds.clone();
            let favicon_probe = canvas(
                move |bounds, _w, _cx| {
                    *favicon_x_slot.borrow_mut() = Some(f32::from(bounds.origin.x));
                },
                |_b, (), _w, _cx| {},
            )
            .absolute()
            .inset_0();
            let row_probe = canvas(
                move |bounds, _w, _cx| {
                    *row_bounds_slot.borrow_mut() =
                        Some((f32::from(bounds.origin.x), f32::from(bounds.size.width)));
                },
                |_b, (), _w, _cx| {},
            )
            .absolute()
            .inset_0();
            let leading_el = div()
                .relative()
                .w(px(TAB_FAVICON_SIZE_PX))
                .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .flex_shrink_0()
                .child(favicon_probe);
            let mut row = style_vertical_tab_row(
                apply_style(
                    div()
                        .id("vtab-test")
                        .relative()
                        .w_full()
                        .h(px(VERTICAL_TAB_ROW_HEIGHT_PX))
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(self.tab_gap_px))
                        .overflow_hidden(),
                    &self.tab_style.base,
                ),
                self.collapsed,
                self.leading_pad_left_px,
            )
            .child(row_probe)
            .child(leading_el);
            if !self.collapsed {
                row = row
                    .child(div().flex_1().min_w_0().truncate().child("Tab title"))
                    .child(
                        div()
                            .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                            .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                            .flex_shrink_0(),
                    );
            }
            apply_style(div().id("panel-test"), &self.panel_style)
                .w(px(self.panel_width_px))
                .h(px(200.0))
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(row)
        }
    }

    #[gpui::test]
    fn vertical_tab_favicon_x_stays_constant_across_expand_animation(
        cx: &mut gpui::TestAppContext,
    ) {
        let sheet = vetra_core::style::parse_stylesheet(vetra_core::DEFAULT_THEME_CSS)
            .expect("default theme parses");
        let panel_style = sheet.resolve(Some("panel-left"), &["panel"]);
        let tab_style = resolve_interactive_style(&sheet, None, &["tab"]);
        let tab_gap_px = tab_style
            .base
            .gap
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);
        let panel_pad_x = style_horizontal_pad_and_border(&panel_style);
        let (_, border_right, _, border_left) = style_border_widths(&tab_style.base);
        let leading_pad_left_px =
            vertical_tab_leading_pad_left_px(panel_pad_x, border_left + border_right, 1.0);

        let expanded_w = 240.0_f32;
        let phases = [0.0_f32, 0.08, 0.14, 0.15, 0.5, 1.0];
        let mut measured_xs = Vec::new();
        let mut collapsed_row = None;

        for phase in phases {
            let panel_width_px = SIDE_PANEL_COLLAPSED_WIDTH_PX
                + (expanded_w - SIDE_PANEL_COLLAPSED_WIDTH_PX) * phase;
            let collapsed = phase < 0.15;
            let favicon_x = Rc::new(RefCell::new(None));
            let row_bounds = Rc::new(RefCell::new(None));
            let fx_ref = favicon_x.clone();
            let rb_ref = row_bounds.clone();
            let ps = panel_style.clone();
            let ts = tab_style.clone();
            let (_view, win_cx) = cx.add_window_view(move |_w, _cx| VerticalTabFaviconProbeView {
                panel_style: ps,
                tab_style: ts,
                tab_gap_px,
                panel_width_px,
                collapsed,
                leading_pad_left_px,
                favicon_x: fx_ref,
                row_bounds: rb_ref,
            });
            win_cx.simulate_resize(gpui::size(gpui::px(300.0), gpui::px(200.0)));
            win_cx.run_until_parked();
            let fx = favicon_x.borrow().expect("favicon bounds measured");
            if phase == 0.0 {
                collapsed_row = *row_bounds.borrow();
            }
            measured_xs.push((phase, fx));
        }

        // At phase 0 (collapsed rail), favicon must be horizontally centered inside the tab pill.
        let (row_x, row_w) = collapsed_row.expect("collapsed row bounds measured");
        let base_x = measured_xs[0].1;
        let left_inset = base_x - row_x;
        let right_inset = (row_x + row_w) - (base_x + TAB_FAVICON_SIZE_PX);
        assert!(
            (left_inset - right_inset).abs() <= 0.5,
            "collapsed favicon must be centered in tab pill (left={left_inset}, right={right_inset})"
        );

        // Across every animation phase (both collapsed and expanded), favicon X must not shift.
        for &(phase, fx) in &measured_xs {
            assert!(
                (fx - base_x).abs() < 0.01,
                "favicon shifted at phase={phase}: got x={fx}, expected {base_x} (all={measured_xs:?})"
            );
        }
    }
}
