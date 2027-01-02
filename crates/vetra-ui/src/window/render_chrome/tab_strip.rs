use super::super::*;
use super::{ChromeMouseDownHandler, ChromeMouseUpHandler};

struct ActiveClosingTabGhost<'a> {
    visual: &'a ClosingTabVisual,
    width_px: f32,
    margin_right_px: f32,
    opacity: f32,
}

pub(super) struct TabAudioStepResult {
    pub(super) states: Vec<(f32, f32, bool)>,
    pub(super) per_tab_floors_px: Vec<f32>,
    pub(super) any_animating: bool,
}

pub(super) struct TabCloseStepResult {
    pub(super) states: Vec<(f32, f32, bool)>,
    pub(super) any_animating: bool,
}

pub(super) struct TabTitleStepResult {
    pub(super) states: Vec<(f32, f32, bool)>,
    pub(super) any_animating: bool,
}

#[derive(Clone, Copy)]
pub(super) struct PinnedSeparatorStepResult {
    pub(super) phase: f32,
    pub(super) opacity: f32,
    pub(super) should_render: bool,
    pub(super) insert_index: usize,
    pub(super) want_visible: bool,
    pub(super) any_animating: bool,
}

struct TabScrollButtonSpec<'a> {
    id: &'static str,
    direction: f32,
    glyph: IconGlyph,
    tooltip: &'static str,
    new_tab_style: &'a ResolvedInteractiveStyle,
    arrow_btn_w: f32,
    scroll_step_px: f32,
    layout: &'a TabBarLayout,
    enabled: bool,
    enabled_opacity: f32,
    arrows_phase: f32,
}

#[derive(Clone, Copy)]
struct TabItemFrameInput {
    idx: usize,
    open_factor: f32,
    audio_state: (f32, f32, bool),
    close_state: (f32, f32, bool),
    title_state: (f32, f32, bool),
    width_spec: TabWidthSpec,
}

#[derive(Clone, Copy)]
struct TabStripFrameTiming {
    scale_factor: f32,
    now: Instant,
    reduce_motion: bool,
}

struct TabStripScrollHostParams<'a> {
    tab_items: Vec<AnyElement>,
    layout: &'a TabBarLayout,
    bar_inner_width_px: f32,
    new_tab_btn_width_px: f32,
    gap_px: f32,
    scale_factor: f32,
    reduce_motion: bool,
    fade_color: Hsla,
}

pub(super) struct TabMouseHandlers {
    pub(super) activate: ChromeMouseDownHandler,
    pub(super) middle_down: ChromeMouseDownHandler,
    pub(super) middle_up: ChromeMouseUpHandler,
    pub(super) right_down: ChromeMouseDownHandler,
    pub(super) right_up: ChromeMouseUpHandler,
}

struct TabStripItemsBuildInput<'a> {
    layout: &'a TabBarLayout,
    live_tab_factors: &'a [f32],
    audio_step: &'a TabAudioStepResult,
    close_step: &'a TabCloseStepResult,
    title_step: &'a TabTitleStepResult,
    width_specs: &'a [TabWidthSpec],
    pinned_sep: PinnedSeparatorStepResult,
    active_ghosts: &'a [ActiveClosingTabGhost<'a>],
    timing: TabStripFrameTiming,
}

struct TabChipVisuals {
    tab_id: TabId,
    is_active: bool,
    is_icon_only: bool,
    rendered_tab_w: f32,
    tab_gap_px: f32,
    show_title: bool,
    title_opacity: f32,
    full_title: SharedString,
    leading_el: gpui::Div,
    audio_wrapper: Option<gpui::Div>,
    audio_badge: Option<gpui::Div>,
    close_wrapper: Option<gpui::Div>,
    inactive_style: ResolvedInteractiveStyle,
    active_style: ResolvedInteractiveStyle,
    visual_dx: f32,
}

struct TabItemRenderCtx<'a> {
    window_ref: &'a VetraWindow,
    layout: &'a TabBarLayout,
    scale_factor: f32,
    now: Instant,
    reduce_motion: bool,
    gap_px: f32,
    total_tab_count: usize,
    audio_icon_pos: TabAudioIconPosition,
    active_tab_drag: Option<TabDragState>,
    strip_vp_bounds: Option<Bounds<Pixels>>,
    tab_bounds_snapshot: HashMap<TabId, Bounds<Pixels>>,
}

impl TabItemRenderCtx<'_> {
    fn resolve_tab_visual_dx(&self, tab_id: TabId, rendered_tab_w: f32) -> (bool, f32) {
        let is_dragged = self.active_tab_drag.is_some_and(|d| d.tab_id == tab_id);
        let visual_dx = if let Some(drag) = self.active_tab_drag.filter(|d| d.tab_id == tab_id) {
            let slot_left = self
                .tab_bounds_snapshot
                .get(&tab_id)
                .map_or(drag.current_x - drag.grab_offset_x, |b| {
                    f32::from(b.origin.x)
                });
            let (vp_left, vp_right) =
                self.strip_vp_bounds
                    .map_or((f32::NEG_INFINITY, f32::INFINITY), |vp| {
                        let l = f32::from(vp.origin.x);
                        (l, l + f32::from(vp.size.width))
                    });
            compute_tab_drag_visual_dx(drag, slot_left, rendered_tab_w, vp_left, vp_right)
        } else {
            self.window_ref
                .tab_strip
                .slide_offsets
                .get(&tab_id)
                .map_or(0.0, |s| s.x)
        };
        (is_dragged, visual_dx)
    }

    fn render_tab_close_button(
        &self,
        tab_id: TabId,
        close_state: (f32, f32, bool),
        tab_gap_px: f32,
        cx: &mut Context<VetraWindow>,
    ) -> Option<gpui::Div> {
        let (close_phase, close_opacity, show_close) = close_state;
        if !show_close {
            return None;
        }
        let tab_strings = self.window_ref.settings.language.strings();
        let close_bounds = Rc::new(RefCell::new(None));
        let close_bounds_probe = close_bounds.clone();
        let on_close_hover = VetraWindow::chrome_tooltip_hover_listener(
            SharedString::from(format!("tab-close-{}", tab_id.0)),
            tab_strings.shortcut_close_tab,
            self.window_ref
                .chrome_tooltip_shortcut_hint(ShortcutAction::CloseTab),
            close_bounds,
            cx,
        );
        let on_close = cx.listener(move |this, _, _, cx| {
            this.close_tab(tab_id, cx);
        });
        let close_btn = InteractiveMotion::new(("tab-close", tab_id.0), move |cframe| {
            let close_bg = lerp_optional_hsla(None, Some(rgba(0xff_ff_ff_24).into()), cframe.hover)
                .map(|c| apply_press_tint(c, cframe.press));

            let mut btn = div()
                .id(("tab-close", tab_id.0))
                .debug_selector(move || format!("tab-close-{}", tab_id.0))
                .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .on_hover(on_close_hover)
                .on_click(on_close)
                .child(VectorIcon::new(IconGlyph::Close).size(12.0));
            if let Some(bg_c) = close_bg {
                btn = btn.bg(bg_c);
            }
            btn
        })
        .on_bounds(move |b| {
            *close_bounds_probe.borrow_mut() = Some(b);
        });
        let mut wrap = div().flex_shrink_0().opacity(close_opacity).on_mouse_down(
            gpui::MouseButton::Left,
            |_, _, cx| {
                cx.stop_propagation();
            },
        );
        if close_phase < 0.999 {
            let clip_w = snap_to_device_px(
                (TAB_CONTROL_INNER_HEIGHT_PX * close_phase).max(0.0),
                self.scale_factor,
            );
            let neg_gap = snap_to_device_px(-tab_gap_px * (1.0 - close_phase), self.scale_factor);
            wrap = wrap.w(px(clip_w)).ml(px(neg_gap)).overflow_hidden();
        }
        Some(wrap.child(close_btn))
    }

    fn render_tab_audio_button(
        &self,
        tab_id: TabId,
        is_audio_muted: bool,
        audio_state: (f32, f32, bool),
        tab_gap_px: f32,
        cx: &mut Context<VetraWindow>,
    ) -> Option<gpui::Div> {
        let (audio_phase, audio_opacity, show_audio) = audio_state;
        if !show_audio {
            return None;
        }
        let tab_strings = self.window_ref.settings.language.strings();
        let audio_bounds = Rc::new(RefCell::new(None));
        let audio_bounds_probe = audio_bounds.clone();
        let audio_tip = if is_audio_muted {
            tab_strings.page_menu_media_unmute
        } else {
            tab_strings.page_menu_media_mute
        };
        let on_audio_hover = VetraWindow::chrome_tooltip_hover_listener(
            SharedString::from(format!("tab-audio-{}", tab_id.0)),
            audio_tip,
            self.window_ref
                .chrome_tooltip_shortcut_hint(ShortcutAction::MuteTab),
            audio_bounds,
            cx,
        );
        let on_toggle_mute = cx.listener(move |this, _, _, cx| {
            this.toggle_tab_mute(tab_id, cx);
        });
        let audio_glyph = if is_audio_muted {
            IconGlyph::VolumeOff
        } else {
            IconGlyph::Volume2
        };
        let audio_btn = InteractiveMotion::new(("tab-audio", tab_id.0), move |aframe| {
            let audio_bg = lerp_optional_hsla(None, Some(rgba(0xff_ff_ff_24).into()), aframe.hover)
                .map(|c| apply_press_tint(c, aframe.press));
            let icon_opacity = if is_audio_muted {
                0.76 + 0.24 * aframe.hover
            } else {
                1.0
            };
            let mut btn = div()
                .id(("tab-audio", tab_id.0))
                .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .opacity(icon_opacity)
                .on_hover(on_audio_hover)
                .on_click(on_toggle_mute)
                .child(VectorIcon::new(audio_glyph).size(13.5));
            if let Some(bg_c) = audio_bg {
                btn = btn.bg(bg_c);
            }
            btn
        })
        .on_bounds(move |b| {
            *audio_bounds_probe.borrow_mut() = Some(b);
        });
        let mut wrap = div()
            .flex_shrink_0()
            .opacity(audio_opacity)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(gpui::MouseButton::Middle, |_, _, cx| {
                cx.stop_propagation();
            });
        if audio_phase < 0.999 {
            let clip_w = snap_to_device_px(
                (TAB_CONTROL_INNER_HEIGHT_PX * audio_phase).max(0.0),
                self.scale_factor,
            );
            let neg_gap = snap_to_device_px(-tab_gap_px * (1.0 - audio_phase), self.scale_factor);
            wrap = wrap.w(px(clip_w)).overflow_hidden();
            wrap = match self.audio_icon_pos {
                TabAudioIconPosition::LeftOfCloseButton => wrap.ml(px(neg_gap)),
                TabAudioIconPosition::RightOfSiteIcon => wrap.mr(px(neg_gap)),
            };
        }
        Some(wrap.child(audio_btn))
    }

    fn build_tab_mouse_handlers(tab_id: TabId, cx: &mut Context<VetraWindow>) -> TabMouseHandlers {
        TabMouseHandlers {
            activate: Box::new(
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    if this.settings.alt_click_toggle_tab_load
                        && super::super::tabs::is_alt_only_modifier(event.modifiers)
                    {
                        this.toggle_tab_loaded(tab_id, cx);
                        cx.stop_propagation();
                        return;
                    }
                    this.activate_tab(tab_id, cx);
                    if !this.toolbar.customize_active && this.settings.tab_drag_reorder {
                        this.begin_tab_drag(
                            tab_id,
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                            cx,
                        );
                    }
                    cx.stop_propagation();
                }),
            ),
            middle_down: Box::new(cx.listener(move |this, _, _, _| {
                if this.settings.middle_click_close_tab {
                    this.tab_context_menu.middle_pressed_tab = Some(tab_id);
                }
            })),
            middle_up: Box::new(cx.listener(move |this, _, _, cx| {
                if this.tab_context_menu.middle_pressed_tab.take() == Some(tab_id)
                    && this.settings.middle_click_close_tab
                {
                    this.close_tab(tab_id, cx);
                }
            })),
            right_down: Box::new(cx.listener(move |this, _, _, cx| {
                this.tab_context_menu.right_pressed_tab = Some(tab_id);
                cx.stop_propagation();
            })),
            right_up: Box::new(
                cx.listener(move |this, event: &gpui::MouseUpEvent, window, cx| {
                    if this.tab_context_menu.right_pressed_tab.take() == Some(tab_id) {
                        this.open_tab_context_menu(tab_id, event.position, window, cx);
                        cx.stop_propagation();
                    }
                }),
            ),
        }
    }

    fn build_tab_motion(
        &self,
        visuals: Box<TabChipVisuals>,
        cx: &mut Context<VetraWindow>,
    ) -> InteractiveMotion {
        let tab_id = visuals.tab_id;
        let is_active = visuals.is_active;
        let (hover_spring, active_spring) =
            resolve_css_motion_springs(&visuals.inactive_style.base);
        let widths_slot = self.window_ref.tab_strip.widths.clone();
        let bounds_slot = self.window_ref.tab_strip.bounds.clone();
        let audio_icon_pos = self.audio_icon_pos;
        let visual_dx = visuals.visual_dx;
        let mouse = Self::build_tab_mouse_handlers(tab_id, cx);

        configure_tab_motion(
            InteractiveMotion::new(("tab", tab_id.0), move |frame| {
                let mut tab_el = apply_animated_interactive_style(
                    div()
                        .id(("tab", tab_id.0))
                        .debug_selector(move || format!("tab-{}", tab_id.0))
                        .relative()
                        .flex()
                        .flex_row(),
                    &visuals.inactive_style,
                    Some(&visuals.active_style),
                    frame,
                )
                .w(px(visuals.rendered_tab_w))
                .min_w(px(0.0))
                .max_w(px(visuals.rendered_tab_w))
                .flex_shrink_0()
                .overflow_hidden()
                .items_center()
                .gap(px(if visuals.is_icon_only {
                    0.0
                } else {
                    visuals.tab_gap_px
                }))
                .line_height(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .on_mouse_down(gpui::MouseButton::Left, mouse.activate)
                .on_mouse_down(gpui::MouseButton::Middle, mouse.middle_down)
                .on_mouse_up(gpui::MouseButton::Middle, mouse.middle_up)
                .on_mouse_down(gpui::MouseButton::Right, mouse.right_down)
                .on_mouse_up(gpui::MouseButton::Right, mouse.right_up);

                if visuals.is_icon_only {
                    tab_el = tab_el.px(px(0.0)).justify_center();
                } else if !visuals.show_title {
                    tab_el = tab_el.justify_between();
                }
                tab_el = tab_el.child(visuals.leading_el);
                let mut pending_audio = visuals.audio_wrapper;
                if audio_icon_pos == TabAudioIconPosition::RightOfSiteIcon
                    && let Some(audio_el) = pending_audio.take()
                {
                    tab_el = tab_el.child(audio_el);
                }
                if visuals.show_title {
                    tab_el = tab_el.child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .opacity(visuals.title_opacity)
                            .child(UiLabel::new(visuals.full_title)),
                    );
                }
                if let Some(audio_el) = pending_audio.take() {
                    tab_el = tab_el.child(audio_el);
                }
                if let Some(close_el) = visuals.close_wrapper {
                    tab_el = tab_el.child(close_el);
                }
                if let Some(badge_el) = visuals.audio_badge {
                    tab_el = tab_el.child(badge_el);
                }
                tab_el
            }),
            is_active,
            hover_spring,
            active_spring,
        )
        .on_bounds(move |bounds| {
            let w = f32::from(bounds.size.width);
            if w > 12.0 {
                widths_slot.borrow_mut().insert(tab_id, w);
                let resting_x =
                    resolve_toolbar_item_resting_x(f32::from(bounds.origin.x), visual_dx);
                bounds_slot.borrow_mut().insert(
                    tab_id,
                    Bounds::new(point(px(resting_x), bounds.origin.y), bounds.size),
                );
            }
        })
    }

    fn wrap_tab_motion_item(
        &self,
        tab_id: TabId,
        open_factor: f32,
        is_dragged: bool,
        visual_dx: f32,
        tab_motion: InteractiveMotion,
    ) -> AnyElement {
        let fade_in_alpha = self
            .window_ref
            .tab_strip
            .item_fade_in
            .get(&tab_id)
            .map_or(1.0, |&started| {
                toolbar_crossfade_progress(started, self.now, self.reduce_motion)
            });
        if open_factor < 0.999 {
            let mr_comp = if self.total_tab_count > 1 {
                -self.gap_px * (1.0 - open_factor)
            } else {
                0.0
            };
            div()
                .flex_shrink_0()
                .mr(px(mr_comp))
                .opacity(open_factor * fade_in_alpha)
                .overflow_hidden()
                .child(tab_motion)
                .into_any_element()
        } else if is_dragged {
            let dragged_wrap = div()
                .flex_shrink_0()
                .relative()
                .left(px(visual_dx))
                .cursor_grabbing()
                .child(tab_motion);
            deferred(dragged_wrap).with_priority(10).into_any_element()
        } else if visual_dx.abs() > 0.05 || fade_in_alpha < 0.999 {
            let mut wrap = div().flex_shrink_0();
            if visual_dx.abs() > 0.05 {
                wrap = wrap.relative().left(px(visual_dx));
            }
            if fade_in_alpha < 0.999 {
                wrap = wrap.opacity(fade_in_alpha);
            }
            wrap.child(tab_motion).into_any_element()
        } else {
            tab_motion.into_any_element()
        }
    }

    fn step_tab_favicon_opacity(
        &self,
        tab_id: TabId,
        is_unloaded: bool,
        active_spring: Option<gpui::SpringConfig>,
        any_favicon_animating: &mut bool,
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
            *any_favicon_animating = true;
        }
        op
    }

    fn resolve_tab_gap_and_show_title(
        inactive_style: &ResolvedInteractiveStyle,
        active_style: &ResolvedInteractiveStyle,
        is_active: bool,
        settled_tab_w: f32,
        audio_state: (f32, f32, bool),
        close_state: (f32, f32, bool),
    ) -> (f32, bool) {
        let (audio_phase, _, show_audio) = audio_state;
        let (_, _, show_close) = close_state;
        let tab_pad_border_x = style_horizontal_pad_and_max_border(inactive_style)
            .max(style_horizontal_pad_and_max_border(active_style));
        let tab_gap_px = if is_active {
            active_style.base.gap.or(inactive_style.base.gap)
        } else {
            inactive_style.base.gap
        }
        .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
        .max(0.0);
        let tab_font_size_px = if is_active {
            active_style
                .base
                .font_size
                .or(inactive_style.base.font_size)
        } else {
            inactive_style.base.font_size
        }
        .unwrap_or(DEFAULT_TAB_FONT_SIZE_PX);
        let audio_extra_px = if show_audio {
            (TAB_CONTROL_INNER_HEIGHT_PX + tab_gap_px) * audio_phase
        } else {
            0.0
        };
        let compact = resolve_tab_compact_chrome_for_controls(
            settled_tab_w,
            tab_pad_border_x,
            tab_gap_px,
            tab_font_size_px,
            show_close,
            audio_extra_px,
        );
        (tab_gap_px, compact.show_title)
    }

    fn render_tab_item(
        &self,
        tab: &vetra_core::Tab,
        input: TabItemFrameInput,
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
        let (_, active_spring) = resolve_css_motion_springs(&inactive_style.base);
        let tab_id = tab.id;
        let settled_tab_w = self
            .layout
            .resolve_tab_width_with_spec_px(input.idx, input.width_spec);
        let rendered_tab_w = if input.open_factor >= 0.999 {
            settled_tab_w
        } else {
            snap_to_device_px(
                (settled_tab_w * input.open_factor).max(0.0),
                self.scale_factor,
            )
        };
        let (title_phase, title_opacity, want_title_render) = input.title_state;
        let is_icon_only = !want_title_render || title_phase < 0.05;
        let use_audio_badge = tab.is_pinned_icon_only() || title_phase < 0.5;
        let (tab_gap_px, fits_title) = Self::resolve_tab_gap_and_show_title(
            &inactive_style,
            &active_style,
            is_active,
            settled_tab_w,
            if use_audio_badge {
                (0.0, 0.0, false)
            } else {
                input.audio_state
            },
            input.close_state,
        );
        let show_title = want_title_render && !is_icon_only && fits_title;
        let favicon_opacity = self.step_tab_favicon_opacity(
            tab_id,
            is_unloaded,
            active_spring,
            any_favicon_animating,
        );
        let leading_el = self.window_ref.render_tab_favicon(tab, favicon_opacity);
        let (is_dragged, visual_dx) = self.resolve_tab_visual_dx(tab_id, rendered_tab_w);
        let close_wrapper = self.render_tab_close_button(tab_id, input.close_state, tab_gap_px, cx);
        let (audio_wrapper, audio_badge) = if use_audio_badge {
            (
                None,
                self.window_ref.render_tab_audio_badge(
                    tab_id,
                    tab.is_audio_muted,
                    input.audio_state,
                    cx,
                ),
            )
        } else {
            (
                self.render_tab_audio_button(
                    tab_id,
                    tab.is_audio_muted,
                    input.audio_state,
                    tab_gap_px,
                    cx,
                ),
                None,
            )
        };
        let tab_motion = self.build_tab_motion(
            Box::new(TabChipVisuals {
                tab_id,
                is_active,
                is_icon_only,
                rendered_tab_w,
                tab_gap_px,
                show_title,
                title_opacity,
                full_title: SharedString::from(tab.title.clone()),
                leading_el,
                audio_wrapper,
                audio_badge,
                close_wrapper,
                inactive_style,
                active_style,
                visual_dx,
            }),
            cx,
        );
        self.wrap_tab_motion_item(tab_id, input.open_factor, is_dragged, visual_dx, tab_motion)
    }
}

pub(super) fn build_tab_mouse_handlers_for(
    tab_id: TabId,
    cx: &mut Context<VetraWindow>,
) -> TabMouseHandlers {
    TabItemRenderCtx::build_tab_mouse_handlers(tab_id, cx)
}

impl VetraWindow {
    fn resolve_tab_strip_bar_inner_width(
        &self,
        bar_style: &vetra_core::style::StyleDeclaration,
        chrome_style: &vetra_core::style::StyleDeclaration,
        root_style: &vetra_core::style::StyleDeclaration,
        viewport_width_px: f32,
        controls_side: Option<WindowControlsSide>,
    ) -> f32 {
        let controls_reserve_px = if controls_side.is_some() {
            WINDOW_CONTROLS_TOTAL_WIDTH_PX
        } else {
            0.0
        };
        let bar_pad_border_x = style_horizontal_pad_and_border(bar_style) + controls_reserve_px;
        let (sampled_vp_w, sampled_inner_w) = self.chrome_metrics.tab_bar_width_sample.get();
        if sampled_vp_w > 4.0 && sampled_inner_w > 4.0 {
            (sampled_inner_w + (viewport_width_px - sampled_vp_w)).max(0.0)
        } else {
            let outer_insets = style_horizontal_outer_insets(root_style)
                + style_horizontal_outer_insets(chrome_style)
                + style_horizontal_margin(bar_style)
                + bar_pad_border_x;
            (viewport_width_px - outer_insets).max(0.0)
        }
    }

    fn resolve_new_tab_button_width(
        &self,
        new_tab_style: &ResolvedInteractiveStyle,
        scale_factor: f32,
    ) -> f32 {
        let new_tab_margin_x = new_tab_style.base.margin.map_or(0.0, |m| {
            snap_to_device_px(m.left, scale_factor) + snap_to_device_px(m.right, scale_factor)
        });
        let measured_nt_w = self.chrome_metrics.measured_new_tab_btn_width.get();
        if measured_nt_w > 4.0 {
            (measured_nt_w + new_tab_margin_x).max(0.0)
        } else {
            estimate_snapped_control_outer_width(
                &new_tab_style.base,
                TAB_CONTROL_INNER_HEIGHT_PX,
                scale_factor,
            )
        }
    }

    pub(super) fn compute_live_tab_open_factors(
        &self,
        now: Instant,
        reduce_motion: bool,
    ) -> Vec<f32> {
        self.state
            .tabs
            .iter()
            .map(|tab| {
                if reduce_motion {
                    1.0
                } else if let Some(&opened_at) = self.tab_strip.opening_tabs.get(&tab.id) {
                    let elapsed =
                        opened_at.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32());
                    let raw = (elapsed / TAB_OPEN_ANIM_DURATION.as_secs_f32()).clamp(0.0, 1.0);
                    if raw >= 0.999 {
                        1.0
                    } else {
                        m3_standard(raw).clamp(0.02, 1.0)
                    }
                } else {
                    1.0
                }
            })
            .collect()
    }

    fn collect_active_closing_tab_ghosts(
        &self,
        gap_px: f32,
        scale_factor: f32,
        now: Instant,
        reduce_motion: bool,
    ) -> (Vec<ActiveClosingTabGhost<'_>>, f32) {
        let snapped_gap_dp = gpui_round_to_device_px(gap_px.max(0.0), scale_factor).max(0.0);
        let mut active_ghosts = Vec::new();
        let mut closing_ghosts_dp = 0.0_f32;
        for ghost_vis in &self.tab_strip.closing_tabs {
            let (raw_width_px, raw_margin_right_px, opacity) =
                ghost_vis.ghost.metrics(now, reduce_motion);
            if raw_width_px <= 0.5 && opacity <= 0.01 {
                continue;
            }
            let width_dp = gpui_round_half_toward_zero(raw_width_px.max(0.0) * scale_factor);
            let mr_dp = gpui_round_half_toward_zero(raw_margin_right_px * scale_factor)
                .clamp(-snapped_gap_dp, 0.0);
            closing_ghosts_dp += (width_dp + snapped_gap_dp + mr_dp).max(0.0);
            active_ghosts.push(ActiveClosingTabGhost {
                visual: ghost_vis,
                width_px: width_dp / scale_factor,
                margin_right_px: mr_dp / scale_factor,
                opacity,
            });
        }
        (active_ghosts, closing_ghosts_dp / scale_factor)
    }

    fn resolve_tab_strip_chrome_metrics(&self, scale_factor: f32) -> (f32, f32, f32, f32) {
        let (min_tab_width_px, max_tab_width_px) = self.resolve_tab_width_bounds();
        let new_tab_style = resolve_interactive_style(&self.stylesheet, None, &["new-tab-button"]);
        let new_tab_btn_width_px = self.resolve_new_tab_button_width(&new_tab_style, scale_factor);
        let tab_bar_gap_px = self
            .stylesheet
            .resolve(None, &["tab-bar"])
            .gap
            .unwrap_or(6.0)
            .max(0.0);
        (
            min_tab_width_px,
            max_tab_width_px,
            tab_bar_gap_px,
            new_tab_btn_width_px,
        )
    }

    pub(super) fn resolve_tab_strip_min_width_px(&self, scale_factor: f32) -> f32 {
        let (min_tab_width_px, _, tab_bar_gap_px, new_tab_btn_width_px) =
            self.resolve_tab_strip_chrome_metrics(scale_factor);
        // Reserve room for at least one minimum-width tab plus the new-tab button.
        let one_tab_min_px = min_tab_width_px.min(180.0);
        one_tab_min_px + tab_bar_gap_px + new_tab_btn_width_px
    }

    pub(super) fn resolve_tab_strip_preferred_width_px(&self, scale_factor: f32) -> f32 {
        let (_, max_tab_width_px, tab_bar_gap_px, new_tab_btn_width_px) =
            self.resolve_tab_strip_chrome_metrics(scale_factor);
        let compact_w = self.resolve_pinned_icon_only_tab_width_px();
        let tab_count = self.state.tabs.len().max(1);
        let count_f = vetra_core::num::usize_to_f32(tab_count);
        let pinned_count = self.state.pinned_tab_count();
        let pinned_sep_w = if pinned_count > 0 && pinned_count < self.state.tabs.len() {
            snap_stroke_to_device_px(1.0, scale_factor) + tab_bar_gap_px
        } else {
            0.0
        };
        let tabs_sum_w: f32 = if self.state.tabs.is_empty() {
            max_tab_width_px
        } else {
            self.state
                .tabs
                .iter()
                .map(|t| {
                    if t.is_pinned_icon_only() {
                        compact_w
                    } else {
                        max_tab_width_px
                    }
                })
                .sum()
        };
        let tabs_w = tabs_sum_w + (count_f - 1.0) * tab_bar_gap_px + pinned_sep_w;
        let preferred = tabs_w + tab_bar_gap_px + new_tab_btn_width_px;
        preferred.max(self.resolve_tab_strip_min_width_px(scale_factor))
    }

    fn resolve_tab_width_bounds(&self) -> (f32, f32) {
        let theme_min_u16 = resolve_theme_min_tab_width_px(&self.stylesheet);
        let theme_min_tab_width_px = f32::from(theme_min_u16);
        let base_tab_decl = self.stylesheet.resolve(None, &["tab"]);
        let explicit_css_tab_w = base_tab_decl.width.and_then(|len| match len {
            vetra_core::style::Length::Px(v) if v > 0.0 => Some(v.max(theme_min_tab_width_px)),
            _ => None,
        });
        let css_max_tab_w = base_tab_decl.max_width.and_then(|len| match len {
            vetra_core::style::Length::Px(v) if v > 0.0 => Some(v),
            _ => None,
        });
        let min_tab_width_px = explicit_css_tab_w.unwrap_or(f32::from(
            self.settings
                .tab_min_width
                .resolve_px(theme_min_u16, self.settings.tab_max_width_px),
        ));
        let mut max_tab_width_px = explicit_css_tab_w
            .unwrap_or(f32::from(self.settings.tab_max_width_px))
            .max(min_tab_width_px);
        if let Some(css_max) = css_max_tab_w
            && explicit_css_tab_w.is_none()
        {
            max_tab_width_px = max_tab_width_px.min(css_max.max(min_tab_width_px));
        }
        (min_tab_width_px, max_tab_width_px)
    }

    pub(super) fn step_tab_audio_indicators(
        &self,
        min_tab_width_px: f32,
        now: Instant,
        reduce_motion: bool,
    ) -> TabAudioStepResult {
        let base_tab_decl = self.stylesheet.resolve(None, &["tab"]);
        let base_tab_pad_border_x = {
            let inactive = resolve_interactive_style(&self.stylesheet, None, &["tab"]);
            let active = resolve_interactive_style(&self.stylesheet, None, &["tab", "active"]);
            style_horizontal_pad_and_max_border(&inactive)
                .max(style_horizontal_pad_and_max_border(&active))
        };
        let base_tab_gap_px = base_tab_decl
            .gap
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);

        let mut any_animating = false;
        let mut states = Vec::with_capacity(self.state.tabs.len());
        let mut per_tab_floors_px = Vec::with_capacity(self.state.tabs.len());
        let mut audio_map = self.favicons.tab_audio_reveal.borrow_mut();
        for tab in &self.state.tabs {
            let want_audio = tab.shows_audio_indicator();
            let (phase, opacity, show) = if want_audio || audio_map.contains_key(&tab.id) {
                let entry = audio_map
                    .entry(tab.id)
                    .or_insert_with(|| CollapseMotionState::new_inline(false, now));
                let cframe = entry.step(
                    want_audio,
                    Some(TAB_CONTROL_INNER_HEIGHT_PX),
                    now,
                    reduce_motion,
                );
                if !cframe.settled {
                    any_animating = true;
                }
                if !want_audio && !cframe.should_render {
                    audio_map.remove(&tab.id);
                    (0.0, 0.0, false)
                } else {
                    (
                        cframe.phase.clamp(0.0, 1.0),
                        cframe.content_opacity.clamp(0.0, 1.0),
                        cframe.should_render,
                    )
                }
            } else {
                (0.0, 0.0, false)
            };
            states.push((phase, opacity, show));
            let floor_px = if !tab.is_pinned_icon_only() && show && phase > 1e-3 {
                let audio_extra = (TAB_CONTROL_INNER_HEIGHT_PX + base_tab_gap_px) * phase;
                let close_extra = if tab.pinned {
                    0.0
                } else {
                    base_tab_gap_px + TAB_CONTROL_INNER_HEIGHT_PX
                };
                let icons_floor =
                    base_tab_pad_border_x + TAB_FAVICON_SIZE_PX + close_extra + audio_extra;
                min_tab_width_px.max(icons_floor)
            } else {
                min_tab_width_px
            };
            per_tab_floors_px.push(floor_px);
        }
        TabAudioStepResult {
            states,
            per_tab_floors_px,
            any_animating,
        }
    }

    pub(super) fn step_tab_close_reveals(
        &self,
        now: Instant,
        reduce_motion: bool,
    ) -> TabCloseStepResult {
        let mut any_animating = false;
        let mut states = Vec::with_capacity(self.state.tabs.len());
        let mut close_map = self.tab_strip.tab_close_reveal.borrow_mut();
        for tab in &self.state.tabs {
            let want_close = !tab.pinned;
            let state = if let Some(entry) = close_map.get_mut(&tab.id) {
                let cframe = entry.step(
                    want_close,
                    Some(TAB_CONTROL_INNER_HEIGHT_PX),
                    now,
                    reduce_motion,
                );
                if !cframe.settled {
                    any_animating = true;
                }
                if cframe.settled {
                    close_map.remove(&tab.id);
                    if want_close {
                        (1.0, 1.0, true)
                    } else {
                        (0.0, 0.0, false)
                    }
                } else {
                    (
                        cframe.phase.clamp(0.0, 1.0),
                        cframe.content_opacity.clamp(0.0, 1.0),
                        cframe.should_render,
                    )
                }
            } else if want_close {
                (1.0, 1.0, true)
            } else {
                (0.0, 0.0, false)
            };
            states.push(state);
        }
        TabCloseStepResult {
            states,
            any_animating,
        }
    }

    pub(super) fn step_tab_title_reveals(
        &self,
        now: Instant,
        reduce_motion: bool,
    ) -> TabTitleStepResult {
        let mut any_animating = false;
        let mut states = Vec::with_capacity(self.state.tabs.len());
        let mut title_map = self.tab_strip.tab_title_reveal.borrow_mut();
        for tab in &self.state.tabs {
            let want_title = !tab.is_pinned_icon_only();
            let state = if let Some(entry) = title_map.get_mut(&tab.id) {
                let cframe = entry.step(want_title, Some(160.0), now, reduce_motion);
                if !cframe.settled {
                    any_animating = true;
                }
                if cframe.settled {
                    title_map.remove(&tab.id);
                    if want_title {
                        (1.0, 1.0, true)
                    } else {
                        (0.0, 0.0, false)
                    }
                } else {
                    (
                        cframe.phase.clamp(0.0, 1.0),
                        cframe.content_opacity.clamp(0.0, 1.0),
                        cframe.should_render,
                    )
                }
            } else if want_title {
                (1.0, 1.0, true)
            } else {
                (0.0, 0.0, false)
            };
            states.push(state);
        }
        TabTitleStepResult {
            states,
            any_animating,
        }
    }

    pub(super) fn render_tab_audio_badge(
        &self,
        tab_id: TabId,
        is_audio_muted: bool,
        audio_state: (f32, f32, bool),
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let (audio_phase, audio_opacity, show_audio) = audio_state;
        if !show_audio || audio_opacity <= 0.005 {
            return None;
        }
        let palette = self.ui_palette();
        let tab_strings = self.settings.language.strings();
        let audio_bounds = Rc::new(RefCell::new(None));
        let audio_bounds_probe = audio_bounds.clone();
        let audio_tip = if is_audio_muted {
            tab_strings.page_menu_media_unmute
        } else {
            tab_strings.page_menu_media_mute
        };
        let on_audio_hover = Self::chrome_tooltip_hover_listener(
            SharedString::from(format!("tab-audio-badge-{}", tab_id.0)),
            audio_tip,
            self.chrome_tooltip_shortcut_hint(ShortcutAction::MuteTab),
            audio_bounds,
            cx,
        );
        let on_toggle_mute = cx.listener(move |this, _, _, cx| {
            this.toggle_tab_mute(tab_id, cx);
        });
        let audio_glyph = if is_audio_muted {
            IconGlyph::VolumeOff
        } else {
            IconGlyph::Volume2
        };
        let badge_size = (10.0 + 4.0 * audio_phase).clamp(10.0, 14.0);
        let badge_btn = InteractiveMotion::new(("tab-audio-badge", tab_id.0), move |aframe| {
            let bg = apply_press_tint(
                lerp_hsla(palette.card_bg, palette.popup_item_hover_bg, aframe.hover),
                aframe.press,
            );
            let icon_opacity = if is_audio_muted {
                0.78 + 0.22 * aframe.hover
            } else {
                1.0
            };
            div()
                .id(("tab-audio-badge", tab_id.0))
                .debug_selector(move || format!("tab-audio-badge-{}", tab_id.0))
                .w(px(badge_size))
                .h(px(badge_size))
                .rounded_full()
                .bg(bg)
                .border_1()
                .border_color(palette.popup_border)
                .flex()
                .items_center()
                .justify_center()
                .opacity(icon_opacity)
                .on_hover(on_audio_hover)
                .on_click(on_toggle_mute)
                .child(VectorIcon::new(audio_glyph).size(9.0))
        })
        .on_bounds(move |b| {
            *audio_bounds_probe.borrow_mut() = Some(b);
        });
        Some(
            div()
                .absolute()
                .right(px(2.0))
                .bottom(px(2.0))
                .opacity(audio_opacity)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(gpui::MouseButton::Middle, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(badge_btn),
        )
    }

    fn build_horizontal_tab_width_specs(
        &self,
        title_step: &TabTitleStepResult,
        audio_step: &TabAudioStepResult,
        bar_avail_for_tabs_px: f32,
        gap_px: f32,
        min_tab_width_px: f32,
        max_tab_width_px: f32,
    ) -> Vec<TabWidthSpec> {
        let compact_w = self.resolve_pinned_icon_only_tab_width_px();
        let n = self.state.tabs.len();
        let mut fixed_count = 0usize;
        let mut flex_count = 0usize;
        for &(phase, _, _) in &title_step.states {
            if phase <= 0.001 {
                fixed_count += 1;
            } else {
                flex_count += 1;
            }
        }
        let gaps_w = vetra_core::num::usize_to_f32(n.saturating_sub(1)) * gap_px.max(0.0);
        let avail_flex = (bar_avail_for_tabs_px
            - gaps_w
            - vetra_core::num::usize_to_f32(fixed_count) * compact_w)
            .max(0.0);
        let flex_ref_w = if flex_count > 0 {
            (avail_flex / vetra_core::num::usize_to_f32(flex_count))
                .clamp(min_tab_width_px, max_tab_width_px)
        } else {
            max_tab_width_px
        };
        title_step
            .states
            .iter()
            .enumerate()
            .map(|(i, &(phase, _, _))| {
                if phase <= 0.001 {
                    TabWidthSpec::Fixed(compact_w)
                } else if phase >= 0.999 {
                    TabWidthSpec::Flex {
                        floor_px: audio_step.per_tab_floors_px[i],
                    }
                } else {
                    TabWidthSpec::Fixed(compact_w + (flex_ref_w - compact_w) * phase)
                }
            })
            .collect()
    }

    pub(super) fn step_pinned_separator_reveal(
        &self,
        extent_px: f32,
        now: Instant,
        reduce_motion: bool,
    ) -> PinnedSeparatorStepResult {
        let pinned_count = self.state.pinned_tab_count();
        let want_visible = pinned_count > 0 && pinned_count < self.state.tabs.len();
        if want_visible {
            self.tab_strip.pinned_separator_last_index.set(pinned_count);
        }
        let mut slot = self.tab_strip.pinned_separator_reveal.borrow_mut();
        let state = slot.get_or_insert_with(|| CollapseMotionState::new_inline(want_visible, now));
        let cframe = state.step(want_visible, Some(extent_px.max(1.0)), now, reduce_motion);
        let insert_index = if want_visible {
            pinned_count
        } else {
            self.tab_strip
                .pinned_separator_last_index
                .get()
                .min(self.state.tabs.len())
        };
        PinnedSeparatorStepResult {
            phase: cframe.phase.clamp(0.0, 1.0),
            opacity: cframe.content_opacity.clamp(0.0, 1.0),
            should_render: cframe.should_render,
            insert_index,
            want_visible,
            any_animating: !cframe.settled,
        }
    }

    fn reconcile_tab_strip_scroll(
        &self,
        layout: &TabBarLayout,
        width_specs: &[TabWidthSpec],
        gap_px: f32,
        reduce_motion: bool,
    ) {
        if !layout.is_overflowing {
            *self.tab_strip.scroll_hold_task.borrow_mut() = None;
            self.tab_strip.pending_reveal_tab.set(None);
            if layout.is_scrollable {
                let actual_left =
                    (-f32::from(self.tab_strip.scroll.offset().x)).clamp(0.0, layout.max_scroll_px);
                if actual_left > 0.25 {
                    let out = self.tab_strip.smooth_scroll.borrow_mut().animate_to_target(
                        0.0,
                        actual_left,
                        layout.max_scroll_px,
                        reduce_motion,
                    );
                    if reduce_motion {
                        self.tab_strip.scroll.set_offset(point(px(-out), px(0.0)));
                    }
                }
            } else if f32::from(self.tab_strip.scroll.offset().x).abs() > 0.25
                || self.tab_strip.smooth_scroll.borrow().active
            {
                self.tab_strip.smooth_scroll.borrow_mut().sync_direct(0.0);
                self.tab_strip.scroll.set_offset(point(px(0.0), px(0.0)));
            }
        } else if let Some(reveal_id) = self.tab_strip.pending_reveal_tab.take()
            && let Some(tab_idx) = self.state.tabs.iter().position(|t| t.id == reveal_id)
        {
            let actual_left = (-f32::from(self.tab_strip.scroll.offset().x))
                .clamp(0.0, layout.settled_max_scroll_px);
            let base_left = {
                let s = self.tab_strip.smooth_scroll.borrow();
                if s.active {
                    s.target_top_px
                } else {
                    actual_left
                }
            };
            let settled_widths: Vec<f32> = (0..self.state.tabs.len())
                .map(|i| layout.resolve_tab_width_with_spec_px(i, width_specs[i]))
                .collect();
            let next_target = compute_reveal_tab_scroll_target_for_widths(
                tab_idx,
                &settled_widths,
                gap_px,
                layout.settled_strip_viewport_width_px,
                base_left,
            );
            let out = self.tab_strip.smooth_scroll.borrow_mut().animate_to_target(
                next_target,
                actual_left,
                layout.settled_max_scroll_px,
                reduce_motion,
            );
            if reduce_motion {
                self.tab_strip
                    .scroll
                    .set_offset(point(px(-out.min(layout.max_scroll_px)), px(0.0)));
            }
        }
    }

    fn render_tab_scroll_button(
        spec: &TabScrollButtonSpec<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let style = spec.new_tab_style.clone();
        let (nt_hover_spring, _) = resolve_css_motion_springs(&style.base);
        let max_s = spec.layout.settled_max_scroll_px;
        let bounds = Rc::new(RefCell::new(None));
        let bounds_probe = bounds.clone();
        let on_hover = Self::chrome_tooltip_hover_listener(spec.id, spec.tooltip, None, bounds, cx);
        let direction = spec.direction;
        let scroll_step_px = spec.scroll_step_px;
        let on_down = cx.listener(move |this, _, _, cx| {
            this.start_tab_bar_scroll_hold(direction, scroll_step_px, max_s, cx);
            cx.stop_propagation();
        });
        let id = spec.id;
        let arrow_btn_w = spec.arrow_btn_w;
        let enabled_opacity = spec.enabled_opacity;
        let glyph = spec.glyph;
        let enabled = spec.enabled;
        let scroll_btn = InteractiveMotion::new(id, move |frame| {
            let mut btn = apply_animated_interactive_style(
                div()
                    .id(id)
                    .w(px(arrow_btn_w))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center(),
                &style,
                None,
                frame,
            )
            .opacity(enabled_opacity)
            .on_hover(on_hover)
            .child(
                div()
                    .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(VectorIcon::new(glyph).size(14.0)),
            );
            if enabled {
                btn = btn.on_mouse_down(gpui::MouseButton::Left, on_down);
            }
            btn
        })
        .disabled(!enabled)
        .hover_spring(nt_hover_spring)
        .on_bounds(move |b| {
            *bounds_probe.borrow_mut() = Some(b);
        });

        let mut slot = div()
            .w(px(spec.layout.arrow_button_clip_width_px))
            .flex_shrink_0()
            .overflow_hidden()
            .flex()
            .opacity(spec.arrows_phase);
        if direction < 0.0 {
            slot = slot
                .mr(px(spec.layout.arrow_button_neg_margin_px))
                .justify_end();
        } else {
            slot = slot
                .ml(px(spec.layout.arrow_button_neg_margin_px))
                .justify_start();
        }
        slot.child(scroll_btn).into_any_element()
    }

    fn render_tab_fade_ghosts(&self, now: Instant, reduce_motion: bool) -> Vec<AnyElement> {
        let mut nodes = Vec::new();
        for ghost in &self.tab_strip.fade_ghosts {
            let opacity = ghost.opacity(now, reduce_motion);
            if opacity <= 0.005 {
                continue;
            }
            let chip = self
                .render_static_tab_visual(&ghost.payload, ghost.w, ghost.w)
                .h(px(ghost.h))
                .opacity(opacity);
            let ghost_node = if let Some((clip_l, clip_r)) = ghost.clip_x {
                let clip_w = (clip_r - clip_l).max(0.0);
                if clip_w <= 0.5 {
                    continue;
                }
                div()
                    .absolute()
                    .left(px(clip_l))
                    .top_0()
                    .w(px(clip_w))
                    .h_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left(px(ghost.x - clip_l))
                            .top(px(ghost.y))
                            .child(chip),
                    )
            } else {
                div()
                    .absolute()
                    .left(px(ghost.x))
                    .top(px(ghost.y))
                    .child(chip)
            };
            nodes.push(ghost_node.into_any_element());
        }
        nodes
    }

    fn render_tab_strip_scroll_host(&self, params: TabStripScrollHostParams<'_>) -> AnyElement {
        let layout = params.layout;
        let strip_scroll = div()
            .id("tab-strip-scroll")
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(params.gap_px))
            .overflow_x_scroll()
            .track_scroll(&self.tab_strip.scroll)
            .children(params.tab_items);

        let strip_vp_slot = self.tab_strip.viewport_bounds.clone();
        let strip_viewport_probe = canvas(
            move |bounds, _window, _cx| {
                if f32::from(bounds.size.width) > 4.0 {
                    *strip_vp_slot.borrow_mut() = Some(bounds);
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0();
        let extra_strip_w = if params.reduce_motion {
            0.0
        } else {
            snap_to_device_px(self.tab_strip.extra_width.x, params.scale_factor)
        };
        let non_strip_siblings_w = params.new_tab_btn_width_px
            + params.gap_px
            + if layout.show_scroll_buttons {
                2.0 * (layout.arrow_button_clip_width_px
                    + layout.arrow_button_neg_margin_px
                    + params.gap_px)
            } else {
                0.0
            };
        let max_strip_host_w =
            (params.bar_inner_width_px - non_strip_siblings_w).max(layout.strip_viewport_width_px);
        let strip_host_w = if extra_strip_w > 0.05 {
            (layout.strip_viewport_width_px + extra_strip_w).min(max_strip_host_w)
        } else {
            layout.strip_viewport_width_px
        };
        let mut strip_host = div()
            .relative()
            .w(px(strip_host_w))
            .flex_shrink_0()
            .overflow_hidden();
        if extra_strip_w < -0.05 {
            strip_host = strip_host.mr(px(extra_strip_w.max(-layout.strip_viewport_width_px)));
        }
        strip_host
            .child(strip_viewport_probe)
            .child(strip_scroll)
            .child(
                TabStripScrollOverlay::new(
                    "tab-strip-scroll-overlay",
                    self.tab_strip.scroll.clone(),
                    self.tab_strip.smooth_scroll.clone(),
                )
                .scrollable(layout.is_scrollable)
                .wheel_enabled(self.settings.tab_bar_wheel_scroll)
                .max_scroll(layout.max_scroll_px, layout.settled_max_scroll_px)
                .fade_color(params.fade_color),
            )
            .into_any_element()
    }

    fn render_new_tab_button(
        &self,
        new_tab_style: &ResolvedInteractiveStyle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let new_tab_style = new_tab_style.clone();
        let (nt_hover_spring, _) = resolve_css_motion_springs(&new_tab_style.base);
        let on_new_tab = cx.listener(|this, _, window, cx| {
            this.open_new_tab(InternalPage::NewTab.url().to_string(), cx);
            this.focus_address_bar(window, cx);
        });
        let nt_bounds = Rc::new(RefCell::new(None));
        let nt_bounds_probe = nt_bounds.clone();
        let on_nt_hover = Self::chrome_tooltip_hover_listener(
            "new-tab-btn",
            self.settings.language.strings().shortcut_new_tab,
            self.chrome_tooltip_shortcut_hint(ShortcutAction::NewTab),
            nt_bounds,
            cx,
        );
        let nt_width_slot = self.chrome_metrics.measured_new_tab_btn_width.clone();
        InteractiveMotion::new("new-tab-btn", move |frame| {
            apply_animated_interactive_style(
                div()
                    .id("new-tab-btn")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center(),
                &new_tab_style,
                None,
                frame,
            )
            .on_hover(on_nt_hover)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(on_new_tab)
            .child(tab_icon_slot(IconGlyph::Plus))
        })
        .hover_spring(nt_hover_spring)
        .on_bounds(move |bounds| {
            *nt_bounds_probe.borrow_mut() = Some(bounds);
            let w = f32::from(bounds.size.width);
            if w > 4.0 {
                nt_width_slot.set(w);
            }
        })
        .into_any_element()
    }

    fn solve_tab_bar_layout(
        &self,
        mut input: TabBarLayoutInput<'_>,
        width_specs: &[TabWidthSpec],
        pinned_sep_width_px: f32,
        settled_pinned_sep_width_px: f32,
        now: Instant,
        reduce_motion: bool,
    ) -> (TabBarLayout, f32) {
        input.arrows_phase = None;
        let probe_layout = compute_tab_bar_layout_with_specs(
            input,
            width_specs,
            pinned_sep_width_px,
            settled_pinned_sep_width_px,
        );
        let arrows_phase = self.tab_strip.scroll_buttons.borrow_mut().step_reveal(
            probe_layout.wants_scroll_buttons,
            now,
            reduce_motion,
        );
        input.arrows_phase = Some(arrows_phase);
        let layout = compute_tab_bar_layout_with_specs(
            input,
            width_specs,
            pinned_sep_width_px,
            settled_pinned_sep_width_px,
        );
        (layout, arrows_phase)
    }

    fn build_tab_strip_items(
        &self,
        input: &TabStripItemsBuildInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let item_ctx = TabItemRenderCtx {
            window_ref: self,
            layout: input.layout,
            scale_factor: input.timing.scale_factor,
            now: input.timing.now,
            reduce_motion: input.timing.reduce_motion,
            gap_px: input.layout.snapped_gap_px,
            total_tab_count: self.state.tabs.len(),
            audio_icon_pos: self.settings.tab_audio_icon_position,
            active_tab_drag: self.tab_strip.drag.filter(|d| d.dragging),
            strip_vp_bounds: *self.tab_strip.viewport_bounds.borrow(),
            tab_bounds_snapshot: self.tab_strip.bounds.borrow().clone(),
        };
        let mut any_favicon_animating = false;
        let mut tab_items: Vec<AnyElement> =
            Vec::with_capacity(self.state.tabs.len() + input.active_ghosts.len() + 1);
        for (idx, tab) in self.state.tabs.iter().enumerate() {
            tab_items.push(item_ctx.render_tab_item(
                tab,
                TabItemFrameInput {
                    idx,
                    open_factor: input.live_tab_factors[idx],
                    audio_state: input.audio_step.states[idx],
                    close_state: input.close_step.states[idx],
                    title_state: input.title_step.states[idx],
                    width_spec: input.width_specs[idx],
                },
                &mut any_favicon_animating,
                cx,
            ));
        }
        if input.pinned_sep.should_render && !tab_items.is_empty() {
            let sf = sanitize_scale_factor(input.timing.scale_factor);
            let line_w = snap_stroke_to_device_px(1.0, sf);
            let gap_px = input.layout.snapped_gap_px;
            let full_slot_w = line_w + gap_px;
            let live_slot_w = snap_to_device_px(full_slot_w * input.pinned_sep.phase, sf);
            let box_w = live_slot_w.min(line_w);
            let neg_mr = (live_slot_w - gap_px - box_w).min(0.0);
            let line_color = self.ui_palette().text_muted.opacity(0.35);
            let sep_el = div()
                .id("tab-pinned-separator")
                .debug_selector(|| "tab-pinned-separator".to_string())
                .flex_shrink_0()
                .w(px(box_w))
                .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                .mr(px(neg_mr))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .opacity(input.pinned_sep.opacity)
                .child(
                    div()
                        .w(px(line_w))
                        .h(px(16.0))
                        .rounded_full()
                        .bg(line_color),
                )
                .into_any_element();
            let sep_idx = input.pinned_sep.insert_index.min(tab_items.len());
            tab_items.insert(sep_idx, sep_el);
        }
        if any_favicon_animating
            || input.audio_step.any_animating
            || input.close_step.any_animating
            || input.title_step.any_animating
            || input.pinned_sep.any_animating
        {
            window.request_animation_frame();
        }
        let sep_offset_for = |visual_idx: usize| -> usize {
            usize::from(
                input.pinned_sep.should_render && visual_idx >= input.pinned_sep.insert_index,
            )
        };
        for ghost in input.active_ghosts {
            let ghost_el = self
                .render_static_tab_visual(
                    &ghost.visual.snapshot,
                    ghost.visual.ghost.initial_width_px,
                    ghost.width_px,
                )
                .mr(px(ghost.margin_right_px))
                .opacity(ghost.opacity);
            let raw_ix = ghost.visual.ghost.visual_index;
            let insert_ix = (raw_ix + sep_offset_for(raw_ix)).min(tab_items.len());
            tab_items.insert(insert_ix, ghost_el.into_any_element());
        }
        tab_items
    }

    fn build_tab_strip_width_probe(&self) -> impl IntoElement {
        let width_sample_slot = self.chrome_metrics.tab_bar_width_sample.clone();
        let bar_bounds_slot = self.tab_strip.bar_bounds.clone();
        canvas(
            move |bounds, window, _cx| {
                let measured_w = f32::from(bounds.size.width);
                if measured_w > 4.0 {
                    width_sample_slot.set((f32::from(window.viewport_size().width), measured_w));
                    bar_bounds_slot.set(Some(bounds));
                }
            },
            |_bounds, (), _window, _cx| {},
        )
        .absolute()
        .inset_0()
    }

    fn resolve_tab_strip_scroll_arrow_state(
        &self,
        layout: &TabBarLayout,
        timing: TabStripFrameTiming,
    ) -> (bool, bool, f32, f32, f32) {
        let scroll_step_px = (layout.base_tab_width_px * 2.5)
            .max(layout.settled_strip_viewport_width_px * 0.4)
            .clamp(120.0, 360.0);
        let scroll_max_bound = layout.settled_max_scroll_px.max(layout.max_scroll_px);
        let live_left = (-f32::from(self.tab_strip.scroll.offset().x)).clamp(0.0, scroll_max_bound);
        let effective_left = {
            let s = self.tab_strip.smooth_scroll.borrow();
            if s.active { s.target_top_px } else { live_left }
        };
        let can_scroll_left = layout.wants_scroll_buttons && effective_left > 0.5;
        let can_scroll_right =
            layout.wants_scroll_buttons && effective_left + 0.5 < layout.settled_max_scroll_px;
        let (left_enabled_opacity, right_enabled_opacity) = if layout.show_scroll_buttons {
            self.tab_strip.scroll_buttons.borrow_mut().step_enabled(
                can_scroll_left,
                can_scroll_right,
                timing.now,
                timing.reduce_motion,
            )
        } else {
            (0.38, 0.38)
        };
        (
            can_scroll_left,
            can_scroll_right,
            left_enabled_opacity,
            right_enabled_opacity,
            scroll_step_px,
        )
    }

    fn assemble_tab_strip_bar(
        &self,
        scroll_host_params: TabStripScrollHostParams<'_>,
        new_tab_style: &ResolvedInteractiveStyle,
        arrows_phase: f32,
        file_drop_indicator: (f32, Option<f32>),
        timing: TabStripFrameTiming,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let layout = scroll_host_params.layout;
        let gap_px = scroll_host_params.gap_px;
        let (
            can_scroll_left,
            can_scroll_right,
            left_enabled_opacity,
            right_enabled_opacity,
            scroll_step_px,
        ) = self.resolve_tab_strip_scroll_arrow_state(layout, timing);
        let arrow_btn_w = snap_to_device_px(TAB_SCROLL_BTN_WIDTH_PX, timing.scale_factor);
        let strings = self.settings.language.strings();
        let (drop_opacity, drop_marker_x) = file_drop_indicator;
        let drop_accent = self.ui_palette().accent_border;

        let mut bar = div()
            .id("tab-strip")
            .relative()
            .w_full()
            .flex()
            .flex_row()
            .gap(px(gap_px))
            .rounded(px(6.0))
            .overflow_hidden()
            .items_center()
            .child(self.build_tab_strip_width_probe());
        if layout.show_scroll_buttons {
            bar = bar.child(Self::render_tab_scroll_button(
                &TabScrollButtonSpec {
                    id: "tab-scroll-left",
                    direction: -1.0,
                    glyph: IconGlyph::ChevronLeft,
                    tooltip: strings.tooltip_scroll_tabs_left,
                    new_tab_style,
                    arrow_btn_w,
                    scroll_step_px,
                    layout,
                    enabled: can_scroll_left,
                    enabled_opacity: left_enabled_opacity,
                    arrows_phase,
                },
                cx,
            ));
        }
        bar = bar
            .children(self.render_tab_fade_ghosts(timing.now, timing.reduce_motion))
            .child(self.render_tab_strip_scroll_host(scroll_host_params));
        if layout.show_scroll_buttons {
            bar = bar.child(Self::render_tab_scroll_button(
                &TabScrollButtonSpec {
                    id: "tab-scroll-right",
                    direction: 1.0,
                    glyph: IconGlyph::ChevronRight,
                    tooltip: strings.tooltip_scroll_tabs_right,
                    new_tab_style,
                    arrow_btn_w,
                    scroll_step_px,
                    layout,
                    enabled: can_scroll_right,
                    enabled_opacity: right_enabled_opacity,
                    arrows_phase,
                },
                cx,
            ));
        }
        bar = bar.child(self.render_new_tab_button(new_tab_style, cx));
        if drop_opacity > 0.005
            && let Some(marker_x) = drop_marker_x
            && let Some(bar_bounds) = self.tab_strip.bar_bounds.get()
        {
            let bar_left = f32::from(bar_bounds.origin.x);
            let bar_w = f32::from(bar_bounds.size.width);
            let marker_w = 2.5_f32;
            let rel_left =
                (marker_x - bar_left - marker_w * 0.5).clamp(0.0, (bar_w - marker_w).max(0.0));
            bar = bar.child(
                div()
                    .id("tab-strip-file-drop-marker")
                    .absolute()
                    .left(px(snap_to_device_px(rel_left, timing.scale_factor)))
                    .top(px(4.0))
                    .bottom(px(4.0))
                    .w(px(marker_w))
                    .rounded_full()
                    .bg(drop_accent)
                    .opacity(drop_opacity),
            );
        }
        bar.into_any_element()
    }

    fn step_horizontal_pinned_separator_metrics(
        &self,
        raw_gap_px: f32,
        scale_factor: f32,
        now: Instant,
        reduce_motion: bool,
    ) -> (PinnedSeparatorStepResult, f32, f32) {
        let sf = sanitize_scale_factor(scale_factor);
        let snapped_raw_gap_px = snap_to_device_px(raw_gap_px.max(0.0), sf);
        let sep_line_w = snap_stroke_to_device_px(1.0, sf);
        let full_sep_slot_w = sep_line_w + snapped_raw_gap_px;
        let pinned_sep = self.step_pinned_separator_reveal(full_sep_slot_w, now, reduce_motion);
        let live_pinned_sep_w = if pinned_sep.should_render {
            snap_to_device_px(full_sep_slot_w * pinned_sep.phase, sf)
        } else {
            0.0
        };
        let settled_pinned_sep_w = if pinned_sep.want_visible {
            full_sep_slot_w
        } else {
            0.0
        };
        (pinned_sep, live_pinned_sep_w, settled_pinned_sep_w)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "tab strip widget renderer threads layout metrics, palette, and drag state"
    )]
    pub(in crate::window) fn render_tab_strip_widget(
        &self,
        viewport_width_px: f32,
        scale_factor: f32,
        now: Instant,
        reduce_motion: bool,
        controls_side: Option<WindowControlsSide>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let timing = TabStripFrameTiming {
            scale_factor,
            now,
            reduce_motion,
        };
        let bar_style = self.resolve_chrome_style(Some("tab-bar"), &[]);
        let chrome_style = self.resolve_chrome_style(Some("chrome"), &[]);
        let root_style = self.resolve_chrome_style(Some("root"), &[]);
        let raw_gap_px = bar_style.gap.unwrap_or(6.0);
        let bar_inner_width_px = self.resolve_tab_strip_bar_inner_width(
            &bar_style,
            &chrome_style,
            &root_style,
            viewport_width_px,
            controls_side,
        );
        let new_tab_style = resolve_new_tab_btn_style(&self.stylesheet, self.is_anonymous);
        let new_tab_btn_width_px = self.resolve_new_tab_button_width(&new_tab_style, scale_factor);
        let live_tab_factors = self.compute_live_tab_open_factors(now, reduce_motion);
        let (active_ghosts, closing_ghosts_width_px) =
            self.collect_active_closing_tab_ghosts(raw_gap_px, scale_factor, now, reduce_motion);
        let (min_tab_width_px, max_tab_width_px) = self.resolve_tab_width_bounds();
        let audio_step = self.step_tab_audio_indicators(min_tab_width_px, now, reduce_motion);
        let close_step = self.step_tab_close_reveals(now, reduce_motion);
        let title_step = self.step_tab_title_reveals(now, reduce_motion);
        let width_specs = self.build_horizontal_tab_width_specs(
            &title_step,
            &audio_step,
            bar_inner_width_px - new_tab_btn_width_px - raw_gap_px.max(0.0),
            raw_gap_px,
            min_tab_width_px,
            max_tab_width_px,
        );
        let (pinned_sep, live_pinned_sep_w, settled_pinned_sep_w) = self
            .step_horizontal_pinned_separator_metrics(raw_gap_px, scale_factor, now, reduce_motion);
        let (layout, arrows_phase) = self.solve_tab_bar_layout(
            TabBarLayoutInput {
                bar_inner_width_px,
                scale_factor,
                live_tab_factors: &live_tab_factors,
                closing_ghosts_width_px,
                min_tab_width_px,
                max_tab_width_px,
                gap_px: raw_gap_px,
                new_tab_btn_width_px,
                scroll_btn_width_px: TAB_SCROLL_BTN_WIDTH_PX,
                arrows_phase: None,
            },
            &width_specs,
            live_pinned_sep_w,
            settled_pinned_sep_w,
            now,
            reduce_motion,
        );
        let gap_px = layout.snapped_gap_px;
        self.reconcile_tab_strip_scroll(&layout, &width_specs, gap_px, reduce_motion);
        let tab_items = self.build_tab_strip_items(
            &TabStripItemsBuildInput {
                layout: &layout,
                live_tab_factors: &live_tab_factors,
                audio_step: &audio_step,
                close_step: &close_step,
                title_step: &title_step,
                width_specs: &width_specs,
                pinned_sep,
                active_ghosts: &active_ghosts,
                timing,
            },
            window,
            cx,
        );
        let fade_color = resolve_tab_bar_fade_color(&bar_style, &chrome_style, &self.stylesheet);
        let file_drop_target = (cx.has_active_drag() && !self.toolbar.customize_active)
            .then(|| self.resolve_tab_strip_file_drop_target(window.mouse_position(), gap_px))
            .flatten();
        let (drop_opacity, drop_marker_x, drop_animating) = self
            .tab_strip
            .external_file_drop
            .borrow_mut()
            .step_indicator(file_drop_target, now, reduce_motion);
        if drop_animating {
            window.request_animation_frame();
        }
        self.assemble_tab_strip_bar(
            TabStripScrollHostParams {
                tab_items,
                layout: &layout,
                bar_inner_width_px,
                new_tab_btn_width_px,
                gap_px,
                scale_factor,
                reduce_motion,
                fade_color,
            },
            &new_tab_style,
            arrows_phase,
            (drop_opacity, drop_marker_x),
            timing,
            cx,
        )
    }

    pub(super) fn render_static_tab_visual(
        &self,
        snap: &TabVisualSnapshot,
        compact_ref_width_px: f32,
        width_px: f32,
    ) -> gpui::Div {
        let ghost_style = resolve_interactive_style(&self.stylesheet, None, &snap.classes);
        let ghost_pad_border_x = style_horizontal_pad_and_max_border(&ghost_style);
        let ghost_gap_px = ghost_style
            .base
            .gap
            .unwrap_or(DEFAULT_TAB_INNER_GAP_PX)
            .max(0.0);
        let ghost_font_size_px = ghost_style
            .base
            .font_size
            .unwrap_or(DEFAULT_TAB_FONT_SIZE_PX);
        let ghost_audio_extra = if snap.audio_glyph.is_some() {
            TAB_CONTROL_INNER_HEIGHT_PX + ghost_gap_px
        } else {
            0.0
        };
        let compact = resolve_tab_compact_chrome_for_controls(
            compact_ref_width_px,
            ghost_pad_border_x,
            ghost_gap_px,
            ghost_font_size_px,
            !snap.is_pinned,
            if snap.is_pinned_icon_only {
                0.0
            } else {
                ghost_audio_extra
            },
        );
        let show_title = !snap.is_pinned_icon_only && compact.show_title;
        let leading = render_static_tab_leading_visual(
            snap.id,
            snap.leading,
            snap.favicon.clone(),
            snap.favicon_opacity,
            false,
        );
        let mut ghost_el = apply_style(div().relative().flex().flex_row(), &ghost_style.base)
            .w(px(width_px))
            .min_w(px(0.0))
            .max_w(px(width_px))
            .flex_shrink_0()
            .overflow_hidden()
            .items_center()
            .gap(px(if snap.is_pinned_icon_only {
                0.0
            } else {
                ghost_gap_px
            }))
            .line_height(px(TAB_CONTROL_INNER_HEIGHT_PX));
        if snap.is_pinned_icon_only {
            ghost_el = ghost_el.px(px(0.0)).justify_center();
        } else if !show_title {
            ghost_el = ghost_el.justify_between();
        }
        ghost_el = ghost_el.child(leading);
        let mut ghost_audio_el = (!snap.is_pinned_icon_only)
            .then_some(snap.audio_glyph)
            .flatten()
            .map(|glyph| {
                div()
                    .flex_shrink_0()
                    .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(VectorIcon::new(glyph).size(13.5))
            });
        if snap.audio_position == TabAudioIconPosition::RightOfSiteIcon
            && let Some(audio_el) = ghost_audio_el.take()
        {
            ghost_el = ghost_el.child(audio_el);
        }
        if show_title {
            ghost_el = ghost_el.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(UiLabel::new(SharedString::from(snap.title.clone()))),
            );
        }
        if let Some(audio_el) = ghost_audio_el.take() {
            ghost_el = ghost_el.child(audio_el);
        }
        if !snap.is_pinned {
            ghost_el = ghost_el.child(
                div()
                    .flex_shrink_0()
                    .w(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .h(px(TAB_CONTROL_INNER_HEIGHT_PX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(VectorIcon::new(IconGlyph::Close).size(12.0)),
            );
        }
        ghost_el
    }

    pub(super) fn render_tab_favicon(
        &self,
        tab: &vetra_core::Tab,
        favicon_opacity: f32,
    ) -> gpui::Div {
        let leading =
            resolve_tab_leading_visual(tab, self.favicons.tab_favicons.contains_key(&tab.id));
        render_static_tab_leading_visual(
            tab.id,
            leading,
            self.favicons.tab_favicons.get(&tab.id).cloned(),
            favicon_opacity,
            true,
        )
    }
}
