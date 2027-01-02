use crate::engine::WebEngine;
use crate::events::{EngineError, EngineEvent, EngineHostId, ViewportRect};
use raw_window_handle::RawWindowHandle;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use vetra_core::{JsDialogResponse, TabId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StubFindRequest {
    pub tab_id: TabId,
    pub query: String,
    pub forward: bool,
    pub match_case: bool,
    pub find_next: bool,
}

struct StubState {
    viewport: ViewportRect,
    live_tabs: HashMap<TabId, String>,
    muted_tabs: HashSet<TabId>,
    tab_zooms: HashMap<TabId, u16>,
    defer_background_tab_media: bool,
    animations_enabled: bool,
    anonymous_hosts: HashSet<EngineHostId>,
    active: Option<TabId>,
    events: Vec<EngineEvent>,
    reloads: Vec<(TabId, bool)>,
    js_dialog_responses: Vec<(TabId, u64, JsDialogResponse)>,
    find_requests: Vec<StubFindRequest>,
    stop_findings: Vec<(TabId, bool)>,
    standalone_favicon_requests: Vec<(String, Vec<String>)>,
}

impl Default for StubState {
    fn default() -> Self {
        Self {
            viewport: ViewportRect::default(),
            live_tabs: HashMap::new(),
            muted_tabs: HashSet::new(),
            tab_zooms: HashMap::new(),
            defer_background_tab_media: true,
            animations_enabled: true,
            anonymous_hosts: HashSet::new(),
            active: None,
            events: Vec::new(),
            reloads: Vec::new(),
            js_dialog_responses: Vec::new(),
            find_requests: Vec::new(),
            stop_findings: Vec::new(),
            standalone_favicon_requests: Vec::new(),
        }
    }
}

/// Lightweight in-memory stub engine for unit tests and headless UI development
/// when CEF binaries are not present yet.
#[derive(Default)]
pub struct StubEngine {
    state: RefCell<StubState>,
}

impl StubEngine {
    pub fn is_tab_audio_muted(&self, tab_id: TabId) -> bool {
        self.state.borrow().muted_tabs.contains(&tab_id)
    }

    pub fn tab_zoom_percent(&self, tab_id: TabId) -> Option<u16> {
        self.state.borrow().tab_zooms.get(&tab_id).copied()
    }

    pub fn defer_background_tab_media(&self) -> bool {
        self.state.borrow().defer_background_tab_media
    }

    pub fn animations_enabled(&self) -> bool {
        self.state.borrow().animations_enabled
    }

    pub fn is_host_anonymous(&self, host_id: EngineHostId) -> bool {
        self.state.borrow().anonymous_hosts.contains(&host_id)
    }

    pub fn take_reloads(&self) -> Vec<(TabId, bool)> {
        std::mem::take(&mut self.state.borrow_mut().reloads)
    }

    pub fn take_js_dialog_responses(&self) -> Vec<(TabId, u64, JsDialogResponse)> {
        std::mem::take(&mut self.state.borrow_mut().js_dialog_responses)
    }

    pub fn take_find_requests(&self) -> Vec<StubFindRequest> {
        std::mem::take(&mut self.state.borrow_mut().find_requests)
    }

    pub fn take_stop_findings(&self) -> Vec<(TabId, bool)> {
        std::mem::take(&mut self.state.borrow_mut().stop_findings)
    }

    pub fn take_standalone_favicon_requests(&self) -> Vec<(String, Vec<String>)> {
        std::mem::take(&mut self.state.borrow_mut().standalone_favicon_requests)
    }

    pub fn push_event(&self, event: EngineEvent) {
        self.state.borrow_mut().events.push(event);
    }
}

impl WebEngine for StubEngine {
    fn backend_name(&self) -> &'static str {
        "stub"
    }

    fn attach_host(
        &self,
        _handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        self.state.borrow_mut().viewport = viewport;
        Ok(())
    }

    fn detach_host(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        self.state.borrow_mut().anonymous_hosts.remove(&host_id);
        Ok(())
    }

    fn set_host_anonymous(&self, host_id: EngineHostId, anonymous: bool) {
        let mut st = self.state.borrow_mut();
        if anonymous {
            st.anonymous_hosts.insert(host_id);
        } else {
            st.anonymous_hosts.remove(&host_id);
        }
    }

    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .live_tabs
            .entry(tab_id)
            .or_insert_with(|| initial_url.to_string());
        Ok(())
    }

    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        self.state.borrow_mut().active = tab_id;
        Ok(())
    }

    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
        self.state.borrow_mut().viewport = rect;
        Ok(())
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.live_tabs.insert(tab_id, url.to_string());
        st.events.push(EngineEvent::UrlChanged {
            tab_id,
            url: url.to_string(),
        });
        st.events.push(EngineEvent::TitleChanged {
            tab_id,
            title: format!("{url} [stub]"),
        });
        Ok(())
    }

    fn go_back(&self, _tab_id: TabId) -> Result<(), EngineError> {
        Ok(())
    }

    fn go_forward(&self, _tab_id: TabId) -> Result<(), EngineError> {
        Ok(())
    }

    fn reload(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.state.borrow_mut().reloads.push((tab_id, false));
        Ok(())
    }

    fn reload_ignore_cache(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.state.borrow_mut().reloads.push((tab_id, true));
        Ok(())
    }

    fn request_history(&self, tab_id: TabId) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .events
            .push(EngineEvent::HistoryEntriesReceived {
                tab_id,
                back: Vec::new(),
                current: None,
                forward: Vec::new(),
            });
        Ok(())
    }

    fn unload_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.live_tabs.remove(&tab_id);
        st.tab_zooms.remove(&tab_id);
        Ok(())
    }

    fn request_close_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.live_tabs.remove(&tab_id);
        st.tab_zooms.remove(&tab_id);
        st.events.push(EngineEvent::TabCloseApproved { tab_id });
        Ok(())
    }

    fn respond_js_dialog(
        &self,
        tab_id: TabId,
        request_id: u64,
        response: JsDialogResponse,
    ) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .js_dialog_responses
            .push((tab_id, request_id, response));
        Ok(())
    }

    fn set_tab_audio_muted(&self, tab_id: TabId, muted: bool) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        if muted {
            st.muted_tabs.insert(tab_id);
        } else {
            st.muted_tabs.remove(&tab_id);
        }
        Ok(())
    }

    fn set_tab_zoom(&self, tab_id: TabId, zoom_percent: u16) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .tab_zooms
            .insert(tab_id, vetra_core::clamp_page_zoom_percent(zoom_percent));
        Ok(())
    }

    fn find_in_page(
        &self,
        tab_id: TabId,
        query: &str,
        forward: bool,
        match_case: bool,
        find_next: bool,
    ) -> Result<(), EngineError> {
        self.state.borrow_mut().find_requests.push(StubFindRequest {
            tab_id,
            query: query.to_string(),
            forward,
            match_case,
            find_next,
        });
        Ok(())
    }

    fn stop_finding(&self, tab_id: TabId, clear_selection: bool) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .stop_findings
            .push((tab_id, clear_selection));
        Ok(())
    }

    fn set_defer_background_tab_media(&self, enabled: bool) {
        self.state.borrow_mut().defer_background_tab_media = enabled;
    }

    fn set_animations_enabled(&self, enabled: bool) {
        self.state.borrow_mut().animations_enabled = enabled;
    }

    fn fetch_standalone_favicon_for(
        &self,
        _host_id: EngineHostId,
        cache_url: &str,
        candidate_urls: &[&str],
    ) -> Result<(), EngineError> {
        self.state.borrow_mut().standalone_favicon_requests.push((
            cache_url.to_string(),
            candidate_urls.iter().map(|s| (*s).to_string()).collect(),
        ));
        Ok(())
    }

    fn request_site_cookies_count(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        if let Some(origin) = vetra_core::url_origin_key(url) {
            self.state
                .borrow_mut()
                .events
                .push(EngineEvent::SiteCookiesCountReceived {
                    tab_id,
                    origin,
                    count: 0,
                });
        }
        Ok(())
    }

    fn clear_site_data(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        if let Some(origin) = vetra_core::url_origin_key(url) {
            self.state
                .borrow_mut()
                .events
                .push(EngineEvent::SiteDataCleared {
                    tab_id,
                    origin,
                    deleted_cookies: 0,
                });
        }
        Ok(())
    }

    fn tick(&self) {}

    fn drain_events(&self) -> Vec<EngineEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    fn shutdown(&self) {
        let mut st = self.state.borrow_mut();
        st.live_tabs.clear();
        st.muted_tabs.clear();
        st.tab_zooms.clear();
        st.anonymous_hosts.clear();
        st.reloads.clear();
        st.js_dialog_responses.clear();
        st.find_requests.clear();
        st.stop_findings.clear();
        st.standalone_favicon_requests.clear();
    }
}
