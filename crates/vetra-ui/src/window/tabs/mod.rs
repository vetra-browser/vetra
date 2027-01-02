mod close_and_transfer;
mod file_drop;
mod navigation;

use super::*;

pub(in crate::window) struct SettledTabStripSlots {
    pub(in crate::window) slots: Vec<(TabId, f32, f32)>,
    pub(in crate::window) strip_vp_width_px: f32,
    pub(in crate::window) is_scrollable: bool,
}

pub(in crate::window) fn is_alt_only_modifier(modifiers: gpui::Modifiers) -> bool {
    modifiers.alt && !modifiers.control && !modifiers.shift && !modifiers.platform
}

pub(in crate::window) fn spawn_child_tab_in_state(
    state: &mut BrowserState,
    engine: &dyn WebEngine,
    host_attached: bool,
    parent_id: Option<TabId>,
    url: String,
    activate: bool,
) -> TabId {
    let id = state.open_child_tab_after(parent_id, url, false);
    if !activate {
        let (is_internal, tab_url) = state.tab_mut(id).map_or((true, String::new()), |tab| {
            (tab.is_internal(), tab.url.clone())
        });
        if !is_internal && !tab_url.trim().is_empty() {
            let evicted = state.load_tab_in_place(id).unwrap_or_default();
            for dead_id in evicted {
                let _ = engine.unload_tab(dead_id);
            }
            if let Some(tab) = state.tab_mut(id) {
                tab.begin_engine_session();
            }
            if host_attached {
                let _ = engine.ensure_tab_loaded(id, &tab_url);
                if engine.backend_name() == "stub" {
                    let _ = engine.navigate(id, &tab_url);
                }
            }
        }
    }
    id
}

pub(in crate::window) fn should_reload_button_click_ignore_cache(event: &gpui::ClickEvent) -> bool {
    let mods = event.modifiers();
    mods.control || mods.platform
}

impl VetraWindow {
    pub(in crate::window) fn sync_active_tab_with_engine(&mut self) {
        if let Some(active_id) = self.state.active_tab
            && self
                .startup_load_queue
                .borrow_mut()
                .promote_on_activate(active_id, Instant::now())
            && let Some(tab) = self.state.tab_mut(active_id)
        {
            debug!(
                tab_id = ?active_id,
                "Promoted startup-queued tab on active sync"
            );
            tab.begin_engine_session();
        }
        sync_active_tab_to_engine(
            &self.state,
            self.engine.as_ref(),
            *self.host_attached.borrow(),
        );
    }

    pub(in crate::window) fn activate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.activate_tab_with_load_policy(id, self.settings.auto_load_unloaded_tabs, cx);
    }

    pub(in crate::window) fn activate_tab_with_load_policy(
        &mut self,
        id: TabId,
        auto_load_unloaded: bool,
        cx: &mut Context<Self>,
    ) {
        let prev_active = self.state.active_tab;
        self.cancel_active_shortcut_recording();
        if self
            .close_confirm
            .active_close_batch
            .as_ref()
            .is_some_and(|b| {
                b.kind == CloseBatchKind::AutoUnloadIdleTabs
                    && (b.waiting_tab == Some(id)
                        || b.remaining.contains(&id)
                        || b.approved.contains(&id))
            })
        {
            self.cancel_close_batch(cx);
        }
        if !is_tab_already_active(&self.state, id)
            && self
                .startup_load_queue
                .borrow_mut()
                .promote_on_activate(id, Instant::now())
            && let Some(tab) = self.state.tab_mut(id)
        {
            debug!(
                tab_id = ?id,
                "Promoted startup-queued tab on user activation"
            );
            tab.begin_engine_session();
        }
        let outcome = TabSwitchCtx {
            state: &mut self.state,
            select_state: &mut self.select_state,
            address_input: &mut self.address.input,
            address_focused: &mut self.address.focused,
            address_drag: &mut self.address.drag,
            pending_reveal_tab: &self.tab_strip.pending_reveal_tab,
            engine: self.engine.as_ref(),
            host_attached: *self.host_attached.borrow(),
            script_engine: &mut self.script_engine,
        }
        .activate_with_policy(id, auto_load_unloaded);
        if outcome.switched {
            if let Some(prev_id) = prev_active
                && let Some(st) = self.internal_pages.settings_tabs.get_mut(&prev_id)
            {
                st.clear_transient_interaction();
            }
            self.reconcile_content_fullscreen_with_active_tab();
            if self
                .state
                .active_tab()
                .is_some_and(|t| t.internal_page() == Some(InternalPage::NewTab))
            {
                self.pending_focus_address_bar = true;
            }
            if !outcome.script_commands.is_empty() {
                self.apply_script_commands(outcome.script_commands);
            }
            self.sync_session_persistence(Instant::now(), false);
        }
        if outcome.needs_notify {
            cx.notify();
        }
    }

    pub(in crate::window) fn capture_tab_visual_snapshot(
        &self,
        id: TabId,
    ) -> Option<(usize, f32, TabVisualSnapshot)> {
        let (idx, tab) = self
            .state
            .tabs
            .iter()
            .enumerate()
            .find(|(_, t)| t.id == id)?;
        let is_active = self.state.active_tab == Some(id);
        let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
        let classes = tab_css_classes(tab, is_active, self.is_anonymous);
        let leading = resolve_tab_leading_visual(tab, self.favicons.tab_favicons.contains_key(&id));
        let favicon = self.favicons.tab_favicons.get(&id).cloned();
        let favicon_opacity = self.favicons.tab_favicon_opacity.borrow().get(&id).map_or(
            if is_unloaded {
                TAB_UNLOADED_FAVICON_OPACITY
            } else {
                1.0
            },
            crate::motion::TabFaviconOpacityState::current_opacity,
        );
        let initial_width_px = self
            .tab_strip
            .widths
            .borrow()
            .get(&id)
            .copied()
            .unwrap_or(f32::from(self.settings.tab_max_width_px))
            .max(36.0);
        let audio_glyph = tab
            .shows_audio_indicator()
            .then_some(if tab.is_audio_muted {
                IconGlyph::VolumeOff
            } else {
                IconGlyph::Volume2
            });
        Some((
            idx,
            initial_width_px,
            TabVisualSnapshot {
                id,
                title: tab.title.clone(),
                is_pinned: tab.pinned,
                is_pinned_icon_only: tab.is_pinned_icon_only(),
                classes,
                favicon_opacity,
                leading,
                favicon,
                audio_glyph,
                audio_position: self.settings.tab_audio_icon_position,
            },
        ))
    }

    pub(in crate::window) fn record_closing_tab(&mut self, id: TabId) {
        self.tab_strip.item_fade_in.remove(&id);
        if !self.settings.animations {
            self.tab_strip.opening_tabs.remove(&id);
            self.tab_strip.widths.borrow_mut().remove(&id);
            return;
        }
        if let Some((idx, initial_width_px, snapshot)) = self.capture_tab_visual_snapshot(id) {
            let gap_px = self
                .stylesheet
                .resolve(Some("tab-bar"), &[])
                .gap
                .unwrap_or(6.0);
            if self.tab_strip.closing_tabs.len() >= MAX_CLOSING_TAB_GHOSTS {
                self.tab_strip.closing_tabs.remove(0);
            }
            self.tab_strip.closing_tabs.push(ClosingTabVisual {
                ghost: ClosingTabGhost {
                    id,
                    visual_index: idx,
                    initial_width_px,
                    gap_px,
                    started_at: Instant::now(),
                },
                snapshot,
            });
        }
        self.tab_strip.opening_tabs.remove(&id);
        self.tab_strip.widths.borrow_mut().remove(&id);
    }

    pub(in crate::window) fn resolve_pinned_icon_only_tab_width_px(&self) -> f32 {
        let decl = self
            .stylesheet
            .resolve(None, &["tab", "pinned", "icon-only"]);
        decl.width
            .and_then(|len| match len {
                vetra_core::style::Length::Px(v) if v >= 24.0 => Some(v),
                _ => None,
            })
            .unwrap_or(PINNED_ICON_ONLY_TAB_WIDTH_PX)
    }

    fn resolve_settled_tab_width_bounds(&self) -> (f32, f32, Vec<TabWidthSpec>) {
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
        let compact_pinned_w = self.resolve_pinned_icon_only_tab_width_px();
        let per_tab_specs: Vec<TabWidthSpec> = self
            .state
            .tabs
            .iter()
            .map(|tab| {
                if tab.is_pinned_icon_only() {
                    TabWidthSpec::Fixed(compact_pinned_w)
                } else if tab.shows_audio_indicator() {
                    let close_extra = if tab.pinned {
                        0.0
                    } else {
                        base_tab_gap_px + TAB_CONTROL_INNER_HEIGHT_PX
                    };
                    let icons_floor = base_tab_pad_border_x
                        + TAB_FAVICON_SIZE_PX
                        + close_extra
                        + (TAB_CONTROL_INNER_HEIGHT_PX + base_tab_gap_px);
                    TabWidthSpec::Flex {
                        floor_px: min_tab_width_px.max(icons_floor),
                    }
                } else {
                    TabWidthSpec::Flex {
                        floor_px: min_tab_width_px,
                    }
                }
            })
            .collect();
        (min_tab_width_px, max_tab_width_px, per_tab_specs)
    }

    pub(in crate::window) fn compute_settled_tab_strip_slots(
        &self,
    ) -> Option<SettledTabStripSlots> {
        if self.state.tabs.is_empty() || !self.tab_strip.slide.should_render_panel() {
            return None;
        }
        let (_, bar_inner_width_px) = self.chrome_metrics.tab_bar_width_sample.get();
        if bar_inner_width_px <= 4.0 {
            return None;
        }
        let vp_bounds = (*self.tab_strip.viewport_bounds.borrow())?;
        let strip_start_x = f32::from(vp_bounds.origin.x);
        let scale_factor = f32::from_bits(self.window_scale_bits.load(Ordering::Relaxed)).max(1.0);
        let gap_px = self
            .stylesheet
            .resolve(Some("tab-bar"), &[])
            .gap
            .unwrap_or(6.0);

        let new_tab_style = resolve_new_tab_btn_style(&self.stylesheet, self.is_anonymous);
        let new_tab_margin_x = new_tab_style.base.margin.map_or(0.0, |m| {
            snap_to_device_px(m.left, scale_factor) + snap_to_device_px(m.right, scale_factor)
        });
        let measured_nt_w = self.chrome_metrics.measured_new_tab_btn_width.get();
        let new_tab_btn_width_px = if measured_nt_w > 4.0 {
            (measured_nt_w + new_tab_margin_x).max(0.0)
        } else {
            estimate_snapped_control_outer_width(
                &new_tab_style.base,
                TAB_CONTROL_INNER_HEIGHT_PX,
                scale_factor,
            )
        };

        let (min_tab_width_px, max_tab_width_px, per_tab_specs) =
            self.resolve_settled_tab_width_bounds();
        let live_tab_factors = vec![1.0_f32; self.state.tabs.len()];
        let arrows_phase = self.tab_strip.scroll_buttons.borrow().reveal_phase();
        let pinned_count = self.state.pinned_tab_count();
        let has_pinned_sep = pinned_count > 0 && pinned_count < self.state.tabs.len();
        let settled_sep_w = if has_pinned_sep {
            snap_stroke_to_device_px(1.0, scale_factor)
                + snap_to_device_px(gap_px.max(0.0), scale_factor)
        } else {
            0.0
        };
        let layout = compute_tab_bar_layout_with_specs(
            TabBarLayoutInput {
                bar_inner_width_px,
                scale_factor,
                live_tab_factors: &live_tab_factors,
                closing_ghosts_width_px: 0.0,
                min_tab_width_px,
                max_tab_width_px,
                gap_px,
                new_tab_btn_width_px,
                scroll_btn_width_px: TAB_SCROLL_BTN_WIDTH_PX,
                arrows_phase: Some(arrows_phase),
            },
            &per_tab_specs,
            settled_sep_w,
            settled_sep_w,
        );
        let scroll_x = if layout.is_scrollable {
            (-f32::from(self.tab_strip.scroll.offset().x)).clamp(0.0, layout.settled_max_scroll_px)
        } else {
            0.0
        };
        let mut cursor = 0.0_f32;
        let mut slots = Vec::with_capacity(self.state.tabs.len());
        for (idx, tab) in self.state.tabs.iter().enumerate() {
            if idx > 0 {
                cursor += layout.snapped_gap_px;
                if has_pinned_sep && idx == pinned_count {
                    cursor += settled_sep_w;
                }
            }
            let w = layout.resolve_tab_width_with_spec_px(idx, per_tab_specs[idx]);
            slots.push((tab.id, strip_start_x - scroll_x + cursor, w));
            cursor += w;
        }
        Some(SettledTabStripSlots {
            slots,
            strip_vp_width_px: layout.strip_viewport_width_px,
            is_scrollable: layout.is_scrollable,
        })
    }

    pub(in crate::window) fn queue_tab_crossfade_out(
        &mut self,
        id: TabId,
        was_scrollable: bool,
        now: Instant,
    ) {
        if !self.settings.animations || !self.tab_strip.slide.should_render_panel() {
            self.tab_strip.item_fade_in.remove(&id);
            return;
        }
        let initial_opacity = self
            .tab_strip
            .item_fade_in
            .remove(&id)
            .map_or(1.0, |started| {
                toolbar_crossfade_progress(started, now, false)
            });
        let Some(bar_b) = self.tab_strip.bar_bounds.get() else {
            return;
        };
        let Some(tab_b) = self.tab_strip.bounds.borrow().get(&id).copied() else {
            return;
        };
        let Some((_, _, snapshot)) = self.capture_tab_visual_snapshot(id) else {
            return;
        };
        let slide_dx = self.tab_strip.slide_offsets.get(&id).map_or(0.0, |s| s.x);
        let rel_x = f32::from(tab_b.origin.x - bar_b.origin.x) + slide_dx;
        let rel_y = f32::from(tab_b.origin.y - bar_b.origin.y);
        let w = f32::from(tab_b.size.width);
        let h = f32::from(tab_b.size.height);
        let clip_x = (*self.tab_strip.viewport_bounds.borrow()).map(|vp_b| {
            let clip_l = f32::from(vp_b.origin.x - bar_b.origin.x).max(0.0);
            let clip_r = if was_scrollable {
                f32::from(vp_b.origin.x + vp_b.size.width - bar_b.origin.x)
            } else {
                f32::from(bar_b.size.width)
            };
            (clip_l, clip_r.max(clip_l))
        });
        if let Some((clip_l, clip_r)) = clip_x
            && (rel_x + w <= clip_l + 0.5 || rel_x >= clip_r - 0.5)
        {
            return;
        }
        if self.tab_strip.fade_ghosts.len() >= MAX_CLOSING_TAB_GHOSTS {
            self.tab_strip.fade_ghosts.remove(0);
        }
        self.tab_strip.fade_ghosts.push(
            TabFadeGhost::new(snapshot, rel_x, rel_y, w, h, now)
                .with_initial_opacity(initial_opacity)
                .with_clip_x(clip_x),
        );
    }

    pub(in crate::window) fn apply_tab_strip_sync(
        &mut self,
        old_strip: &SettledTabStripSlots,
        skip_slide_tab: Option<TabId>,
    ) {
        if !self.settings.animations {
            return;
        }
        let Some(new_strip) = self.compute_settled_tab_strip_slots() else {
            return;
        };
        let (deltas, vp_delta) = compute_tab_strip_sync_deltas(
            &old_strip.slots,
            old_strip.strip_vp_width_px,
            &new_strip.slots,
            new_strip.strip_vp_width_px,
            skip_slide_tab,
        );
        let mut any_queued = false;
        for (id, dx) in deltas {
            self.tab_strip
                .slide_offsets
                .entry(id)
                .or_default()
                .add_sync_delta(dx);
            any_queued = true;
        }
        if vp_delta.abs() > 0.1 {
            self.tab_strip.extra_width.add_sync_delta(vp_delta);
            any_queued = true;
        }
        {
            let mut map = self.tab_strip.bounds.borrow_mut();
            for &(id, new_left, new_w) in &new_strip.slots {
                if let Some(b) = map.get_mut(&id) {
                    b.origin.x = px(new_left);
                    b.size.width = px(new_w);
                }
            }
        }
        if any_queued {
            self.tab_strip.slide_last_step = None;
        }
    }

    pub(in crate::window) fn toggle_tab_mute(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(muted) = self.state.toggle_tab_audio_muted(tab_id) else {
            return;
        };
        let _ = self.engine.set_tab_audio_muted(tab_id, muted);
        debug!(?tab_id, muted, "Toggled tab audio mute");
        cx.notify();
    }

    pub(in crate::window) fn toggle_tab_pin(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let old_order: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        let old_strip = self
            .settings
            .animations
            .then(|| self.compute_settled_tab_strip_slots())
            .flatten();
        let fade_now = Instant::now();
        let was_icon_only = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(vetra_core::Tab::is_pinned_icon_only);
        let Some((pinned, from_idx, final_idx)) = self.state.toggle_tab_pinned(tab_id) else {
            return;
        };
        let is_icon_only = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(vetra_core::Tab::is_pinned_icon_only);
        if self.settings.animations {
            self.tab_strip
                .tab_close_reveal
                .borrow_mut()
                .entry(tab_id)
                .or_insert_with(|| CollapseMotionState::new_inline(pinned, fade_now));
            if was_icon_only != is_icon_only {
                self.tab_strip
                    .tab_title_reveal
                    .borrow_mut()
                    .entry(tab_id)
                    .or_insert_with(|| CollapseMotionState::new_inline(!was_icon_only, fade_now));
            }
        } else {
            self.tab_strip.tab_close_reveal.borrow_mut().remove(&tab_id);
            self.tab_strip.tab_title_reveal.borrow_mut().remove(&tab_id);
        }
        debug!(
            ?tab_id,
            pinned,
            from_index = from_idx,
            to_index = final_idx,
            "Toggled tab pin state"
        );
        let new_order: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        if old_order != new_order
            && let Some(ref old) = old_strip
        {
            let jumped = from_idx.abs_diff(final_idx) >= 2;
            if jumped {
                self.queue_tab_crossfade_out(tab_id, old.is_scrollable, fade_now);
            }
            let moved_jump = if jumped { Some(tab_id) } else { None };
            if let Some(jumped_id) = moved_jump {
                self.tab_strip.item_fade_in.insert(jumped_id, fade_now);
                self.tab_strip.slide_offsets.remove(&jumped_id);
            }
            self.apply_tab_strip_sync(old, moved_jump);
        }
        self.tab_strip.pending_reveal_tab.set(Some(tab_id));
        self.stage_unsaved_session_snapshot(fade_now);
        self.bump_animation_pacing();
        cx.notify();
    }

    pub(in crate::window) fn toggle_tab_pinned_show_title(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) {
        let was_icon_only = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(vetra_core::Tab::is_pinned_icon_only);
        let fade_now = Instant::now();
        let Some(show_title) = self.state.toggle_tab_pinned_show_title(tab_id) else {
            return;
        };
        if self.settings.animations {
            self.tab_strip
                .tab_title_reveal
                .borrow_mut()
                .entry(tab_id)
                .or_insert_with(|| CollapseMotionState::new_inline(!was_icon_only, fade_now));
            if self.is_tab_strip_vertical() {
                self.tab_strip.item_fade_in.insert(tab_id, fade_now);
            }
        } else {
            self.tab_strip.tab_title_reveal.borrow_mut().remove(&tab_id);
        }
        debug!(?tab_id, show_title, "Toggled pinned tab title visibility");
        self.tab_strip.pending_reveal_tab.set(Some(tab_id));
        self.stage_unsaved_session_snapshot(fade_now);
        self.bump_animation_pacing();
        cx.notify();
    }

    pub(in crate::window) fn open_new_tab(&mut self, url: String, cx: &mut Context<Self>) {
        self.open_new_tab_after(None, url, cx);
    }

    pub(in crate::window) fn open_new_tab_before(
        &mut self,
        before_id: Option<TabId>,
        url: String,
        cx: &mut Context<Self>,
    ) {
        let id = self.state.open_tab_before(before_id, url, false);
        if self.settings.animations {
            self.tab_strip.opening_tabs.insert(id, None);
        }
        self.activate_tab_with_load_policy(id, true, cx);
    }

    pub(in crate::window) fn open_new_tab_after(
        &mut self,
        after_id: Option<TabId>,
        url: String,
        cx: &mut Context<Self>,
    ) {
        let id = self.state.open_tab_after(after_id, url, false);
        if self.settings.animations {
            self.tab_strip.opening_tabs.insert(id, None);
        }
        self.activate_tab_with_load_policy(id, true, cx);
    }

    pub(in crate::window) fn open_child_tab_with_url(
        &mut self,
        parent_id: Option<TabId>,
        raw_url: &str,
        activate: bool,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        if raw_url.trim().is_empty() {
            return None;
        }
        let url = normalize_url_with_search_engines(raw_url, &self.settings.search_engines);
        let id = spawn_child_tab_in_state(
            &mut self.state,
            self.engine.as_ref(),
            *self.host_attached.borrow(),
            parent_id,
            url,
            activate,
        );
        self.refresh_tab_cached_favicon(id, Some(cx));
        if self.settings.animations {
            self.tab_strip.opening_tabs.insert(id, None);
            self.bump_animation_pacing();
        }
        if activate {
            self.tab_strip.pending_reveal_tab.set(Some(id));
            self.activate_tab_with_load_policy(id, true, cx);
        } else {
            self.sync_session_persistence(Instant::now(), false);
            cx.notify();
        }
        Some(id)
    }

    pub(in crate::window) fn insert_adopted_live_popup_tab(
        &mut self,
        tab_id: TabId,
        after_id: Option<TabId>,
        url: String,
        activate: bool,
        cx: &mut Context<Self>,
    ) {
        self.state
            .insert_live_tab_after(tab_id, after_id, url, activate);
        if let Some(tab) = self.state.tab_mut(tab_id) {
            tab.begin_engine_session();
        }
        self.refresh_tab_cached_favicon(tab_id, Some(cx));
        if self.settings.animations {
            self.tab_strip.opening_tabs.insert(tab_id, None);
            self.bump_animation_pacing();
        }
        if activate {
            self.tab_strip.pending_reveal_tab.set(Some(tab_id));
            self.sync_active_tab_with_engine();
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(in crate::window) fn open_url_from_link(
        &mut self,
        source_tab_id: Option<TabId>,
        raw_url: &str,
        disposition: OpenTabDisposition,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if raw_url.trim().is_empty() {
            return;
        }
        let url = normalize_url_with_search_engines(raw_url, &self.settings.search_engines);
        match disposition {
            OpenTabDisposition::NewWindow => {
                self.open_new_regular_window(
                    None,
                    vec![url],
                    true,
                    false,
                    self.is_anonymous,
                    window,
                    cx,
                );
            }
            OpenTabDisposition::BackgroundTab | OpenTabDisposition::ForegroundTab => {
                let activate = disposition == OpenTabDisposition::ForegroundTab;
                if self.is_popup_window {
                    let is_anonymous = self.is_anonymous;
                    let regular_target = self
                        .window_hub
                        .borrow()
                        .windows
                        .iter()
                        .rev()
                        .find(|w| !w.is_popup && w.is_anonymous == is_anonymous)
                        .map(|w| (w.handle, w.hwnd_raw));
                    if let Some((target_handle, target_hwnd)) = regular_target {
                        cx.spawn(async move |_this, cx| {
                            let _ = target_handle.update(cx, |target, _win, cx| {
                                let anchor = target.state.active_tab;
                                target.open_child_tab_with_url(anchor, &url, activate, cx);
                            });
                            if activate && !is_background_test_mode() && target_hwnd != 0 {
                                activate_browser_window(target_hwnd);
                            }
                        })
                        .detach();
                    } else {
                        self.open_new_regular_window(
                            None,
                            vec![url],
                            activate,
                            false,
                            self.is_anonymous,
                            window,
                            cx,
                        );
                    }
                } else {
                    self.open_child_tab_with_url(source_tab_id, &url, activate, cx);
                }
            }
        }
    }

    pub(in crate::window) fn duplicate_tab_ui(&mut self, source_id: TabId, cx: &mut Context<Self>) {
        let Some(new_id) = self.state.duplicate_tab(source_id, false) else {
            return;
        };
        if self
            .state
            .tabs
            .iter()
            .find(|t| t.id == new_id)
            .is_some_and(|t| t.is_audio_muted)
        {
            let _ = self.engine.set_tab_audio_muted(new_id, true);
        }
        if let Some(existing_favicon) = self.favicons.tab_favicons.get(&source_id).cloned() {
            self.favicons.tab_favicons.insert(new_id, existing_favicon);
            self.favicons.tab_favicon_opacity.borrow_mut().insert(
                new_id,
                TabFaviconOpacityState::new_settled(false, Instant::now()),
            );
        }
        if self.settings.animations {
            self.tab_strip.opening_tabs.insert(new_id, None);
        }
        self.activate_tab_with_load_policy(new_id, true, cx);
    }

    pub(in crate::window) fn flush_closed_tabs_to_hub(&mut self) {
        if self.state.closed_tabs.is_empty() {
            return;
        }
        let mut hub = self.window_hub.borrow_mut();
        let stack = if self.is_anonymous {
            &mut hub.anonymous_recently_closed
        } else {
            &mut hub.recently_closed
        };
        for closed in self.state.closed_tabs.drain(..) {
            stack.push_tab(closed);
        }
    }

    pub(in crate::window) fn reopen_closed_tab_ui(&mut self, cx: &mut Context<Self>) {
        let entry = {
            let mut hub = self.window_hub.borrow_mut();
            if self.is_anonymous {
                hub.anonymous_recently_closed.pop()
            } else {
                hub.recently_closed.pop()
            }
        };
        let Some(entry) = entry else {
            return;
        };
        match entry {
            RecentlyClosedEntry::Tab(closed) => {
                let new_id = self.state.restore_closed_tab(closed, false);
                if self
                    .state
                    .tabs
                    .iter()
                    .find(|t| t.id == new_id)
                    .is_some_and(|t| t.is_audio_muted)
                {
                    let _ = self.engine.set_tab_audio_muted(new_id, true);
                }
                if let Some(png) = self
                    .state
                    .tabs
                    .iter()
                    .find(|t| t.id == new_id)
                    .and_then(|t| t.favicon_png.clone())
                    && let Some(render_img) = decode_favicon_render_image(&png, cx)
                {
                    self.favicons.tab_favicons.insert(new_id, render_img);
                    self.favicons.tab_favicon_opacity.borrow_mut().insert(
                        new_id,
                        TabFaviconOpacityState::new_settled(false, Instant::now()),
                    );
                }
                if self.settings.animations {
                    self.tab_strip.opening_tabs.insert(new_id, None);
                }
                self.activate_tab_with_load_policy(new_id, true, cx);
            }
            RecentlyClosedEntry::Window(snapshot) => {
                let background_test = is_background_test_mode();
                let persist_window_test = is_persist_window_test_mode();
                let mut snapshot = snapshot;
                if let Some(ref mut placement) = snapshot.window {
                    placement.minimized = false;
                    placement.z_order = None;
                }
                let resolved_initial_window = if background_test && !persist_window_test {
                    ResolvedInitialWindow {
                        window_bounds: WindowBounds::Windowed(bounds(
                            point(px(-10_000.0), px(-10_000.0)),
                            size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
                        )),
                        display_id: None,
                        minimized: false,
                    }
                } else {
                    resolve_initial_window_for_app(snapshot.window.as_ref(), cx)
                };
                let hub = self.window_hub.clone();
                let is_anonymous = self.is_anonymous;
                open_browser_window(
                    &hub,
                    OpenBrowserWindowSpec {
                        restored_window: Some(snapshot),
                        adopted_tab: None,
                        initial_urls: vec![InternalPage::NewTab.url().to_string()],
                        resolved_initial_window,
                        background_test,
                        persist_window_test,
                        focus_window: !background_test,
                        paint_immediately: !background_test,
                        focus_after_restart: false,
                        focus_address_bar: false,
                        is_popup_window: false,
                        is_anonymous,
                        defer_show: false,
                    },
                    cx,
                )
                .detach();
            }
        }
    }

    pub(in crate::window) fn reload_or_load_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        self.reload_or_load_tab_with_cache_mode(tab_id, false, cx);
    }

    pub(in crate::window) fn reload_or_load_tab_with_cache_mode(
        &mut self,
        tab_id: TabId,
        ignore_cache: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((is_internal, is_unloaded, url)) =
            self.state.tabs.iter().find(|t| t.id == tab_id).map(|t| {
                (
                    t.is_internal(),
                    t.lifecycle == TabLifecycle::Unloaded,
                    t.url.clone(),
                )
            })
        else {
            return;
        };
        if is_internal {
            if self.has_unsaved_internal_page_changes(tab_id) {
                self.request_settings_before_unload(tab_id, PendingSettingsLeaveAction::Reload, cx);
            }
            return;
        }
        let is_active = self.state.active_tab == Some(tab_id);
        if is_active && self.settings.animations {
            self.chrome_metrics.reload_spin_nonce =
                self.chrome_metrics.reload_spin_nonce.wrapping_add(1);
            self.chrome_metrics
                .reload_last_anim
                .set(ReloadIconAnim::Spin(self.chrome_metrics.reload_spin_nonce));
        }
        if let Some(slot) = self.internal_pages.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        let was_startup_queued = self.startup_load_queue.borrow_mut().remove(tab_id);
        if is_unloaded || was_startup_queued {
            if let Some(tab) = self.state.tab_mut(tab_id) {
                tab.begin_engine_session();
            }
            let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
            for dead_id in evicted {
                self.fullscreen_ui.state.forget_tab(dead_id);
                let _ = self.engine.unload_tab(dead_id);
            }
            if is_active {
                self.sync_active_tab_with_engine();
            } else if *self.host_attached.borrow() {
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
            }
            if ignore_cache && *self.host_attached.borrow() {
                let _ = self.engine.reload_ignore_cache(tab_id);
            }
        } else {
            self.record_or_redirect_tab_visit(tab_id, &url, Instant::now());
            if ignore_cache {
                let _ = self.engine.reload_ignore_cache(tab_id);
            } else {
                let _ = self.engine.reload(tab_id);
            }
        }
        cx.notify();
    }

    pub(in crate::window) fn stop_tab_loading(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.state.tab_mut(tab_id) else {
            return;
        };
        if tab.is_internal() || tab.lifecycle == TabLifecycle::Unloaded {
            return;
        }
        if tab.is_loading {
            tab.is_loading = false;
            debug!(?tab_id, "Stopped tab loading");
        }
        let _ = self.engine.stop_load(tab_id);
        cx.notify();
    }

    pub(in crate::window) fn unload_single_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let can_unload = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded);
        if !can_unload {
            return;
        }
        self.begin_close_batch(vec![tab_id], CloseBatchKind::UnloadTabs, cx);
    }

    pub(in crate::window) fn toggle_tab_loaded(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some((is_internal, is_unloaded)) = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| (t.is_internal(), t.lifecycle == TabLifecycle::Unloaded))
        else {
            return;
        };
        if is_internal {
            return;
        }
        if is_unloaded {
            self.reload_or_load_tab(tab_id, cx);
        } else {
            self.unload_single_tab(tab_id, cx);
        }
    }

    pub(in crate::window) fn unload_other_tabs_ui(
        &mut self,
        keep_id: TabId,
        cx: &mut Context<Self>,
    ) {
        let protect_pinned = self.state.unload_policy.protect_pinned;
        let victims: Vec<TabId> = self
            .state
            .tabs
            .iter()
            .filter(|t| {
                t.id != keep_id
                    && !t.is_internal()
                    && !(protect_pinned && t.pinned)
                    && t.lifecycle != TabLifecycle::Unloaded
            })
            .map(|t| t.id)
            .collect();
        if victims.is_empty() {
            return;
        }
        self.begin_close_batch(victims, CloseBatchKind::UnloadTabs, cx);
    }

    pub(in crate::window) fn finalize_unload_batch_tabs(
        &mut self,
        ids: &[TabId],
        restore_active: Option<TabId>,
        is_auto: bool,
        cx: &mut Context<Self>,
    ) {
        let mut unloaded = Vec::new();
        for &id in ids {
            if is_auto && self.state.active_tab == Some(id) {
                self.engine.cancel_close_tab(id);
                continue;
            }
            if self.state.unload_tab(id) {
                self.startup_load_queue.borrow_mut().remove(id);
                self.fullscreen_ui.state.forget_tab(id);
                let _ = self.engine.unload_tab(id);
                unloaded.push(id);
            }
        }
        if unloaded.is_empty() {
            return;
        }
        let restore_target = restore_active
            .filter(|id| !unloaded.contains(id) && self.state.tabs.iter().any(|t| t.id == *id));
        if !is_auto && let Some(target) = restore_target {
            if self.state.active_tab != Some(target) {
                self.activate_tab(target, cx);
            }
        } else if self
            .state
            .active_tab
            .is_some_and(|active| unloaded.contains(&active))
        {
            self.reconcile_content_fullscreen_with_active_tab();
            self.sync_active_tab_with_engine();
        }
        if is_auto {
            debug!(
                count = unloaded.len(),
                ids = ?unloaded,
                "Auto-unloaded idle tabs"
            );
        } else if unloaded.len() == 1 {
            debug!(tab_id = ?unloaded[0], "Manually unloaded tab");
        } else {
            debug!(count = unloaded.len(), "Manually unloaded tabs");
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(in crate::window) fn copy_tab_address(&self, tab_id: TabId, cx: &mut App) {
        if let Some(url) = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| t.url.trim().to_string())
            && !url.is_empty()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(url));
            debug!(?tab_id, "Copied tab address to clipboard");
        }
    }

    pub(in crate::window) fn execute_tab_context_action(
        &mut self,
        tab_id: TabId,
        action: TabContextAction,
        main_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        match action {
            TabContextAction::ToggleMute => {
                self.toggle_tab_mute(tab_id, cx);
            }
            TabContextAction::Reload => {
                self.reload_or_load_tab(tab_id, cx);
            }
            TabContextAction::Duplicate => {
                self.duplicate_tab_ui(tab_id, cx);
            }
            TabContextAction::TogglePin => {
                self.toggle_tab_pin(tab_id, cx);
            }
            TabContextAction::TogglePinnedTitle => {
                self.toggle_tab_pinned_show_title(tab_id, cx);
            }
            TabContextAction::CopyAddress => {
                self.copy_tab_address(tab_id, cx);
            }
            TabContextAction::MoveLeft => {
                if let Some(idx) = self.state.tabs.iter().position(|t| t.id == tab_id) {
                    self.move_tab_within_window(tab_id, idx.saturating_sub(1), cx);
                }
            }
            TabContextAction::MoveRight => {
                if let Some(idx) = self.state.tabs.iter().position(|t| t.id == tab_id) {
                    self.move_tab_within_window(tab_id, idx + 1, cx);
                }
            }
            TabContextAction::MoveToBeginning => {
                self.move_tab_within_window(tab_id, 0, cx);
            }
            TabContextAction::MoveToEnd => {
                let last = self.state.tabs.len().saturating_sub(1);
                self.move_tab_within_window(tab_id, last, cx);
            }
            TabContextAction::MoveToWindow(host_id) => {
                self.move_tab_to_window(tab_id, host_id, cx);
            }
            TabContextAction::MoveToNewWindow => {
                self.move_tab_to_new_window(tab_id, main_window, cx);
            }
            TabContextAction::UnloadTab => {
                self.unload_single_tab(tab_id, cx);
            }
            TabContextAction::UnloadOtherTabs => {
                self.unload_other_tabs_ui(tab_id, cx);
            }
            TabContextAction::NewTabLeft => {
                self.open_new_tab_before(Some(tab_id), InternalPage::NewTab.url().to_string(), cx);
                self.pending_focus_address_bar = true;
            }
            TabContextAction::NewTabRight => {
                self.open_new_tab_after(Some(tab_id), InternalPage::NewTab.url().to_string(), cx);
                self.pending_focus_address_bar = true;
            }
            TabContextAction::NewWindow => {
                if let Some(win) = main_window {
                    self.open_new_window(win, cx);
                }
            }
            TabContextAction::NewAnonymousWindow => {
                if let Some(win) = main_window {
                    self.open_new_anonymous_window(win, cx);
                }
            }
            TabContextAction::CloseTab => {
                self.close_tab(tab_id, cx);
            }
            TabContextAction::CloseOtherTabs => {
                self.close_other_tabs_ui(tab_id, cx);
            }
            TabContextAction::CloseTabsToRight => {
                self.close_tabs_to_right_ui(tab_id, cx);
            }
            TabContextAction::ReopenClosedTab => {
                self.reopen_closed_tab_ui(cx);
            }
            TabContextAction::CustomizeToolbar => {
                self.enter_customize_toolbar_for_item(ToolbarItem::TabStrip, cx);
            }
        }
    }

    pub(in crate::window) fn open_settings_tab(
        &mut self,
        target_section: Option<SettingsSection>,
        cx: &mut Context<Self>,
    ) {
        let section = target_section.unwrap_or_default();
        self.open_new_tab(section.url().to_string(), cx);
    }

    pub(in crate::window) fn open_settings_tab_after_parent(
        &mut self,
        parent_id: Option<TabId>,
        target_section: Option<SettingsSection>,
        cx: &mut Context<Self>,
    ) {
        let section = target_section.unwrap_or_default();
        let id = self.state.open_child_tab_immediately_after(
            parent_id,
            section.url().to_string(),
            false,
        );
        if self.settings.animations {
            self.tab_strip.opening_tabs.insert(id, None);
        }
        self.activate_tab_with_load_policy(id, true, cx);
    }

    pub(in crate::window) fn open_internal_tab(
        &mut self,
        page: InternalPage,
        cx: &mut Context<Self>,
    ) {
        if let InternalPage::Settings(section) = page {
            self.open_settings_tab(Some(section), cx);
            return;
        }
        if let Some(existing_id) = self
            .state
            .tabs
            .iter()
            .find(|t| {
                t.internal_page().is_some_and(|existing| {
                    if page.is_bookmarks() {
                        existing.is_bookmarks()
                    } else {
                        existing == page
                    }
                })
            })
            .map(|t| t.id)
        {
            self.tab_strip.pending_reveal_tab.set(Some(existing_id));
            self.activate_tab(existing_id, cx);
            cx.notify();
        } else {
            self.open_new_tab(page.url().to_string(), cx);
        }
    }
}
