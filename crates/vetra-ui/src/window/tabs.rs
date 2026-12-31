use super::*;

pub(super) struct SettledTabStripSlots {
    pub(super) slots: Vec<(TabId, f32, f32)>,
    pub(super) strip_vp_width_px: f32,
    pub(super) is_scrollable: bool,
}

pub(super) fn is_alt_only_modifier(modifiers: gpui::Modifiers) -> bool {
    modifiers.alt && !modifiers.control && !modifiers.shift && !modifiers.platform
}

pub(super) fn spawn_child_tab_in_state(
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

pub(super) fn should_reload_button_click_ignore_cache(event: &gpui::ClickEvent) -> bool {
    let mods = event.modifiers();
    mods.control || mods.platform
}

impl VetraWindow {
    pub(super) fn sync_active_tab_with_engine(&mut self) {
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

    pub(super) fn activate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.activate_tab_with_load_policy(id, self.settings.auto_load_unloaded_tabs, cx);
    }

    pub(super) fn activate_tab_with_load_policy(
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

    pub(super) fn capture_tab_visual_snapshot(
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
                classes,
                favicon_opacity,
                leading,
                favicon,
                audio_glyph,
                audio_position: self.settings.tab_audio_icon_position,
            },
        ))
    }

    pub(super) fn record_closing_tab(&mut self, id: TabId) {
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

    fn resolve_settled_tab_width_bounds(&self) -> (f32, f32, Vec<f32>) {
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
        let per_tab_floors_px: Vec<f32> = self
            .state
            .tabs
            .iter()
            .map(|tab| {
                if tab.shows_audio_indicator() {
                    let three_icons_floor = base_tab_pad_border_x
                        + TAB_FAVICON_SIZE_PX
                        + base_tab_gap_px
                        + TAB_CONTROL_INNER_HEIGHT_PX
                        + (TAB_CONTROL_INNER_HEIGHT_PX + base_tab_gap_px);
                    min_tab_width_px.max(three_icons_floor)
                } else {
                    min_tab_width_px
                }
            })
            .collect();
        (min_tab_width_px, max_tab_width_px, per_tab_floors_px)
    }

    pub(super) fn compute_settled_tab_strip_slots(&self) -> Option<SettledTabStripSlots> {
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

        let (min_tab_width_px, max_tab_width_px, per_tab_floors_px) =
            self.resolve_settled_tab_width_bounds();
        let live_tab_factors = vec![1.0_f32; self.state.tabs.len()];
        let arrows_phase = self.tab_strip.scroll_buttons.borrow().reveal_phase();
        let layout = compute_tab_bar_layout_with_floors(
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
            &per_tab_floors_px,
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
            }
            let w = layout.resolve_tab_width_with_floor_px(idx, per_tab_floors_px[idx]);
            slots.push((tab.id, strip_start_x - scroll_x + cursor, w));
            cursor += w;
        }
        Some(SettledTabStripSlots {
            slots,
            strip_vp_width_px: layout.strip_viewport_width_px,
            is_scrollable: layout.is_scrollable,
        })
    }

    pub(super) fn queue_tab_crossfade_out(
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

    pub(super) fn apply_tab_strip_sync(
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

    pub(super) fn toggle_tab_mute(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(muted) = self.state.toggle_tab_audio_muted(tab_id) else {
            return;
        };
        let _ = self.engine.set_tab_audio_muted(tab_id, muted);
        debug!(?tab_id, muted, "Toggled tab audio mute");
        cx.notify();
    }

    pub(super) fn open_new_tab(&mut self, url: String, cx: &mut Context<Self>) {
        self.open_new_tab_after(None, url, cx);
    }

    pub(super) fn open_new_tab_before(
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

    pub(super) fn open_new_tab_after(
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

    pub(super) fn open_child_tab_with_url(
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

    pub(super) fn insert_adopted_live_popup_tab(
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

    pub(super) fn open_url_from_link(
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

    pub(super) fn duplicate_tab_ui(&mut self, source_id: TabId, cx: &mut Context<Self>) {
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

    pub(super) fn flush_closed_tabs_to_hub(&mut self) {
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

    pub(super) fn reopen_closed_tab_ui(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn reload_or_load_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        self.reload_or_load_tab_with_cache_mode(tab_id, false, cx);
    }

    pub(super) fn reload_or_load_tab_with_cache_mode(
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

    pub(super) fn stop_tab_loading(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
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

    pub(super) fn unload_single_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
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

    pub(super) fn toggle_tab_loaded(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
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

    pub(super) fn unload_other_tabs_ui(&mut self, keep_id: TabId, cx: &mut Context<Self>) {
        let victims: Vec<TabId> = self
            .state
            .tabs
            .iter()
            .filter(|t| {
                t.id != keep_id && !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded
            })
            .map(|t| t.id)
            .collect();
        if victims.is_empty() {
            return;
        }
        self.begin_close_batch(victims, CloseBatchKind::UnloadTabs, cx);
    }

    pub(super) fn finalize_unload_batch_tabs(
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

    pub(super) fn finish_bulk_close_sync(
        &mut self,
        prev_active: Option<TabId>,
        cx: &mut Context<Self>,
    ) {
        let switched = prev_active != self.state.active_tab;
        if switched {
            self.select_state.dismiss();
            self.tab_strip.pending_reveal_tab.set(self.state.active_tab);
            if let Some(tab) = self.state.active_tab() {
                self.address.input.set_text(address_bar_text_for_tab(tab));
                self.address.blur();
                self.close_address_suggestions(true, cx);
            }
            self.sync_active_tab_with_engine();
            if let Some(active_id) = self.state.active_tab
                && let Some(ref mut se) = self.script_engine
                && let Ok(cmds) = se.emit_event(BrowserEvent::TabActivated(active_id.0))
                && !cmds.is_empty()
            {
                self.apply_script_commands(cmds);
            }
        }
        self.reconcile_content_fullscreen_with_active_tab();
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(super) fn is_live_attached_web_tab(&self, id: TabId) -> bool {
        *self.host_attached.borrow()
            && !self.is_tab_queued_for_startup_load(id)
            && self
                .state
                .tabs
                .iter()
                .find(|t| t.id == id)
                .is_some_and(|t| !t.is_internal() && t.lifecycle != TabLifecycle::Unloaded)
    }

    pub(super) fn has_live_attached_web_tabs(&self) -> bool {
        *self.host_attached.borrow()
            && self.state.tabs.iter().any(|t| {
                !t.is_internal()
                    && t.lifecycle != TabLifecycle::Unloaded
                    && !self.is_tab_queued_for_startup_load(t.id)
            })
    }

    pub(super) fn has_close_guarded_tabs(&self) -> bool {
        self.has_live_attached_web_tabs() || self.has_any_unsaved_internal_page_tabs()
    }

    fn is_tab_guarded_for_batch(&self, id: TabId, kind: CloseBatchKind) -> bool {
        if self.is_live_attached_web_tab(id) {
            return true;
        }
        matches!(
            kind,
            CloseBatchKind::TabsOnly | CloseBatchKind::CloseWindow | CloseBatchKind::ExitApproval
        ) && self.has_unsaved_internal_page_changes(id)
    }

    pub(super) fn request_close_window(&mut self, cx: &mut Context<Self>) {
        if self
            .close_confirm
            .active_close_batch
            .as_ref()
            .is_some_and(|b| b.kind == CloseBatchKind::CloseWindow)
        {
            return;
        }
        if !self.has_close_guarded_tabs() {
            self.close_confirm.confirmed_single_window_close = true;
            self.close_current_window(false, cx);
            return;
        }
        let all_tabs = ordered_tabs_for_window_close(&self.state.tabs, self.state.active_tab);
        self.begin_close_batch(all_tabs, CloseBatchKind::CloseWindow, cx);
    }

    pub(super) fn begin_close_batch(
        &mut self,
        tabs: Vec<TabId>,
        kind: CloseBatchKind,
        cx: &mut Context<Self>,
    ) {
        let mut unique = Vec::with_capacity(tabs.len());
        for id in tabs {
            if self.state.tabs.iter().any(|t| t.id == id) && !unique.contains(&id) {
                unique.push(id);
            }
        }
        if unique.is_empty() {
            if kind == CloseBatchKind::CloseWindow {
                self.close_confirm.confirmed_single_window_close = true;
                self.close_current_window(false, cx);
            }
            return;
        }
        // Fast path when no targeted tab can trigger `beforeunload`.
        if !unique
            .iter()
            .any(|id| self.is_tab_guarded_for_batch(*id, kind))
        {
            match kind {
                CloseBatchKind::CloseWindow => {
                    self.close_confirm.confirmed_single_window_close = true;
                    self.close_current_window(false, cx);
                }
                CloseBatchKind::TabsOnly => {
                    self.finalize_close_batch_tabs(&unique, cx);
                }
                CloseBatchKind::UnloadTabs => {
                    self.finalize_unload_batch_tabs(&unique, self.state.active_tab, false, cx);
                }
                CloseBatchKind::AutoUnloadIdleTabs => {
                    self.finalize_unload_batch_tabs(&unique, None, true, cx);
                }
                CloseBatchKind::ExitApproval => {
                    self.close_confirm.exit_approved_tabs = unique;
                    self.on_window_exit_approved(cx);
                }
            }
            return;
        }
        // Replace any previously active batch cleanly by releasing its tabs first.
        self.cancel_close_batch(cx);
        self.close_confirm.active_close_batch = Some(CloseBatch {
            kind,
            waiting_tab: None,
            remaining: std::collections::VecDeque::from(unique),
            approved: Vec::new(),
            restore_active_tab: self.state.active_tab,
        });
        self.advance_close_batch(cx);
    }

    pub(super) fn advance_close_batch(&mut self, cx: &mut Context<Self>) {
        loop {
            let next = match self.close_confirm.active_close_batch.as_mut() {
                Some(batch) if batch.waiting_tab.is_none() => batch.remaining.pop_front(),
                _ => return,
            };
            let Some(tab_id) = next else {
                let Some(batch) = self.close_confirm.active_close_batch.take() else {
                    return;
                };
                match batch.kind {
                    CloseBatchKind::CloseWindow => {
                        self.close_confirm.confirmed_single_window_close = true;
                        self.close_current_window(false, cx);
                    }
                    CloseBatchKind::TabsOnly => {
                        self.finalize_close_batch_tabs(&batch.approved, cx);
                    }
                    CloseBatchKind::UnloadTabs => {
                        self.finalize_unload_batch_tabs(
                            &batch.approved,
                            batch.restore_active_tab,
                            false,
                            cx,
                        );
                    }
                    CloseBatchKind::AutoUnloadIdleTabs => {
                        self.finalize_unload_batch_tabs(&batch.approved, None, true, cx);
                    }
                    CloseBatchKind::ExitApproval => {
                        self.close_confirm.exit_approved_tabs = batch.approved;
                        self.on_window_exit_approved(cx);
                    }
                }
                return;
            };
            if !self.state.tabs.iter().any(|t| t.id == tab_id) {
                continue;
            }
            if self.is_live_attached_web_tab(tab_id) {
                if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                    batch.waiting_tab = Some(tab_id);
                }
                let _ = self.engine.request_close_tab(tab_id);
                return;
            }
            let batch_kind = self
                .close_confirm
                .active_close_batch
                .as_ref()
                .map(|b| b.kind);
            if let Some(kind) = batch_kind
                && self.is_tab_guarded_for_batch(tab_id, kind)
            {
                if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                    batch.waiting_tab = Some(tab_id);
                }
                self.request_settings_before_unload(
                    tab_id,
                    PendingSettingsLeaveAction::CloseBatch,
                    cx,
                );
                return;
            }
            if let Some(batch) = self.close_confirm.active_close_batch.as_mut() {
                batch.approved.push(tab_id);
            }
        }
    }

    pub(super) fn cancel_close_batch(&mut self, cx: &mut Context<Self>) {
        let Some(batch) = self.close_confirm.active_close_batch.take() else {
            return;
        };
        if let Some(waiting) = batch.waiting_tab {
            self.engine.cancel_close_tab(waiting);
        }
        for approved in batch.approved {
            self.engine.cancel_close_tab(approved);
        }
        if batch.kind == CloseBatchKind::ExitApproval {
            self.cancel_exit_all_batch(cx);
        }
    }

    pub(super) fn release_exit_approved_tabs(&mut self) {
        for tab_id in self.close_confirm.exit_approved_tabs.drain(..) {
            self.engine.cancel_close_tab(tab_id);
        }
    }

    fn finalize_close_batch_tabs(&mut self, ids: &[TabId], cx: &mut Context<Self>) {
        let existing: Vec<TabId> = ids
            .iter()
            .copied()
            .filter(|id| self.state.tabs.iter().any(|t| t.id == *id))
            .collect();
        if existing.is_empty() {
            return;
        }
        if existing.len() == 1 {
            self.finalize_close_tab(existing[0], cx);
            return;
        }
        if existing.len() >= self.state.tabs.len() {
            for id in &existing {
                let _ = self.engine.unload_tab(*id);
            }
            self.close_confirm.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
            return;
        }
        let prev_active = self.state.active_tab;
        for id in &existing {
            self.startup_load_queue.borrow_mut().remove(*id);
            self.record_closing_tab(*id);
            self.internal_pages.tab_active_visit.remove(id);
            self.favicons.tab_favicons.remove(id);
            self.favicons.tab_favicon_opacity.borrow_mut().remove(id);
            self.favicons.tab_audio_reveal.borrow_mut().remove(id);
            self.tab_strip.bounds.borrow_mut().remove(id);
            self.tab_strip.slide_offsets.remove(id);
            if self.tab_strip.drag.is_some_and(|d| d.tab_id == *id) {
                self.tab_strip.drag = None;
                self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
            }
            self.fullscreen_ui.state.forget_tab(*id);
            let _ = self.engine.set_tab_audio_muted(*id, false);
            let _ = self.engine.unload_tab(*id);
            let _ = self
                .state
                .close_tab_with_settings(*id, self.close_tab_policy());
        }
        self.flush_closed_tabs_to_hub();
        self.finish_bulk_close_sync(prev_active, cx);
    }

    pub(super) fn close_other_tabs_ui(&mut self, keep_id: TabId, cx: &mut Context<Self>) {
        if !self.state.tabs.iter().any(|t| t.id == keep_id) {
            return;
        }
        let victims: Vec<TabId> = self
            .state
            .tabs
            .iter()
            .filter(|t| t.id != keep_id)
            .map(|t| t.id)
            .collect();
        self.begin_close_batch(victims, CloseBatchKind::TabsOnly, cx);
    }

    pub(super) fn close_tabs_to_right_ui(&mut self, anchor_id: TabId, cx: &mut Context<Self>) {
        let Some(idx) = self.state.tabs.iter().position(|t| t.id == anchor_id) else {
            return;
        };
        let victims: Vec<TabId> = self.state.tabs[(idx + 1)..].iter().map(|t| t.id).collect();
        self.begin_close_batch(victims, CloseBatchKind::TabsOnly, cx);
    }

    pub(super) fn move_tab_within_window(
        &mut self,
        tab_id: TabId,
        to_index: usize,
        cx: &mut Context<Self>,
    ) {
        let old_order: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        let old_strip = self
            .settings
            .animations
            .then(|| self.compute_settled_tab_strip_slots())
            .flatten();
        let fade_now = Instant::now();
        let jumped_candidate_pre =
            old_order
                .iter()
                .position(|&id| id == tab_id)
                .is_some_and(|from_idx| {
                    from_idx.abs_diff(to_index.min(old_order.len().saturating_sub(1))) >= 2
                });
        if jumped_candidate_pre && let Some(ref old) = old_strip {
            self.queue_tab_crossfade_out(tab_id, old.is_scrollable, fade_now);
        }
        let Some((from_idx, final_idx)) = self.state.move_tab(tab_id, to_index) else {
            return;
        };
        debug!(
            ?tab_id,
            from_index = from_idx,
            to_index = final_idx,
            "Moved tab within window"
        );
        let new_order: Vec<TabId> = self.state.tabs.iter().map(|t| t.id).collect();
        if old_order != new_order
            && let Some(ref old) = old_strip
        {
            let moved_jump = detect_single_moved_strip_item(&old_order, &new_order, |_| true);
            if let Some(jumped_id) = moved_jump {
                self.tab_strip.item_fade_in.insert(jumped_id, fade_now);
                self.tab_strip.slide_offsets.remove(&jumped_id);
            }
            self.apply_tab_strip_sync(old, moved_jump);
        }
        self.tab_strip.pending_reveal_tab.set(Some(tab_id));
        self.stage_unsaved_session_snapshot(Instant::now());
        cx.notify();
    }

    pub(super) fn detach_tab_for_transfer(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> Option<(Tab, Option<Arc<RenderImage>>, bool, bool)> {
        self.detach_tab_for_transfer_with_options(tab_id, true, cx)
    }

    pub(super) fn detach_tab_for_transfer_with_options(
        &mut self,
        tab_id: TabId,
        fade_out_ghost: bool,
        cx: &mut Context<Self>,
    ) -> Option<(Tab, Option<Arc<RenderImage>>, bool, bool)> {
        let idx = self.state.tabs.iter().position(|t| t.id == tab_id)?;
        let was_startup_queued = self.startup_load_queue.borrow_mut().remove(tab_id);
        let will_remain_open = self.state.tabs.len() > 1;
        let old_strip = (self.settings.animations && will_remain_open)
            .then(|| self.compute_settled_tab_strip_slots())
            .flatten();
        if fade_out_ghost && let Some(ref old) = old_strip {
            self.queue_tab_crossfade_out(tab_id, old.is_scrollable, Instant::now());
        } else {
            self.tab_strip.item_fade_in.remove(&tab_id);
        }

        let tab = self.state.tabs.remove(idx);
        let favicon_img = self.favicons.tab_favicons.remove(&tab_id);
        let was_active = self.state.active_tab == Some(tab_id);

        self.tab_strip.opening_tabs.remove(&tab_id);
        self.internal_pages.settings_tabs.remove(&tab_id);
        self.tab_strip.widths.borrow_mut().remove(&tab_id);
        self.internal_pages.tab_active_visit.remove(&tab_id);
        self.favicons
            .tab_favicon_opacity
            .borrow_mut()
            .remove(&tab_id);
        self.favicons.tab_audio_reveal.borrow_mut().remove(&tab_id);
        self.tab_strip.bounds.borrow_mut().remove(&tab_id);
        self.tab_strip.slide_offsets.remove(&tab_id);
        if self.tab_strip.drag.is_some_and(|d| d.tab_id == tab_id) {
            self.tab_strip.drag = None;
            self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
        }
        self.fullscreen_ui.state.forget_tab(tab_id);
        self.stash_js_dialog_for_tab_transfer(tab_id, cx);

        let window_empty = self.state.tabs.is_empty();
        if window_empty {
            self.state.active_tab = None;
            let _ = self.engine.set_active_tab(None);
        } else {
            if was_active {
                let next_idx = idx.min(self.state.tabs.len() - 1);
                let next_id = self.state.tabs[next_idx].id;
                self.state.active_tab = Some(next_id);
                let _ = self
                    .state
                    .activate_tab_with_policy(next_id, self.settings.auto_load_unloaded_tabs);
                self.sync_active_tab_with_engine();
            }
            if let Some(ref old) = old_strip {
                self.apply_tab_strip_sync(old, None);
            }
        }

        let live_in_engine =
            !tab.is_internal() && tab.lifecycle != TabLifecycle::Unloaded && !was_startup_queued;
        self.stage_unsaved_session_snapshot(Instant::now());
        cx.notify();
        Some((tab, favicon_img, window_empty, live_in_engine))
    }

    pub(super) fn move_tab_to_window(
        &mut self,
        tab_id: TabId,
        target_host_raw: u64,
        cx: &mut Context<Self>,
    ) {
        let target_host = EngineHostId(target_host_raw);
        if target_host == self.host_id {
            return;
        }
        let target_entry = self
            .window_hub
            .borrow()
            .windows
            .iter()
            .find(|e| e.host_id == target_host)
            .map(|e| (e.handle, e.hwnd_raw));
        let Some((target_handle, target_hwnd)) = target_entry else {
            return;
        };
        let transferred_settings = self.internal_pages.settings_tabs.remove(&tab_id);
        let Some((mut tab, favicon_img, source_empty, live_in_engine)) =
            self.detach_tab_for_transfer(tab_id, cx)
        else {
            if let Some(st) = transferred_settings {
                self.internal_pages.settings_tabs.insert(tab_id, st);
            }
            return;
        };

        let is_loaded_web = !tab.is_internal() && tab.lifecycle != TabLifecycle::Unloaded;
        if is_loaded_web {
            tab.lifecycle = TabLifecycle::Active;
            if live_in_engine {
                let _ = self.engine.transfer_tab(tab_id, target_host);
            } else {
                tab.begin_engine_session();
            }
        }

        let target_tab_id = tab.id;
        cx.spawn(async move |_this, cx| {
            let _ = target_handle.update(cx, |target, _win, cx| {
                let old_strip = target
                    .settings
                    .animations
                    .then(|| target.compute_settled_tab_strip_slots())
                    .flatten();
                let now = Instant::now();
                if let Some(st) = transferred_settings {
                    target
                        .internal_pages
                        .settings_tabs
                        .insert(target_tab_id, st);
                }
                if let Some(img) = favicon_img {
                    target.favicons.tab_favicons.insert(target_tab_id, img);
                }
                let is_unloaded = tab.lifecycle == TabLifecycle::Unloaded;
                target.favicons.tab_favicon_opacity.borrow_mut().insert(
                    target_tab_id,
                    TabFaviconOpacityState::new_settled(is_unloaded, now),
                );
                target.state.tabs.push(tab);
                target.state.activate_tab(target_tab_id);
                target.tab_strip.pending_reveal_tab.set(Some(target_tab_id));
                target.sync_active_tab_with_engine();
                if target.settings.animations && target.tab_strip.slide.should_render_panel() {
                    target.tab_strip.item_fade_in.insert(target_tab_id, now);
                    if let Some(ref old) = old_strip {
                        target.apply_tab_strip_sync(old, Some(target_tab_id));
                    }
                }
                target.stage_unsaved_session_snapshot(now);
                cx.notify();
            });
            if !is_background_test_mode() && target_hwnd != 0 {
                activate_browser_window(target_hwnd);
            }
        })
        .detach();

        if source_empty {
            self.close_confirm.confirmed_single_window_close = true;
            self.close_window_after_tab_transfer(cx);
        }
    }

    pub(super) fn move_tab_to_new_window(
        &mut self,
        tab_id: TabId,
        main_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.state.tabs.len() <= 1 {
            return;
        }
        if let Some(win) = main_window {
            self.refresh_tracked_window_placement(win, cx);
        }
        let Some((tab, _favicon_img, _, live_in_engine)) = self.detach_tab_for_transfer(tab_id, cx)
        else {
            return;
        };
        let background_test = is_background_test_mode();
        let persist_window_test = is_persist_window_test_mode();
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
            let cascaded = cascade_window_placement(self.session.tracked_window_placement.as_ref());
            resolve_initial_window_for_app(cascaded.as_ref(), cx)
        };
        let hub = self.window_hub.clone();
        let is_anonymous = self.is_anonymous;
        open_browser_window(
            &hub,
            OpenBrowserWindowSpec {
                restored_window: None,
                adopted_tab: Some((tab, live_in_engine)),
                initial_urls: Vec::new(),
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

    pub(super) fn copy_tab_address(&self, tab_id: TabId, cx: &mut App) {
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

    pub(super) fn execute_tab_context_action(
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

    pub(super) fn open_settings_tab(
        &mut self,
        target_section: Option<SettingsSection>,
        cx: &mut Context<Self>,
    ) {
        let section = target_section.unwrap_or_default();
        self.open_new_tab(section.url().to_string(), cx);
    }

    pub(super) fn open_settings_tab_after_parent(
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

    pub(super) fn open_internal_tab(&mut self, page: InternalPage, cx: &mut Context<Self>) {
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

    pub(super) fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        if self.is_live_attached_web_tab(id) {
            let _ = self.engine.request_close_tab(id);
            return;
        }
        if self.has_unsaved_internal_page_changes(id) {
            self.request_settings_before_unload(id, PendingSettingsLeaveAction::CloseTab, cx);
            return;
        }
        self.finalize_close_tab(id, cx);
    }

    pub(super) fn finalize_close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.internal_pages.settings_tabs.remove(&id);
        if self.internal_pages.bookmarks.editor_tab_id == Some(id) {
            self.internal_pages.bookmarks.discard_inline_editor();
        }
        self.startup_load_queue.borrow_mut().remove(id);
        self.record_closing_tab(id);
        self.internal_pages.tab_active_visit.remove(&id);
        self.favicons.tab_favicons.remove(&id);
        self.favicons.tab_favicon_opacity.borrow_mut().remove(&id);
        self.favicons.tab_audio_reveal.borrow_mut().remove(&id);
        self.tab_strip.bounds.borrow_mut().remove(&id);
        self.tab_strip.slide_offsets.remove(&id);
        if self.tab_strip.drag.is_some_and(|d| d.tab_id == id) {
            self.tab_strip.drag = None;
            self.tab_strip.drag_generation = self.tab_strip.drag_generation.wrapping_add(1);
        }
        self.fullscreen_ui.state.forget_tab(id);
        let _ = self.engine.set_tab_audio_muted(id, false);
        if self.state.tabs.len() <= 1 && self.state.tabs.iter().any(|t| t.id == id) {
            let _ = self.engine.unload_tab(id);
            self.close_confirm.confirmed_single_window_close = true;
            self.close_current_window(true, cx);
            return;
        }
        let close_policy = self.close_tab_policy();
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
        .close_and_sync_with_policy(id, close_policy);
        if let Some(outcome) = outcome {
            if outcome.switched
                && let Some(active_id) = self.state.active_tab
                && self
                    .startup_load_queue
                    .borrow_mut()
                    .promote_on_activate(active_id, Instant::now())
                && let Some(tab) = self.state.tab_mut(active_id)
            {
                debug!(
                    tab_id = ?active_id,
                    "Promoted startup-queued tab after closing active tab"
                );
                tab.begin_engine_session();
            }
            self.flush_closed_tabs_to_hub();
            self.reconcile_content_fullscreen_with_active_tab();
            if !outcome.script_commands.is_empty() {
                self.apply_script_commands(outcome.script_commands);
            }
            self.sync_session_persistence(Instant::now(), false);
            if outcome.needs_notify {
                cx.notify();
            }
        }
    }

    pub(super) fn close_window_after_tab_transfer(&self, cx: &mut Context<Self>) {
        let handle = {
            let mut hub = self.window_hub.borrow_mut();
            hub.windows
                .iter_mut()
                .find(|entry| entry.host_id == self.host_id)
                .map(|entry| {
                    entry.closed_via_last_tab = true;
                    entry.closed_via_tab_transfer = true;
                    entry.handle
                })
        };
        if let Some(handle) = handle {
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |this, win, cx| {
                    this.close_close_confirm_dialog(cx);
                    this.prepare_for_window_close(win, cx);
                    remove_gpui_window_cleanly(win);
                });
            })
            .detach();
        }
    }

    pub(super) fn close_current_window(&self, from_last_tab: bool, cx: &mut Context<Self>) {
        let (handle, is_last_window) = {
            let mut hub = self.window_hub.borrow_mut();
            let is_last = hub.windows.len() <= 1;
            if is_last {
                hub.acquire_shutdown_guard();
            }
            let h = hub
                .windows
                .iter_mut()
                .find(|entry| entry.host_id == self.host_id)
                .map(|entry| {
                    if from_last_tab {
                        entry.closed_via_last_tab = true;
                    }
                    entry.handle
                });
            (h, is_last)
        };
        if let Some(handle) = handle {
            cx.spawn(async move |_, cx| {
                let mut hwnd_to_hide = 0usize;
                let _ = handle.update(cx, |this, win, cx| {
                    this.close_close_confirm_dialog(cx);
                    this.prepare_for_window_close(win, cx);
                    hwnd_to_hide = this.window_hwnd.load(Ordering::Relaxed);
                });
                if hwnd_to_hide != 0 {
                    quiesce_removed_gpui_hwnd(hwnd_to_hide);
                    if is_last_window {
                        hide_window_immediately_for_exit(hwnd_to_hide);
                    }
                }
                let _ = handle.update(cx, |_, win, _| {
                    remove_gpui_window_cleanly(win);
                });
            })
            .detach();
        }
    }

    pub(super) fn navigate_tab_normalized(
        &mut self,
        tab_id: TabId,
        url: &str,
        mut cx: Option<&mut App>,
    ) {
        self.select_state.dismiss();
        self.startup_load_queue.borrow_mut().remove(tab_id);
        if let Some(slot) = self.internal_pages.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        let is_selected = self.state.active_tab == Some(tab_id);
        let language = self.settings.language;
        let plan = self
            .state
            .tab_mut(tab_id)
            .map(|tab| tab.plan_user_url_navigation(url.to_string(), language));
        let Some(plan) = plan else {
            return;
        };

        match plan {
            TabUrlNavPlan::ShowInternal(page) => {
                if !page.is_settings() {
                    self.internal_pages.settings_tabs.remove(&tab_id);
                }
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.lifecycle = if is_selected {
                        TabLifecycle::Active
                    } else {
                        TabLifecycle::Loaded
                    };
                    tab.last_active_at = Instant::now();
                    tab.is_loading = false;
                }
                self.favicons.tab_favicons.remove(&tab_id);
                self.favicons
                    .tab_favicon_opacity
                    .borrow_mut()
                    .remove(&tab_id);
                self.fullscreen_ui.state.forget_tab(tab_id);
                let _ = self.engine.unload_tab(tab_id);
                if is_selected {
                    let _ = self.engine.set_active_tab(None);
                    let _ = self.engine.focus_host();
                }
            }
            TabUrlNavPlan::LoadFreshWeb { url } => {
                self.internal_pages.settings_tabs.remove(&tab_id);
                let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
                for dead_id in evicted {
                    self.fullscreen_ui.state.forget_tab(dead_id);
                    let _ = self.engine.unload_tab(dead_id);
                }
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.begin_engine_session();
                }
                self.refresh_tab_cached_favicon(tab_id, cx.as_deref_mut());
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if self.engine.backend_name() == "stub" {
                    let _ = self.engine.navigate(tab_id, &url);
                }
            }
            TabUrlNavPlan::NavigateLiveWeb { url, same_url } => {
                self.refresh_tab_cached_favicon(tab_id, cx);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if same_url {
                    self.record_or_redirect_tab_visit(tab_id, &url, Instant::now());
                }
                let _ = self.engine.navigate(tab_id, &url);
            }
        }

        if is_selected
            && !self.address.focused
            && let Some(tab) = self.state.active_tab()
        {
            self.address.input.set_text(address_bar_text_for_tab(tab));
        }
    }

    pub(super) fn step_tab_history(&mut self, tab_id: TabId, delta: isize, cx: &mut Context<Self>) {
        let can_step = self
            .state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| (delta < 0 && t.can_go_back) || (delta > 0 && t.can_go_forward));
        if can_step && self.has_unsaved_internal_page_changes(tab_id) {
            self.request_settings_before_unload(
                tab_id,
                PendingSettingsLeaveAction::StepHistory { delta },
                cx,
            );
            return;
        }
        self.step_tab_history_unchecked(tab_id, delta, cx);
    }

    pub(super) fn step_tab_history_unchecked(
        &mut self,
        tab_id: TabId,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        if let Some(slot) = self.internal_pages.tab_active_visit.get_mut(&tab_id) {
            slot.2 = true;
        }
        let is_selected = self.state.active_tab == Some(tab_id);
        let plan = self
            .state
            .tab_mut(tab_id)
            .and_then(|tab| tab.plan_history_delta_navigation(delta));
        let Some(plan) = plan else {
            return;
        };

        match plan {
            TabHistoryDeltaPlan::ShowInternal(page) => {
                if !page.is_settings() {
                    self.internal_pages.settings_tabs.remove(&tab_id);
                }
                if let InternalPage::Bookmarks(folder_id) = page
                    && is_selected
                {
                    self.sync_bookmarks_page_folder_from_url(folder_id);
                }
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.lifecycle = if is_selected {
                        TabLifecycle::Active
                    } else {
                        TabLifecycle::Loaded
                    };
                    tab.last_active_at = Instant::now();
                    tab.is_loading = false;
                }
                self.favicons.tab_favicons.remove(&tab_id);
                self.favicons
                    .tab_favicon_opacity
                    .borrow_mut()
                    .remove(&tab_id);
                self.fullscreen_ui.state.forget_tab(tab_id);
                let _ = self.engine.unload_tab(tab_id);
                if is_selected {
                    let _ = self.engine.set_active_tab(None);
                    let _ = self.engine.focus_host();
                }
            }
            TabHistoryDeltaPlan::EngineDelta(engine_delta) => {
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                if engine_delta != 0 {
                    let _ = self.engine.go_to_history_delta(tab_id, engine_delta);
                }
            }
            TabHistoryDeltaPlan::MaterializeInLiveEngine { url } => {
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                let _ = self.engine.navigate(tab_id, &url);
            }
            TabHistoryDeltaPlan::LoadFreshWeb { url } => {
                self.internal_pages.settings_tabs.remove(&tab_id);
                let evicted = self.state.load_tab_in_place(tab_id).unwrap_or_default();
                for dead_id in evicted {
                    self.fullscreen_ui.state.forget_tab(dead_id);
                    let _ = self.engine.unload_tab(dead_id);
                }
                if let Some(tab) = self.state.tab_mut(tab_id) {
                    tab.begin_engine_session();
                }
                self.refresh_tab_cached_favicon(tab_id, Some(cx));
                let _ = self.engine.ensure_tab_loaded(tab_id, &url);
                if is_selected {
                    let _ = self.engine.set_active_tab(Some(tab_id));
                }
                if self.engine.backend_name() == "stub" {
                    let _ = self.engine.navigate(tab_id, &url);
                }
            }
        }

        if is_selected
            && !self.address.focused
            && let Some(tab) = self.state.active_tab()
        {
            self.address.input.set_text(address_bar_text_for_tab(tab));
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(super) fn navigate_active(&mut self, raw_input: &str, cx: &mut Context<Self>) {
        if raw_input.trim().is_empty() {
            return;
        }
        let url = normalize_url_with_search_engines(raw_input, &self.settings.search_engines);
        let display_text = if InternalPage::parse(&url) == Some(InternalPage::NewTab) {
            String::new()
        } else {
            url.clone()
        };
        self.address.input.set_text(display_text);
        self.address.blur();
        self.close_address_suggestions(true, cx);
        if let Some(active_id) = self.state.active_tab {
            if self.has_unsaved_internal_page_changes(active_id) {
                self.request_settings_before_unload(
                    active_id,
                    PendingSettingsLeaveAction::NavigateUrl {
                        url,
                        clear_search: true,
                    },
                    cx,
                );
                cx.notify();
                return;
            }
            self.navigate_tab_normalized(active_id, &url, Some(cx));
        }
        self.sync_session_persistence(Instant::now(), false);
        cx.notify();
    }

    pub(super) fn resolve_tab_strip_file_drop_target(
        &self,
        mouse_pos: gpui::Point<Pixels>,
        gap_px: f32,
    ) -> Option<TabStripFileDropTarget> {
        let bar_bounds = self.tab_strip.bar_bounds.get()?;
        if !tab_strip_file_drop_hit_contains(bar_bounds, mouse_pos) {
            return None;
        }
        let bar_left = f32::from(bar_bounds.origin.x);
        let bar_right = bar_left + f32::from(bar_bounds.size.width);
        let (min_x, max_x) = if let Some(vp) = *self.tab_strip.viewport_bounds.borrow() {
            let vp_left = f32::from(vp.origin.x);
            let vp_right = vp_left + f32::from(vp.size.width);
            (
                vp_left.max(bar_left + 1.5),
                (vp_right + gap_px * 0.5).min(bar_right - 1.5),
            )
        } else {
            (bar_left + 1.5, bar_right - 1.5)
        };
        let bounds_map = self.tab_strip.bounds.borrow();
        let tab_rects: Vec<(usize, f32, f32)> = self
            .state
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(idx, tab)| {
                let b = bounds_map.get(&tab.id)?;
                let left = f32::from(b.origin.x);
                Some((idx, left, left + f32::from(b.size.width)))
            })
            .collect();
        Some(compute_tab_strip_file_drop_target(
            f32::from(mouse_pos.x),
            &tab_rects,
            min_x,
            max_x,
            gap_px,
        ))
    }

    pub(super) fn handle_external_paths_drop(
        &mut self,
        paths: &[std::path::PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let mouse_pos = window.mouse_position();
        let tab_strip_target = if self.toolbar.customize_active {
            None
        } else {
            let gap_px = self
                .resolve_chrome_style(Some("tab-bar"), &[])
                .gap
                .unwrap_or(6.0);
            self.resolve_tab_strip_file_drop_target(mouse_pos, gap_px)
        };
        let (reuse_empty_newtab, insert_at) = resolve_external_file_drop_policy(tab_strip_target);
        {
            self.tab_strip.external_file_drop.borrow_mut().raise_task = None;
        }
        debug!(
            file_count = paths.len(),
            ?insert_at,
            reuse_empty_newtab,
            mouse_x = f32::from(mouse_pos.x),
            mouse_y = f32::from(mouse_pos.y),
            "Scheduling deferred external file drop"
        );
        // Defer browser/tab creation and window activation until after OLE `IDropTarget::Drop`
        // returns to the drag source (e.g. Explorer) so creating a CEF child HWND never contends
        // with an in-flight `DoDragDrop` modal loop. Use `activate_browser_window` instead of
        // `gpui::Window::activate_window()` because `gpui_platform_windows 0.3` synthesizes
        // `SendInput(VK_MENU)` (Alt) which falls through to `DefWindowProcW(SC_KEYMENU)` and
        // enters an invisible modal menu loop that stalls CEF navigation until focus changes.
        let dropped_paths = paths.to_vec();
        let hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        cx.spawn_in(window, async move |this, cx| {
            let opened = this
                .update_in(cx, |view, _window, cx| {
                    view.open_local_files(&dropped_paths, reuse_empty_newtab, insert_at, cx)
                })
                .unwrap_or(false);
            if opened {
                activate_browser_window(hwnd_raw);
            }
        })
        .detach();
    }

    pub(super) fn open_local_files(
        &mut self,
        paths: &[std::path::PathBuf],
        reuse_empty_newtab: bool,
        insert_at: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let active_is_empty_newtab = self
            .state
            .active_tab()
            .is_some_and(|t| t.internal_page() == Some(InternalPage::NewTab));
        let plan = plan_open_local_files(
            paths,
            active_is_empty_newtab,
            self.is_popup_window,
            reuse_empty_newtab,
        );
        if plan.is_empty() {
            return false;
        }
        if let Some(url) = plan.navigate_active {
            self.navigate_active(&url, cx);
        }
        let before_id = insert_at.and_then(|idx| self.state.tabs.get(idx).map(|t| t.id));
        for url in plan.open_new_tabs {
            if before_id.is_some() {
                self.open_new_tab_before(before_id, url, cx);
            } else {
                self.open_new_tab(url, cx);
            }
        }
        true
    }

    pub(super) fn prompt_and_open_files(&mut self, cx: &mut Context<Self>) {
        let s = self.settings.language.strings();
        let dialog_strings = OpenFileDialogStrings {
            title: s.open_file_dialog_title.to_string(),
            filter_all: s.open_file_filter_all.to_string(),
        };
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let pick_task = cx
            .background_executor()
            .spawn(async move { show_open_files_dialog_blocking(owner_hwnd_raw, dialog_strings) });
        cx.spawn(async move |this, cx| {
            let paths = pick_task.await;
            if paths.is_empty() {
                return;
            }
            let _ = this.update(cx, |view, cx| {
                view.open_local_files(&paths, true, None, cx);
            });
        })
        .detach();
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct LocalFilesOpenPlan {
    pub(super) navigate_active: Option<String>,
    pub(super) open_new_tabs: Vec<String>,
}

impl LocalFilesOpenPlan {
    pub(super) fn is_empty(&self) -> bool {
        self.navigate_active.is_none() && self.open_new_tabs.is_empty()
    }
}

pub(super) fn plan_open_local_files(
    paths: &[std::path::PathBuf],
    active_is_empty_newtab: bool,
    is_popup_window: bool,
    reuse_empty_newtab: bool,
) -> LocalFilesOpenPlan {
    let mut urls = Vec::with_capacity(paths.len());
    for path in paths {
        let abs = if path.is_absolute() {
            path.clone()
        } else {
            match std::path::absolute(path) {
                Ok(p) => p,
                Err(_) => continue,
            }
        };
        if let Some(url) = vetra_core::file_path_to_url(&abs) {
            urls.push(url);
        }
    }
    if urls.is_empty() {
        return LocalFilesOpenPlan::default();
    }
    if is_popup_window {
        return LocalFilesOpenPlan {
            navigate_active: Some(urls.remove(0)),
            open_new_tabs: Vec::new(),
        };
    }
    if reuse_empty_newtab && active_is_empty_newtab {
        let first = urls.remove(0);
        LocalFilesOpenPlan {
            navigate_active: Some(first),
            open_new_tabs: urls,
        }
    } else {
        LocalFilesOpenPlan {
            navigate_active: None,
            open_new_tabs: urls,
        }
    }
}

const TAB_STRIP_FILE_DROP_HIT_PAD_X_PX: f32 = 4.0;
const TAB_STRIP_FILE_DROP_HIT_PAD_Y_PX: f32 = 6.0;

pub(super) fn resolve_external_file_drop_policy(
    tab_strip_target: Option<TabStripFileDropTarget>,
) -> (bool, Option<usize>) {
    match tab_strip_target {
        Some(target) => (false, Some(target.insert_index)),
        None => (true, None),
    }
}

pub(super) fn tab_strip_file_drop_hit_contains(
    bar_bounds: gpui::Bounds<Pixels>,
    mouse_pos: gpui::Point<Pixels>,
) -> bool {
    let left = f32::from(bar_bounds.origin.x) - TAB_STRIP_FILE_DROP_HIT_PAD_X_PX;
    let right = f32::from(bar_bounds.origin.x)
        + f32::from(bar_bounds.size.width)
        + TAB_STRIP_FILE_DROP_HIT_PAD_X_PX;
    let top = f32::from(bar_bounds.origin.y) - TAB_STRIP_FILE_DROP_HIT_PAD_Y_PX;
    let bottom = f32::from(bar_bounds.origin.y)
        + f32::from(bar_bounds.size.height)
        + TAB_STRIP_FILE_DROP_HIT_PAD_Y_PX;
    let x = f32::from(mouse_pos.x);
    let y = f32::from(mouse_pos.y);
    (left..=right).contains(&x) && (top..=bottom).contains(&y)
}

#[cfg(test)]
mod open_local_files_tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reuses_empty_new_tab_when_allowed_and_opens_rest_in_new_tabs() {
        let paths = vec![
            PathBuf::from(r"C:\tmp\photo.png"),
            PathBuf::from(r"C:\tmp\archive.mhtml"),
            PathBuf::from(r"C:\tmp\script.js"),
        ];
        let plan = plan_open_local_files(&paths, true, false, true);
        assert_eq!(
            plan,
            LocalFilesOpenPlan {
                navigate_active: Some("file:///C:/tmp/photo.png".to_string()),
                open_new_tabs: vec![
                    "file:///C:/tmp/archive.mhtml".to_string(),
                    "file:///C:/tmp/script.js".to_string(),
                ],
            }
        );
    }

    #[test]
    fn opens_all_in_new_tabs_when_active_is_not_new_tab_or_dropped_on_tab_strip() {
        let paths = vec![
            PathBuf::from(r"C:\tmp\photo.png"),
            PathBuf::from(r"C:\tmp\script.js"),
        ];
        // Active tab is a website or settings page -> never overwrite it.
        let plan_busy = plan_open_local_files(&paths, false, false, true);
        assert_eq!(plan_busy.navigate_active, None);
        assert_eq!(plan_busy.open_new_tabs.len(), 2);

        // Dropped onto tab strip -> always open new tabs even on an empty NewTab.
        let plan_strip = plan_open_local_files(&paths, true, false, false);
        assert_eq!(plan_strip.navigate_active, None);
        assert_eq!(plan_strip.open_new_tabs.len(), 2);
    }

    #[test]
    fn navigates_single_file_in_popup_window_and_ignores_empty_list() {
        let paths = vec![
            PathBuf::from(r"C:\tmp\first.html"),
            PathBuf::from(r"C:\tmp\second.html"),
        ];
        let plan = plan_open_local_files(&paths, false, true, true);
        assert_eq!(
            plan,
            LocalFilesOpenPlan {
                navigate_active: Some("file:///C:/tmp/first.html".to_string()),
                open_new_tabs: Vec::new(),
            }
        );
        assert!(plan_open_local_files(&[], true, false, true).is_empty());
    }

    #[test]
    fn tab_strip_file_drop_target_picks_nearest_gap_and_clamps_marker() {
        let tabs = vec![(0, 10.0, 110.0), (1, 116.0, 216.0), (2, 222.0, 322.0)];
        // Left half of first tab -> before index 0
        let t0 = compute_tab_strip_file_drop_target(30.0, &tabs, 8.0, 400.0, 6.0);
        assert_eq!(t0.insert_index, 0);
        assert!((t0.marker_x_px - 8.0).abs() < 0.01);

        // Right half of first tab -> between 0 and 1 (index 1, midpoint of 110..116 = 113)
        let t1 = compute_tab_strip_file_drop_target(90.0, &tabs, 8.0, 400.0, 6.0);
        assert_eq!(t1.insert_index, 1);
        assert!((t1.marker_x_px - 113.0).abs() < 0.01);

        // Left half of second tab -> also index 1
        let t1b = compute_tab_strip_file_drop_target(140.0, &tabs, 8.0, 400.0, 6.0);
        assert_eq!(t1b.insert_index, 1);
        assert!((t1b.marker_x_px - 113.0).abs() < 0.01);

        // Empty trailing space past last tab -> append at end (index 3, right after 322 + 3 = 325)
        let t_end = compute_tab_strip_file_drop_target(380.0, &tabs, 8.0, 400.0, 6.0);
        assert_eq!(t_end.insert_index, 3);
        assert!((t_end.marker_x_px - 325.0).abs() < 0.01);

        // Non-contiguous measured indices still map to the original tab-strip indices.
        let sparse = vec![(0, 10.0, 90.0), (3, 96.0, 176.0)];
        let t_mid = compute_tab_strip_file_drop_target(100.0, &sparse, 8.0, 400.0, 6.0);
        assert_eq!(t_mid.insert_index, 3);
        let t_after = compute_tab_strip_file_drop_target(250.0, &sparse, 8.0, 400.0, 6.0);
        assert_eq!(t_after.insert_index, 4);

        // Empty strip -> index 0 at min_x
        let empty = compute_tab_strip_file_drop_target(50.0, &[], 12.0, 400.0, 6.0);
        assert_eq!(empty.insert_index, 0);
        assert!((empty.marker_x_px - 12.0).abs() < 0.01);
    }

    #[test]
    fn external_file_drop_policy_uses_strip_index_when_hit_and_reuses_newtab_otherwise() {
        let target = TabStripFileDropTarget {
            insert_index: 1,
            marker_x_px: 113.0,
        };
        assert_eq!(
            resolve_external_file_drop_policy(Some(target)),
            (false, Some(1))
        );
        assert_eq!(resolve_external_file_drop_policy(None), (true, None));
    }

    #[test]
    fn external_file_drop_indicator_snaps_initial_x_slides_smoothly_and_fades_out() {
        let mut state = crate::window::state::ExternalFileDropState::default();
        let t0 = Instant::now();
        let target_a = TabStripFileDropTarget {
            insert_index: 1,
            marker_x_px: 120.0,
        };
        let (op0, x0, anim0) = state.step_indicator(Some(target_a), t0, false);
        assert_eq!(x0, Some(120.0));
        assert!(op0 < 0.05);
        assert!(anim0);

        let t1 = t0 + Duration::from_millis(60);
        let (op1, x1, _) = state.step_indicator(Some(target_a), t1, false);
        assert!(op1 > 0.2);
        assert_eq!(x1, Some(120.0));

        // Moving to another slot slides x smoothly rather than jumping immediately.
        let target_b = TabStripFileDropTarget {
            insert_index: 2,
            marker_x_px: 240.0,
        };
        let t2 = t1 + Duration::from_millis(16);
        let (_, x2, anim2) = state.step_indicator(Some(target_b), t2, false);
        let x2_val = x2.expect("marker x");
        assert!(x2_val > 120.0 && x2_val < 240.0);
        assert!(anim2);

        // Reduced motion snaps immediately and clears target when hidden.
        let (op_rm, x_rm, anim_rm) = state.step_indicator(Some(target_b), t2, true);
        assert_eq!(op_rm, 1.0);
        assert_eq!(x_rm, Some(240.0));
        assert!(!anim_rm);

        let (op_hide, x_hide, anim_hide) = state.step_indicator(None, t2, true);
        assert_eq!(op_hide, 0.0);
        assert_eq!(x_hide, None);
        assert!(!anim_hide);
        assert!(state.target.is_none());
    }

    #[test]
    fn tab_strip_file_drop_hit_includes_bar_row_padding() {
        let bar = gpui::Bounds::new(
            gpui::point(px(40.0), px(8.0)),
            gpui::size(px(300.0), px(28.0)),
        );
        assert!(tab_strip_file_drop_hit_contains(
            bar,
            gpui::point(px(120.0), px(20.0))
        ));
        // Inside top/bottom tab-bar row padding (within 6px) still counts as over the strip.
        assert!(tab_strip_file_drop_hit_contains(
            bar,
            gpui::point(px(120.0), px(3.0))
        ));
        assert!(tab_strip_file_drop_hit_contains(
            bar,
            gpui::point(px(120.0), px(41.0))
        ));
        // Well below the tab bar (address bar / content area) does not.
        assert!(!tab_strip_file_drop_hit_contains(
            bar,
            gpui::point(px(120.0), px(48.0))
        ));
    }
}
