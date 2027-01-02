use gpui::{App, Context};
use std::time::Instant;
use vetra_core::{
    InternalPage, TabHistoryDeltaPlan, TabId, TabLifecycle, TabUrlNavPlan,
    normalize_url_with_search_engines,
};

use crate::window::{PendingSettingsLeaveAction, VetraWindow, address_bar_text_for_tab};

impl VetraWindow {
    pub(in crate::window) fn navigate_tab_normalized(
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

        if is_selected {
            self.refresh_extension_actions_for_active_tab();
        }
        if is_selected
            && !self.address.focused
            && let Some(tab) = self.state.active_tab()
        {
            self.address.input.set_text(address_bar_text_for_tab(tab));
        }
    }

    pub(in crate::window) fn step_tab_history(
        &mut self,
        tab_id: TabId,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::window) fn step_tab_history_unchecked(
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

        if is_selected {
            self.refresh_extension_actions_for_active_tab();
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

    pub(in crate::window) fn navigate_active(&mut self, raw_input: &str, cx: &mut Context<Self>) {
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
}
