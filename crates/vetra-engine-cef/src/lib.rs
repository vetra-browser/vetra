use cef::args::Args;
use cef::rc::Rc;
use cef::{
    App, Browser, BrowserSettings, CefString, CefStringList, Client, CommandLine, DisplayHandler,
    DownloadImageCallback, Frame, Image, ImplApp, ImplBinaryValue, ImplBrowser, ImplBrowserHost,
    ImplClient, ImplCommandLine, ImplDisplayHandler, ImplDownloadImageCallback, ImplFrame,
    ImplImage, ImplKeyboardHandler, ImplLifeSpanHandler, ImplLoadHandler, KeyEvent, KeyEventType,
    KeyboardHandler, LifeSpanHandler, LoadHandler, Rect, RuntimeStyle, Settings, WindowInfo,
    WrapApp, WrapClient, WrapDisplayHandler, WrapDownloadImageCallback, WrapKeyboardHandler,
    WrapLifeSpanHandler, WrapLoadHandler, api_hash, browser_host_create_browser,
    do_message_loop_work, execute_process, initialize, shutdown, wrap_app, wrap_client,
    wrap_display_handler, wrap_download_image_callback, wrap_keyboard_handler,
    wrap_life_span_handler, wrap_load_handler,
};
use raw_window_handle::RawWindowHandle;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use tracing::{info, warn};
use vetra_core::TabId;
use vetra_engine::{EngineError, EngineEvent, ViewportRect, WebEngine};

#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOP, IsWindow, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER,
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
    shutting_down: bool,
    browsers: HashMap<TabId, Browser>,
    pending_creates: HashSet<TabId>,
    pending_navigations: HashMap<TabId, String>,
    favicon_generations: HashMap<TabId, u64>,
    intercepted_shortcuts: HashSet<String>,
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
            let deferred_url = state.pending_navigations.remove(&self.tab_id);
            state.browsers.insert(self.tab_id, browser.clone());
            if was_expected {
                state.pending_ops.push(EngineOp::SyncWindows);
                if let Some(url) = deferred_url {
                    state.pending_ops.push(EngineOp::Navigate {
                        tab_id: self.tab_id,
                        url,
                    });
                }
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
            state.pending_navigations.remove(&self.tab_id);
            state.favicon_generations.remove(&self.tab_id);
        }
    }
}

const FAVICON_MAX_DOWNLOAD_SIZE_PX: u32 = 32;

/// Reads all strings from a borrowed `&mut CefStringList` without calling `CefStringList::clone()`.
///
/// Note: in `cef 158.1`, `CefStringList::clone()` downgrades `BorrowedMut` to `Borrowed`, and
/// `CefStringList::into_iter()` returns an empty iterator for `Borrowed` lists because it converts
/// via `From<&mut CefStringList> for *mut _cef_string_list_t`. Re-wrapping the raw `*mut` pointer
/// preserves `BorrowedMut` (with a no-op `Drop`) so every URL is read cleanly.
fn collect_cef_string_list(list: &mut CefStringList) -> Vec<String> {
    let raw: *mut cef::sys::_cef_string_list_t = list.into();
    if raw.is_null() {
        return Vec::new();
    }
    CefStringList::from(raw).into_iter().collect()
}

fn normalize_favicon_candidates(urls: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in urls {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn extract_png_from_cef_image(image: &mut Image) -> Option<Vec<u8>> {
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let mut pixel_w = 0;
    let mut pixel_h = 0;
    let bin = image
        .as_png(2.0, 1, Some(&mut pixel_w), Some(&mut pixel_h))
        .or_else(|| image.as_png(1.0, 1, Some(&mut pixel_w), Some(&mut pixel_h)))?;
    let size = bin.size();
    if size == 0 {
        return None;
    }
    let mut bytes = vec![0u8; size];
    let copied = bin.data(Some(&mut bytes), 0);
    if copied == 0 {
        return None;
    }
    bytes.truncate(copied);
    Some(bytes)
}

fn record_downloaded_favicon(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    generation: u64,
    png_bytes: Vec<u8>,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if state.shutting_down {
        return false;
    }
    if state.favicon_generations.get(&tab_id) != Some(&generation) {
        return false;
    }
    if !state.browsers.contains_key(&tab_id) && !state.pending_creates.contains(&tab_id) {
        return false;
    }
    state.events.push(EngineEvent::FaviconChanged {
        tab_id,
        png_bytes: Some(png_bytes),
    });
    true
}

fn start_next_favicon_download(
    browser: Option<&mut Browser>,
    tab_id: TabId,
    generation: u64,
    mut candidates: Vec<String>,
    shared: Weak<Mutex<SharedState>>,
) {
    if candidates.is_empty() {
        return;
    }
    let Some(host) = browser.and_then(|b| b.host()) else {
        return;
    };
    let next_url = candidates.remove(0);
    let cef_url = CefString::from(next_url.as_str());
    let mut callback = VetraFaviconDownloadCallback::new(tab_id, generation, candidates, shared);
    host.download_image(
        Some(&cef_url),
        1,
        FAVICON_MAX_DOWNLOAD_SIZE_PX,
        0,
        Some(&mut callback),
    );
}

wrap_download_image_callback! {
    struct VetraFaviconDownloadCallback {
        tab_id: TabId,
        generation: u64,
        remaining_urls: Vec<String>,
        shared: Weak<Mutex<SharedState>>,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            _http_status_code: ::std::os::raw::c_int,
            image: Option<&mut Image>,
        ) {
            let Some(shared) = self.shared.upgrade() else {
                return;
            };
            if let Some(png_bytes) = image.and_then(extract_png_from_cef_image) {
                let _ = record_downloaded_favicon(
                    &shared,
                    self.tab_id,
                    self.generation,
                    png_bytes,
                );
                return;
            }
            if self.remaining_urls.is_empty() {
                return;
            }
            let mut browser = {
                let state = shared.lock().expect("cef state lock");
                if state.shutting_down
                    || state.favicon_generations.get(&self.tab_id) != Some(&self.generation)
                {
                    return;
                }
                state.browsers.get(&self.tab_id).cloned()
            };
            start_next_favicon_download(
                browser.as_mut(),
                self.tab_id,
                self.generation,
                self.remaining_urls.clone(),
                Arc::downgrade(&shared),
            );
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

        fn on_favicon_urlchange(
            &self,
            browser: Option<&mut Browser>,
            icon_urls: Option<&mut CefStringList>,
        ) {
            let candidates = icon_urls
                .map(|list| normalize_favicon_candidates(collect_cef_string_list(list)))
                .unwrap_or_default();
            if candidates.is_empty() {
                return;
            }
            let generation = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down || !state.browsers.contains_key(&self.tab_id) {
                    return;
                }
                let entry = state.favicon_generations.entry(self.tab_id).or_insert(0);
                *entry = entry.wrapping_add(1);
                *entry
            };
            start_next_favicon_download(
                browser,
                self.tab_id,
                generation,
                candidates,
                Arc::downgrade(&self.shared),
            );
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

wrap_keyboard_handler! {
    struct VetraKeyboardHandler {
        shared: Arc<Mutex<SharedState>>,
    }

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut cef::sys::MSG>,
            _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let Some(event) = event else {
                return 0;
            };
            handle_pre_key_event(&self.shared, event)
        }
    }
}

wrap_client! {
    struct VetraClient {
        life_span: LifeSpanHandler,
        display: DisplayHandler,
        load: LoadHandler,
        keyboard: KeyboardHandler,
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

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(self.keyboard.clone())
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
                shutting_down: false,
                browsers: HashMap::new(),
                pending_creates: HashSet::new(),
                pending_navigations: HashMap::new(),
                favicon_generations: HashMap::new(),
                intercepted_shortcuts: HashSet::new(),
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
        let keyboard = VetraKeyboardHandler::new(self.shared.clone());
        let mut client = VetraClient::new(life_span, display, load, keyboard);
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
            state.pending_navigations.remove(&tab_id);
            state.favicon_generations.remove(&tab_id);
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
                    let browser = {
                        let mut state = self.shared.lock().expect("cef state lock");
                        if let Some(b) = state.browsers.get(&tab_id).cloned() {
                            Some(b)
                        } else {
                            if state.pending_creates.contains(&tab_id) {
                                state.pending_navigations.insert(tab_id, url.clone());
                            }
                            None
                        }
                    };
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

    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.active_tab = tab_id;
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
        state.pending_navigations.remove(&tab_id);
        state.pending_ops.push(EngineOp::DiscardTab { tab_id });
        Ok(())
    }

    fn focus_host(&self) -> Result<(), EngineError> {
        let mut state = self.shared.lock().expect("cef state lock");
        state.pending_ops.push(EngineOp::FocusHost);
        Ok(())
    }

    fn set_intercepted_shortcuts(&self, shortcuts: &[String]) -> Result<(), EngineError> {
        let normalized: HashSet<String> = shortcuts
            .iter()
            .filter_map(|s| vetra_core::normalize_shortcut(s))
            .collect();
        let mut state = self.shared.lock().expect("cef state lock");
        state.intercepted_shortcuts = normalized;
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
            state.shutting_down = true;
            state.pending_ops.clear();
            state.pending_creates.clear();
            state.pending_navigations.clear();
            state.favicon_generations.clear();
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
                ShowWindow(hwnd, SW_SHOWNA);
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

fn vk_to_key_name(vk: i32) -> Option<&'static str> {
    match vk {
        0x41 => Some("a"),
        0x42 => Some("b"),
        0x43 => Some("c"),
        0x44 => Some("d"),
        0x45 => Some("e"),
        0x46 => Some("f"),
        0x47 => Some("g"),
        0x48 => Some("h"),
        0x49 => Some("i"),
        0x4A => Some("j"),
        0x4B => Some("k"),
        0x4C => Some("l"),
        0x4D => Some("m"),
        0x4E => Some("n"),
        0x4F => Some("o"),
        0x50 => Some("p"),
        0x51 => Some("q"),
        0x52 => Some("r"),
        0x53 => Some("s"),
        0x54 => Some("t"),
        0x55 => Some("u"),
        0x56 => Some("v"),
        0x57 => Some("w"),
        0x58 => Some("x"),
        0x59 => Some("y"),
        0x5A => Some("z"),
        0x30 => Some("0"),
        0x31 => Some("1"),
        0x32 => Some("2"),
        0x33 => Some("3"),
        0x34 => Some("4"),
        0x35 => Some("5"),
        0x36 => Some("6"),
        0x37 => Some("7"),
        0x38 => Some("8"),
        0x39 => Some("9"),
        0x70 => Some("f1"),
        0x71 => Some("f2"),
        0x72 => Some("f3"),
        0x73 => Some("f4"),
        0x74 => Some("f5"),
        0x75 => Some("f6"),
        0x76 => Some("f7"),
        0x77 => Some("f8"),
        0x78 => Some("f9"),
        0x79 => Some("f10"),
        0x7A => Some("f11"),
        0x7B => Some("f12"),
        0x7C => Some("f13"),
        0x7D => Some("f14"),
        0x7E => Some("f15"),
        0x7F => Some("f16"),
        0x80 => Some("f17"),
        0x81 => Some("f18"),
        0x82 => Some("f19"),
        0x83 => Some("f20"),
        0x84 => Some("f21"),
        0x85 => Some("f22"),
        0x86 => Some("f23"),
        0x87 => Some("f24"),
        0x08 => Some("backspace"),
        0x09 => Some("tab"),
        0x0D => Some("enter"),
        0x1B => Some("escape"),
        0x20 => Some("space"),
        0x21 => Some("pageup"),
        0x22 => Some("pagedown"),
        0x23 => Some("end"),
        0x24 => Some("home"),
        0x25 => Some("left"),
        0x26 => Some("up"),
        0x27 => Some("right"),
        0x28 => Some("down"),
        0x2D => Some("insert"),
        0x2E => Some("delete"),
        0xBA => Some(";"),
        0xBB => Some("="),
        0xBC => Some(","),
        0xBD => Some("-"),
        0xBE => Some("."),
        0xBF => Some("/"),
        0xC0 => Some("`"),
        0xDB => Some("["),
        0xDC => Some("\\"),
        0xDD => Some("]"),
        0xDE => Some("'"),
        _ => None,
    }
}

fn shortcut_from_cef_key_event(event: &KeyEvent) -> Option<(String, bool)> {
    if !matches!(event.type_, KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN) {
        return None;
    }

    let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;
    let ctrl_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_CONTROL_DOWN.0 as u32;
    let alt_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_ALT_DOWN.0 as u32;
    let cmd_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_COMMAND_DOWN.0 as u32;
    let altgr_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_ALTGR_DOWN.0 as u32;
    let repeat_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_IS_REPEAT.0 as u32;

    if (event.modifiers & altgr_flag) != 0 {
        return None;
    }

    let ctrl = (event.modifiers & (ctrl_flag | cmd_flag)) != 0;
    let shift = (event.modifiers & shift_flag) != 0;
    let alt = (event.modifiers & alt_flag) != 0;
    let is_repeat = (event.modifiers & repeat_flag) != 0;

    let key_name = vk_to_key_name(event.windows_key_code)?;
    let shortcut = vetra_core::format_shortcut(ctrl, shift, alt, key_name)?;
    Some((shortcut, is_repeat))
}

fn handle_pre_key_event(shared: &Mutex<SharedState>, event: &KeyEvent) -> ::std::os::raw::c_int {
    let Some((shortcut, is_repeat)) = shortcut_from_cef_key_event(event) else {
        return 0;
    };
    let mut state = shared.lock().expect("cef state lock");
    if !state.intercepted_shortcuts.contains(&shortcut) {
        return 0;
    }
    if !is_repeat {
        state.events.push(EngineEvent::HotkeyIntercepted { shortcut });
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_shared_state(shortcuts: &[&str]) -> Mutex<SharedState> {
        Mutex::new(SharedState {
            shutting_down: false,
            browsers: HashMap::new(),
            pending_creates: HashSet::new(),
            pending_navigations: HashMap::new(),
            favicon_generations: HashMap::new(),
            intercepted_shortcuts: shortcuts.iter().map(|s| (*s).to_string()).collect(),
            active_tab: None,
            viewport: ViewportRect::default(),
            events: Vec::new(),
            pending_ops: Vec::new(),
            #[cfg(target_os = "windows")]
            pending_destroy_hwnds: Vec::new(),
        })
    }

    #[test]
    fn intercepts_registered_shortcuts_in_pre_key_event_and_passes_web_keys_through() {
        let ctrl_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_CONTROL_DOWN.0 as u32;
        let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;
        let repeat_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_IS_REPEAT.0 as u32;

        let shared = test_shared_state(&["ctrl+b", "ctrl+shift+b", "f9"]);

        // Ctrl+B on RAWKEYDOWN -> intercepted (1) and queued once.
        let ctrl_b = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: ctrl_flag,
            windows_key_code: i32::from(b'B'),
            ..KeyEvent::default()
        };
        assert_eq!(handle_pre_key_event(&shared, &ctrl_b), 1);

        // Held repeat of Ctrl+B -> still consumed (1), no duplicate event queued.
        let ctrl_b_repeat = KeyEvent {
            modifiers: ctrl_flag | repeat_flag,
            ..ctrl_b.clone()
        };
        assert_eq!(handle_pre_key_event(&shared, &ctrl_b_repeat), 1);

        // KEYUP of Ctrl+B -> not intercepted as a second trigger.
        let ctrl_b_up = KeyEvent {
            type_: KeyEventType::KEYUP,
            ..ctrl_b.clone()
        };
        assert_eq!(handle_pre_key_event(&shared, &ctrl_b_up), 0);

        // Ctrl+Shift+B -> intercepted (1).
        let ctrl_shift_b = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: ctrl_flag | shift_flag,
            windows_key_code: i32::from(b'B'),
            ..KeyEvent::default()
        };
        assert_eq!(handle_pre_key_event(&shared, &ctrl_shift_b), 1);

        // Unregistered Ctrl+C -> passed through to web page (0) so copy keeps working.
        let ctrl_c = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: ctrl_flag,
            windows_key_code: i32::from(b'C'),
            ..KeyEvent::default()
        };
        assert_eq!(handle_pre_key_event(&shared, &ctrl_c), 0);

        // Function key F9 (VK_F9 = 0x78) without modifiers -> intercepted (1).
        let f9 = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: 0,
            windows_key_code: 0x78,
            ..KeyEvent::default()
        };
        assert_eq!(handle_pre_key_event(&shared, &f9), 1);

        let events = std::mem::take(&mut shared.lock().unwrap().events);
        assert_eq!(
            events,
            vec![
                EngineEvent::HotkeyIntercepted {
                    shortcut: "ctrl+b".into(),
                },
                EngineEvent::HotkeyIntercepted {
                    shortcut: "ctrl+shift+b".into(),
                },
                EngineEvent::HotkeyIntercepted {
                    shortcut: "f9".into(),
                },
            ]
        );
    }

    #[test]
    fn normalizes_favicon_candidates_and_rejects_stale_or_discarded_favicon_downloads() {
        let candidates = normalize_favicon_candidates(vec![
            "  ".to_string(),
            "https://site.test/favicon.svg".to_string(),
            "https://site.test/favicon.svg ".to_string(),
            "https://site.test/favicon.ico".to_string(),
        ]);
        assert_eq!(
            candidates,
            vec![
                "https://site.test/favicon.svg".to_string(),
                "https://site.test/favicon.ico".to_string(),
            ]
        );

        let shared = test_shared_state(&[]);
        let tab = TabId(7);
        {
            let mut st = shared.lock().unwrap();
            st.pending_creates.insert(tab);
            st.favicon_generations.insert(tab, 2);
        }

        // Stale generation 1 from previous navigation must be ignored.
        assert!(!record_downloaded_favicon(&shared, tab, 1, vec![1, 2, 3]));
        assert!(shared.lock().unwrap().events.is_empty());

        // Matching generation 2 while tab is live queues FaviconChanged.
        assert!(record_downloaded_favicon(&shared, tab, 2, vec![8, 9]));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::FaviconChanged {
                tab_id: tab,
                png_bytes: Some(vec![8, 9]),
            }]
        );

        // Once tab is closed/discarded from CEF state, in-flight callbacks are dropped cleanly.
        {
            let mut st = shared.lock().unwrap();
            st.pending_creates.remove(&tab);
        }
        assert!(!record_downloaded_favicon(&shared, tab, 2, vec![4, 5]));
        assert!(shared.lock().unwrap().events.is_empty());
    }
}
