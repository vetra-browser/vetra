use super::vertical_tab_motion::{
    VerticalPinnedGlideInput, compute_vertical_pinned_glide_layout,
    compute_vertical_tab_resting_rects, render_vertical_glide_container,
};
use super::*;
use crate::widgets::{FLUENT_SCROLLBAR_THICKNESS_PX, VerticalScrollbar};

pub(in crate::window) const VERTICAL_TAB_ROW_HEIGHT_PX: f32 = 34.0;

pub(in crate::window) struct VerticalTabStripRenderOptions<'a> {
    pub(in crate::window) panel_id: &'a str,
    pub(in crate::window) collapsed: bool,
    pub(in crate::window) expand_phase: f32,
    pub(in crate::window) current_panel_width_px: f32,
    pub(in crate::window) record_bounds: bool,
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
    current_avail_w: f32,
    record_bounds: bool,
    gutter_px: f32,
    panel_horizontal_pad_px: f32,
    gap_px: f32,
    pinned_cols: usize,
    sep_offset_y: f32,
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

    fn resolve_visual_offset_2d(
        &self,
        tab_id: TabId,
        allow_horizontal_drag: bool,
    ) -> (bool, (f32, f32), f32, Option<f32>) {
        let is_dragged = self
            .window_ref
            .tab_strip
            .drag
            .is_some_and(|d| d.dragging && d.tab_id == tab_id);
        if let Some(drag) = self.window_ref.tab_strip.drag.filter(|_| is_dragged) {
            let (resting_left, resting_top, resting_w, resting_h) = self
                .window_ref
                .tab_strip
                .bounds
                .borrow()
                .get(&tab_id)
                .map_or((0.0, 0.0, 0.0, VERTICAL_TAB_ROW_HEIGHT_PX), |b| {
                    (
                        f32::from(b.origin.x),
                        f32::from(b.origin.y),
                        f32::from(b.size.width),
                        f32::from(b.size.height),
                    )
                });
            let vp = *self.window_ref.tab_strip.viewport_bounds.borrow();
            let dx = if allow_horizontal_drag {
                let desired_left = drag.pointer_x - drag.grab_offset_2d_x;
                let visual_left = if let Some(vp) = vp {
                    let strip_left = f32::from(vp.origin.x);
                    let strip_right =
                        strip_left + (f32::from(vp.size.width) - self.gutter_px).max(0.0);
                    if strip_right > strip_left + resting_w {
                        desired_left.clamp(strip_left, strip_right - resting_w)
                    } else {
                        strip_left
                    }
                } else {
                    desired_left
                };
                visual_left - resting_left
            } else {
                0.0
            };
            let desired_top = drag.current_x - drag.grab_offset_x;
            let visual_top = if let Some(vp) = vp {
                let vp_top = f32::from(vp.origin.y);
                let vp_bottom = vp_top + f32::from(vp.size.height);
                if vp_bottom > vp_top + resting_h {
                    desired_top.clamp(vp_top, vp_bottom - resting_h)
                } else {
                    desired_top
                }
            } else {
                desired_top
            };
            let dy = visual_top - resting_top;
            (true, (dx, dy), 0.0, None)
        } else {
            let slide_y = self
                .window_ref
                .tab_strip
                .slide_offsets
                .get(&tab_id)
                .map_or(0.0, |s| s.x);
            let (reflow_x, reflow_y, reflow_w, resting_w) = if self.record_bounds {
                self.window_ref
                    .tab_strip
                    .vertical_layout_reflow
                    .borrow()
                    .rect_offset_for(tab_id)
            } else {
                (0.0, 0.0, 0.0, None)
            };
            let dy = if slide_y.abs() > 0.01 {
                slide_y
            } else {
                reflow_y
            };
            (false, (reflow_x, dy), reflow_w, resting_w)
        }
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
        offset: (f32, f32),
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
            .left(px(offset.0))
            .top(px(offset.1))
            .overflow_hidden()
            .opacity(opacity)
            .child(motion);
        if is_dragged {
            wrapper = wrapper.cursor_grabbing();
            return gpui::deferred(wrapper).with_priority(10).into_any_element();
        }
        wrapper.into_any_element()
    }

    fn attach_tab_bounds_probe_2d(
        &self,
        motion: InteractiveMotion,
        tab_id: TabId,
        offset: (f32, f32),
        width_offset: f32,
    ) -> InteractiveMotion {
        if !self.record_bounds {
            return motion;
        }
        let bounds_map = self.window_ref.tab_strip.bounds.clone();
        motion.on_bounds(move |bounds| {
            let resting_x = px(f32::from(bounds.origin.x) - offset.0);
            let resting_y = px(f32::from(bounds.origin.y) - offset.1);
            let resting_w = px((f32::from(bounds.size.width) - width_offset).max(1.0));
            let resting = Bounds::new(
                point(resting_x, resting_y),
                size(resting_w, bounds.size.height),
            );
            bounds_map.borrow_mut().insert(tab_id, resting);
        })
    }

    fn resolve_tab_styles(
        &self,
        tab: &vetra_core::Tab,
    ) -> (
        ResolvedInteractiveStyle,
        ResolvedInteractiveStyle,
        Option<gpui::SpringConfig>,
        Option<gpui::SpringConfig>,
    ) {
        let inactive_classes = tab_css_classes(tab, false, self.window_ref.is_anonymous);
        let active_classes = tab_css_classes(tab, true, self.window_ref.is_anonymous);
        let inactive_style =
            resolve_interactive_style(&self.window_ref.stylesheet, None, &inactive_classes);
        let active_style =
            resolve_interactive_style(&self.window_ref.stylesheet, None, &active_classes);
        let (hover_spring, active_spring) = resolve_css_motion_springs(&inactive_style.base);
        (inactive_style, active_style, hover_spring, active_spring)
    }

    fn render_pinned_icon_tile(
        &self,
        tab: &vetra_core::Tab,
        open_factor: f32,
        audio_state: (f32, f32, bool),
        any_favicon_animating: &mut bool,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let is_active = self.window_ref.state.active_tab == Some(tab.id);
        let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
        let (inactive_style, active_style, hover_spring, active_spring) =
            self.resolve_tab_styles(tab);
        let tab_id = tab.id;
        let favicon_opacity =
            self.step_favicon_opacity(tab_id, is_unloaded, active_spring, any_favicon_animating);
        let leading_el = self.window_ref.render_tab_favicon(tab, favicon_opacity);
        let (is_dragged, offset, width_offset, resting_w) =
            self.resolve_visual_offset_2d(tab_id, true);
        let audio_badge =
            self.window_ref
                .render_tab_audio_badge(tab_id, tab.is_audio_muted, audio_state, cx);
        let handlers = super::tab_strip::build_tab_mouse_handlers_for(tab_id, cx);
        let morph_width = !is_dragged && width_offset.abs() > 0.25 && resting_w.is_some();

        let motion = self.attach_tab_bounds_probe_2d(
            InteractiveMotion::new(("vtab", tab_id.0), move |frame| {
                let mut tile = apply_animated_interactive_style(
                    div()
                        .id(("vtab", tab_id.0))
                        .debug_selector(move || format!("vtab-{}", tab_id.0))
                        .relative()
                        .w_full()
                        .h(px(VERTICAL_TAB_ROW_HEIGHT_PX))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .px(px(0.0))
                        .gap(px(0.0))
                        .overflow_hidden(),
                    &inactive_style,
                    Some(&active_style),
                    frame,
                )
                .on_mouse_down(gpui::MouseButton::Left, handlers.activate)
                .on_mouse_down(gpui::MouseButton::Middle, handlers.middle_down)
                .on_mouse_up(gpui::MouseButton::Middle, handlers.middle_up)
                .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
                .child(leading_el);
                if let Some(badge) = audio_badge {
                    tile = tile.child(badge);
                }
                tile
            })
            .active(is_active)
            .pressable(false)
            .hover_spring(hover_spring)
            .active_spring(active_spring),
            tab_id,
            offset,
            if morph_width { width_offset } else { 0.0 },
        );

        let fade_in = self
            .window_ref
            .tab_strip
            .item_fade_in
            .get(&tab_id)
            .map_or(1.0, |&started| {
                toolbar_crossfade_progress(started, self.now, self.reduce_motion)
            });
        let opacity = (open_factor * fade_in).clamp(0.0, 1.0);
        if morph_width && let Some(base_w) = resting_w {
            let animated_w = (base_w + width_offset).max(1.0);
            return div()
                .flex_1()
                .min_w_0()
                .h(px(VERTICAL_TAB_ROW_HEIGHT_PX))
                .relative()
                .opacity(opacity)
                .child(
                    div()
                        .absolute()
                        .left(px(offset.0))
                        .top(px(offset.1))
                        .w(px(animated_w))
                        .h(px(VERTICAL_TAB_ROW_HEIGHT_PX))
                        .child(motion),
                )
                .into_any_element();
        }
        let mut wrapper = div()
            .flex_1()
            .min_w_0()
            .h(px(VERTICAL_TAB_ROW_HEIGHT_PX))
            .relative()
            .left(px(offset.0))
            .top(px(offset.1))
            .opacity(opacity)
            .child(motion);
        if is_dragged {
            wrapper = wrapper.cursor_grabbing();
            return gpui::deferred(wrapper).with_priority(10).into_any_element();
        }
        wrapper.into_any_element()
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
        let (inactive_style, active_style, hover_spring, active_spring) =
            self.resolve_tab_styles(tab);
        let tab_id = tab.id;
        let tab_gap_px = inactive_style
            .base
            .gap
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);
        let favicon_opacity =
            self.step_favicon_opacity(tab_id, is_unloaded, active_spring, any_favicon_animating);
        let leading_el = self.window_ref.render_tab_favicon(tab, favicon_opacity);
        let (is_dragged, offset, _, _) = self.resolve_visual_offset_2d(tab_id, false);
        let close_wrapper = self.render_close_button(tab_id, close_state, cx);
        let mut audio_wrapper =
            self.render_audio_button(tab_id, tab.is_audio_muted, audio_state, cx);
        let collapsed_audio_badge = self
            .collapsed
            .then(|| {
                self.window_ref
                    .render_tab_audio_badge(tab_id, tab.is_audio_muted, audio_state, cx)
            })
            .flatten();
        let handlers = super::tab_strip::build_tab_mouse_handlers_for(tab_id, cx);
        let tab_title = SharedString::from(tab.title.clone());
        let audio_icon_pos = self.window_ref.settings.tab_audio_icon_position;
        let collapsed = self.collapsed;
        let expand_phase = self.expand_phase;

        let (_, border_right, _, border_left) = style_border_widths(&inactive_style.base);
        let leading_pad_left = vertical_tab_leading_pad_left_px(
            self.panel_horizontal_pad_px,
            border_left + border_right,
            self.scale_factor,
        );
        let motion = self.attach_tab_bounds_probe_2d(
            InteractiveMotion::new(("vtab", tab_id.0), move |frame| {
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
                } else if let Some(badge) = collapsed_audio_badge {
                    row = row.child(badge);
                }
                row
            })
            .active(is_active)
            .pressable(false)
            .hover_spring(hover_spring)
            .active_spring(active_spring),
            tab_id,
            offset,
            0.0,
        );

        self.wrap_tab_motion(tab_id, open_factor, is_dragged, offset, motion)
    }

    fn flush_pinned_icon_run(
        &self,
        pending_run: &mut Vec<usize>,
        live_tab_factors: &[f32],
        audio_states: &[(f32, f32, bool)],
        tab_rows: &mut Vec<AnyElement>,
        any_favicon_animating: &mut bool,
        cx: &mut Context<VetraWindow>,
    ) {
        if pending_run.is_empty() {
            return;
        }
        let chunk_size = self.pinned_cols.max(1);
        if self.expand_phase > 0.001
            && self.expand_phase < 0.999
            && pending_run.len() > 1
            && chunk_size > 1
        {
            let glide = compute_vertical_pinned_glide_layout(VerticalPinnedGlideInput {
                count: pending_run.len(),
                cols: chunk_size,
                avail_w: self.current_avail_w,
                row_h: VERTICAL_TAB_ROW_HEIGHT_PX,
                gap_px: self.gap_px,
                expand_phase: self.expand_phase,
                scale_factor: self.scale_factor,
            });
            let mut positioned_tiles = Vec::with_capacity(pending_run.len());
            for (&idx, &slot) in pending_run.iter().zip(glide.tiles.iter()) {
                let tab = &self.window_ref.state.tabs[idx];
                let tile = self.render_pinned_icon_tile(
                    tab,
                    live_tab_factors[idx],
                    audio_states[idx],
                    any_favicon_animating,
                    cx,
                );
                positioned_tiles.push((slot, tile));
            }
            tab_rows.push(render_vertical_glide_container(
                glide.container_height_px,
                VERTICAL_TAB_ROW_HEIGHT_PX,
                positioned_tiles,
            ));
            pending_run.clear();
            return;
        }
        for chunk in pending_run.chunks(chunk_size) {
            let mut row_tiles = Vec::with_capacity(chunk.len());
            for &idx in chunk {
                let tab = &self.window_ref.state.tabs[idx];
                row_tiles.push(self.render_pinned_icon_tile(
                    tab,
                    live_tab_factors[idx],
                    audio_states[idx],
                    any_favicon_animating,
                    cx,
                ));
            }
            let row_el = div()
                .w_full()
                .h(px(VERTICAL_TAB_ROW_HEIGHT_PX))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(self.gap_px))
                .children(row_tiles)
                .into_any_element();
            tab_rows.push(row_el);
        }
        pending_run.clear();
    }

    fn build_vertical_tab_rows(
        &self,
        live_tab_factors: &[f32],
        audio_states: &[(f32, f32, bool)],
        close_states: &[(f32, f32, bool)],
        pinned_sep: super::tab_strip::PinnedSeparatorStepResult,
        sep_full_h: f32,
        cx: &mut Context<VetraWindow>,
    ) -> (Vec<AnyElement>, bool) {
        let mut any_favicon_animating = false;
        let mut tab_rows: Vec<AnyElement> =
            Vec::with_capacity(self.window_ref.state.tabs.len() + 1);
        let mut sep_inserted = false;
        let mut pending_icon_run: Vec<usize> = Vec::new();
        for (idx, tab) in self.window_ref.state.tabs.iter().enumerate() {
            if pinned_sep.should_render && !sep_inserted && idx == pinned_sep.insert_index {
                self.flush_pinned_icon_run(
                    &mut pending_icon_run,
                    live_tab_factors,
                    audio_states,
                    &mut tab_rows,
                    &mut any_favicon_animating,
                    cx,
                );
                tab_rows.push(self.window_ref.render_vertical_pinned_separator(
                    pinned_sep,
                    sep_full_h,
                    self.gap_px,
                    self.sep_offset_y,
                    self.scale_factor,
                ));
                sep_inserted = true;
            }
            if self.expand_phase > 0.001 && tab.is_pinned_icon_only() {
                pending_icon_run.push(idx);
            } else {
                self.flush_pinned_icon_run(
                    &mut pending_icon_run,
                    live_tab_factors,
                    audio_states,
                    &mut tab_rows,
                    &mut any_favicon_animating,
                    cx,
                );
                tab_rows.push(self.render_tab_row(
                    tab,
                    live_tab_factors[idx],
                    audio_states[idx],
                    close_states[idx],
                    &mut any_favicon_animating,
                    cx,
                ));
            }
        }
        self.flush_pinned_icon_run(
            &mut pending_icon_run,
            live_tab_factors,
            audio_states,
            &mut tab_rows,
            &mut any_favicon_animating,
            cx,
        );
        if pinned_sep.should_render && !sep_inserted && !tab_rows.is_empty() {
            tab_rows.push(self.window_ref.render_vertical_pinned_separator(
                pinned_sep,
                sep_full_h,
                self.gap_px,
                self.sep_offset_y,
                self.scale_factor,
            ));
        }
        self.insert_closing_ghosts(&mut tab_rows);
        (tab_rows, any_favicon_animating)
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
        offset_y: f32,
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
            .relative()
            .top(px(offset_y))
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

    fn vertical_tab_strip_scrollbar_state(
        &self,
        options: &VerticalTabStripRenderOptions<'_>,
    ) -> (bool, f32) {
        let show_scrollbar =
            options.record_bounds && !options.collapsed && options.expand_phase >= 0.999;
        let has_overflow =
            show_scrollbar && f32::from(self.tab_strip.vertical_scroll.max_offset().y) > 0.5;
        let gutter_px = if has_overflow {
            FLUENT_SCROLLBAR_THICKNESS_PX
        } else {
            0.0
        };
        (show_scrollbar, gutter_px)
    }

    fn wrap_vertical_tab_scroll_host(
        &self,
        tab_rows: Vec<AnyElement>,
        gap_px: f32,
        record_bounds: bool,
        show_scrollbar: bool,
        gutter_px: f32,
    ) -> gpui::Div {
        let scroll_handle = self.tab_strip.vertical_scroll.clone();
        let smooth_scroll = self.tab_strip.vertical_smooth_scroll.clone();
        let content_wrap = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(gap_px))
            .children(tab_rows);
        let scroll_list = div()
            .id("vertical-tab-strip-scroll")
            .w_full()
            .min_h_0()
            .flex_shrink_1()
            .when(record_bounds, |el| {
                el.overflow_y_scroll().track_scroll(&scroll_handle)
            })
            .when(!record_bounds, gpui::Styled::overflow_hidden)
            .pr(px(gutter_px))
            .flex()
            .flex_col()
            .child(content_wrap);
        let mut list_host = div()
            .relative()
            .w_full()
            .min_h_0()
            .flex_shrink_1()
            .flex()
            .flex_col()
            .child(scroll_list);
        if show_scrollbar {
            list_host = list_host.child(
                VerticalScrollbar::new("vertical-tab-strip-scrollbar", scroll_handle)
                    .palette(self.ui_palette())
                    .smooth_scroll(smooth_scroll),
            );
        }
        list_host
    }

    fn resolve_vertical_strip_avail_width_px(
        &self,
        panel_id: &str,
        panel_horizontal_pad_px: f32,
        gutter_px: f32,
    ) -> f32 {
        let panel_w = self.settings.panel_by_id(panel_id).map_or(
            f32::from(vetra_core::SIDE_PANEL_DEFAULT_WIDTH_PX),
            |(_, p)| f32::from(p.resolved_width_px()),
        );
        (panel_w - panel_horizontal_pad_px - gutter_px).max(VERTICAL_PINNED_TILE_MIN_WIDTH_PX)
    }

    fn step_vertical_tab_reflow(
        &self,
        options: &VerticalTabStripRenderOptions<'_>,
        pinned_cols: usize,
        avail_w: f32,
        gap_px: f32,
        pinned_sep: super::tab_strip::PinnedSeparatorStepResult,
        sep_full_h: f32,
    ) -> (bool, f32) {
        if !options.record_bounds {
            return (false, 0.0);
        }
        let sep_live_slot_h = snap_to_device_px(
            (sep_full_h + gap_px) * pinned_sep.phase,
            sanitize_scale_factor(options.scale_factor),
        );
        let sep_idx = pinned_sep.should_render.then_some(pinned_sep.insert_index);
        let (rects, sep_y) = compute_vertical_tab_resting_rects(
            &self.state.tabs,
            pinned_cols,
            avail_w,
            VERTICAL_TAB_ROW_HEIGHT_PX,
            gap_px,
            sep_idx,
            sep_live_slot_h,
        );
        let dragged_tab_id = self.tab_strip.drag.filter(|d| d.dragging).map(|d| d.tab_id);
        let regular_vertical_drag_active = dragged_tab_id
            .and_then(|id| self.state.tabs.iter().find(|t| t.id == id))
            .is_some_and(|t| !t.pinned);
        let mut reflow = self.tab_strip.vertical_layout_reflow.borrow_mut();
        let animating = reflow.update_and_step(
            &rects,
            sep_y,
            dragged_tab_id,
            options.expand_phase >= 0.999 && !regular_vertical_drag_active,
            options.now,
            options.reduce_motion,
        );
        (animating, reflow.separator_offset_y())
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
        let (show_scrollbar, gutter_px) = self.vertical_tab_strip_scrollbar_state(options);
        let avail_w = self.resolve_vertical_strip_avail_width_px(
            options.panel_id,
            panel_horizontal_pad_px,
            gutter_px,
        );
        let current_avail_w =
            (options.current_panel_width_px - panel_horizontal_pad_px - gutter_px).max(1.0);
        let pinned_cols = vertical_pinned_grid_columns(avail_w, gap_px);
        let (reflow_animating, sep_offset_y) = self.step_vertical_tab_reflow(
            options,
            pinned_cols,
            avail_w,
            gap_px,
            pinned_sep,
            sep_full_h,
        );
        let render_ctx = VerticalTabRenderCtx {
            window_ref: self,
            collapsed,
            expand_phase,
            current_avail_w,
            record_bounds: options.record_bounds,
            gutter_px,
            panel_horizontal_pad_px,
            gap_px,
            pinned_cols,
            sep_offset_y,
            scale_factor,
            now,
            reduce_motion,
        };
        let (tab_rows, any_favicon_animating) = render_ctx.build_vertical_tab_rows(
            &live_tab_factors,
            &audio_step.states,
            &close_step.states,
            pinned_sep,
            sep_full_h,
            cx,
        );

        if any_favicon_animating
            || audio_step.any_animating
            || close_step.any_animating
            || pinned_sep.any_animating
            || reflow_animating
        {
            window.request_animation_frame();
        }

        let bounds_probe = options.record_bounds.then(|| {
            let bar_bounds_slot = self.tab_strip.bar_bounds.clone();
            let vp_bounds_slot = self.tab_strip.viewport_bounds.clone();
            canvas(
                move |bounds, _window, _cx| {
                    bar_bounds_slot.set(Some(bounds));
                    *vp_bounds_slot.borrow_mut() = Some(bounds);
                },
                |_bounds, (), _window, _cx| {},
            )
            .absolute()
            .inset_0()
        });

        let list_host = self.wrap_vertical_tab_scroll_host(
            tab_rows,
            gap_px,
            options.record_bounds,
            show_scrollbar,
            gutter_px,
        );

        div()
            .id("tab-strip")
            .relative()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(gap_px))
            .when_some(bounds_probe, gpui::ParentElement::child)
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
