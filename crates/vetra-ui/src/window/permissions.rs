use super::*;
use crate::dialogs::{
    BLOCKED_POPUPS_GAP_BELOW_BAR_PX, BLOCKED_POPUPS_SLIDE_OFFSET_PX, BLOCKED_POPUPS_WIDTH_PX,
    BlockedPopupsPopupView, PERMISSION_PROMPT_GAP_BELOW_BAR_PX, PERMISSION_PROMPT_SLIDE_OFFSET_PX,
    PERMISSION_PROMPT_WIDTH_PX, PermissionPromptPopupView, blocked_popups_popup_height,
    permission_prompt_height,
};
use std::collections::{BTreeMap, HashSet, VecDeque};
use vetra_core::{
    DefaultPermissionPolicy, PermissionDecision, SitePermission, SitePermissionGroup,
    SitePermissions, normalize_permission_origin, parse_user_site_origin,
};
use vetra_engine::{PermissionPromptRequest, PermissionPromptResponse, PopupWindowSpec};

const MAX_BLOCKED_POPUPS_PER_TAB: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BlockedPopupEntry {
    pub(super) source_origin: String,
    pub(super) target_url: String,
    pub(super) popup_window: Option<PopupWindowSpec>,
}

#[derive(Default)]
pub(super) struct BlockedPopupsUiState {
    pub(super) by_tab: HashMap<TabId, Vec<BlockedPopupEntry>>,
    pub(super) displayed_tab: Option<TabId>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<BlockedPopupsPopupView>>,
    pub(super) closing_window: Option<WindowHandle<BlockedPopupsPopupView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) closed_at: Option<Instant>,
    pub(super) badge_snapshot: Rc<RefCell<Option<SharedString>>>,
    pub(super) badge_width_spring: Rc<RefCell<InlineWidthSpringState>>,
}

pub(super) fn record_blocked_popup_entry(
    by_tab: &mut HashMap<TabId, Vec<BlockedPopupEntry>>,
    tab_id: TabId,
    source_origin: String,
    target_url: String,
    popup_window: Option<PopupWindowSpec>,
) {
    let list = by_tab.entry(tab_id).or_default();
    if let Some(pos) = list.iter().position(|e| e.target_url == target_url) {
        list.remove(pos);
    }
    list.push(BlockedPopupEntry {
        source_origin,
        target_url,
        popup_window,
    });
    if list.len() > MAX_BLOCKED_POPUPS_PER_TAB {
        let excess = list.len() - MAX_BLOCKED_POPUPS_PER_TAB;
        list.drain(0..excess);
    }
}

pub(super) fn is_openable_blocked_popup_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if let Some((scheme, _)) = trimmed.split_once("://") {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    } else {
        false
    }
}

type ObservedSiteEntry = (
    BTreeMap<SitePermission, PermissionDecision>,
    Option<u16>,
    bool,
);

pub(super) struct SitesSettingsUiState {
    pub(super) add_site_open: bool,
    pub(super) add_site_input: TextInputController,
    pub(super) add_site_invalid: bool,
    pub(super) added_empty_sites: Vec<String>,
    pub(super) expanded_site_origins: HashSet<String>,
    pub(super) expanded_default_groups: HashSet<SitePermissionGroup>,
    pub(super) last_observed_sites: Option<BTreeMap<String, ObservedSiteEntry>>,
    pub(super) entering_site_origins: HashSet<String>,
    pub(super) closing_sites: HashMap<String, crate::pages::ClosingSiteCardSnapshot>,
    pub(super) settled_closed_sites: Rc<RefCell<Vec<String>>>,
    pub(super) entering_site_perms: HashSet<(String, SitePermission)>,
    pub(super) closing_site_perms: HashMap<(String, SitePermission), PermissionDecision>,
    pub(super) settled_closed_site_perms: Rc<RefCell<Vec<(String, SitePermission)>>>,
    pub(super) entering_site_zoom: HashSet<String>,
    pub(super) closing_site_zoom: HashMap<String, u16>,
    pub(super) settled_closed_site_zoom: Rc<RefCell<Vec<String>>>,
}

impl SitesSettingsUiState {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            add_site_open: false,
            add_site_input: TextInputController::new("", now),
            add_site_invalid: false,
            added_empty_sites: Vec::new(),
            expanded_site_origins: HashSet::new(),
            expanded_default_groups: HashSet::new(),
            last_observed_sites: None,
            entering_site_origins: HashSet::new(),
            closing_sites: HashMap::new(),
            settled_closed_sites: Rc::new(RefCell::new(Vec::new())),
            entering_site_perms: HashSet::new(),
            closing_site_perms: HashMap::new(),
            settled_closed_site_perms: Rc::new(RefCell::new(Vec::new())),
            entering_site_zoom: HashSet::new(),
            closing_site_zoom: HashMap::new(),
            settled_closed_site_zoom: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub(super) fn blur(&mut self) {
        self.add_site_input.blur();
    }

    pub(super) fn reset_site_list_motion(&mut self) {
        self.last_observed_sites = None;
        self.entering_site_origins.clear();
        self.closing_sites.clear();
        self.settled_closed_sites.borrow_mut().clear();
        self.entering_site_perms.clear();
        self.closing_site_perms.clear();
        self.settled_closed_site_perms.borrow_mut().clear();
        self.entering_site_zoom.clear();
        self.closing_site_zoom.clear();
        self.settled_closed_site_zoom.borrow_mut().clear();
    }

    pub(super) fn reconcile_sites_for_render(
        &mut self,
        store: &SitePermissions,
        is_sites_visible: bool,
    ) {
        if !is_sites_visible {
            self.reset_site_list_motion();
            return;
        }

        {
            let mut settled = self.settled_closed_sites.borrow_mut();
            for origin in settled.drain(..) {
                self.closing_sites.remove(&origin);
            }
        }
        {
            let mut settled_perms = self.settled_closed_site_perms.borrow_mut();
            for key in settled_perms.drain(..) {
                self.closing_site_perms.remove(&key);
            }
        }
        {
            let mut settled_zoom = self.settled_closed_site_zoom.borrow_mut();
            for origin in settled_zoom.drain(..) {
                self.closing_site_zoom.remove(&origin);
            }
        }

        let mut current: BTreeMap<String, ObservedSiteEntry> = BTreeMap::new();
        for origin in store.all_site_origins() {
            let overrides = store.sites.get(&origin).cloned().unwrap_or_default();
            let zoom_override = store.site_zoom_override(&origin);
            current.insert(
                origin.clone(),
                (
                    overrides,
                    zoom_override,
                    self.expanded_site_origins.contains(&origin),
                ),
            );
        }
        for origin in &self.added_empty_sites {
            current.entry(origin.clone()).or_insert_with(|| {
                (
                    BTreeMap::new(),
                    None,
                    self.expanded_site_origins.contains(origin),
                )
            });
        }

        self.entering_site_origins.clear();
        self.entering_site_perms.clear();
        self.entering_site_zoom.clear();

        if let Some(prev) = &self.last_observed_sites {
            for (origin, (cur_overrides, cur_zoom, _)) in &current {
                self.closing_sites.remove(origin);
                if let Some((prev_overrides, prev_zoom, _)) = prev.get(origin) {
                    for &perm in cur_overrides.keys() {
                        self.closing_site_perms.remove(&(origin.clone(), perm));
                        if !prev_overrides.contains_key(&perm) {
                            self.entering_site_perms.insert((origin.clone(), perm));
                        }
                    }
                    for (&perm, &prev_decision) in prev_overrides {
                        if !cur_overrides.contains_key(&perm) {
                            self.closing_site_perms
                                .insert((origin.clone(), perm), prev_decision);
                        }
                    }
                    match (cur_zoom, prev_zoom) {
                        (Some(_), None) => {
                            self.closing_site_zoom.remove(origin);
                            self.entering_site_zoom.insert(origin.clone());
                        }
                        (Some(_), Some(_)) => {
                            self.closing_site_zoom.remove(origin);
                        }
                        (None, Some(pz)) => {
                            self.closing_site_zoom.insert(origin.clone(), *pz);
                        }
                        (None, None) => {}
                    }
                } else {
                    self.entering_site_origins.insert(origin.clone());
                }
            }
            for (origin, (prev_overrides, prev_zoom, prev_expanded)) in prev {
                if !current.contains_key(origin) {
                    self.closing_site_perms.retain(|(o, _), _| o != origin);
                    self.closing_site_zoom.remove(origin);
                    self.closing_sites.insert(
                        origin.clone(),
                        crate::pages::ClosingSiteCardSnapshot {
                            overrides: prev_overrides.clone(),
                            zoom_override: *prev_zoom,
                            expanded: *prev_expanded,
                        },
                    );
                }
            }
        }

        self.last_observed_sites = Some(current);
    }
}

#[derive(Default)]
pub(super) struct PermissionPromptUiState {
    pub(super) pending_by_tab: HashMap<TabId, VecDeque<PermissionPromptRequest>>,
    pub(super) displayed: Option<(TabId, u64)>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<PermissionPromptPopupView>>,
    pub(super) closing_window: Option<WindowHandle<PermissionPromptPopupView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
}

impl VetraWindow {
    pub(super) fn current_site_permissions(&self) -> SitePermissions {
        let hub = self.window_hub.borrow();
        if self.is_anonymous {
            hub.anonymous_site_permissions.clone()
        } else {
            hub.site_permissions.clone()
        }
    }

    pub(super) fn is_permission_prompt_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(
            self.permission_prompt.opening,
            self.permission_prompt.window,
            cx,
        )
    }

    pub(super) fn handle_permission_prompt_requested(
        &mut self,
        tab_id: TabId,
        request: PermissionPromptRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.current_site_permissions();
        if let Some(decision) = store.resolve_prompt(&request.origin, &request.permissions) {
            let response = match decision {
                PermissionDecision::Allow => PermissionPromptResponse::Allow,
                PermissionDecision::Block => PermissionPromptResponse::Deny,
                PermissionDecision::Ask => unreachable!(),
            };
            let _ = self
                .engine
                .respond_permission_prompt(tab_id, request.request_id, response);
            return;
        }

        let queue = self
            .permission_prompt
            .pending_by_tab
            .entry(tab_id)
            .or_default();
        if !queue.iter().any(|r| r.request_id == request.request_id) {
            queue.push_back(request);
        }
        self.sync_permission_prompt_for_active_tab(window, cx);
    }

    pub(super) fn handle_permission_prompt_dismissed(
        &mut self,
        tab_id: TabId,
        request_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(queue) = self.permission_prompt.pending_by_tab.get_mut(&tab_id) {
            queue.retain(|r| r.request_id != request_id);
            if queue.is_empty() {
                self.permission_prompt.pending_by_tab.remove(&tab_id);
            }
        }
        if self.permission_prompt.displayed == Some((tab_id, request_id)) {
            self.close_permission_prompt_popup(false, cx);
        }
        self.sync_permission_prompt_for_active_tab(window, cx);
    }

    pub(super) fn sync_permission_prompt_for_active_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Prune queues for closed tabs.
        self.permission_prompt
            .pending_by_tab
            .retain(|tab_id, q| !q.is_empty() && self.state.tabs.iter().any(|t| t.id == *tab_id));
        self.blocked_popups.by_tab.retain(|tab_id, list| {
            !list.is_empty() && self.state.tabs.iter().any(|t| t.id == *tab_id)
        });
        let should_close_blocked = (self.blocked_popups.displayed_tab != self.active_web_tab_id()
            || self.is_fullscreen()
            || self.customize_toolbar_active)
            && (self.blocked_popups.displayed_tab.is_some()
                || self.blocked_popups.opening
                || self.blocked_popups.window.is_some());
        if should_close_blocked {
            self.close_blocked_popups_popup(true, cx);
        }
        self.sync_open_zoom_controls(cx);

        if self.is_fullscreen() || self.customize_toolbar_active {
            if self.permission_prompt.displayed.is_some() || self.permission_prompt.opening {
                self.close_permission_prompt_popup(true, cx);
            }
            return;
        }

        let desired = self.active_web_tab_id().and_then(|tab_id| {
            self.permission_prompt
                .pending_by_tab
                .get(&tab_id)
                .and_then(|q| q.front())
                .map(|req| (tab_id, req.clone()))
        });

        match desired {
            Some((tab_id, req)) => {
                if self.permission_prompt.displayed == Some((tab_id, req.request_id))
                    && (self.permission_prompt.opening || self.permission_prompt.window.is_some())
                {
                    return;
                }
                self.close_permission_prompt_popup(true, cx);
                self.open_permission_prompt_popup(tab_id, req, window, cx);
            }
            None => {
                if self.permission_prompt.displayed.is_some()
                    || self.permission_prompt.opening
                    || self.permission_prompt.window.is_some()
                {
                    self.close_permission_prompt_popup(false, cx);
                }
            }
        }
    }

    fn open_permission_prompt_popup(
        &mut self,
        tab_id: TabId,
        request: PermissionPromptRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let bar_bounds = self.address_bar_bounds_logical();
        let popup_w = PERMISSION_PROMPT_WIDTH_PX;
        let popup_h = permission_prompt_height(self.is_anonymous);

        let (anchor_x_logical, anchor_y_logical) = if let Some(b) = bar_bounds {
            (
                f32::from(b.origin.x),
                f32::from(b.origin.y + b.size.height) + PERMISSION_PROMPT_GAP_BELOW_BAR_PX,
            )
        } else {
            (12.0, DEFAULT_EXPANDED_CHROME_BOTTOM_Y)
        };

        let raw_x = f32::from(parent_bounds.origin.x) + anchor_x_logical;
        let raw_y = f32::from(parent_bounds.origin.y) + anchor_y_logical;
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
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

        let request_id = request.request_id;
        let weak_allow = cx.entity().downgrade();
        let on_allow = Rc::new(move |app: &mut App| {
            let weak = weak_allow.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.respond_active_permission_prompt(
                        tab_id,
                        request_id,
                        PermissionPromptResponse::Allow,
                        cx,
                    );
                });
            })
            .detach();
        });
        let weak_block = cx.entity().downgrade();
        let on_block = Rc::new(move |app: &mut App| {
            let weak = weak_block.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.respond_active_permission_prompt(
                        tab_id,
                        request_id,
                        PermissionPromptResponse::Deny,
                        cx,
                    );
                });
            })
            .detach();
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.respond_active_permission_prompt(
                        tab_id,
                        request_id,
                        PermissionPromptResponse::Dismiss,
                        cx,
                    );
                });
            })
            .detach();
        });

        self.permission_prompt.open_gen = self.permission_prompt.open_gen.wrapping_add(1);
        let open_gen = self.permission_prompt.open_gen;
        self.permission_prompt.opening = true;
        self.permission_prompt.displayed = Some((tab_id, request_id));
        self.bump_animation_pacing();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let is_anonymous = self.is_anonymous;
        let animations_enabled = self.settings.animations;
        let bg_test = is_background_test_mode();
        let origin = request.origin.clone();
        let perms = request.permissions.clone();

        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-permission-prompt", false, None),
            move |_win, cx| {
                cx.new(|_cx| {
                    PermissionPromptPopupView::new(
                        palette,
                        language,
                        &origin,
                        &perms,
                        is_anonymous,
                        animations_enabled,
                        on_allow,
                        on_block,
                        on_dismiss,
                    )
                })
            },
        );

        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let anchor_screen_px = client_point_to_screen_px(
            parent_hwnd_raw,
            anchor_x_logical,
            anchor_y_logical,
            parent_scale,
        );
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, _cx| {
                    if view.permission_prompt.open_gen != open_gen
                        || view.permission_prompt.displayed != Some((tab_id, request_id))
                    {
                        view.permission_prompt.opening = false;
                        should_close = true;
                        return;
                    }
                    view.permission_prompt.opening = false;
                    view.permission_prompt.window = Some(handle);
                    view.permission_prompt.hwnd = popup_hwnd;
                    if popup_hwnd != 0 && !view.active_popup_hwnds.contains(&popup_hwnd) {
                        view.active_popup_hwnds.push(popup_hwnd);
                    }
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let mut final_tx = (clamped_x * sf).round() as i32;
                let mut final_ty = (clamped_y * sf).round() as i32;
                if popup_hwnd != 0 {
                    let win_w_px = (popup_w * sf).round().max(1.0) as i32;
                    let win_h_px = (popup_h * sf).round().max(1.0) as i32;
                    let (ax, ay) = anchor_screen_px.unwrap_or((final_tx, final_ty));
                    let (tx, ty) = align_popup_hwnd_origin_for_anchor(
                        ax,
                        ay,
                        win_w_px,
                        win_h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    );
                    final_tx = tx;
                    final_ty = ty;
                    let initial_ty = if animations_enabled {
                        ty - (PERMISSION_PROMPT_SLIDE_OFFSET_PX * sf).round() as i32
                    } else {
                        ty
                    };
                    configure_owned_floating_panel_hwnd_hidden(
                        popup_hwnd,
                        parent_hwnd_raw,
                        tx,
                        initial_ty,
                        popup_w,
                        popup_h,
                        sf,
                        bg_test,
                    );
                }
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, final_tx, final_ty, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, false, bg_test);
            }
            Err(_) => {
                let _ = this.update(cx, |view, _| {
                    if view.permission_prompt.open_gen == open_gen {
                        view.permission_prompt.opening = false;
                        view.permission_prompt.displayed = None;
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn close_permission_prompt_popup(
        &mut self,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
        self.permission_prompt.open_gen = self.permission_prompt.open_gen.wrapping_add(1);
        self.permission_prompt.opening = false;
        self.permission_prompt.displayed = None;

        match advance_popup_close_slots(
            &mut self.permission_prompt.window,
            &mut self.permission_prompt.hwnd,
            &mut self.permission_prompt.closing_window,
            &mut self.permission_prompt.closing_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                self.bump_animation_pacing();
                let weak_self = cx.entity().downgrade();
                let on_done = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.permission_prompt.closing_window == Some(closing) {
                                view.permission_prompt.closing_window = None;
                                let ch = view.permission_prompt.closing_hwnd;
                                view.permission_prompt.closing_hwnd = 0;
                                if ch != 0 {
                                    view.active_popup_hwnds.retain(|&h| h != ch);
                                }
                            }
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    })
                    .detach();
                });
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_exit(on_done, cx);
                    win.refresh();
                });
            }
        }
    }

    pub(super) fn respond_active_permission_prompt(
        &mut self,
        tab_id: TabId,
        request_id: u64,
        response: PermissionPromptResponse,
        cx: &mut Context<Self>,
    ) {
        let taken = self
            .permission_prompt
            .pending_by_tab
            .get_mut(&tab_id)
            .and_then(|q| {
                q.iter()
                    .position(|r| r.request_id == request_id)
                    .map(|idx| q.remove(idx))
            })
            .flatten();
        if self
            .permission_prompt
            .pending_by_tab
            .get(&tab_id)
            .is_some_and(|q| q.is_empty())
        {
            self.permission_prompt.pending_by_tab.remove(&tab_id);
        }

        if let Some(ref req) = taken {
            let decision = match response {
                PermissionPromptResponse::Allow => Some(PermissionDecision::Allow),
                PermissionPromptResponse::Deny => Some(PermissionDecision::Block),
                PermissionPromptResponse::Dismiss => None,
            };
            if let Some(decision) = decision
                && let Some(origin) = normalize_permission_origin(&req.origin)
            {
                let mut changed = false;
                {
                    let mut hub = self.window_hub.borrow_mut();
                    let store = if self.is_anonymous {
                        &mut hub.anonymous_site_permissions
                    } else {
                        &mut hub.site_permissions
                    };
                    for &perm in &req.permissions {
                        if store.set_site_permission(&origin, perm, decision) {
                            changed = true;
                        }
                    }
                }
                for &perm in &req.permissions {
                    if decision != PermissionDecision::Allow || perm.is_persistable_allow() {
                        self.engine.sync_site_permission(
                            self.is_anonymous,
                            Some(&origin),
                            perm,
                            Some(decision),
                        );
                    }
                }
                if changed {
                    self.persist_and_broadcast_site_permissions(cx);
                }
            }
        }

        let _ = self
            .engine
            .respond_permission_prompt(tab_id, request_id, response);
        self.close_permission_prompt_popup(false, cx);
        cx.notify();
    }

    pub(super) fn set_site_permission_from_settings(
        &mut self,
        origin: String,
        permission: SitePermission,
        decision: Option<PermissionDecision>,
        cx: &mut Context<Self>,
    ) {
        let changed = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            store.set_site_override(&origin, permission, decision)
        };
        if decision.is_some() {
            for st in self.settings_tabs.values_mut() {
                st.sites_settings_ui
                    .added_empty_sites
                    .retain(|o| o != &origin);
            }
        }
        if changed {
            self.engine.sync_site_permission(
                self.is_anonymous,
                Some(&origin),
                permission,
                decision,
            );
            self.persist_and_broadcast_site_permissions(cx);
            cx.notify();
        }
    }

    pub(super) fn remove_site_permissions_from_settings(
        &mut self,
        origin: String,
        cx: &mut Context<Self>,
    ) {
        let mut removed_empty = false;
        for st in self.settings_tabs.values_mut() {
            let before = st.sites_settings_ui.added_empty_sites.len();
            st.sites_settings_ui
                .added_empty_sites
                .retain(|o| o != &origin);
            st.sites_settings_ui.expanded_site_origins.remove(&origin);
            if st.sites_settings_ui.added_empty_sites.len() != before {
                removed_empty = true;
            }
        }
        let (removed_perms, had_zoom): (Vec<SitePermission>, bool) = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            let perms = store
                .sites
                .get(&origin)
                .map(|m| m.keys().copied().collect())
                .unwrap_or_default();
            let had_zoom = store.site_zoom.contains_key(&origin);
            store.remove_site(&origin);
            (perms, had_zoom)
        };
        if !removed_perms.is_empty() || had_zoom {
            for perm in removed_perms {
                self.engine
                    .sync_site_permission(self.is_anonymous, Some(&origin), perm, None);
            }
            if had_zoom {
                let snapshot = self.current_site_permissions();
                self.sync_live_tabs_zoom_with_engine(&snapshot);
                self.sync_open_zoom_controls(cx);
            }
            self.persist_and_broadcast_site_permissions(cx);
            cx.notify();
        } else if removed_empty {
            cx.notify();
        }
    }

    pub(super) fn clear_all_site_permissions_from_settings(&mut self, cx: &mut Context<Self>) {
        let mut had_empty = false;
        for st in self.settings_tabs.values_mut() {
            if !st.sites_settings_ui.added_empty_sites.is_empty() {
                had_empty = true;
            }
            st.sites_settings_ui.added_empty_sites.clear();
            st.sites_settings_ui.expanded_site_origins.clear();
        }
        let (removed, had_zoom): (Vec<(String, Vec<SitePermission>)>, bool) = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            let pairs = store
                .sites
                .iter()
                .map(|(origin, perms)| (origin.clone(), perms.keys().copied().collect()))
                .collect();
            let had_zoom = !store.site_zoom.is_empty();
            store.clear_sites();
            (pairs, had_zoom)
        };
        if !removed.is_empty() || had_zoom {
            for (origin, perms) in removed {
                for perm in perms {
                    self.engine
                        .sync_site_permission(self.is_anonymous, Some(&origin), perm, None);
                }
            }
            if had_zoom {
                let snapshot = self.current_site_permissions();
                self.sync_live_tabs_zoom_with_engine(&snapshot);
                self.sync_open_zoom_controls(cx);
            }
            self.persist_and_broadcast_site_permissions(cx);
            cx.notify();
        } else if had_empty {
            cx.notify();
        }
    }

    pub(super) fn set_default_permission_policy_from_settings(
        &mut self,
        permission: SitePermission,
        policy: DefaultPermissionPolicy,
        cx: &mut Context<Self>,
    ) {
        let changed = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            store.set_default_policy(permission, policy)
        };
        if changed {
            let synced = if policy.to_decision() == permission.factory_default() {
                None
            } else {
                Some(policy.to_decision())
            };
            self.engine
                .sync_site_permission(self.is_anonymous, None, permission, synced);
            self.persist_and_broadcast_site_permissions(cx);
            cx.notify();
        }
    }

    pub(super) fn reset_default_permissions_from_settings(&mut self, cx: &mut Context<Self>) {
        let (reset, had_custom_zoom) = {
            let mut hub = self.window_hub.borrow_mut();
            let store = if self.is_anonymous {
                &mut hub.anonymous_site_permissions
            } else {
                &mut hub.site_permissions
            };
            let had_custom_zoom = store.default_zoom() != vetra_core::DEFAULT_PAGE_ZOOM_PERCENT;
            (store.reset_defaults(), had_custom_zoom)
        };
        if !reset.is_empty() || had_custom_zoom {
            for perm in reset {
                self.engine
                    .sync_site_permission(self.is_anonymous, None, perm, None);
            }
            if had_custom_zoom {
                let snapshot = self.current_site_permissions();
                self.sync_live_tabs_zoom_with_engine(&snapshot);
                self.sync_open_zoom_controls(cx);
            }
            self.persist_and_broadcast_site_permissions(cx);
            cx.notify();
        }
    }

    pub(super) fn toggle_add_site_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        let Some(tab_id) = self.active_settings_tab_id() else {
            return;
        };
        let is_open = {
            let st = self.settings_tab_state_mut(tab_id);
            st.sites_settings_ui.add_site_open = !st.sites_settings_ui.add_site_open;
            st.sites_settings_ui.add_site_invalid = false;
            if st.sites_settings_ui.add_site_open {
                st.settings_search.blur();
                st.search_engine_editor.blur_all();
                st.sites_settings_ui
                    .add_site_input
                    .focus_select_all(Instant::now());
            } else {
                st.sites_settings_ui.add_site_input.input.set_text("");
                st.sites_settings_ui.add_site_input.blur();
            }
            st.sites_settings_ui.add_site_open
        };
        if is_open {
            self.address.blur();
            self.focus_handle.focus(window, cx);
            let _ = self.engine.focus_host();
        }
        cx.notify();
    }

    pub(super) fn submit_add_site(&mut self, cx: &mut Context<Self>) {
        let Some(tab_id) = self.active_settings_tab_id() else {
            return;
        };
        let raw = {
            let Some(st) = self.settings_tabs.get(&tab_id) else {
                return;
            };
            st.sites_settings_ui.add_site_input.input.text().to_string()
        };
        let Some(origin) = parse_user_site_origin(&raw) else {
            if let Some(st) = self.settings_tabs.get_mut(&tab_id) {
                st.sites_settings_ui.add_site_invalid = true;
            }
            cx.notify();
            return;
        };
        let already_saved = {
            let hub = self.window_hub.borrow();
            let store = if self.is_anonymous {
                &hub.anonymous_site_permissions
            } else {
                &hub.site_permissions
            };
            store.sites.contains_key(&origin) || store.site_zoom.contains_key(&origin)
        };
        if let Some(st) = self.settings_tabs.get_mut(&tab_id) {
            st.sites_settings_ui.add_site_invalid = false;
            st.sites_settings_ui.add_site_open = false;
            st.sites_settings_ui.add_site_input.input.set_text("");
            st.sites_settings_ui.add_site_input.blur();
            if !already_saved && !st.sites_settings_ui.added_empty_sites.contains(&origin) {
                st.sites_settings_ui.added_empty_sites.push(origin.clone());
            }
            st.sites_settings_ui.expanded_site_origins.insert(origin);
        }
        cx.notify();
    }

    pub(super) fn toggle_site_expanded(&mut self, origin: String, cx: &mut Context<Self>) {
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut()
            && !st.sites_settings_ui.expanded_site_origins.remove(&origin)
        {
            st.sites_settings_ui.expanded_site_origins.insert(origin);
        }
        cx.notify();
    }

    pub(super) fn toggle_default_group_expanded(
        &mut self,
        group: SitePermissionGroup,
        cx: &mut Context<Self>,
    ) {
        self.select_state.dismiss();
        if let Some(st) = self.active_settings_state_mut()
            && !st.sites_settings_ui.expanded_default_groups.remove(&group)
        {
            st.sites_settings_ui.expanded_default_groups.insert(group);
        }
        cx.notify();
    }

    pub(super) fn handle_popup_blocked(
        &mut self,
        tab_id: TabId,
        source_origin: String,
        target_url: String,
        popup_window: Option<PopupWindowSpec>,
        cx: &mut Context<Self>,
    ) {
        if !self.state.tabs.iter().any(|t| t.id == tab_id) {
            return;
        }
        let fallback_origin = if source_origin.is_empty() {
            self.state
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .and_then(|t| normalize_permission_origin(&t.url))
                .unwrap_or_default()
        } else {
            source_origin
        };
        tracing::debug!(
            ?tab_id,
            source_origin = %fallback_origin,
            target_url = %target_url,
            popup_window = ?popup_window,
            "UI recorded blocked popup for tab"
        );
        record_blocked_popup_entry(
            &mut self.blocked_popups.by_tab,
            tab_id,
            fallback_origin,
            target_url,
            popup_window,
        );
        cx.notify();
    }

    pub(super) fn clear_blocked_popups_for_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.blocked_popups.by_tab.remove(&tab_id).is_some() {
            if self.blocked_popups.displayed_tab == Some(tab_id) {
                self.close_blocked_popups_popup(true, cx);
            }
            cx.notify();
        }
    }

    pub(super) fn active_tab_blocked_popups_count(&self) -> usize {
        self.active_web_tab_id()
            .and_then(|id| self.blocked_popups.by_tab.get(&id))
            .map_or(0, Vec::len)
    }

    pub(super) fn is_blocked_popups_open(&self, cx: &App) -> bool {
        Self::is_popup_window_open(self.blocked_popups.opening, self.blocked_popups.window, cx)
    }

    pub(super) fn toggle_blocked_popups_popup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_blocked_popups_open(cx) {
            self.close_blocked_popups_popup(false, cx);
            return;
        }
        if let Some(closed_at) = self.blocked_popups.closed_at
            && closed_at.elapsed() < Duration::from_millis(180)
        {
            self.blocked_popups.closed_at = None;
            return;
        }
        self.open_blocked_popups_popup(window, cx);
    }

    fn open_blocked_popups_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_id) = self.active_web_tab_id() else {
            return;
        };
        let Some(entries) = self.blocked_popups.by_tab.get(&tab_id) else {
            return;
        };
        if entries.is_empty() {
            return;
        }
        let source_origin = entries
            .last()
            .map(|e| e.source_origin.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.state
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .and_then(|t| normalize_permission_origin(&t.url))
            })
            .unwrap_or_default();
        let openable_urls: Vec<String> = entries
            .iter()
            .map(|e| e.target_url.clone())
            .filter(|u| is_openable_blocked_popup_url(u))
            .collect();
        let store = self.current_site_permissions();
        let currently_allowed = if source_origin.is_empty() {
            false
        } else {
            store.effective_decision(&source_origin, SitePermission::Popups)
                == PermissionDecision::Allow
        };

        self.dismiss_all_popup_menus(cx);

        let parent_bounds = window.bounds();
        let area_bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or(parent_bounds);
        let bar_bounds = self.address_bar_bounds_logical();
        let popup_w = BLOCKED_POPUPS_WIDTH_PX;
        let popup_h = blocked_popups_popup_height(openable_urls.len(), self.is_anonymous);

        let (anchor_x_logical, anchor_y_logical) = if let Some(b) = bar_bounds {
            let right_edge = f32::from(b.origin.x + b.size.width);
            (
                (right_edge - popup_w).max(f32::from(b.origin.x)),
                f32::from(b.origin.y + b.size.height) + BLOCKED_POPUPS_GAP_BELOW_BAR_PX,
            )
        } else {
            (12.0, DEFAULT_EXPANDED_CHROME_BOTTOM_Y)
        };

        let raw_x = f32::from(parent_bounds.origin.x) + anchor_x_logical;
        let raw_y = f32::from(parent_bounds.origin.y) + anchor_y_logical;
        let (clamped_x, clamped_y) = clamp_context_menu_origin(
            raw_x,
            raw_y,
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

        let weak_open = cx.entity().downgrade();
        let on_open_url = Rc::new(move |url: String, app: &mut App| {
            let weak = weak_open.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.open_blocked_popup_url(tab_id, url, cx);
                });
            })
            .detach();
        });
        let weak_toggle = cx.entity().downgrade();
        let origin_for_toggle = source_origin.clone();
        let on_toggle_allow = Rc::new(move |allow: bool, app: &mut App| {
            let weak = weak_toggle.clone();
            let orig = origin_for_toggle.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.set_blocked_popup_site_allow(&orig, allow, cx);
                });
            })
            .detach();
        });
        let weak_manage = cx.entity().downgrade();
        let on_manage = Rc::new(move |app: &mut App| {
            let weak = weak_manage.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.open_sites_settings_from_blocked_popups(cx);
                });
            })
            .detach();
        });
        let weak_dismiss = cx.entity().downgrade();
        let on_dismiss = Rc::new(move |app: &mut App| {
            let weak = weak_dismiss.clone();
            app.spawn(async move |cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.close_blocked_popups_popup(false, cx);
                });
            })
            .detach();
        });

        self.blocked_popups.open_gen = self.blocked_popups.open_gen.wrapping_add(1);
        let open_gen = self.blocked_popups.open_gen;
        self.blocked_popups.opening = true;
        self.blocked_popups.displayed_tab = Some(tab_id);
        self.bump_animation_pacing();

        let palette = self.ui_palette();
        let language = self.settings.language;
        let is_anonymous = self.is_anonymous;
        let animations_enabled = self.settings.animations;
        let bg_test = is_background_test_mode();
        let origin_clone = source_origin.clone();

        let open_task = cx.open_window(
            popup_overlay_window_options(popup_bounds, "vetra-blocked-popups", false, None),
            move |_win, cx| {
                cx.new(|_cx| {
                    BlockedPopupsPopupView::new(
                        palette,
                        language,
                        &origin_clone,
                        currently_allowed,
                        openable_urls,
                        is_anonymous,
                        animations_enabled,
                        on_open_url,
                        on_toggle_allow,
                        on_manage,
                        on_dismiss,
                    )
                })
            },
        );

        let parent_hwnd_raw = raw_window_hwnd_usize(window);
        let parent_scale = window.scale_factor();
        let anchor_screen_px = client_point_to_screen_px(
            parent_hwnd_raw,
            anchor_x_logical,
            anchor_y_logical,
            parent_scale,
        );
        let area_left_px = (f32::from(area_bounds.origin.x) * parent_scale).round() as i32;
        let area_top_px = (f32::from(area_bounds.origin.y) * parent_scale).round() as i32;
        let area_right_px = (f32::from(area_bounds.origin.x + area_bounds.size.width)
            * parent_scale)
            .round() as i32;
        let area_bottom_px = (f32::from(area_bounds.origin.y + area_bounds.size.height)
            * parent_scale)
            .round() as i32;

        cx.spawn(async move |this, cx| match open_task.await {
            Ok(handle) => {
                let (popup_hwnd, sf) = handle
                    .update(cx, |_, win, _| {
                        (raw_window_hwnd_usize(win), win.scale_factor())
                    })
                    .unwrap_or((0, parent_scale));
                let mut should_close = false;
                let _ = this.update(cx, |view, cx| {
                    if view.blocked_popups.open_gen != open_gen
                        || view.blocked_popups.displayed_tab != Some(tab_id)
                    {
                        view.blocked_popups.opening = false;
                        should_close = true;
                        return;
                    }
                    view.blocked_popups.opening = false;
                    view.blocked_popups.window = Some(handle);
                    view.blocked_popups.hwnd = popup_hwnd;
                    view.spawn_popup_dismiss_watcher(popup_hwnd, cx);
                });
                if should_close {
                    let _ = handle.update(cx, |_, win, _| {
                        remove_gpui_window_cleanly(win);
                    });
                    return;
                }
                let mut final_tx = (clamped_x * sf).round() as i32;
                let mut final_ty = (clamped_y * sf).round() as i32;
                if popup_hwnd != 0 {
                    let win_w_px = (popup_w * sf).round().max(1.0) as i32;
                    let win_h_px = (popup_h * sf).round().max(1.0) as i32;
                    let (ax, ay) = anchor_screen_px.unwrap_or((final_tx, final_ty));
                    let (tx, ty) = align_popup_hwnd_origin_for_anchor(
                        ax,
                        ay,
                        win_w_px,
                        win_h_px,
                        area_left_px,
                        area_top_px,
                        area_right_px,
                        area_bottom_px,
                    );
                    final_tx = tx;
                    final_ty = ty;
                    let initial_ty = if animations_enabled {
                        ty - (BLOCKED_POPUPS_SLIDE_OFFSET_PX * sf).round() as i32
                    } else {
                        ty
                    };
                    configure_owned_floating_panel_hwnd_hidden(
                        popup_hwnd,
                        parent_hwnd_raw,
                        tx,
                        initial_ty,
                        popup_w,
                        popup_h,
                        sf,
                        bg_test,
                    );
                }
                let _ = handle.update(cx, |view, win, cx| {
                    view.begin_enter(popup_hwnd, final_tx, final_ty, sf, cx);
                    win.refresh();
                });
                show_noactivate_popup_hwnd(popup_hwnd, false, bg_test);
            }
            Err(_) => {
                let _ = this.update(cx, |view, _| {
                    if view.blocked_popups.open_gen == open_gen {
                        view.blocked_popups.opening = false;
                        view.blocked_popups.displayed_tab = None;
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn close_blocked_popups_popup(&mut self, immediate: bool, cx: &mut Context<Self>) {
        self.blocked_popups.open_gen = self.blocked_popups.open_gen.wrapping_add(1);
        self.blocked_popups.opening = false;
        self.blocked_popups.displayed_tab = None;

        match advance_popup_close_slots(
            &mut self.blocked_popups.window,
            &mut self.blocked_popups.hwnd,
            &mut self.blocked_popups.closing_window,
            &mut self.blocked_popups.closing_hwnd,
            &mut self.active_popup_hwnds,
            immediate,
            self.settings.animations,
        ) {
            PopupCloseDisposition::NothingToAnimate { flushed_closing } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
            }
            PopupCloseDisposition::CloseImmediate {
                active,
                flushed_closing,
            } => {
                if let Some(prev) = flushed_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                let _ = active.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
            }
            PopupCloseDisposition::AnimateExit {
                closing,
                replaced_closing,
            } => {
                if let Some(prev) = replaced_closing {
                    let _ = prev.update(cx, |_, win, _| remove_gpui_window_cleanly(win));
                }
                self.bump_animation_pacing();
                let weak_self = cx.entity().downgrade();
                let on_done = Rc::new(move |app: &mut App| {
                    let weak = weak_self.clone();
                    app.spawn(async move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.blocked_popups.closing_window == Some(closing) {
                                view.blocked_popups.closing_window = None;
                                let ch = view.blocked_popups.closing_hwnd;
                                view.blocked_popups.closing_hwnd = 0;
                                if ch != 0 {
                                    view.active_popup_hwnds.retain(|&h| h != ch);
                                }
                            }
                            let _ = closing.update(cx, |_, win, _| {
                                remove_gpui_window_cleanly(win);
                            });
                        });
                    })
                    .detach();
                });
                let _ = closing.update(cx, |view, win, cx| {
                    view.begin_exit(on_done, cx);
                    win.refresh();
                });
            }
        }
    }

    pub(super) fn open_popup_browser_window(
        &self,
        spec: PopupWindowSpec,
        adopted_tab: Option<Tab>,
        initial_urls: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let popup_w = spec.width.unwrap_or(800).clamp(240, 3840) as f32;
        let popup_h = (spec.height.unwrap_or(600).clamp(180, 2160) as f32) + 46.0;
        let background_test = is_background_test_mode();
        let persist_window_test = is_persist_window_test_mode();
        let resolved_initial_window = if background_test && !persist_window_test {
            ResolvedInitialWindow {
                window_bounds: WindowBounds::Windowed(bounds(
                    point(px(-10_000.0), px(-10_000.0)),
                    size(px(popup_w), px(popup_h)),
                )),
                display_id: None,
                minimized: false,
            }
        } else {
            let base_x = self
                .tracked_window_placement
                .as_ref()
                .map(|p| p.x + 32.0)
                .unwrap_or(160.0);
            let base_y = self
                .tracked_window_placement
                .as_ref()
                .map(|p| p.y + 32.0)
                .unwrap_or(120.0);
            let display_uuid = self
                .tracked_window_placement
                .as_ref()
                .and_then(|p| p.display_uuid.clone());
            let x = spec.x.map(|v| v as f32).unwrap_or(base_x);
            let y = spec.y.map(|v| v as f32).unwrap_or(base_y);
            let placement = SavedWindowPlacement::new(x, y, popup_w, popup_h, false, display_uuid);
            resolve_initial_window_for_app(placement.as_ref(), cx)
        };
        let hub = self.window_hub.clone();
        let is_anonymous = self.is_anonymous;
        open_browser_window(
            hub,
            None,
            adopted_tab.map(|t| (t, true)),
            initial_urls,
            resolved_initial_window,
            background_test,
            persist_window_test,
            !background_test,
            !background_test,
            false,
            false,
            true,
            is_anonymous,
            false,
            cx,
        )
        .detach();
    }

    fn open_blocked_popup_url(&mut self, tab_id: TabId, url: String, cx: &mut Context<Self>) {
        self.close_blocked_popups_popup(true, cx);
        let mut popup_window = None;
        if let Some(list) = self.blocked_popups.by_tab.get_mut(&tab_id) {
            if let Some(entry) = list.iter().rev().find(|e| e.target_url == url) {
                popup_window = entry.popup_window;
            }
            list.retain(|e| e.target_url != url);
            if list.is_empty() {
                self.blocked_popups.by_tab.remove(&tab_id);
            }
        }
        if let Some(spec) = popup_window {
            self.open_popup_browser_window(spec, None, vec![url], cx);
        } else {
            self.open_new_tab_after(Some(tab_id), url, cx);
        }
        cx.notify();
    }

    fn set_blocked_popup_site_allow(
        &mut self,
        source_origin: &str,
        allow: bool,
        cx: &mut Context<Self>,
    ) {
        self.close_blocked_popups_popup(false, cx);
        if source_origin.trim().is_empty() {
            return;
        }
        let decision = if allow {
            PermissionDecision::Allow
        } else {
            PermissionDecision::Block
        };
        self.set_site_permission_from_settings(
            source_origin.to_string(),
            SitePermission::Popups,
            Some(decision),
            cx,
        );
    }

    fn open_sites_settings_from_blocked_popups(&mut self, cx: &mut Context<Self>) {
        self.close_blocked_popups_popup(true, cx);
        self.open_settings_tab(Some(SettingsSection::Sites), cx);
        cx.notify();
    }

    pub(super) fn persist_and_broadcast_site_permissions(&self, cx: &mut Context<Self>) {
        let (path, snapshot, siblings, pump_wake) = {
            let hub = self.window_hub.borrow();
            let path = if self.is_anonymous {
                None
            } else {
                Some(hub.permissions_path.clone())
            };
            let snapshot = if self.is_anonymous {
                hub.anonymous_site_permissions.clone()
            } else {
                hub.site_permissions.clone()
            };
            let siblings: Vec<WindowHandle<VetraWindow>> = hub
                .windows
                .iter()
                .filter(|w| w.host_id != self.host_id && w.is_anonymous == self.is_anonymous)
                .map(|w| w.handle)
                .collect();
            (path, snapshot, siblings, hub.pump_wake.clone())
        };
        if let Some(path) = path {
            cx.background_executor()
                .spawn(async move {
                    if let Err(err) = snapshot.save_to_file(&path) {
                        warn!(%err, path = %path.display(), "Failed to save permissions.cfg");
                    }
                })
                .detach();
        }
        if !siblings.is_empty() {
            cx.spawn(async move |_, cx| {
                for handle in siblings {
                    let _ = handle.update(cx, |view, _, cx| {
                        view.sync_open_zoom_controls(cx);
                        if !is_hwnd_minimized(view.window_hwnd.load(Ordering::Relaxed)) {
                            view.pending_paint_flush.store(true, Ordering::Release);
                        }
                        cx.notify();
                    });
                }
                pump_wake.wake_ui_now();
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod blocked_popups_tests {
    use super::*;

    #[test]
    fn record_blocked_popup_deduplicates_and_caps_per_tab() {
        let mut by_tab: HashMap<TabId, Vec<BlockedPopupEntry>> = HashMap::new();
        let tab = TabId(7);
        for i in 0..25 {
            record_blocked_popup_entry(
                &mut by_tab,
                tab,
                "https://example.com".to_string(),
                format!("https://ads.example/{i}"),
                None,
            );
        }
        assert_eq!(by_tab[&tab].len(), MAX_BLOCKED_POPUPS_PER_TAB);
        assert_eq!(by_tab[&tab][0].target_url, "https://ads.example/5");
        assert_eq!(
            by_tab[&tab].last().unwrap().target_url,
            "https://ads.example/24"
        );

        // Re-blocking an existing URL moves it to the end and preserves its popup window spec.
        let spec = PopupWindowSpec {
            x: Some(120),
            y: Some(80),
            width: Some(420),
            height: Some(360),
        };
        record_blocked_popup_entry(
            &mut by_tab,
            tab,
            "https://example.com".to_string(),
            "https://ads.example/10".to_string(),
            Some(spec),
        );
        assert_eq!(by_tab[&tab].len(), MAX_BLOCKED_POPUPS_PER_TAB);
        let last = by_tab[&tab].last().unwrap();
        assert_eq!(last.target_url, "https://ads.example/10");
        assert_eq!(last.popup_window, Some(spec));
    }

    #[test]
    fn openable_blocked_popup_url_accepts_http_and_https_only() {
        assert!(is_openable_blocked_popup_url("https://example.com/a"));
        assert!(is_openable_blocked_popup_url("http://127.0.0.1:8080/p"));
        assert!(!is_openable_blocked_popup_url("about:blank"));
        assert!(!is_openable_blocked_popup_url("javascript:alert(1)"));
        assert!(!is_openable_blocked_popup_url(""));
    }

    #[test]
    fn sites_list_reconciler_animates_adds_removals_and_readds_without_initial_flash() {
        let now = Instant::now();
        let mut ui = SitesSettingsUiState::new(now);
        let mut store = SitePermissions::default();
        store.set_site_permission(
            "https://a.example",
            SitePermission::Geolocation,
            PermissionDecision::Allow,
        );

        // Initial mount while Sites is visible: existing sites mount settled (no enter anim).
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_origins.is_empty());
        assert!(ui.closing_sites.is_empty());

        // Adding a new site marks only the new site as entering for one frame.
        ui.added_empty_sites.push("https://b.example".to_string());
        ui.expanded_site_origins
            .insert("https://b.example".to_string());
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_origins.contains("https://b.example"));
        assert!(!ui.entering_site_origins.contains("https://a.example"));

        // Next frame clears entering flag once mounted.
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_origins.is_empty());

        // Removing a site preserves a closing snapshot with its overrides for collapse anim.
        store.remove_site("https://a.example");
        ui.reconcile_sites_for_render(&store, true);
        let snap = ui
            .closing_sites
            .get("https://a.example")
            .expect("removed site should enter closing_sites");
        assert_eq!(
            snap.overrides.get(&SitePermission::Geolocation),
            Some(&PermissionDecision::Allow)
        );

        // Re-adding a site mid-collapse cancels closing and reverses cleanly.
        store.set_site_permission(
            "https://a.example",
            SitePermission::Popups,
            PermissionDecision::Allow,
        );
        ui.reconcile_sites_for_render(&store, true);
        assert!(!ui.closing_sites.contains_key("https://a.example"));

        // Removing again and reporting settled-closed cleans up the snapshot.
        store.remove_site("https://a.example");
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.closing_sites.contains_key("https://a.example"));
        ui.settled_closed_sites
            .borrow_mut()
            .push("https://a.example".to_string());
        ui.reconcile_sites_for_render(&store, true);
        assert!(!ui.closing_sites.contains_key("https://a.example"));

        // Leaving Sites section resets motion tracking so re-entering mounts settled.
        ui.reconcile_sites_for_render(&store, false);
        assert!(ui.last_observed_sites.is_none());
        assert!(ui.entering_site_origins.is_empty());
        assert!(ui.closing_sites.is_empty());
        assert!(ui.entering_site_perms.is_empty());
        assert!(ui.closing_site_perms.is_empty());
    }

    #[test]
    fn sites_list_reconciler_animates_individual_override_rows_within_a_site_card() {
        let now = Instant::now();
        let mut ui = SitesSettingsUiState::new(now);
        let mut store = SitePermissions::default();
        store.set_site_permission(
            "https://a.example",
            SitePermission::Geolocation,
            PermissionDecision::Allow,
        );
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_perms.is_empty());
        assert!(ui.closing_site_perms.is_empty());

        // Adding a second override on an existing site marks that row as entering.
        store.set_site_permission(
            "https://a.example",
            SitePermission::Camera,
            PermissionDecision::Block,
        );
        ui.reconcile_sites_for_render(&store, true);
        assert!(
            ui.entering_site_perms
                .contains(&("https://a.example".to_string(), SitePermission::Camera))
        );

        // Next frame clears entering flag.
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_perms.is_empty());

        // Clearing one override while another remains puts that row into closing_site_perms.
        store.set_site_override("https://a.example", SitePermission::Camera, None);
        ui.reconcile_sites_for_render(&store, true);
        assert_eq!(
            ui.closing_site_perms
                .get(&("https://a.example".to_string(), SitePermission::Camera)),
            Some(&PermissionDecision::Block)
        );
        assert!(!ui.closing_sites.contains_key("https://a.example"));

        // Settled-closed cleans up the closing row.
        ui.settled_closed_site_perms
            .borrow_mut()
            .push(("https://a.example".to_string(), SitePermission::Camera));
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.closing_site_perms.is_empty());
    }

    #[test]
    fn sites_list_reconciler_animates_site_zoom_rows_and_zoom_only_cards() {
        let now = Instant::now();
        let mut ui = SitesSettingsUiState::new(now);
        let mut store = SitePermissions::default();
        store.set_site_permission(
            "https://mixed.example",
            SitePermission::Geolocation,
            PermissionDecision::Allow,
        );
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_zoom.is_empty());
        assert!(ui.closing_site_zoom.is_empty());

        // Adding custom zoom on an existing site animates the zoom row in.
        store.set_site_zoom_override("https://mixed.example", Some(125));
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_zoom.contains("https://mixed.example"));

        // Next frame clears entering flag.
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_zoom.is_empty());

        // Resetting zoom on a site that still has permission rules animates the zoom row closed.
        store.clear_site_zoom("https://mixed.example");
        ui.reconcile_sites_for_render(&store, true);
        assert_eq!(
            ui.closing_site_zoom.get("https://mixed.example"),
            Some(&125)
        );
        assert!(!ui.closing_sites.contains_key("https://mixed.example"));

        ui.settled_closed_site_zoom
            .borrow_mut()
            .push("https://mixed.example".to_string());
        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.closing_site_zoom.is_empty());

        // A site that ONLY has custom zoom enters as a new card and collapses cleanly on Ctrl+0 reset.
        store.set_site_zoom_override("https://zoom-only.example", Some(150));
        ui.reconcile_sites_for_render(&store, true);
        assert!(
            ui.entering_site_origins
                .contains("https://zoom-only.example")
        );

        ui.reconcile_sites_for_render(&store, true);
        assert!(ui.entering_site_origins.is_empty());

        store.clear_site_zoom("https://zoom-only.example");
        ui.reconcile_sites_for_render(&store, true);
        let snap = ui
            .closing_sites
            .get("https://zoom-only.example")
            .expect("zoom-only site cleared via reset should animate card collapse");
        assert_eq!(snap.zoom_override, Some(150));
    }
}
