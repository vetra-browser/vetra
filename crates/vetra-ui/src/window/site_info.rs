use super::*;
use crate::dialogs::{
    CERT_MODAL_HEIGHT_PX, CERT_MODAL_WIDTH_PX, CertificateModalView, SITE_INFO_GAP_BELOW_BAR_PX,
    SITE_INFO_POPUP_WIDTH_PX, SITE_INFO_SLIDE_OFFSET_PX, SiteInfoPopupCallbacks, SiteInfoPopupData,
    SiteInfoPopupView, site_info_popup_height,
};
use vetra_core::{
    CertificateInfo, PermissionDecision, SettingsSection, SitePermission, SiteSecurityState,
    TabSecurityInfo, classify_url_security_fallback, format_permission_origin_for_display,
    format_url_for_display, normalize_permission_origin,
};

#[derive(Default)]
pub(super) struct CertificateModalUiState {
    pub(super) opening: bool,
    pub(super) window: Option<WindowHandle<CertificateModalView>>,
    pub(super) hwnd: usize,
    pub(super) scrim_hwnd: usize,
    pub(super) closing_window: Option<WindowHandle<CertificateModalView>>,
    pub(super) closing_hwnd: usize,
    pub(super) closing_scrim_cell: Option<Rc<Cell<usize>>>,
}

#[derive(Default, Clone, PartialEq, Eq)]
pub(super) struct SiteInfoTabDirtyState {
    pub(super) origin: String,
    pub(super) needs_reload: bool,
    pub(super) cookies_cleared: bool,
}

#[derive(Default)]
pub(super) struct SiteInfoUiState {
    pub(super) displayed_tab: Option<TabId>,
    pub(super) displayed_origin: Option<String>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<SiteInfoPopupView>>,
    pub(super) closing_window: Option<WindowHandle<SiteInfoPopupView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) closed_at: Option<Instant>,
    pub(super) btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) badge_snapshot: Rc<RefCell<Option<(SiteSecurityState, SharedString)>>>,
    pub(super) badge_width_spring: Rc<RefCell<InlineWidthSpringState>>,
    pub(super) cookie_count: Option<usize>,
    pub(super) cookies_cleared: bool,
    pub(super) needs_reload: bool,
    pub(super) dirty_tabs: HashMap<TabId, SiteInfoTabDirtyState>,
    pub(super) cert_modal: CertificateModalUiState,
}

struct SiteInfoCallbackTarget {
    tab_id: TabId,
    origin: Option<String>,
    url: String,
    display_host: String,
    cert: Option<CertificateInfo>,
}

#[derive(Clone, Copy)]
struct SiteInfoPopupPresentArgs {
    open_gen: u64,
    anchor_screen_px: Option<(i32, i32)>,
    fallback_logical_origin: (f32, f32),
    width_logical: f32,
    height_logical: f32,
    area_px: PopupAreaPx,
    scale_factor: f32,
    animations_enabled: bool,
    background_test: bool,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "tracks independent window frame, fullscreen, motion, and background-test presentation flags"
)]
#[derive(Clone, Copy)]
struct CertModalPresentArgs {
    parent_hwnd_raw: usize,
    parent_scale: f32,
    fallback_rect: crate::fullscreen_anim::PhysicalRect,
    anchor_screen_px: Option<(i32, i32)>,
    popup_origin_logical: (f32, f32),
    system_window_frame: bool,
    is_fullscreen: bool,
    reduce_motion: bool,
    background_test: bool,
}

impl VetraWindow {
    pub(super) fn active_tab_security_snapshot(&self) -> TabSecurityInfo {
        let Some(tab) = self.state.active_tab() else {
            return TabSecurityInfo::default();
        };
        if tab.is_internal() {
            return TabSecurityInfo {
                state: SiteSecurityState::InternalPage,
                certificate: None,
            };
        }
        if tab.lifecycle == TabLifecycle::Unloaded {
            return TabSecurityInfo::from_url_fallback(&tab.url);
        }
        let fallback = classify_url_security_fallback(&tab.url);
        if tab.security.state == SiteSecurityState::Neutral
            && fallback != SiteSecurityState::Neutral
        {
            TabSecurityInfo {
                state: fallback,
                certificate: tab.security.certificate.clone(),
            }
        } else {
            tab.security.clone()
        }
    }

    fn build_site_info_popup_data(&self) -> Option<(TabId, Option<String>, SiteInfoPopupData)> {
        let tab = self.state.active_tab()?;
        let security = self.active_tab_security_snapshot();
        if security.state == SiteSecurityState::Neutral {
            return None;
        }
        let origin = if security.state.is_web_origin() {
            normalize_permission_origin(&tab.url)
        } else {
            None
        };
        let display_host = if let Some(ref orig) = origin {
            format_permission_origin_for_display(orig)
        } else if security.state == SiteSecurityState::InternalPage {
            tab.url.clone()
        } else {
            format_url_for_display(&tab.url)
        };
        let permissions: Vec<(SitePermission, PermissionDecision)> = if let Some(ref orig) = origin
        {
            let store = self.current_site_permissions();
            store
                .sites
                .get(orig)
                .map_or_default(|m| m.iter().map(|(&p, &d)| (p, d)).collect())
        } else {
            Vec::new()
        };
        Some((
            tab.id,
            origin.clone(),
            SiteInfoPopupData {
                display_host,
                origin,
                security,
                permissions,
                cookie_count: self.site_info.cookie_count,
                cookies_cleared: self.site_info.cookies_cleared,
                needs_reload: self.site_info.needs_reload,
                is_anonymous: self.is_anonymous,
            },
        ))
    }

    pub(super) fn is_site_info_popup_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.site_info.opening, self.site_info.window, cx)
    }

    pub(super) fn toggle_site_info_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_site_info_popup_open(cx) {
            self.close_site_info_popup(false, cx);
            cx.notify();
            return;
        }
        if let Some(closed_at) = self.site_info.closed_at
            && closed_at.elapsed() < Duration::from_millis(180)
        {
            self.site_info.closed_at = None;
            return;
        }
        self.open_site_info_popup(window, cx);
    }

    fn build_site_info_permission_callbacks(
        origin: Option<String>,
        weak_self: &gpui::WeakEntity<Self>,
    ) -> (
        crate::dialogs::SiteInfoTogglePermHandler,
        crate::dialogs::SiteInfoResetPermHandler,
        crate::dialogs::SiteInfoActionHandler,
    ) {
        let on_toggle_permission = {
            let weak = weak_self.clone();
            let orig_slot = origin.clone();
            Rc::new(
                move |perm: SitePermission, dec: PermissionDecision, app: &mut App| {
                    let Some(ref orig) = orig_slot else {
                        return;
                    };
                    let (orig, weak) = (orig.clone(), weak.clone());
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.set_site_permission_from_site_info(&orig, perm, Some(dec), cx);
                        });
                    })
                    .detach();
                },
            )
        };
        let on_reset_permission = {
            let weak = weak_self.clone();
            let orig_slot = origin.clone();
            Rc::new(move |perm: SitePermission, app: &mut App| {
                let Some(ref orig) = orig_slot else {
                    return;
                };
                let (orig, weak) = (orig.clone(), weak.clone());
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.set_site_permission_from_site_info(&orig, perm, None, cx);
                    });
                })
                .detach();
            })
        };
        let on_open_site_settings = {
            let weak = weak_self.clone();
            Rc::new(move |app: &mut App| {
                let (weak, orig) = (weak.clone(), origin.clone());
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_site_info_popup(false, cx);
                        this.open_site_settings_for_origin(orig.as_deref(), cx);
                    });
                })
                .detach();
            })
        };
        (
            on_toggle_permission,
            on_reset_permission,
            on_open_site_settings,
        )
    }

    fn build_site_info_callbacks(
        &self,
        target: SiteInfoCallbackTarget,
        window: &Window,
        cx: &Context<Self>,
    ) -> SiteInfoPopupCallbacks {
        let main_handle = self.resolve_main_window_handle(window);
        let weak_self = cx.entity().downgrade();
        let tab_id = target.tab_id;
        let (toggle_permission, reset_permission, open_site_settings) =
            Self::build_site_info_permission_callbacks(target.origin.clone(), &weak_self);

        let open_certificate = {
            let cert = target.cert;
            let host = target.display_host;
            Rc::new(move |app: &mut App| {
                let (Some(mh), Some(cert_info)) = (main_handle, cert.clone()) else {
                    return;
                };
                let host = host.clone();
                app.spawn(async move |cx| {
                    let _ = mh.update(cx, |this, main_win, cx| {
                        this.close_site_info_popup(true, cx);
                        this.open_certificate_modal(host, cert_info, main_win, cx);
                    });
                })
                .detach();
            })
        };

        let clear_cookies = {
            let weak = weak_self.clone();
            let clear_url = target.url;
            let clear_origin = target.origin.clone();
            Rc::new(move |app: &mut App| {
                let (weak, url, orig) = (weak.clone(), clear_url.clone(), clear_origin.clone());
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        let _ = this.engine.clear_site_data(tab_id, &url);
                        if let Some(ref origin) = orig {
                            this.mark_tab_site_info_dirty(tab_id, origin, true);
                        }
                        this.site_info.cookies_cleared = true;
                        this.site_info.cookie_count = Some(0);
                        this.site_info.needs_reload = true;
                        this.sync_open_site_info_popup(cx);
                    });
                })
                .detach();
            })
        };

        let reload_page = {
            let weak = weak_self.clone();
            Rc::new(move |app: &mut App| {
                let weak = weak.clone();
                app.spawn(async move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.clear_tab_site_info_dirty(tab_id);
                        this.close_site_info_popup(false, cx);
                        let _ = this.engine.reload(tab_id);
                        cx.notify();
                    });
                })
                .detach();
            })
        };

        let dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_self.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_site_info_popup(false, cx);
                    cx.notify();
                });
            })
            .detach();
        });

        let shortcut = Rc::new(move |shortcut: String, app: &mut App| {
            let Some(mh) = main_handle else {
                return;
            };
            app.spawn(async move |cx| {
                let _ = mh.update(cx, |this, main_win, cx| {
                    if this.handle_browser_shortcut(&shortcut, main_win, cx) {
                        cx.notify();
                    }
                });
            })
            .detach();
        });

        SiteInfoPopupCallbacks {
            open_certificate,
            toggle_permission,
            reset_permission,
            open_site_settings,
            clear_cookies,
            reload_page,
            dismiss,
            shortcut,
        }
    }

    pub(super) fn mark_tab_site_info_dirty(
        &mut self,
        tab_id: TabId,
        origin: &str,
        cookies_cleared: bool,
    ) {
        let entry =
            self.site_info
                .dirty_tabs
                .entry(tab_id)
                .or_insert_with(|| SiteInfoTabDirtyState {
                    origin: origin.to_string(),
                    needs_reload: false,
                    cookies_cleared: false,
                });
        if entry.origin != origin {
            entry.origin = origin.to_string();
            entry.cookies_cleared = false;
        }
        entry.needs_reload = true;
        if cookies_cleared {
            entry.cookies_cleared = true;
        }
    }

    pub(super) fn clear_tab_site_info_dirty(&mut self, tab_id: TabId) {
        self.site_info.dirty_tabs.remove(&tab_id);
        if self.site_info.displayed_tab == Some(tab_id) {
            self.site_info.needs_reload = false;
            self.site_info.cookies_cleared = false;
        }
    }

    fn set_site_permission_from_site_info(
        &mut self,
        origin: &str,
        permission: SitePermission,
        decision: Option<PermissionDecision>,
        cx: &mut Context<Self>,
    ) {
        {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            store.set_site_override(origin, permission, decision);
        }
        self.engine
            .sync_site_permission(self.is_anonymous, Some(origin), permission, decision);
        self.persist_and_broadcast_site_permissions(cx);
        if let Some(tab_id) = self.site_info.displayed_tab.or(self.state.active_tab) {
            self.mark_tab_site_info_dirty(tab_id, origin, false);
        }
        self.site_info.needs_reload = true;
        self.sync_open_site_info_popup(cx);
        cx.notify();
    }

    fn open_site_settings_for_origin(&mut self, origin: Option<&str>, cx: &mut Context<Self>) {
        let parent_id = self.state.active_tab;
        self.open_settings_tab_after_parent(parent_id, Some(SettingsSection::Sites), cx);
        if let Some(orig) = origin
            && let Some(active_id) = self.state.active_tab
        {
            let has_saved = self
                .current_site_permissions()
                .all_site_origins()
                .iter()
                .any(|o| o == orig);
            let st = self.settings_tab_state_mut(active_id);
            if !has_saved
                && !st
                    .sites_settings_ui
                    .added_empty_sites
                    .iter()
                    .any(|o| o == orig)
            {
                st.sites_settings_ui
                    .added_empty_sites
                    .push(orig.to_string());
            }
            st.sites_settings_ui
                .expanded_site_origins
                .insert(orig.to_string());
        }
        cx.notify();
    }

    fn spawn_site_info_popup_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<SiteInfoPopupView>>>,
        args: SiteInfoPopupPresentArgs,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let Ok(handle) = open_task.await else {
                let _ = this.update(cx, |view, cx| {
                    if view.site_info.open_gen == args.open_gen {
                        view.site_info.opening = false;
                        cx.notify();
                    }
                });
                return;
            };
            let popup_hwnd = handle
                .update(cx, |_, win, _| raw_window_hwnd_usize(win))
                .unwrap_or(0);
            let still_wanted = this
                .update(cx, |view, cx| {
                    if view.site_info.open_gen != args.open_gen {
                        return false;
                    }
                    view.site_info.opening = false;
                    view.site_info.window = Some(handle);
                    view.site_info.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                    true
                })
                .unwrap_or(false);
            if !still_wanted {
                let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                return;
            }
            let spec = PopupPresentSpec {
                popup_hwnd,
                style: PopupHwndStyle::FramelessMenu { topmost: true },
                anchor_screen_px: args.anchor_screen_px,
                fallback_logical_origin: args.fallback_logical_origin,
                width_logical: args.width_logical,
                height_logical: args.height_logical,
                area_px: args.area_px,
                scale_factor: args.scale_factor,
                slide_offset_px: SITE_INFO_SLIDE_OFFSET_PX,
                animations_enabled: args.animations_enabled,
                background_test: args.background_test,
            };
            let (tx, ty) = prepare_popup_hwnd_for_enter(&spec);
            let _ = handle.update(cx, |view, win, cx| {
                view.begin_enter(popup_hwnd, tx, ty, args.scale_factor, cx);
                win.refresh();
            });
            present_prepared_popup_hwnd(&spec);
        })
        .detach();
    }

    fn restore_active_tab_site_info_state(&mut self) {
        let active_tab_id = self.state.active_tab;
        let active_origin = self
            .state
            .active_tab()
            .and_then(|t| normalize_permission_origin(&t.url));
        let restored = active_tab_id
            .and_then(|id| self.site_info.dirty_tabs.get(&id))
            .filter(|dirty| active_origin.as_deref() == Some(dirty.origin.as_str()))
            .cloned();
        self.site_info.cookies_cleared = restored.as_ref().is_some_and(|d| d.cookies_cleared);
        self.site_info.needs_reload = restored.as_ref().is_some_and(|d| d.needs_reload);
        self.site_info.cookie_count = if self.site_info.cookies_cleared {
            Some(0)
        } else {
            None
        };
    }

    pub(super) fn open_site_info_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_active_tab_site_info_state();

        let Some((tab_id, origin, data)) = self.build_site_info_popup_data() else {
            return;
        };
        let url = self.state.active_tab().map_or_default(|t| t.url.clone());

        self.dismiss_all_popup_menus(cx);

        if data.security.state.is_web_origin()
            && origin.is_some()
            && !self.site_info.cookies_cleared
        {
            let _ = self.engine.request_site_cookies_count(tab_id, &url);
        }

        let parent_bounds = window.bounds();
        let area_bounds = window.display(cx).map_or(parent_bounds, |d| d.bounds());
        let popup_w = SITE_INFO_POPUP_WIDTH_PX;
        let popup_h = site_info_popup_height(&data);
        let (anchor_left_logical, anchor_top_logical) = match (
            *self.site_info.btn_bounds.borrow(),
            self.address_bar_bounds_logical(),
        ) {
            (btn_opt, Some(bar_b)) => {
                let anchor_b = btn_opt.unwrap_or(bar_b);
                (
                    f32::from(anchor_b.origin.x),
                    f32::from(bar_b.origin.y + bar_b.size.height) + SITE_INFO_GAP_BELOW_BAR_PX,
                )
            }
            _ => (12.0, DEFAULT_EXPANDED_CHROME_BOTTOM_Y),
        };

        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            f32::from(parent_bounds.origin.x) + anchor_left_logical,
            f32::from(parent_bounds.origin.y) + anchor_top_logical,
            popup_w,
            popup_h,
            f32::from(area_bounds.origin.x),
            f32::from(area_bounds.origin.y),
            f32::from(area_bounds.size.width),
            f32::from(area_bounds.size.height),
        );
        let popup_bounds = bounds(
            point(px(clamped_x), px(clamped_y)),
            size(px(popup_w), px(popup_h)),
        );

        let callbacks = self.build_site_info_callbacks(
            SiteInfoCallbackTarget {
                tab_id,
                origin: origin.clone(),
                url,
                display_host: data.display_host.clone(),
                cert: data.security.certificate.clone(),
            },
            window,
            cx,
        );

        self.site_info.open_gen = self.site_info.open_gen.wrapping_add(1);
        let open_gen = self.site_info.open_gen;
        self.site_info.opening = true;
        self.site_info.displayed_tab = Some(tab_id);
        self.site_info.displayed_origin = origin;
        self.bump_animation_pacing();
        cx.notify();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let animations_enabled = self.settings.animations;
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-site-info", false, None),
            move |_win, cx| {
                cx.new(|_cx| {
                    SiteInfoPopupView::new(&palette, language, data, animations_enabled, callbacks)
                })
            },
        );

        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        Self::spawn_site_info_popup_present(
            open_task,
            SiteInfoPopupPresentArgs {
                open_gen,
                anchor_screen_px: client_point_to_screen_px(
                    parent_hwnd_raw,
                    anchor_left_logical,
                    anchor_top_logical,
                    parent_scale,
                ),
                fallback_logical_origin: (clamped_x, clamped_y),
                width_logical: popup_w,
                height_logical: popup_h,
                area_px: PopupAreaPx::from_logical_bounds(area_bounds, parent_scale),
                scale_factor: parent_scale,
                animations_enabled,
                background_test: is_background_test_mode(),
            },
            cx,
        );
    }

    pub(super) fn close_site_info_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.site_info.displayed_tab = None;
        self.site_info.displayed_origin = None;
        self.site_info.open_gen = self.site_info.open_gen.wrapping_add(1);
        self.site_info.opening = false;
        let clickthrough_hwnd = (self.site_info.hwnd != 0).then_some(self.site_info.hwnd);
        let disposition = advance_popup_close_slots(
            &mut self.site_info.window,
            &mut self.site_info.hwnd,
            &mut self.site_info.closing_window,
            &mut self.site_info.closing_hwnd,
            &mut self.close_confirm.active_popup_hwnds,
            immediate,
            self.settings.animations && !is_background_test_mode(),
        );
        self.finish_popup_close_disposition(
            disposition,
            clickthrough_hwnd,
            false,
            |view, closing| {
                if view.site_info.closing_window == Some(closing) {
                    view.site_info.closing_window = None;
                    let ch = std::mem::replace(&mut view.site_info.closing_hwnd, 0);
                    if ch != 0 {
                        view.close_confirm.active_popup_hwnds.retain(|&h| h != ch);
                    }
                }
            },
            |view, _win, on_done, cx| view.begin_exit(on_done, cx),
            cx,
        );
    }

    pub(super) fn sync_open_site_info_popup(&mut self, cx: &mut Context<Self>) {
        let has_popup = self.site_info.displayed_tab.is_some()
            || self.site_info.opening
            || self.site_info.window.is_some();
        if !has_popup {
            return;
        }
        let Some((tab_id, origin, data)) = self.build_site_info_popup_data() else {
            self.close_site_info_popup(true, cx);
            return;
        };
        if self.is_fullscreen()
            || self.toolbar.customize_active
            || self.site_info.displayed_tab != Some(tab_id)
            || self.site_info.displayed_origin != origin
        {
            self.close_site_info_popup(true, cx);
            return;
        }
        if let Some(handle) = self.site_info.window {
            let _ = handle.update(cx, |view, _win, cx| {
                view.update_data(data, cx);
            });
        }
    }

    pub(super) fn handle_security_info_changed(
        &mut self,
        tab_id: TabId,
        security: TabSecurityInfo,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.state.tab_mut(tab_id) {
            tab.security = security;
        }
        if self.state.active_tab == Some(tab_id) {
            self.sync_open_site_info_popup(cx);
        }
    }

    pub(super) fn handle_site_cookies_count_received(
        &mut self,
        tab_id: TabId,
        origin: &str,
        count: usize,
        cx: &mut Context<Self>,
    ) {
        if self.site_info.displayed_tab == Some(tab_id)
            && self.site_info.displayed_origin.as_deref() == Some(origin)
        {
            self.site_info.cookie_count = Some(count);
            self.sync_open_site_info_popup(cx);
        }
    }

    pub(super) fn handle_site_data_cleared(
        &mut self,
        tab_id: TabId,
        origin: &str,
        _deleted_cookies: usize,
        cx: &mut Context<Self>,
    ) {
        self.mark_tab_site_info_dirty(tab_id, origin, true);
        if self.site_info.displayed_tab == Some(tab_id)
            && self.site_info.displayed_origin.as_deref() == Some(origin)
        {
            self.site_info.cookies_cleared = true;
            self.site_info.cookie_count = Some(0);
            self.site_info.needs_reload = true;
            self.sync_open_site_info_popup(cx);
        }
    }

    fn prepare_cert_modal_scrim_and_hwnd(
        popup_hwnd: usize,
        args: CertModalPresentArgs,
    ) -> (usize, i32, i32) {
        let (tx, ty) = args.anchor_screen_px.unwrap_or_else(|| {
            (
                vetra_core::num::f32_to_i32(
                    (args.popup_origin_logical.0 * args.parent_scale).round(),
                ),
                vetra_core::num::f32_to_i32(
                    (args.popup_origin_logical.1 * args.parent_scale).round(),
                ),
            )
        });
        let initial_ty = if args.reduce_motion {
            ty
        } else {
            ty + vetra_core::num::f32_to_i32(
                (crate::motion::MODAL_SLIDE_OFFSET_PX * args.parent_scale).round(),
            )
        };
        // Demote `popup_hwnd` from `WS_EX_TOPMOST` and attach `GWLP_HWNDPARENT` BEFORE presenting
        // the dimming scrim beneath it so `SetWindowPos(scrim, popup)` never promotes the scrim
        // into the topmost band.
        if popup_hwnd != 0 {
            configure_owned_modal_dialog_hwnd(
                popup_hwnd,
                args.parent_hwnd_raw,
                tx,
                initial_ty,
                CERT_MODAL_WIDTH_PX,
                CERT_MODAL_HEIGHT_PX,
                args.parent_scale,
                args.background_test,
            );
        }
        let scrim_hwnd = if !args.background_test && args.parent_hwnd_raw != 0 {
            let geom = query_modal_scrim_geometry(
                args.parent_hwnd_raw,
                args.fallback_rect,
                args.parent_scale,
                args.system_window_frame,
                args.is_fullscreen,
            );
            let scrim =
                ensure_dimming_scrim_hwnd(0, args.parent_hwnd_raw, DimmingScrimInput::Block);
            if scrim != 0 {
                present_dimming_scrim_hwnd_below(
                    scrim,
                    popup_hwnd,
                    geom,
                    MODAL_SCRIM_ALPHA,
                    if args.reduce_motion { 255 } else { 0 },
                    args.background_test,
                );
                set_dimming_scrim_focus_target(scrim, popup_hwnd);
            }
            scrim
        } else {
            0
        };
        (scrim_hwnd, tx, ty)
    }

    fn spawn_certificate_modal_present(
        open_task: gpui::Task<gpui::Result<WindowHandle<CertificateModalView>>>,
        args: CertModalPresentArgs,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let Ok(handle) = open_task.await else {
                let _ = this.update(cx, |view, _| {
                    view.site_info.cert_modal.opening = false;
                });
                return;
            };
            let popup_hwnd = handle
                .update(cx, |_, win, _| raw_window_hwnd_usize(win))
                .unwrap_or(0);
            let still_wanted = this
                .update(cx, |view, _| {
                    if !view.site_info.cert_modal.opening {
                        return false;
                    }
                    view.site_info.cert_modal.opening = false;
                    view.site_info.cert_modal.window = Some(handle);
                    view.site_info.cert_modal.hwnd = popup_hwnd;
                    true
                })
                .unwrap_or(false);
            if !still_wanted {
                let _ = handle.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                return;
            }
            let (scrim_hwnd, tx, ty) = Self::prepare_cert_modal_scrim_and_hwnd(popup_hwnd, args);
            let _ = this.update(cx, |view, _| {
                view.site_info.cert_modal.scrim_hwnd = scrim_hwnd;
            });
            let _ = handle.update(cx, |view, win, cx| {
                view.attach_host_overlay(
                    popup_hwnd,
                    scrim_hwnd,
                    tx,
                    ty,
                    args.parent_scale,
                    args.background_test,
                    args.reduce_motion,
                    cx,
                );
                win.refresh();
            });
            if !args.background_test && args.parent_hwnd_raw != 0 {
                set_window_enabled(args.parent_hwnd_raw, false);
            }
            if popup_hwnd != 0 {
                show_and_focus_owned_modal_dialog_hwnd(popup_hwnd, args.background_test);
            }
        })
        .detach();
    }

    pub(super) fn open_certificate_modal(
        &mut self,
        host: String,
        cert: CertificateInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.site_info.cert_modal.opening || self.site_info.cert_modal.window.is_some() {
            return;
        }
        self.dismiss_all_popup_menus(cx);
        self.finish_closing_cert_modal_immediately(cx);

        let parent_bounds = window.bounds();
        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let parent_w = f32::from(parent_bounds.size.width);
        let parent_h = f32::from(parent_bounds.size.height);
        let local_x = ((parent_w - CERT_MODAL_WIDTH_PX) * 0.5).max(0.0);
        let local_y = ((parent_h - CERT_MODAL_HEIGHT_PX) * 0.5).max(0.0);
        let popup_origin_logical = (
            f32::from(parent_bounds.origin.x) + local_x,
            f32::from(parent_bounds.origin.y) + local_y,
        );
        let popup_bounds = bounds(
            point(px(popup_origin_logical.0), px(popup_origin_logical.1)),
            size(px(CERT_MODAL_WIDTH_PX), px(CERT_MODAL_HEIGHT_PX)),
        );
        let bg_test = is_background_test_mode();
        let reduce_motion = !self.settings.animations || bg_test;
        let fallback_rect = crate::fullscreen_anim::PhysicalRect {
            left: vetra_core::num::f32_to_i32(
                (f32::from(parent_bounds.origin.x) * parent_scale).round(),
            ),
            top: vetra_core::num::f32_to_i32(
                (f32::from(parent_bounds.origin.y) * parent_scale).round(),
            ),
            width: vetra_core::num::f32_to_i32((parent_w * parent_scale).round().max(1.0)),
            height: vetra_core::num::f32_to_i32((parent_h * parent_scale).round().max(1.0)),
        };

        let weak_close = cx.entity().downgrade();
        let on_close: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
            let weak = weak_close.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.dismiss_certificate_modal(cx);
                });
            })
            .detach();
        });

        self.site_info.cert_modal.opening = true;
        self.bump_animation_pacing();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-certificate-modal", false, None),
            move |win, cx| {
                cx.new(|cx| {
                    CertificateModalView::new(
                        &palette,
                        language,
                        host,
                        cert,
                        reduce_motion,
                        on_close,
                        win,
                        cx,
                    )
                })
            },
        );

        Self::spawn_certificate_modal_present(
            open_task,
            CertModalPresentArgs {
                parent_hwnd_raw,
                parent_scale,
                fallback_rect,
                anchor_screen_px: client_point_to_screen_px(
                    parent_hwnd_raw,
                    local_x,
                    local_y,
                    parent_scale,
                ),
                popup_origin_logical,
                system_window_frame: self.startup_system_window_frame,
                is_fullscreen: self.is_fullscreen(),
                reduce_motion,
                background_test: bg_test,
            },
            cx,
        );
    }

    fn take_closing_cert_modal_parts(
        &mut self,
    ) -> (Option<WindowHandle<CertificateModalView>>, usize) {
        let win = self.site_info.cert_modal.closing_window.take();
        self.site_info.cert_modal.closing_hwnd = 0;
        let scrim = self
            .site_info
            .cert_modal
            .closing_scrim_cell
            .take()
            .map_or(0, |c| c.replace(0));
        (win, scrim)
    }

    fn finish_closing_cert_modal_immediately(&mut self, cx: &mut Context<Self>) {
        let (closing_win, closing_scrim) = self.take_closing_cert_modal_parts();
        if let Some(handle) = closing_win {
            let _ = handle.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
        if closing_scrim != 0 {
            cx.foreground_executor()
                .spawn(async move {
                    destroy_dimming_scrim_hwnd(closing_scrim);
                })
                .detach();
        }
    }

    pub(super) fn close_certificate_modal_immediately(&mut self, cx: &mut Context<Self>) {
        self.site_info.cert_modal.opening = false;
        self.site_info.cert_modal.hwnd = 0;
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let active_scrim = std::mem::replace(&mut self.site_info.cert_modal.scrim_hwnd, 0);
        let active_win = self.site_info.cert_modal.window.take();
        let (closing_win, closing_scrim) = self.take_closing_cert_modal_parts();

        set_window_enabled(parent_hwnd_raw, true);
        if active_scrim != 0 {
            destroy_dimming_scrim_hwnd(active_scrim);
        }
        if closing_scrim != 0 {
            destroy_dimming_scrim_hwnd(closing_scrim);
        }
        if let Some(existing) = active_win {
            let _ = existing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
        if let Some(closing) = closing_win {
            let _ = closing.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }
    }

    pub(super) fn dismiss_certificate_modal(&mut self, cx: &mut Context<Self>) {
        self.site_info.cert_modal.opening = false;
        let closing_hwnd = std::mem::replace(&mut self.site_info.cert_modal.hwnd, 0);
        let parent_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let scrim_hwnd = std::mem::replace(&mut self.site_info.cert_modal.scrim_hwnd, 0);
        let Some(modal_handle) = self.site_info.cert_modal.window.take() else {
            cx.foreground_executor()
                .spawn(async move {
                    set_window_enabled(parent_hwnd_raw, true);
                    if scrim_hwnd != 0 {
                        destroy_dimming_scrim_hwnd(scrim_hwnd);
                    }
                })
                .detach();
            return;
        };

        let bg_test = is_background_test_mode();
        let should_animate = self.settings.animations && !bg_test;
        let (prev_closing_win, prev_closing_scrim) = self.take_closing_cert_modal_parts();
        if let Some(prev) = prev_closing_win {
            let _ = prev.update(cx, |view, win, _| {
                view.disarm_exit_callback();
                remove_gpui_window_cleanly(win);
            });
        }

        if !should_animate {
            cx.spawn(async move |_, cx| {
                if prev_closing_scrim != 0 {
                    destroy_dimming_scrim_hwnd(prev_closing_scrim);
                }
                set_window_enabled(parent_hwnd_raw, true);
                if scrim_hwnd != 0 {
                    destroy_dimming_scrim_hwnd(scrim_hwnd);
                }
                let _ = modal_handle.update(cx, |view, win, _| {
                    view.disarm_exit_callback();
                    remove_gpui_window_cleanly(win);
                });
            })
            .detach();
            return;
        }

        let scrim_cell = Rc::new(Cell::new(scrim_hwnd));
        self.site_info.cert_modal.closing_window = Some(modal_handle);
        self.site_info.cert_modal.closing_hwnd = closing_hwnd;
        self.site_info.cert_modal.closing_scrim_cell = Some(scrim_cell.clone());
        self.bump_animation_pacing();

        cx.foreground_executor()
            .spawn(async move {
                if prev_closing_scrim != 0 {
                    destroy_dimming_scrim_hwnd(prev_closing_scrim);
                }
                prepare_modal_exit_hwnds(parent_hwnd_raw, 0, scrim_hwnd, bg_test);
                if closing_hwnd != 0 {
                    make_popup_hwnd_clickthrough(closing_hwnd);
                }
            })
            .detach();

        let weak_self = cx.entity().downgrade();
        let on_exit_done: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
            let weak = weak_self.clone();
            let scrim_cell = scrim_cell.clone();
            app.spawn(async move |cx| {
                let scrim = scrim_cell.replace(0);
                if scrim != 0 {
                    destroy_dimming_scrim_hwnd(scrim);
                }
                let _ = weak.update(cx, |view, _| {
                    if view.site_info.cert_modal.closing_window == Some(modal_handle) {
                        view.site_info.cert_modal.closing_window = None;
                        view.site_info.cert_modal.closing_hwnd = 0;
                        view.site_info.cert_modal.closing_scrim_cell = None;
                    }
                });
            })
            .detach();
        });

        let (started, _) = modal_handle
            .update(cx, |view, win, cx| {
                view.begin_exit(scrim_hwnd, on_exit_done, win, cx)
            })
            .unwrap_or((false, 0));
        if !started {
            self.finish_closing_cert_modal_immediately(cx);
        }
    }
}
