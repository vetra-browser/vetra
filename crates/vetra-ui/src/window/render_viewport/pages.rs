use super::super::customize::{CustomizeScrimPrepaintSync, CustomizeViewportScrimInput};
use super::super::*;

struct ViewportAttachContext {
    engine_rc: Rc<dyn WebEngine>,
    host_attached: Rc<RefCell<bool>>,
    host_id: EngineHostId,
    pending_adopt_transfer_tab: Rc<Cell<Option<TabId>>>,
    startup_load_queue: Rc<RefCell<StartupLoadQueue>>,
    last_viewport: Rc<RefCell<ViewportRect>>,
    latest_viewport_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    customize_scrim_sync: Option<CustomizeScrimPrepaintSync>,
    viewport_guard: Rc<RefCell<ViewportTransitionGuard>>,
    pending_paint_flush: Arc<AtomicBool>,
    active_tab: Option<vetra_core::Tab>,
    initial_active_web_tab: Option<(TabId, String)>,
    initial_chrome_claims_focus: bool,
}

fn sync_customize_scrim_from_prepaint_bounds(
    sync: &CustomizeScrimPrepaintSync,
    bounds: Bounds<Pixels>,
    window: &Window,
    cx: &App,
) {
    let scale = window.scale_factor();
    let owner_hwnd_raw = if sync.owner_hwnd_raw != 0 {
        sync.owner_hwnd_raw
    } else {
        raw_window_hwnd_usize(window)
    };
    let viewport_size = query_hwnd_client_logical_size(owner_hwnd_raw, scale)
        .unwrap_or_else(|| window.viewport_size());
    let scrim_geom = VetraWindow::compute_customize_scrim_geometry_for_viewport_bounds(
        CustomizeViewportScrimInput {
            owner_hwnd_raw,
            window_bounds: window.bounds(),
            viewport_size,
            scale,
            viewport_bounds: bounds,
            startup_system_window_frame: sync.startup_system_window_frame,
            is_fullscreen: sync.is_fullscreen || window.is_fullscreen(),
        },
    );
    if sync.scrim_last_rect.get() == Some(scrim_geom) {
        return;
    }
    sync.scrim_last_rect.set(Some(scrim_geom));
    stage_customize_overlay_sync(StagedCustomizeOverlaySync {
        owner_hwnd_raw,
        bar_hwnd_raw: sync.bar_hwnd_raw,
        bar_rect_px: None,
        scrim_hwnd_raw: sync.scrim_hwnd_raw,
        scrim_update: Some((scrim_geom, CUSTOMIZE_SCRIM_ALPHA, sync.scrim_factor)),
        background_test: sync.background_test,
    });
    if !sync.overlay_sync_scheduled.replace(true) {
        let flag = sync.overlay_sync_scheduled.clone();
        cx.foreground_executor()
            .spawn(async move {
                flag.set(false);
                flush_staged_customize_overlay_syncs();
            })
            .detach();
    }
}

fn attach_engine_host_on_first_paint(
    ctx: &ViewportAttachContext,
    window: &Window,
    rect: ViewportRect,
) {
    let mut attached = ctx.host_attached.borrow_mut();
    if *attached {
        return;
    }
    let Ok(wh) = raw_window_handle::HasWindowHandle::window_handle(window) else {
        warn!("window_handle() failed");
        return;
    };
    debug!(?rect, "Attaching web engine to GPUI host window");
    if let Err(err) = ctx.engine_rc.attach_host(wh.as_raw(), rect) {
        warn!(%err, "attach_host failed");
        return;
    }
    *attached = true;
    *ctx.last_viewport.borrow_mut() = rect;
    ctx.engine_rc
        .set_host_keyboard_focus_claimed(ctx.initial_chrome_claims_focus);
    if let Some(adopted_id) = ctx.pending_adopt_transfer_tab.take() {
        debug!(
            ?adopted_id,
            host_id = ?ctx.host_id,
            "Transferring adopted live tab into new host window"
        );
        if let Err(err) = ctx.engine_rc.transfer_tab(adopted_id, ctx.host_id) {
            warn!(%err, "transfer_tab failed on adopt");
        }
    }
    if let Some((tab_id, ref tab_url)) = ctx.initial_active_web_tab {
        debug!(?tab_id, url = %tab_url, "Ensuring initial active tab loaded");
        if let Err(err) = ctx.engine_rc.ensure_tab_loaded(tab_id, tab_url) {
            warn!(%err, "ensure_tab_loaded failed");
        }
    }
    let prio_id = ctx.initial_active_web_tab.as_ref().map(|(id, _)| *id);
    ctx.startup_load_queue
        .borrow_mut()
        .arm(prio_id, Instant::now());
    if let Some(ref tab) = ctx.active_tab {
        if tab.is_internal() || tab.url.trim().is_empty() || tab.lifecycle == TabLifecycle::Unloaded
        {
            let _ = ctx.engine_rc.set_active_tab(None);
        } else if let Err(err) = ctx.engine_rc.set_active_tab(Some(tab.id)) {
            warn!(%err, "set_active_tab failed");
        }
    }
    let _ = ctx.engine_rc.refresh_extensions();
    let _ = ctx
        .engine_rc
        .refresh_extension_actions(ctx.active_tab.as_ref().map(|t| t.id));
}

pub(in crate::window) fn compute_cef_tab_bar_reserve_logical(
    is_fullscreen: bool,
    tab_strip_on_top: bool,
    slide: &crate::motion::TabBarSlideState,
    measured_tab_bar_height: f32,
) -> f32 {
    if !is_fullscreen && tab_strip_on_top && slide.cef_reserves_tab_bar() && !slide.is_settled() {
        measured_tab_bar_height * (1.0 - slide.phase())
    } else {
        0.0
    }
}

impl VetraWindow {
    fn build_viewport_host_canvas(&self, is_fullscreen: bool) -> impl IntoElement {
        let active_tab = self.state.active_tab().cloned();
        let adopt_skip_id = self.pending_adopt_transfer_tab.get();
        let initial_active_web_tab = if *self.host_attached.borrow() {
            None
        } else {
            active_tab
                .as_ref()
                .filter(|t| {
                    !t.is_internal()
                        && !t.url.trim().is_empty()
                        && t.lifecycle != TabLifecycle::Unloaded
                        && Some(t.id) != adopt_skip_id
                })
                .map(|t| (t.id, t.url.clone()))
        };
        let tab_strip_on_top = self
            .settings
            .panels
            .iter()
            .any(|p| p.edge == PanelEdge::Top && p.items.contains(&ToolbarItem::TabStrip));
        let cef_extra_reserve_logical = compute_cef_tab_bar_reserve_logical(
            is_fullscreen,
            tab_strip_on_top,
            &self.tab_strip.slide,
            self.chrome_metrics.measured_tab_bar_height.get(),
        );
        let attach_ctx = ViewportAttachContext {
            engine_rc: self.engine.clone(),
            host_attached: self.host_attached.clone(),
            host_id: self.host_id,
            pending_adopt_transfer_tab: self.pending_adopt_transfer_tab.clone(),
            startup_load_queue: self.startup_load_queue.clone(),
            last_viewport: self.last_viewport.clone(),
            latest_viewport_bounds: self.chrome_metrics.latest_viewport_bounds.clone(),
            customize_scrim_sync: self.build_customize_scrim_prepaint_sync(is_fullscreen),
            viewport_guard: self.viewport_guard.clone(),
            pending_paint_flush: self.pending_paint_flush.clone(),
            active_tab,
            initial_active_web_tab,
            initial_chrome_claims_focus: self.chrome_claims_keyboard_focus(),
        };

        canvas(
            move |bounds, window, cx| {
                let scale = window.scale_factor();
                let win_phys = window_physical_size(window);
                let adj_top_logical = f32::from(bounds.origin.y) + cef_extra_reserve_logical;
                let adj_height_logical =
                    (f32::from(bounds.size.height) - cef_extra_reserve_logical).max(1.0);
                let rect = ViewportRect {
                    x: vetra_core::num::f32_to_i32((f32::from(bounds.origin.x) * scale).round()),
                    y: vetra_core::num::f32_to_i32((adj_top_logical * scale).round()),
                    width: vetra_core::num::f32_to_u32(
                        (f32::from(bounds.size.width) * scale).max(1.0).round(),
                    ),
                    height: vetra_core::num::f32_to_u32(
                        (adj_height_logical * scale).max(1.0).round(),
                    ),
                };
                if f32::from(bounds.size.width) < 2.0 || f32::from(bounds.size.height) < 2.0 {
                    return;
                }
                attach_ctx.latest_viewport_bounds.set(Some(bounds));
                if let Some(ref scrim_sync) = attach_ctx.customize_scrim_sync {
                    sync_customize_scrim_from_prepaint_bounds(scrim_sync, bounds, window, cx);
                }
                attach_ctx
                    .pending_paint_flush
                    .store(false, Ordering::Release);
                if !*attach_ctx.host_attached.borrow() {
                    attach_engine_host_on_first_paint(&attach_ctx, window, rect);
                } else if let Some(filtered) = attach_ctx
                    .viewport_guard
                    .borrow_mut()
                    .filter_canvas_viewport(win_phys, rect, Instant::now())
                    && *attach_ctx.last_viewport.borrow() != filtered
                {
                    *attach_ctx.last_viewport.borrow_mut() = filtered;
                    let _ = attach_ctx.engine_rc.set_viewport(filtered);
                }
            },
            |_bounds, _state, _window, _cx| {},
        )
        .size_full()
    }

    fn build_internal_page_overlay(page: InternalPage, cx: &mut Context<Self>) -> gpui::Div {
        div().absolute().inset_0().on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                let mut changed = false;
                if this.address.focused {
                    this.address.blur();
                    debug!(target_page = ?page, "Blurred address input via internal page overlay click");
                    changed = true;
                }
                if this.blur_active_settings_inputs() {
                    debug!(target_page = ?page, "Blurred settings inputs via internal page overlay click");
                    changed = true;
                }
                if this.internal_pages.history_search.focused {
                    this.internal_pages.history_search.blur();
                    debug!(target_page = ?page, "Blurred history search via internal page overlay click");
                    changed = true;
                }
                if this.internal_pages.bookmarks.blur_inputs() {
                    debug!(target_page = ?page, "Blurred bookmarks inputs via internal page overlay click");
                    changed = true;
                }
                if let Some(st) = this.active_settings_state_mut()
                    && matches!(st.shortcut_edit, ShortcutEditState::Recording { .. })
                {
                    st.shortcut_edit = ShortcutEditState::Idle;
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            }),
        )
    }

    fn build_downloads_page_actions(cx: &mut Context<Self>) -> crate::pages::DownloadsPageActions {
        crate::pages::DownloadsPageActions {
            search_mouse_down: Box::new(cx.listener(
                |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.address.blur();
                    this.internal_pages.history_search.blur();
                    this.blur_active_settings_inputs();
                    this.internal_pages.downloads_search.handle_mouse_down(
                        f32::from(event.position.x),
                        event.click_count,
                        event.modifiers.shift,
                        Instant::now(),
                    );
                    this.focus_handle.focus(window, cx);
                    this.sync_engine_keyboard_focus_claim();
                    cx.notify();
                },
            )),
            clear_search: Box::new(cx.listener(|this, _, _, cx| {
                this.internal_pages.downloads_search.input.set_text("");
                cx.notify();
            })),
            select_filter: Rc::new(cx.listener(|this, &filter, _, cx| {
                this.internal_pages.downloads_filter = filter;
                cx.notify();
            })),
            open_downloads_folder: Box::new(cx.listener(|this, _, _, _| {
                this.open_downloads_folder_in_os();
            })),
            clear_finished: Box::new(cx.listener(|this, _, _, cx| {
                this.clear_finished_downloads(cx);
            })),
            open_file: Rc::new(cx.listener(|this, &id, _, cx| {
                this.open_download_file(id, cx);
            })),
            show_in_folder: Rc::new(cx.listener(|this, &id, _, cx| {
                this.show_download_in_folder(id, cx);
            })),
            pause: Rc::new(cx.listener(|this, &id, _, cx| {
                this.pause_download_by_id(id, cx);
            })),
            resume: Rc::new(cx.listener(|this, &id, _, cx| {
                this.resume_download_by_id(id, cx);
            })),
            cancel: Rc::new(cx.listener(|this, &id, _, cx| {
                this.cancel_download_by_id(id, cx);
            })),
            retry: Rc::new(cx.listener(|this, &id, _, cx| {
                this.retry_download_by_id(id, cx);
            })),
            copy_link: Rc::new(cx.listener(|this, &id, _, cx| {
                this.copy_download_link(id, cx);
            })),
            remove: Rc::new(cx.listener(|this, &id, _, cx| {
                this.remove_download_by_id(id, cx);
            })),
        }
    }

    fn render_downloads_internal_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.ui_palette();
        let entries = self.downloads_entries_snapshot();
        let has_finished = entries.iter().any(|e| e.state.is_finished());
        let data = crate::pages::DownloadsPageData {
            palette,
            language: self.settings.language,
            scroll_handle: self.internal_pages.downloads_scroll.clone(),
            smooth_scroll: self.internal_pages.downloads_smooth_scroll.clone(),
            overlay_scrollbars: self.prefers_overlay_scrollbars,
            is_anonymous: self.is_anonymous,
            filter: self.internal_pages.downloads_filter,
            entries,
            has_finished,
            search_query: self
                .internal_pages
                .downloads_search
                .input
                .text()
                .to_string(),
            search_focused: self.internal_pages.downloads_search.focused,
            search_cursor: self.internal_pages.downloads_search.input.cursor(),
            search_selection: self.internal_pages.downloads_search.input.selected_range(),
            search_caret_active_at: self.internal_pages.downloads_search.caret_active_at,
            search_text_line: self.internal_pages.downloads_search.shaped_line.clone(),
            search_text_origin_x: self.internal_pages.downloads_search.text_origin_x.clone(),
        };
        let actions = Self::build_downloads_page_actions(cx);
        crate::pages::render_downloads_page(data, actions).into_any_element()
    }

    fn render_about_internal_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.ui_palette();
        let profile_dir =
            resolve_profile_dir_path(&self.config.theme_path, &self.config.settings_path)
                .map_or_default(|p| p.display().to_string());
        let engine_info = self.engine.build_info();
        let about_data = AboutPageData {
            palette,
            language: self.settings.language,
            scroll_handle: self.internal_pages.about_scroll.clone(),
            smooth_scroll: self.internal_pages.about_smooth_scroll.clone(),
            overlay_scrollbars: self.prefers_overlay_scrollbars,
            app_name: APP_NAME.to_string(),
            version: self.config.app_version.clone(),
            author_label: APP_AUTHOR_LABEL.to_string(),
            engine_display: engine_info.display_name,
            profile_dir,
        };
        let about_actions = AboutPageActions {
            author_url: Box::new(
                cx.listener(|this, &disp: &LinkClickDisposition, window, cx| {
                    if let ResolvedLinkClick::Open(open_disp) = disp.resolve_link_click(
                        &this.settings.link_clicks,
                        Some(OpenTabDisposition::ForegroundTab),
                    ) {
                        this.open_url_from_link(
                            this.state.active_tab,
                            APP_AUTHOR_URL,
                            open_disp,
                            Some(window),
                            cx,
                        );
                    }
                }),
            ),
            profile_dir: Box::new(cx.listener(|this, _, _, cx| {
                this.open_profile_directory(cx);
            })),
            credits: Box::new(
                cx.listener(|this, &disp: &LinkClickDisposition, window, cx| {
                    match disp.resolve_link_click(&this.settings.link_clicks, None) {
                        ResolvedLinkClick::Open(open_disp) => {
                            this.open_url_from_link(
                                this.state.active_tab,
                                &InternalPage::Credits.url(),
                                open_disp,
                                Some(window),
                                cx,
                            );
                        }
                        ResolvedLinkClick::Default => {
                            this.open_internal_tab(InternalPage::Credits, cx);
                        }
                        ResolvedLinkClick::Ignored => {}
                    }
                }),
            ),
        };
        render_about_page(about_data, about_actions).into_any_element()
    }

    fn render_credits_internal_page(
        &self,
        backend_name: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.ui_palette();
        let engine_info = self.engine.build_info();
        let credits_data = CreditsPageData {
            palette,
            language: self.settings.language,
            scroll_handle: self.internal_pages.credits_scroll.clone(),
            smooth_scroll: self.internal_pages.credits_smooth_scroll.clone(),
            overlay_scrollbars: self.prefers_overlay_scrollbars,
            engine_display: engine_info.display_name,
            engine_source_label: engine_info.source_label,
            engine_source_url: engine_info.source_url,
            has_live_cef_pages: backend_name == "cef",
            expanded_ids: self.internal_pages.credits_expanded.clone(),
        };
        let credits_actions = CreditsPageActions {
            on_open_url: Rc::new(cx.listener(
                |this, (url, disp): &(String, LinkClickDisposition), window, cx| {
                    if let ResolvedLinkClick::Open(open_disp) = disp.resolve_link_click(
                        &this.settings.link_clicks,
                        Some(OpenTabDisposition::ForegroundTab),
                    ) {
                        this.open_url_from_link(
                            this.state.active_tab,
                            url,
                            open_disp,
                            Some(window),
                            cx,
                        );
                    }
                },
            )),
            on_toggle_section: Rc::new(cx.listener(|this, section_id: &str, _, cx| {
                if !this.internal_pages.credits_expanded.remove(section_id) {
                    this.internal_pages
                        .credits_expanded
                        .insert(section_id.to_string());
                }
                cx.notify();
            })),
        };
        render_credits_page(credits_data, credits_actions).into_any_element()
    }

    fn render_unloaded_tab_overlay(
        &self,
        unloaded_tab: &vetra_core::Tab,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.ui_palette();
        let target_id = unloaded_tab.id;
        let page_overlay = div().absolute().inset_0().on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if this.address.focused {
                    this.address.blur();
                    cx.notify();
                }
            }),
        );
        let placeholder_data = UnloadedTabPageData {
            tab_id: target_id,
            palette,
            language: self.settings.language,
            title: unloaded_tab.title.clone(),
            url: unloaded_tab.url.clone(),
            favicon: self.favicons.tab_favicons.get(&target_id).cloned(),
        };
        let on_load = Box::new(cx.listener(move |this, _, _, cx| {
            this.reload_or_load_tab(target_id, cx);
        }));
        page_overlay
            .child(render_unloaded_tab_page(placeholder_data, on_load))
            .into_any_element()
    }

    fn render_stub_viewport_overlay(&self) -> AnyElement {
        let url = self.state.active_tab().map_or_default(|t| t.url.clone());
        let hint = self.settings.language.strings().stub_viewport_hint;
        let msg = format!("StubEngine viewport — {url}\n{hint}");
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(SharedString::from(msg))
            .into_any_element()
    }

    pub(super) fn render_viewport_slot(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let active_tab = self.state.active_tab().cloned();
        let active_internal = active_tab.as_ref().and_then(vetra_core::Tab::internal_page);
        let active_unloaded_web = active_tab
            .as_ref()
            .filter(|t| !t.is_internal() && t.lifecycle == TabLifecycle::Unloaded)
            .cloned();
        let backend_name = self.engine.backend_name();
        let is_fullscreen = self.visual_fullscreen();
        let web_fullscreen_backdrop = is_fullscreen
            && active_internal.is_none()
            && active_unloaded_web.is_none()
            && backend_name != "stub";

        let slot_canvas = self.build_viewport_host_canvas(is_fullscreen);
        let mut container = div().relative().flex_1().size_full().child(slot_canvas);
        if web_fullscreen_backdrop {
            container = container.bg(gpui::black());
        }

        if let Some(page) = active_internal {
            let page_overlay = Self::build_internal_page_overlay(page, cx);
            let page_el = match page {
                InternalPage::NewTab => Some(
                    render_new_tab_page(NewTabPageData {
                        palette: self.ui_palette(),
                        app_name: APP_NAME.to_string(),
                        is_anonymous: self.is_anonymous,
                        language: self.settings.language,
                    })
                    .into_any_element(),
                ),
                InternalPage::Downloads => Some(self.render_downloads_internal_page(cx)),
                InternalPage::Extensions => Some(self.render_extensions_internal_page(cx)),
                InternalPage::Bookmarks(folder_id) => {
                    Some(self.render_bookmarks_internal_page(folder_id, cx))
                }
                InternalPage::History => Some(self.render_history_internal_page(cx)),
                InternalPage::Settings(active_section) => {
                    self.render_settings_internal_page(active_section, cx)
                }
                InternalPage::About => Some(self.render_about_internal_page(cx)),
                InternalPage::Credits => Some(self.render_credits_internal_page(backend_name, cx)),
            };
            if let Some(el) = page_el {
                container = container.child(page_overlay.child(el));
            }
        } else if let Some(ref unloaded_tab) = active_unloaded_web {
            container = container.child(self.render_unloaded_tab_overlay(unloaded_tab, cx));
        } else if backend_name == "stub" {
            container = container.child(self.render_stub_viewport_overlay());
        }

        if self.toolbar.customize_active {
            container = container.child(
                div()
                    .id("viewport-customize-shield")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.focus_handle.focus(window, cx);
                            let _ = this.engine.focus_host();
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(|this, _, window, cx| {
                            this.focus_handle.focus(window, cx);
                            let _ = this.engine.focus_host();
                            cx.stop_propagation();
                        }),
                    )
                    .on_scroll(|_, _, cx| cx.stop_propagation()),
            );
        }

        container
    }
}
