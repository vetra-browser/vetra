use crate::engine::WebEngine;
use crate::events::{EngineError, EngineEvent, EngineHostId, ViewportRect};
use raw_window_handle::RawWindowHandle;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use vetra_core::{ExtensionActionState, ExtensionInfo, JsDialogResponse, TabId};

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
    extensions_bridge_available: bool,
    extensions: Vec<ExtensionInfo>,
    extension_actions: HashMap<Option<TabId>, Vec<ExtensionActionState>>,
    extension_icons: HashMap<String, Vec<u8>>,
    clicked_extension_actions: Vec<(Option<TabId>, String)>,
    reloaded_extensions: Vec<String>,
    opened_extension_popups: Vec<String>,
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
            extensions_bridge_available: true,
            extensions: Vec::new(),
            extension_actions: HashMap::new(),
            extension_icons: HashMap::new(),
            clicked_extension_actions: Vec::new(),
            reloaded_extensions: Vec::new(),
            opened_extension_popups: Vec::new(),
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

    pub fn set_extensions_bridge_available(&self, available: bool) {
        self.state.borrow_mut().extensions_bridge_available = available;
    }

    pub fn seed_extensions(&self, extensions: Vec<ExtensionInfo>) {
        let mut st = self.state.borrow_mut();
        st.extensions.clone_from(&extensions);
        let bridge_available = st.extensions_bridge_available;
        st.events.push(EngineEvent::ExtensionsListUpdated {
            extensions,
            bridge_available,
        });
    }

    pub fn seed_extension_actions(
        &self,
        tab_id: Option<TabId>,
        actions: Vec<ExtensionActionState>,
    ) {
        let mut st = self.state.borrow_mut();
        st.extension_actions.insert(tab_id, actions.clone());
        st.events
            .push(EngineEvent::ExtensionActionsUpdated { tab_id, actions });
    }

    pub fn seed_extension_icon(&self, extension_id: impl Into<String>, png_bytes: Vec<u8>) {
        self.state
            .borrow_mut()
            .extension_icons
            .insert(extension_id.into(), png_bytes);
    }

    pub fn take_clicked_extension_actions(&self) -> Vec<(Option<TabId>, String)> {
        std::mem::take(&mut self.state.borrow_mut().clicked_extension_actions)
    }

    pub fn take_reloaded_extensions(&self) -> Vec<String> {
        std::mem::take(&mut self.state.borrow_mut().reloaded_extensions)
    }

    pub fn take_opened_extension_popups(&self) -> Vec<String> {
        std::mem::take(&mut self.state.borrow_mut().opened_extension_popups)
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

    fn extensions_bridge_available(&self) -> bool {
        self.state.borrow().extensions_bridge_available
    }

    fn refresh_extensions(&self) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        let extensions = st.extensions.clone();
        let bridge_available = st.extensions_bridge_available;
        st.events.push(EngineEvent::ExtensionsListUpdated {
            extensions,
            bridge_available,
        });
        Ok(())
    }

    fn refresh_extension_actions(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        let actions = st
            .extension_actions
            .get(&tab_id)
            .or_else(|| st.extension_actions.get(&None))
            .cloned()
            .unwrap_or_default();
        st.events
            .push(EngineEvent::ExtensionActionsUpdated { tab_id, actions });
        Ok(())
    }

    fn request_extension_icon(
        &self,
        extension_id: &str,
        tab_id: Option<TabId>,
    ) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        if let Some(png_bytes) = st.extension_icons.get(extension_id).cloned() {
            st.events.push(EngineEvent::ExtensionIconUpdated {
                extension_id: extension_id.to_string(),
                tab_id,
                png_bytes,
            });
        }
        Ok(())
    }

    fn load_unpacked_extension(&self, path: &Path) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Unpacked Extension")
            .to_string();
        let id = format!("stub-unpacked-{}", st.extensions.len() + 1);
        st.extensions.push(ExtensionInfo {
            id: id.clone(),
            name,
            version: "1.0.0".to_string(),
            description: String::new(),
            enabled: true,
            terminated: false,
            is_unpacked: true,
            has_action: true,
            incognito_enabled: false,
            options_url: String::new(),
            install_path: path.to_string_lossy().into_owned(),
        });
        let extensions = st.extensions.clone();
        let bridge_available = st.extensions_bridge_available;
        st.events.push(EngineEvent::ExtensionInstallCompleted {
            ok: true,
            extension_id: Some(id),
            error: None,
        });
        st.events.push(EngineEvent::ExtensionsListUpdated {
            extensions,
            bridge_available,
        });
        Ok(())
    }

    fn install_crx_extension(&self, path: &Path) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("CRX Extension")
            .to_string();
        let id = format!("stub-crx-{}", st.extensions.len() + 1);
        st.extensions.push(ExtensionInfo {
            id: id.clone(),
            name,
            version: "1.0.0".to_string(),
            description: String::new(),
            enabled: true,
            terminated: false,
            is_unpacked: false,
            has_action: true,
            incognito_enabled: false,
            options_url: String::new(),
            install_path: path.to_string_lossy().into_owned(),
        });
        let extensions = st.extensions.clone();
        let bridge_available = st.extensions_bridge_available;
        st.events.push(EngineEvent::ExtensionInstallCompleted {
            ok: true,
            extension_id: Some(id),
            error: None,
        });
        st.events.push(EngineEvent::ExtensionsListUpdated {
            extensions,
            bridge_available,
        });
        Ok(())
    }

    fn set_extension_enabled(&self, extension_id: &str, enabled: bool) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        if let Some(ext) = st.extensions.iter_mut().find(|e| e.id == extension_id) {
            ext.enabled = enabled;
        }
        let extensions = st.extensions.clone();
        let bridge_available = st.extensions_bridge_available;
        st.events.push(EngineEvent::ExtensionsListUpdated {
            extensions,
            bridge_available,
        });
        Ok(())
    }

    fn reload_extension(&self, extension_id: &str) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .reloaded_extensions
            .push(extension_id.to_string());
        Ok(())
    }

    fn uninstall_extension(&self, extension_id: &str) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.extensions.retain(|e| e.id != extension_id);
        for actions in st.extension_actions.values_mut() {
            actions.retain(|a| a.extension_id != extension_id);
        }
        let extensions = st.extensions.clone();
        let bridge_available = st.extensions_bridge_available;
        st.events.push(EngineEvent::ExtensionsListUpdated {
            extensions,
            bridge_available,
        });
        Ok(())
    }

    fn set_extension_incognito_enabled(
        &self,
        extension_id: &str,
        enabled: bool,
    ) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        if let Some(ext) = st.extensions.iter_mut().find(|e| e.id == extension_id) {
            ext.incognito_enabled = enabled;
        }
        let extensions = st.extensions.clone();
        let bridge_available = st.extensions_bridge_available;
        st.events.push(EngineEvent::ExtensionsListUpdated {
            extensions,
            bridge_available,
        });
        Ok(())
    }

    fn click_extension_action(
        &self,
        tab_id: Option<TabId>,
        extension_id: &str,
    ) -> Result<(), EngineError> {
        let mut st = self.state.borrow_mut();
        st.clicked_extension_actions
            .push((tab_id, extension_id.to_string()));
        let popup_url = st
            .extension_actions
            .get(&tab_id)
            .or_else(|| st.extension_actions.get(&None))
            .and_then(|list| list.iter().find(|a| a.extension_id == extension_id))
            .map_or_default(|a| a.popup_url.clone());
        if !popup_url.is_empty() {
            st.events.push(EngineEvent::ExtensionActionPopupRequested {
                extension_id: extension_id.to_string(),
                tab_id,
                popup_url,
            });
        }
        Ok(())
    }

    fn open_extension_popup(
        &self,
        _parent_handle: RawWindowHandle,
        _rect: ViewportRect,
        popup_url: &str,
    ) -> Result<(), EngineError> {
        self.state
            .borrow_mut()
            .opened_extension_popups
            .push(popup_url.to_string());
        Ok(())
    }

    fn close_extension_popup(&self) -> Result<(), EngineError> {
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
