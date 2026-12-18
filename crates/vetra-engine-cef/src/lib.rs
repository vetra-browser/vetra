use cef::args::Args;
use cef::rc::Rc;
use cef::{
    App, Browser, BrowserSettings, CefString, Client, CommandLine, DisplayHandler, Frame, ImplApp,
    ImplBrowser, ImplBrowserHost, ImplClient, ImplCommandLine, ImplDisplayHandler, ImplFrame,
    ImplLifeSpanHandler, ImplLoadHandler, LifeSpanHandler, LoadHandler, Rect, RuntimeStyle,
    Settings, WindowInfo, WrapApp, WrapClient, WrapDisplayHandler, WrapLifeSpanHandler,
    WrapLoadHandler, api_hash, browser_host_create_browser, do_message_loop_work, execute_process,
    initialize, shutdown, wrap_app, wrap_client, wrap_display_handler, wrap_life_span_handler,
    wrap_load_handler,
};
use raw_window_handle::RawWindowHandle;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tracing::{info, warn};
use vetra_core::TabId;
use vetra_engine::{EngineError, EngineEvent, ViewportRect, WebEngine};

#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOP, IsWindow, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SetWindowPos, ShowWindow,
};

wrap_app! {
    struct VetraApp;

    impl App {
        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            if let Some(cmd) = command_line {
                cmd.append_switch(Some(&CefString::from("disable-extensions")));
                cmd.append_switch(Some(&CefString::from(
                    "disable-component-extensions-with-background-pages",
                )));
                cmd.append_switch(Some(&CefString::from("disable-default-apps")));
            }
        }
    }
}

/// Must be called at the very start of `main()` before creating any UI.
/// If this process was launched by CEF as a renderer/GPU/utility subprocess,
/// returns `Some(exit_code)` and the caller must exit immediately.
pub fn try_execute_subprocess() -> Option<i32> {
    let _ = api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let mut app = VetraApp::new();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if code >= 0 { Some(code) } else { None }
}

enum EngineOp {
    EnsureTabLoaded { tab_id: TabId, initial_url: String },
    SyncWindows,
    FocusHost,
    Navigate { tab_id: TabId, url: String },
    GoBack { tab_id: TabId },
    GoForward { tab_id: TabId },
    Reload { tab_id: TabId },
    DiscardTab { tab_id: TabId },
}

struct SharedState {
    browsers: HashMap<TabId, Browser>,
    pending_creates: HashSet<TabId>,
    active_tab: Option<TabId>,
    viewport: ViewportRect,
    events: Vec<EngineEvent>,
    pending_ops: Vec<EngineOp>,
    #[cfg(target_os = "windows")]
    pending_destroy_hwnds: Vec<usize>,
}

wrap_life_span_handler! {
    struct VetraLifeSpanHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let mut state = self.shared.lock().expect("cef state lock");
            let was_expected = state.pending_creates.remove(&self.tab_id);
            state.browsers.insert(self.tab_id, browser.clone());
            if was_expected {
                state.pending_ops.push(EngineOp::SyncWindows);
            } else {
                // Tab was discarded/closed before creation completed; close it cleanly on next tick.
                state.pending_ops.push(EngineOp::DiscardTab { tab_id: self.tab_id });
            }
        }

        fn do_close(&self, browser: Option<&mut Browser>) -> ::std::os::raw::c_int {
            #[cfg(target_os = "windows")]
            {
                // For a child HWND inside a multi-tab host window, returning 0 causes CEF to
                // send WM_CLOSE to the top-level GPUI parent window. Instead, return 1 to cancel
                // the default parent close and destroy only this tab's child HWND on the next tick.
                if let Some(hwnd) = browser
                    .and_then(|b| b.host())
                    .map(|h| h.window_handle().0 as usize)
                    && hwnd != 0
                {
                    let mut state = self.shared.lock().expect("cef state lock");
                    state.pending_destroy_hwnds.push(hwnd);
                }
                1
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = browser;
                0
            }
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            let mut state = self.shared.lock().expect("cef state lock");
            state.browsers.remove(&self.tab_id);
            state.pending_creates.remove(&self.tab_id);
        }
    }
}

wrap_display_handler! {
    struct VetraDisplayHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
    }

    impl DisplayHandler {
        fn on_address_change(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if let Some(url) = url {
                let url_str = url.to_string();
                let mut state = self.shared.lock().expect("cef state lock");
                state.events.push(EngineEvent::UrlChanged {
                    tab_id: self.tab_id,
                    url: url_str,
                });
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let Some(title) = title {
                let title_str = title.to_string();
                let mut state = self.shared.lock().expect("cef state lock");
                state.events.push(EngineEvent::TitleChanged {
                    tab_id: self.tab_id,
                    title: title_str,
                });
            }
        }
    }
}

wrap_load_handler! {
    struct VetraLoadHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            let mut state = self.shared.lock().expect("cef state lock");
            state.events.push(EngineEvent::LoadingStateChanged {
                tab_id: self.tab_id,
                is_loading: is_loading != 0,
                can_go_back: can_go_back != 0,
                can_go_forward: can_go_forward != 0,
            });
        }
    }
}

wrap_client! {
    struct VetraClient {
        life_span: LifeSpanHandler,
        display: DisplayHandler,
        load: LoadHandler,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.life_span.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.display.clone())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.load.clone())
        }
    }
}

pub struct CefEngine {
    initialized: AtomicBool,
    host_handle: Cell<Option<RawWindowHandle>>,
    shared: Arc<Mutex<SharedState>>,
}

impl CefEngine {
    pub fn new(cache_dir: Option<&std::path::Path>) -> Result<Self, EngineError> {
        let _ = api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
        let args = Args::new();
        let mut settings = Settings {
            no_sandbox: 1,
            external_message_pump: 1,
            multi_threaded_message_loop: 0,
            ..Default::default()
        };

        if let Some(dir) = cache_dir {
            let _ = std::fs::create_dir_all(dir);
            let path_str = dir.to_string_lossy();
            settings.root_cache_path = CefString::from(path_str.as_ref());
        }

        let mut app = VetraApp::new();
        let ok = initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(&mut app),
            std::ptr::null_mut(),
        );
        if ok == 0 {
            return Err(EngineError::Init(
                "cef::initialize returned 0 (check CEF binaries/resources in PATH or target dir)"
                    .into(),
            ));
        }

        info!("CEF initialized (external message pump, native child window mode)");

        Ok(Self {
            initialized: AtomicBool::new(true),
            host_handle: Cell::new(None),
            shared: Arc::new(Mutex::new(SharedState {
                browsers: HashMap::new(),
                pending_creates: HashSet::new(),
                active_tab: None,
                viewport: ViewportRect::default(),
                events: Vec::new(),
                pending_ops: Vec::new(),
                #[cfg(target_os = "windows")]
                pending_destroy_hwnds: Vec::new(),
            })),
        })
    }

    fn parent_cef_handle(&self) -> Result<cef::sys::cef_window_handle_t, EngineError> {
        let handle = self
            .host_handle
            .get()
            .ok_or(EngineError::UnsupportedHandle)?;
        match handle {
            #[cfg(target_os = "windows")]
            RawWindowHandle::Win32(win32) => {
                Ok(cef::sys::HWND(win32.hwnd.get() as *mut cef::sys::HWND__))
            }
            _ => Err(EngineError::UnsupportedHandle),
        }
    }

    fn sync_windows_now(&self) {
        let (viewport, active, snapshot): (ViewportRect, Option<TabId>, Vec<(TabId, Browser)>) = {
            let state = self.shared.lock().expect("cef state lock");
            let list = state
                .browsers
                .iter()
                .map(|(&id, b)| (id, b.clone()))
                .collect();
            (state.viewport, state.active_tab, list)
        };
        for (id, browser) in snapshot {
            apply_browser_window_state(&browser, viewport, Some(id) == active);
        }
    }

    fn create_browser_now(&self, tab_id: TabId, initial_url: &str) {
        let viewport = {
            let state = self.shared.lock().expect("cef state lock");
            if state.browsers.contains_key(&tab_id) || !state.pending_creates.contains(&tab_id) {
                return;
            }
            state.viewport
        };

        let Ok(parent) = self.parent_cef_handle() else {
            warn!(
                ?tab_id,
                "Cannot create CEF browser before host window is attached"
            );
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_creates.remove(&tab_id);
            return;
        };

        let rect = Rect {
            x: viewport.x,
            y: viewport.y,
            width: viewport.width.max(1) as i32,
            height: viewport.height.max(1) as i32,
        };

        let mut window_info = WindowInfo::default().set_as_child(parent, &rect);
        window_info.runtime_style = RuntimeStyle::ALLOY;
        let life_span = VetraLifeSpanHandler::new(tab_id, self.shared.clone());
        let display = VetraDisplayHandler::new(tab_id, self.shared.clone());
        let load = VetraLoadHandler::new(tab_id, self.shared.clone());
        let mut client = VetraClient::new(life_span, display, load);
        let url = CefString::from(initial_url);
        let browser_settings = BrowserSettings::default();

        let created = browser_host_create_browser(
            Some(&window_info),
            Some(&mut client),
            Some(&url),
            Some(&browser_settings),
            None,
            None,
        );
        if created == 0 {
            warn!(?tab_id, "browser_host_create_browser returned 0");
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_creates.remove(&tab_id);
        }
    }

    fn discard_tab_now(&self, tab_id: TabId) {
        let browser = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_creates.remove(&tab_id);
            state.browsers.remove(&tab_id)
        };
        if let Some(browser) = browser {
            apply_browser_window_state(&browser, ViewportRect::default(), false);
            if let Some(host) = browser.host() {
                info!(?tab_id, "Discarding tab: closing CEF browser host");
                host.close_browser(1);
            }
        }
    }

    fn flush_pending_ops(&self) {
        let ops = {
            let mut state = self.shared.lock().expect("cef state lock");
            std::mem::take(&mut state.pending_ops)
        };
        if ops.is_empty() {
            return;
        }
        let mut needs_sync = false;
        for op in ops {
            match op {
                EngineOp::EnsureTabLoaded {
                    tab_id,
                    initial_url,
                } => {
                    self.create_browser_now(tab_id, &initial_url);
                }
                EngineOp::SyncWindows => {
                    needs_sync = true;
                }
                EngineOp::FocusHost =>
                {
                    #[cfg(target_os = "windows")]
                    if let Ok(parent) = self.parent_cef_handle() {
                        let hwnd = parent.0 as windows_sys::Win32::Foundation::HWND;
                        if !hwnd.is_null() {
                            unsafe {
                                if IsWindow(hwnd) != 0 {
                                    SetFocus(hwnd);
                                }
                            }
                        }
                    }
                }
                EngineOp::Navigate { tab_id, url } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser
                        && let Some(frame) = browser.main_frame()
                    {
                        let cef_url = CefString::from(url.as_str());
                        frame.load_url(Some(&cef_url));
                    }
                }
                EngineOp::GoBack { tab_id } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        browser.go_back();
                    }
                }
                EngineOp::GoForward { tab_id } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        browser.go_forward();
                    }
                }
                EngineOp::Reload { tab_id } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        browser.reload();
                    }
                }
                EngineOp::DiscardTab { tab_id } => {
                    self.discard_tab_now(tab_id);
                }
            }
        }
        if needs_sync {
            self.sync_windows_now();
        }
    }

    fn flush_pending_destroys(&self) {
        #[cfg(target_os = "windows")]
        {
            let hwnds = {
                let mut state = self.shared.lock().expect("cef state lock");
                std::mem::take(&mut state.pending_destroy_hwnds)
            };
            for raw in hwnds {
                let hwnd = raw as windows_sys::Win32::Foundation::HWND;
                if !hwnd.is_null() {
                    unsafe {
                        if IsWindow(hwnd) != 0 {
                            ShowWindow(hwnd, SW_HIDE);
                            DestroyWindow(hwnd);
                        }
                    }
                }
            }
        }
    }
}

impl WebEngine for CefEngine {
    fn backend_name(&self) -> &'static str {
        "cef"
    }

    fn attach_host(
        &self,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        self.host_handle.set(Some(handle));
        self.set_viewport(viewport)
    }

    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        if state.browsers.contains_key(&tab_id) || !state.pending_creates.insert(tab_id) {
            return Ok(());
        }
        state.pending_ops.push(EngineOp::EnsureTabLoaded {
            tab_id,
            initial_url: initial_url.to_string(),
        });
        Ok(())
    }

    fn set_active_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.active_tab = Some(tab_id);
        state.pending_ops.push(EngineOp::SyncWindows);
        Ok(())
    }

    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        if state.viewport == rect {
            return Ok(());
        }
        state.viewport = rect;
        state.pending_ops.push(EngineOp::SyncWindows);
        Ok(())
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.pending_ops.push(EngineOp::Navigate {
            tab_id,
            url: url.to_string(),
        });
        Ok(())
    }

    fn go_back(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.pending_ops.push(EngineOp::GoBack { tab_id });
        Ok(())
    }

    fn go_forward(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.pending_ops.push(EngineOp::GoForward { tab_id });
        Ok(())
    }

    fn reload(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.pending_ops.push(EngineOp::Reload { tab_id });
        Ok(())
    }

    fn discard_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.pending_creates.remove(&tab_id);
        state.pending_ops.push(EngineOp::DiscardTab { tab_id });
        Ok(())
    }

    fn focus_host(&self) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.pending_ops.push(EngineOp::FocusHost);
        Ok(())
    }

    fn tick(&self) {
        if !self.initialized.load(Ordering::Acquire) {
            return;
        }
        self.flush_pending_ops();
        self.flush_pending_destroys();
        do_message_loop_work();
        self.flush_pending_destroys();
    }

    fn drain_events(&self) -> Vec<EngineEvent> {
        let mut state = self.shared.lock().expect("cef state lock");
        std::mem::take(&mut state.events)
    }

    fn shutdown(&self) {
        if !self.initialized.swap(false, Ordering::AcqRel) {
            return;
        }
        info!("Shutting down CEF engine");
        let browsers: Vec<Browser> = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_ops.clear();
            state.pending_creates.clear();
            state.browsers.values().cloned().collect()
        };
        for browser in browsers {
            if let Some(host) = browser.host() {
                host.close_browser(1);
            }
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            self.flush_pending_destroys();
            do_message_loop_work();
            let remaining = self.shared.lock().expect("cef state lock").browsers.len();
            if remaining == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.flush_pending_destroys();
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state.browsers.clear();
        }
        shutdown();
        info!("CEF engine shutdown complete");
    }
}

impl Drop for CefEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn apply_browser_window_state(browser: &Browser, rect: ViewportRect, visible: bool) {
    let Some(host) = browser.host() else {
        return;
    };
    #[cfg(target_os = "windows")]
    {
        let hwnd = host.window_handle().0 as windows_sys::Win32::Foundation::HWND;
        if hwnd.is_null() {
            return;
        }
        unsafe {
            if IsWindow(hwnd) == 0 {
                return;
            }
            if visible {
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    rect.x,
                    rect.y,
                    rect.width.max(1) as i32,
                    rect.height.max(1) as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                ShowWindow(hwnd, SW_SHOW);
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (host, rect, visible);
    }
}
