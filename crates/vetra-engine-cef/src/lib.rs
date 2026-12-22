pub mod linux_ffmpeg;
pub use linux_ffmpeg::ensure_linux_system_ffmpeg;

use cef::args::Args;
use cef::rc::Rc;
use cef::{
    App, Browser, BrowserProcessHandler, BrowserSettings, CefString, CefStringList, Client,
    CommandLine, DisplayHandler, DownloadImageCallback, Errorcode, Frame, Image, ImplApp,
    ImplBinaryValue, ImplBrowser, ImplBrowserHost, ImplBrowserProcessHandler, ImplClient,
    ImplCommandLine, ImplDisplayHandler, ImplDownloadImageCallback, ImplFrame, ImplImage,
    ImplKeyboardHandler, ImplLifeSpanHandler, ImplLoadHandler, ImplNavigationEntry,
    ImplNavigationEntryVisitor, ImplRequestHandler, KeyEvent, KeyEventType, KeyboardHandler,
    LifeSpanHandler, LoadHandler, NavigationEntry, NavigationEntryVisitor, Rect, Request,
    RequestHandler, RuntimeStyle, Settings, TransitionType, WindowInfo, WrapApp,
    WrapBrowserProcessHandler, WrapClient, WrapDisplayHandler, WrapDownloadImageCallback,
    WrapKeyboardHandler, WrapLifeSpanHandler, WrapLoadHandler, WrapNavigationEntryVisitor,
    WrapRequestHandler, api_hash, browser_host_create_browser, do_message_loop_work,
    execute_process, initialize, shutdown, wrap_app, wrap_browser_process_handler, wrap_client,
    wrap_display_handler, wrap_download_image_callback, wrap_keyboard_handler,
    wrap_life_span_handler, wrap_load_handler, wrap_navigation_entry_visitor, wrap_request_handler,
};
use raw_window_handle::RawWindowHandle;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use tracing::{debug, info, warn};
use vetra_core::TabId;
use vetra_engine::{
    EngineBuildInfo, EngineError, EngineEvent, EngineHostId, NavigationHistoryEntry,
    PumpWakeSignal, ViewportRect, WebEngine,
};

#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus, SetFocus};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GWL_STYLE, GetWindowLongPtrW, HWND_TOP, IsChild, IsWindow, SW_HIDE, SW_SHOWNA,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOZORDER, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WS_CLIPSIBLINGS, WS_VISIBLE,
};

type PumpWakeSlot = Arc<Mutex<HashMap<EngineHostId, Arc<PumpWakeSignal>>>>;

fn notify_pump_wake_ui(slot: &PumpWakeSlot) {
    let signals: Vec<Arc<PumpWakeSignal>> = slot
        .lock()
        .expect("pump wake slot lock")
        .values()
        .cloned()
        .collect();
    for sig in signals {
        sig.wake_ui_now();
    }
}

fn notify_pump_wake_host(slot: &PumpWakeSlot, host_id: EngineHostId) {
    let signal = slot
        .lock()
        .expect("pump wake slot lock")
        .get(&host_id)
        .cloned();
    if let Some(sig) = signal {
        sig.wake_ui_now();
    } else {
        notify_pump_wake_ui(slot);
    }
}

fn notify_pump_schedule_cef(slot: &PumpWakeSlot, delay_ms: i64) {
    let signals: Vec<Arc<PumpWakeSignal>> = slot
        .lock()
        .expect("pump wake slot lock")
        .values()
        .cloned()
        .collect();
    for sig in signals {
        sig.schedule_engine_work(delay_ms);
    }
}

wrap_browser_process_handler! {
    struct VetraBrowserProcessHandler {
        pump_wake: PumpWakeSlot,
    }

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            notify_pump_schedule_cef(&self.pump_wake, delay_ms);
        }
    }
}

fn feature_list_contains(list: &str, feature_name: &str) -> bool {
    list.split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .any(|token| {
            let base = token
                .split_once([':', '<'])
                .map_or(token, |(head, _)| head)
                .trim();
            base == feature_name
        })
}

fn resolve_permanent_scrollbar_disable_features(
    existing_enable: &str,
    existing_disable: &str,
) -> Option<String> {
    const FEATURE: &str = "OverlayScrollbar";
    if feature_list_contains(existing_enable, FEATURE)
        || feature_list_contains(existing_disable, FEATURE)
    {
        return None;
    }
    let mut parts: Vec<&str> = existing_disable
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect();
    parts.push(FEATURE);
    Some(parts.join(","))
}

fn read_cef_switch_value(cmd: &CommandLine, name: &str) -> String {
    let key = CefString::from(name);
    if cmd.has_switch(Some(&key)) == 0 {
        return String::new();
    }
    let raw = cmd.switch_value(Some(&key));
    CefString::from(&raw).to_string()
}

wrap_app! {
    struct VetraApp {
        browser_process_handler: Option<BrowserProcessHandler>,
    }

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

                // Keep Chromium's permanent non-overlay Fluent scrollbar across all desktop
                // platforms (`mode/classic`, matching Vivaldi / desktop Chrome and disabling
                // macOS's default-on `OverlayScrollbar`) without clobbering existing flags.
                let existing_enable = read_cef_switch_value(cmd, "enable-features");
                let existing_disable = read_cef_switch_value(cmd, "disable-features");
                if let Some(merged) = resolve_permanent_scrollbar_disable_features(
                    &existing_enable,
                    &existing_disable,
                ) {
                    cmd.append_switch_with_value(
                        Some(&CefString::from("disable-features")),
                        Some(&CefString::from(merged.as_str())),
                    );
                }
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            self.browser_process_handler.clone()
        }
    }
}

/// Must be called at the very start of `main()` before creating any UI.
/// If this process was launched by CEF as a renderer/GPU/utility subprocess,
/// returns `Some(exit_code)` and the caller must exit immediately.
pub fn try_execute_subprocess() -> Option<i32> {
    let _ = api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let mut app = VetraApp::new(None);
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if code >= 0 { Some(code) } else { None }
}

enum EngineOp {
    EnsureTabLoaded {
        host_id: EngineHostId,
        tab_id: TabId,
        initial_url: String,
    },
    SyncWindows,
    FocusHost {
        host_id: EngineHostId,
    },
    ExitFullscreen {
        tab_id: TabId,
        will_cause_resize: bool,
    },
    Navigate {
        tab_id: TabId,
        url: String,
    },
    GoBack {
        tab_id: TabId,
    },
    GoForward {
        tab_id: TabId,
    },
    Reload {
        tab_id: TabId,
    },
    StopLoad {
        tab_id: TabId,
    },
    RequestHistory {
        tab_id: TabId,
    },
    GoToHistoryDelta {
        tab_id: TabId,
        delta: isize,
    },
    UnloadTab {
        tab_id: TabId,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct TabLoadTracker {
    pending_main_commit: bool,
    committed_main_loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    last_emitted: (bool, bool, bool),
}

impl TabLoadTracker {
    fn is_loading(&self) -> bool {
        self.pending_main_commit || self.committed_main_loading
    }
}

/// Duration to keep an outgoing live tab's child HWND visible underneath the newly
/// activated `HWND_TOP` tab while Chromium's GPU process (`viz`) processes `WasShown`
/// and commits the incoming tab's DirectComposition visual.
const TAB_SWITCH_HIDE_GRACE: std::time::Duration = std::time::Duration::from_millis(120);

#[derive(Debug, Clone, PartialEq, Eq)]
struct WindowVisibilityPlan {
    show_top: Option<TabId>,
    keep_underneath: Vec<TabId>,
    hide_now: Vec<TabId>,
    next_wakeup_after: Option<std::time::Duration>,
}

fn plan_window_visibility_sync(
    active_tab: Option<TabId>,
    live_tabs: &[(TabId, bool)],
    pending_hide_until: &mut HashMap<TabId, std::time::Instant>,
    now: std::time::Instant,
    grace: std::time::Duration,
) -> WindowVisibilityPlan {
    pending_hide_until
        .retain(|id, _| Some(*id) != active_tab && live_tabs.iter().any(|(tid, _)| tid == id));

    let active_entry =
        active_tab.and_then(|act| live_tabs.iter().copied().find(|(id, _)| *id == act));

    let Some((act_id, act_was_visible)) = active_entry else {
        pending_hide_until.clear();
        let hide_now = live_tabs
            .iter()
            .filter_map(|&(id, self_visible)| self_visible.then_some(id))
            .collect();
        return WindowVisibilityPlan {
            show_top: None,
            keep_underneath: Vec::new(),
            hide_now,
            next_wakeup_after: None,
        };
    };

    let mut keep_underneath = Vec::new();
    let mut hide_now = Vec::new();
    let mut earliest_deadline: Option<std::time::Instant> = None;

    for &(id, self_visible) in live_tabs {
        if id == act_id {
            continue;
        }
        if !self_visible {
            pending_hide_until.remove(&id);
            continue;
        }
        let deadline = if !act_was_visible && !grace.is_zero() {
            let target = now + grace;
            pending_hide_until.insert(id, target);
            target
        } else if let Some(&existing) = pending_hide_until.get(&id) {
            existing
        } else {
            hide_now.push(id);
            continue;
        };

        if now < deadline {
            keep_underneath.push(id);
            earliest_deadline = Some(match earliest_deadline {
                Some(prev) => prev.min(deadline),
                None => deadline,
            });
        } else {
            pending_hide_until.remove(&id);
            hide_now.push(id);
        }
    }

    WindowVisibilityPlan {
        show_top: Some(act_id),
        keep_underneath,
        hide_now,
        next_wakeup_after: earliest_deadline.map(|d| d.saturating_duration_since(now)),
    }
}

fn should_defer_unload_close(
    shutting_down: bool,
    tab_id: TabId,
    tab_self_visible: bool,
    active_tab: Option<TabId>,
    active_tab_has_browser: bool,
) -> bool {
    !shutting_down
        && tab_self_visible
        && matches!(active_tab, Some(act) if act != tab_id && active_tab_has_browser)
}

#[derive(Default)]
struct HostState {
    handle: Option<RawWindowHandle>,
    active_tab: Option<TabId>,
    viewport: ViewportRect,
    last_synced_viewport: ViewportRect,
    pending_hide_until: HashMap<TabId, std::time::Instant>,
    events: Vec<EngineEvent>,
}

struct SharedState {
    shutting_down: bool,
    hosts: HashMap<EngineHostId, HostState>,
    tab_hosts: HashMap<TabId, EngineHostId>,
    browsers: HashMap<TabId, Browser>,
    pending_creates: HashSet<TabId>,
    pending_unloads: HashSet<TabId>,
    pending_navigations: HashMap<TabId, String>,
    favicon_generations: HashMap<TabId, u64>,
    tab_loads: HashMap<TabId, TabLoadTracker>,
    fullscreen_tabs: HashSet<TabId>,
    intercepted_shortcuts: HashSet<String>,
    pending_hide_until: HashMap<TabId, std::time::Instant>,
    pending_closes: HashSet<TabId>,
    events: Vec<EngineEvent>,
    pending_ops: Vec<EngineOp>,
    #[cfg(target_os = "windows")]
    pending_destroy_hwnds: Vec<usize>,
}

impl SharedState {
    fn push_event_for_tab(&mut self, tab_id: TabId, event: EngineEvent) {
        if let Some(&host_id) = self.tab_hosts.get(&tab_id)
            && let Some(host) = self.hosts.get_mut(&host_id)
        {
            host.events.push(event);
        } else {
            self.events.push(event);
        }
    }

    fn remove_tab_from_hide_queues(&mut self, tab_id: TabId) {
        self.pending_hide_until.remove(&tab_id);
        for host in self.hosts.values_mut() {
            host.pending_hide_until.remove(&tab_id);
        }
    }
}

fn is_current_tab_browser(
    state: &SharedState,
    tab_id: TabId,
    browser: Option<&mut Browser>,
) -> bool {
    match (state.browsers.get(&tab_id), browser) {
        (Some(cur), Some(candidate)) => cur.is_same(Some(candidate)) != 0,
        _ => false,
    }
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
                // Tab was unloaded/closed before creation completed; close it cleanly on next tick.
                state.pending_ops.push(EngineOp::UnloadTab { tab_id: self.tab_id });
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

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let mut state = self.shared.lock().expect("cef state lock");
            let matches_current = match (state.browsers.get(&self.tab_id), browser) {
                (Some(cur), Some(closing)) => cur.is_same(Some(closing)) != 0,
                (None, _) => true,
                (Some(_), None) => true,
            };
            if !matches_current {
                return;
            }
            state.browsers.remove(&self.tab_id);
            if !state.pending_creates.contains(&self.tab_id) {
                state.pending_navigations.remove(&self.tab_id);
                state.favicon_generations.remove(&self.tab_id);
                state.tab_loads.remove(&self.tab_id);
                state.fullscreen_tabs.remove(&self.tab_id);
                state.remove_tab_from_hide_queues(self.tab_id);
                state.pending_closes.remove(&self.tab_id);
                state.tab_hosts.remove(&self.tab_id);
            }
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
    state.push_event_for_tab(
        tab_id,
        EngineEvent::FaviconChanged {
            tab_id,
            png_bytes: Some(png_bytes),
        },
    );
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
        pump_wake: PumpWakeSlot,
    }

    impl DisplayHandler {
        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if let Some(url) = url {
                let url_str = url.to_string();
                let mut state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
                state.push_event_for_tab(
                    self.tab_id,
                    EngineEvent::UrlChanged {
                        tab_id: self.tab_id,
                        url: url_str,
                    },
                );
            }
        }

        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let Some(title) = title {
                let title_str = title.to_string();
                let mut state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
                state.push_event_for_tab(
                    self.tab_id,
                    EngineEvent::TitleChanged {
                        tab_id: self.tab_id,
                        title: title_str,
                    },
                );
            }
        }

        fn on_favicon_urlchange(
            &self,
            browser: Option<&mut Browser>,
            icon_urls: Option<&mut CefStringList>,
        ) {
            let mut browser = browser;
            let candidates = icon_urls
                .map(|list| normalize_favicon_candidates(collect_cef_string_list(list)))
                .unwrap_or_default();
            if candidates.is_empty() {
                return;
            }
            let generation = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.shutting_down
                    || !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut())
                {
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

        fn on_fullscreen_mode_change(
            &self,
            browser: Option<&mut Browser>,
            fullscreen: ::std::os::raw::c_int,
        ) {
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
            }
            if record_fullscreen_mode_change(&self.shared, self.tab_id, fullscreen != 0) {
                notify_pump_wake_ui(&self.pump_wake);
            }
        }
    }
}

fn record_fullscreen_mode_change(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_fullscreen: bool,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        state.fullscreen_tabs.remove(&tab_id);
        return false;
    }
    let changed = if is_fullscreen {
        state.fullscreen_tabs.insert(tab_id)
    } else {
        state.fullscreen_tabs.remove(&tab_id)
    };
    if changed {
        state.push_event_for_tab(
            tab_id,
            EngineEvent::FullscreenChanged {
                tab_id,
                fullscreen: is_fullscreen,
            },
        );
    }
    changed
}

fn is_main_cef_frame(frame: Option<&mut Frame>) -> bool {
    frame.is_some_and(|f| f.is_main() != 0)
}

fn browser_nav_caps(browser: Option<&mut Browser>) -> Option<(bool, bool)> {
    browser.map(|b| (b.can_go_back() != 0, b.can_go_forward() != 0))
}

#[derive(Debug, Clone)]
struct RawNavigationEntry {
    index: i32,
    is_current: bool,
    url: String,
    title: String,
}

fn split_navigation_history(
    raw: Vec<RawNavigationEntry>,
) -> (
    Vec<NavigationHistoryEntry>,
    Option<NavigationHistoryEntry>,
    Vec<NavigationHistoryEntry>,
) {
    let Some(current_idx) = raw.iter().find(|e| e.is_current).map(|e| e.index) else {
        return (Vec::new(), None, Vec::new());
    };
    let mut back: Vec<(i32, NavigationHistoryEntry)> = Vec::new();
    let mut current: Option<NavigationHistoryEntry> = None;
    let mut forward: Vec<(i32, NavigationHistoryEntry)> = Vec::new();
    for entry in raw {
        let delta = entry.index.saturating_sub(current_idx) as isize;
        let title = if entry.title.trim().is_empty() {
            entry.url.clone()
        } else {
            entry.title
        };
        let item = NavigationHistoryEntry {
            delta,
            url: entry.url,
            title,
        };
        if entry.index == current_idx {
            current = Some(item);
        } else if entry.index < current_idx {
            back.push((entry.index, item));
        } else {
            forward.push((entry.index, item));
        }
    }
    back.sort_by(|a, b| b.0.cmp(&a.0));
    forward.sort_by(|a, b| a.0.cmp(&b.0));
    (
        back.into_iter().map(|(_, e)| e).collect(),
        current,
        forward.into_iter().map(|(_, e)| e).collect(),
    )
}

wrap_navigation_entry_visitor! {
    struct VetraNavigationEntryVisitor {
        entries: Arc<Mutex<Vec<RawNavigationEntry>>>,
    }

    impl NavigationEntryVisitor {
        fn visit(
            &self,
            entry: Option<&mut NavigationEntry>,
            current: ::std::os::raw::c_int,
            index: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let Some(entry) = entry
                && entry.is_valid() != 0
            {
                let url = CefString::from(&entry.url()).to_string();
                let display_url = CefString::from(&entry.display_url()).to_string();
                let title = CefString::from(&entry.title()).to_string();
                let resolved_url = if !url.trim().is_empty() {
                    url
                } else {
                    display_url
                };
                if let Ok(mut list) = self.entries.lock() {
                    list.push(RawNavigationEntry {
                        index,
                        is_current: current != 0,
                        url: resolved_url,
                        title,
                    });
                }
            }
            1
        }
    }
}

wrap_request_handler! {
    struct VetraRequestHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let mut browser = browser;
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut()) {
                    return 0;
                }
            }
            let is_main = is_main_cef_frame(frame);
            let nav_caps = if is_main {
                browser_nav_caps(browser)
            } else {
                None
            };
            let _ = record_frame_before_browse(&self.shared, self.tab_id, is_main, nav_caps);
            0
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
            browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser) {
                    return;
                }
            }
            let _ = record_loading_state_change(
                &self.shared,
                self.tab_id,
                is_loading != 0,
                can_go_back != 0,
                can_go_forward != 0,
            );
        }

        fn on_load_start(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            let mut browser = browser;
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut()) {
                    return;
                }
            }
            let is_main = is_main_cef_frame(frame);
            let nav_caps = if is_main {
                browser_nav_caps(browser)
            } else {
                None
            };
            let _ = record_frame_load_start(&self.shared, self.tab_id, is_main, nav_caps);
        }

        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: ::std::os::raw::c_int,
        ) {
            let mut browser = browser;
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut()) {
                    return;
                }
            }
            let is_main = is_main_cef_frame(frame);
            let nav_caps = if is_main {
                browser_nav_caps(browser)
            } else {
                None
            };
            let _ = record_frame_load_end(&self.shared, self.tab_id, is_main, nav_caps);
        }

        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _error_code: Errorcode,
            _error_text: Option<&CefString>,
            _failed_url: Option<&CefString>,
        ) {
            let mut browser = browser;
            {
                let state = self.shared.lock().expect("cef state lock");
                if !is_current_tab_browser(&state, self.tab_id, browser.as_deref_mut()) {
                    return;
                }
            }
            let is_main = is_main_cef_frame(frame);
            let nav_caps = if is_main {
                browser_nav_caps(browser)
            } else {
                None
            };
            let _ = record_frame_load_error(&self.shared, self.tab_id, is_main, nav_caps);
        }
    }
}

fn is_live_or_pending_tab(state: &SharedState, tab_id: TabId) -> bool {
    !state.shutting_down
        && !state.pending_closes.contains(&tab_id)
        && (state.browsers.contains_key(&tab_id) || state.pending_creates.contains(&tab_id))
}

fn emit_tab_load_if_changed(state: &mut SharedState, tab_id: TabId) -> bool {
    let Some(tracker) = state.tab_loads.get_mut(&tab_id) else {
        return false;
    };
    let snapshot = (
        tracker.is_loading(),
        tracker.can_go_back,
        tracker.can_go_forward,
    );
    if tracker.last_emitted == snapshot {
        return false;
    }
    tracker.last_emitted = snapshot;
    state.push_event_for_tab(
        tab_id,
        EngineEvent::LoadingStateChanged {
            tab_id,
            is_loading: snapshot.0,
            can_go_back: snapshot.1,
            can_go_forward: snapshot.2,
        },
    );
    true
}

fn queue_ensure_tab_loaded_for(
    shared: &Mutex<SharedState>,
    host_id: EngineHostId,
    tab_id: TabId,
    initial_url: &str,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    let has_active_browser =
        state.browsers.contains_key(&tab_id) && !state.pending_unloads.contains(&tab_id);
    if state.shutting_down || has_active_browser || !state.pending_creates.insert(tab_id) {
        return false;
    }
    state.pending_unloads.remove(&tab_id);
    state.tab_hosts.insert(tab_id, host_id);
    state.tab_loads.insert(
        tab_id,
        TabLoadTracker {
            pending_main_commit: true,
            ..TabLoadTracker::default()
        },
    );
    let _ = emit_tab_load_if_changed(&mut state, tab_id);
    state.pending_ops.push(EngineOp::EnsureTabLoaded {
        host_id,
        tab_id,
        initial_url: initial_url.to_string(),
    });
    true
}

#[cfg(test)]
fn queue_ensure_tab_loaded(shared: &Mutex<SharedState>, tab_id: TabId, initial_url: &str) -> bool {
    queue_ensure_tab_loaded_for(shared, EngineHostId(0), tab_id, initial_url)
}

fn queue_stop_load(shared: &Mutex<SharedState>, tab_id: TabId) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.pending_main_commit = false;
    tracker.committed_main_loading = false;
    let _ = emit_tab_load_if_changed(&mut state, tab_id);
    state.pending_ops.push(EngineOp::StopLoad { tab_id });
    true
}

fn record_frame_before_browse(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main_frame: bool,
    nav_caps: Option<(bool, bool)>,
) -> bool {
    if !is_main_frame {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.pending_main_commit = true;
    if let Some((back, forward)) = nav_caps {
        tracker.can_go_back = back;
        tracker.can_go_forward = forward;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

fn record_frame_load_start(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main_frame: bool,
    nav_caps: Option<(bool, bool)>,
) -> bool {
    if !is_main_frame {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.pending_main_commit = false;
    tracker.committed_main_loading = true;
    if let Some((back, forward)) = nav_caps {
        tracker.can_go_back = back;
        tracker.can_go_forward = forward;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

fn record_frame_load_end(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main_frame: bool,
    nav_caps: Option<(bool, bool)>,
) -> bool {
    if !is_main_frame {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.committed_main_loading = false;
    if let Some((back, forward)) = nav_caps {
        tracker.can_go_back = back;
        tracker.can_go_forward = forward;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

fn record_frame_load_error(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    is_main_frame: bool,
    nav_caps: Option<(bool, bool)>,
) -> bool {
    if !is_main_frame {
        return false;
    }
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.pending_main_commit = false;
    if let Some((back, forward)) = nav_caps {
        tracker.can_go_back = back;
        tracker.can_go_forward = forward;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

fn record_loading_state_change(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    browser_is_loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if !is_live_or_pending_tab(&state, tab_id) {
        return false;
    }
    let tracker = state.tab_loads.entry(tab_id).or_default();
    tracker.can_go_back = can_go_back;
    tracker.can_go_forward = can_go_forward;
    // Subframe (`<iframe>`) navigations trigger `browser_is_loading = true` even when the main
    // document is idle, so never turn the tab spinner ON here; only clear main-frame flags when
    // the entire browser goes idle (`browser_is_loading = false`) as a safety floor.
    if !browser_is_loading {
        tracker.pending_main_commit = false;
        tracker.committed_main_loading = false;
    }
    emit_tab_load_if_changed(&mut state, tab_id)
}

wrap_keyboard_handler! {
    struct VetraKeyboardHandler {
        tab_id: TabId,
        shared: Arc<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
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
            let (handled, pushed_event) =
                handle_pre_key_event_inner(&self.shared, self.tab_id, event);
            if pushed_event {
                notify_pump_wake_ui(&self.pump_wake);
            }
            handled
        }
    }
}

wrap_client! {
    struct VetraClient {
        life_span: LifeSpanHandler,
        display: DisplayHandler,
        load: LoadHandler,
        request: RequestHandler,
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

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.request.clone())
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(self.keyboard.clone())
        }
    }
}

pub struct CefEngine {
    initialized: AtomicBool,
    host_handle: Cell<Option<RawWindowHandle>>,
    pump_wake: PumpWakeSlot,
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

        let pump_wake: PumpWakeSlot = Arc::new(Mutex::new(HashMap::new()));
        let bph = VetraBrowserProcessHandler::new(pump_wake.clone());
        let mut app = VetraApp::new(Some(bph));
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
            pump_wake,
            shared: Arc::new(Mutex::new(SharedState {
                shutting_down: false,
                hosts: HashMap::new(),
                tab_hosts: HashMap::new(),
                browsers: HashMap::new(),
                pending_creates: HashSet::new(),
                pending_unloads: HashSet::new(),
                pending_navigations: HashMap::new(),
                favicon_generations: HashMap::new(),
                tab_loads: HashMap::new(),
                fullscreen_tabs: HashSet::new(),
                intercepted_shortcuts: HashSet::new(),
                pending_hide_until: HashMap::new(),
                pending_closes: HashSet::new(),
                events: Vec::new(),
                pending_ops: Vec::new(),
                #[cfg(target_os = "windows")]
                pending_destroy_hwnds: Vec::new(),
            })),
        })
    }

    fn raw_handle_to_cef(
        handle: RawWindowHandle,
    ) -> Result<cef::sys::cef_window_handle_t, EngineError> {
        match handle {
            #[cfg(target_os = "windows")]
            RawWindowHandle::Win32(win32) => {
                Ok(cef::sys::HWND(win32.hwnd.get() as *mut cef::sys::HWND__))
            }
            _ => Err(EngineError::UnsupportedHandle),
        }
    }

    fn parent_cef_handle_for(
        &self,
        host_id: EngineHostId,
    ) -> Result<cef::sys::cef_window_handle_t, EngineError> {
        let handle = {
            let state = self.shared.lock().expect("cef state lock");
            state
                .hosts
                .get(&host_id)
                .and_then(|h| h.handle)
                .or_else(|| self.host_handle.get())
        }
        .ok_or(EngineError::UnsupportedHandle)?;
        Self::raw_handle_to_cef(handle)
    }

    fn has_expired_pending_hides(&self, now: std::time::Instant) -> bool {
        let state = self.shared.lock().expect("cef state lock");
        state
            .pending_hide_until
            .values()
            .any(|&deadline| now >= deadline)
            || state.hosts.values().any(|host| {
                host.pending_hide_until
                    .values()
                    .any(|&deadline| now >= deadline)
            })
    }

    fn sync_windows_now(&self) {
        let host_ids: Vec<EngineHostId> = {
            let state = self.shared.lock().expect("cef state lock");
            state.hosts.keys().copied().collect()
        };
        if host_ids.is_empty() {
            return;
        }
        for host_id in host_ids {
            self.sync_host_windows_now(host_id);
        }
    }

    fn sync_host_windows_now(&self, host_id: EngineHostId) {
        let (viewport, viewport_changed, active, snapshot): (
            ViewportRect,
            bool,
            Option<TabId>,
            Vec<(TabId, Browser)>,
        ) = {
            let mut state = self.shared.lock().expect("cef state lock");
            let Some(host) = state.hosts.get_mut(&host_id) else {
                return;
            };
            let vp = host.viewport;
            let vp_changed = host.last_synced_viewport != vp;
            host.last_synced_viewport = vp;
            let act = host.active_tab;
            let list = state
                .browsers
                .iter()
                .filter(|(id, _)| state.tab_hosts.get(id).copied() == Some(host_id))
                .map(|(&id, b)| (id, b.clone()))
                .collect();
            (vp, vp_changed, act, list)
        };
        tracing::debug!(
            ?host_id,
            ?viewport,
            ?active,
            count = snapshot.len(),
            "cef sync_windows_now"
        );

        let mut live_tabs = Vec::with_capacity(snapshot.len());
        let mut by_id = HashMap::with_capacity(snapshot.len());
        for (id, browser) in snapshot {
            let vis = is_browser_window_self_visible(&browser);
            live_tabs.push((id, vis));
            by_id.insert(id, browser);
        }

        let now = std::time::Instant::now();
        let plan = {
            let mut state = self.shared.lock().expect("cef state lock");
            let Some(host) = state.hosts.get_mut(&host_id) else {
                return;
            };
            plan_window_visibility_sync(
                active,
                &live_tabs,
                &mut host.pending_hide_until,
                now,
                TAB_SWITCH_HIDE_GRACE,
            )
        };

        #[cfg(target_os = "windows")]
        let parent_hwnd = self
            .parent_cef_handle_for(host_id)
            .ok()
            .map(|h| h.0 as windows_sys::Win32::Foundation::HWND)
            .unwrap_or(std::ptr::null_mut());

        // 1. Show & raise the active tab to `HWND_TOP` FIRST so there is never an uncovered gap.
        if let Some(top_id) = plan.show_top
            && let Some(browser) = by_id.get(&top_id)
        {
            show_browser_window_top(browser, viewport);
        }

        // 2. Keep outgoing live tabs unclipped underneath while the incoming tab's GPU DComp
        //    surface commits, evacuating keyboard focus so stray keys cannot hit the old tab.
        for under_id in &plan.keep_underneath {
            if let Some(browser) = by_id.get(under_id) {
                #[cfg(target_os = "windows")]
                evacuate_focus_from_inactive_browser(parent_hwnd, browser);
                keep_browser_window_underneath(browser, viewport, viewport_changed);
            }
        }

        // 3. Hide tabs whose grace window expired (or all tabs immediately when switching to an
        //    internal `vetra://` page or opening a brand-new tab). If a hidden tab was deferred by
        //    `unload_tab_now`, finalize its CEF browser teardown now that it is no longer visible.
        for hide_id in &plan.hide_now {
            if let Some(browser) = by_id.get(hide_id) {
                #[cfg(target_os = "windows")]
                evacuate_focus_from_inactive_browser(parent_hwnd, browser);
                hide_browser_window(browser);
            }
            let closing_browser = {
                let mut state = self.shared.lock().expect("cef state lock");
                if state.pending_closes.remove(hide_id) {
                    state.browsers.remove(hide_id)
                } else {
                    None
                }
            };
            if let Some(browser) = closing_browser
                && let Some(host) = browser.host()
            {
                debug!(tab_id = ?hide_id, "Unloading tab after close handoff grace: closing CEF browser host");
                host.close_browser(1);
            }
        }

        if let Some(delay) = plan.next_wakeup_after {
            let delay_ms = (delay.as_millis() as i64).max(1);
            notify_pump_schedule_cef(&self.pump_wake, delay_ms);
        }
    }

    fn create_browser_now(&self, host_id: EngineHostId, tab_id: TabId, initial_url: &str) {
        let (viewport, is_active) = {
            let state = self.shared.lock().expect("cef state lock");
            if state.browsers.contains_key(&tab_id) || !state.pending_creates.contains(&tab_id) {
                return;
            }
            let Some(host) = state.hosts.get(&host_id) else {
                return;
            };
            (host.viewport, host.active_tab == Some(tab_id))
        };

        let Ok(parent) = self.parent_cef_handle_for(host_id) else {
            warn!(
                ?host_id,
                ?tab_id,
                "Cannot create CEF browser before host window is attached"
            );
            let mut state = self.shared.lock().expect("cef state lock");
            state.tab_loads.remove(&tab_id);
            if state.pending_creates.remove(&tab_id) {
                state.push_event_for_tab(
                    tab_id,
                    EngineEvent::LoadingStateChanged {
                        tab_id,
                        is_loading: false,
                        can_go_back: false,
                        can_go_forward: false,
                    },
                );
            }
            return;
        };

        let rect = Rect {
            x: viewport.x,
            y: viewport.y,
            width: viewport.width.max(1) as i32,
            height: viewport.height.max(1) as i32,
        };

        let mut window_info = WindowInfo::default().set_as_child(parent, &rect);
        #[cfg(target_os = "windows")]
        {
            // Strip `WS_CLIPSIBLINGS` so `win32k` `CalcVisRgn` does not clip the outgoing live
            // tab's region during the brief Z-order overlap before Chromium's `viz` process
            // commits the incoming tab's DirectComposition frame.
            window_info.style &= !WS_CLIPSIBLINGS;
            if !is_active {
                window_info.style &= !WS_VISIBLE;
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = is_active;
        window_info.runtime_style = RuntimeStyle::ALLOY;
        let life_span = VetraLifeSpanHandler::new(tab_id, self.shared.clone());
        let display = VetraDisplayHandler::new(tab_id, self.shared.clone(), self.pump_wake.clone());
        let load = VetraLoadHandler::new(tab_id, self.shared.clone());
        let request = VetraRequestHandler::new(tab_id, self.shared.clone());
        let keyboard =
            VetraKeyboardHandler::new(tab_id, self.shared.clone(), self.pump_wake.clone());
        let mut client = VetraClient::new(life_span, display, load, request, keyboard);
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
            state.tab_loads.remove(&tab_id);
            if state.pending_creates.remove(&tab_id) {
                state.push_event_for_tab(
                    tab_id,
                    EngineEvent::LoadingStateChanged {
                        tab_id,
                        is_loading: false,
                        can_go_back: false,
                        can_go_forward: false,
                    },
                );
            }
        }
    }

    fn unload_tab_now(&self, tab_id: TabId) -> bool {
        let (candidate, recreating) = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_unloads.remove(&tab_id);
            let recreating = state.pending_creates.contains(&tab_id);
            if !recreating {
                state.pending_creates.remove(&tab_id);
                state.pending_navigations.remove(&tab_id);
                state.favicon_generations.remove(&tab_id);
                state.tab_loads.remove(&tab_id);
                state.fullscreen_tabs.remove(&tab_id);
            }
            (state.browsers.get(&tab_id).cloned(), recreating)
        };
        let Some(browser) = candidate else {
            let mut state = self.shared.lock().expect("cef state lock");
            if !recreating {
                state.remove_tab_from_hide_queues(tab_id);
                state.pending_closes.remove(&tab_id);
                state.tab_hosts.remove(&tab_id);
            }
            return false;
        };

        let self_visible = is_browser_window_self_visible(&browser);
        let deferred = {
            let mut state = self.shared.lock().expect("cef state lock");
            let host_active = state
                .tab_hosts
                .get(&tab_id)
                .and_then(|hid| state.hosts.get(hid))
                .and_then(|h| h.active_tab);
            let active_has_browser =
                host_active.is_some_and(|act| state.browsers.contains_key(&act));
            if !recreating
                && should_defer_unload_close(
                    state.shutting_down,
                    tab_id,
                    self_visible,
                    host_active,
                    active_has_browser,
                )
            {
                state.pending_closes.insert(tab_id);
                true
            } else {
                state.remove_tab_from_hide_queues(tab_id);
                state.pending_closes.remove(&tab_id);
                state.browsers.remove(&tab_id);
                false
            }
        };
        if deferred {
            debug!(
                ?tab_id,
                "Deferring CEF browser close until incoming live tab completes overlap handoff"
            );
            return true;
        }
        hide_browser_window(&browser);
        if let Some(host) = browser.host() {
            debug!(?tab_id, "Unloading tab: closing CEF browser host");
            host.close_browser(1);
        }
        false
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
                    host_id,
                    tab_id,
                    initial_url,
                } => {
                    self.create_browser_now(host_id, tab_id, &initial_url);
                }
                EngineOp::SyncWindows => {
                    needs_sync = true;
                }
                EngineOp::FocusHost { host_id } => {
                    #[cfg(target_os = "windows")]
                    if let Ok(parent) = self.parent_cef_handle_for(host_id) {
                        let hwnd = parent.0 as windows_sys::Win32::Foundation::HWND;
                        if !hwnd.is_null() {
                            unsafe {
                                if IsWindow(hwnd) != 0 && GetActiveWindow() == hwnd {
                                    SetFocus(hwnd);
                                }
                            }
                        }
                    }
                    #[cfg(not(target_os = "windows"))]
                    let _ = host_id;
                }
                EngineOp::ExitFullscreen {
                    tab_id,
                    will_cause_resize,
                } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser
                        && let Some(host) = browser.host()
                    {
                        host.exit_fullscreen(i32::from(will_cause_resize));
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
                EngineOp::StopLoad { tab_id } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        browser.stop_load();
                    }
                }
                EngineOp::RequestHistory { tab_id } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    let (back, current, forward) = if let Some(browser) = browser
                        && let Some(host) = browser.host()
                    {
                        let collected = Arc::new(Mutex::new(Vec::new()));
                        let mut visitor = VetraNavigationEntryVisitor::new(collected.clone());
                        host.navigation_entries(Some(&mut visitor), 0);
                        let raw = collected.lock().expect("history entries lock").clone();
                        let raw_len = raw.len();
                        let (back, current, forward) = split_navigation_history(raw);
                        tracing::debug!(
                            ?tab_id,
                            raw_len,
                            back_len = back.len(),
                            forward_len = forward.len(),
                            "Navigation history entries collected"
                        );
                        (back, current, forward)
                    } else {
                        (Vec::new(), None, Vec::new())
                    };
                    let mut state = self.shared.lock().expect("cef state lock");
                    state.push_event_for_tab(
                        tab_id,
                        EngineEvent::HistoryEntriesReceived {
                            tab_id,
                            back,
                            current,
                            forward,
                        },
                    );
                    drop(state);
                    notify_pump_wake_ui(&self.pump_wake);
                }
                EngineOp::GoToHistoryDelta { tab_id, delta } => {
                    let browser = self
                        .shared
                        .lock()
                        .expect("cef state lock")
                        .browsers
                        .get(&tab_id)
                        .cloned();
                    if let Some(browser) = browser {
                        match delta {
                            0 => {}
                            -1 => browser.go_back(),
                            1 => browser.go_forward(),
                            d => {
                                if let Some(frame) = browser.main_frame() {
                                    let script = format!("window.history.go({d});");
                                    let code = CefString::from(script.as_str());
                                    frame.execute_java_script(Some(&code), None, 0);
                                }
                            }
                        }
                    }
                }
                EngineOp::UnloadTab { tab_id } => {
                    if self.unload_tab_now(tab_id) {
                        needs_sync = true;
                    }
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

pub const CEF_FULL_VERSION: &str = env!("VETRA_CEF_FULL_VERSION");
pub const CEF_SOURCE_REPO: &str = env!("VETRA_CEF_SOURCE_REPO");

pub fn format_cef_display_name(full_version: &str) -> String {
    match full_version.split_once("+chromium-") {
        Some((cef_ver, chromium_ver)) if !cef_ver.is_empty() && !chromium_ver.is_empty() => {
            format!("CEF {cef_ver} (Chromium {chromium_ver})")
        }
        _ => format!("CEF {full_version}"),
    }
}

pub fn cef_build_info() -> EngineBuildInfo {
    let repo = CEF_SOURCE_REPO.trim().trim_matches('/');
    EngineBuildInfo {
        display_name: format_cef_display_name(CEF_FULL_VERSION),
        source_label: Some(format!("github.com/{repo}")),
        source_url: Some(format!("https://github.com/{repo}")),
    }
}

impl WebEngine for CefEngine {
    fn backend_name(&self) -> &'static str {
        "cef"
    }

    fn build_info(&self) -> EngineBuildInfo {
        cef_build_info()
    }

    fn attach_host(
        &self,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        self.attach_host_for(EngineHostId(0), handle, viewport)
    }

    fn attach_host_for(
        &self,
        host_id: EngineHostId,
        handle: RawWindowHandle,
        viewport: ViewportRect,
    ) -> Result<(), EngineError> {
        if host_id == EngineHostId(0) {
            self.host_handle.set(Some(handle));
        }
        {
            let mut state = self.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            host.handle = Some(handle);
            host.viewport = viewport;
            state.pending_ops.push(EngineOp::SyncWindows);
        }
        notify_pump_wake_host(&self.pump_wake, host_id);
        Ok(())
    }

    fn detach_host(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        let browsers: Vec<Browser> = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.hosts.remove(&host_id);
            let tab_ids: Vec<TabId> = state
                .tab_hosts
                .iter()
                .filter_map(|(&tab_id, &owner)| (owner == host_id).then_some(tab_id))
                .collect();
            let mut closing = Vec::new();
            for tab_id in tab_ids {
                state.tab_hosts.remove(&tab_id);
                state.pending_creates.remove(&tab_id);
                state.pending_navigations.remove(&tab_id);
                state.favicon_generations.remove(&tab_id);
                state.tab_loads.remove(&tab_id);
                state.fullscreen_tabs.remove(&tab_id);
                state.pending_closes.remove(&tab_id);
                state.remove_tab_from_hide_queues(tab_id);
                if let Some(browser) = state.browsers.remove(&tab_id) {
                    closing.push(browser);
                }
            }
            closing
        };
        self.pump_wake
            .lock()
            .expect("pump wake slot lock")
            .remove(&host_id);
        for browser in browsers {
            hide_browser_window(&browser);
            if let Some(host) = browser.host() {
                host.close_browser(1);
            }
        }
        Ok(())
    }

    fn ensure_tab_loaded(&self, tab_id: TabId, initial_url: &str) -> Result<(), EngineError> {
        self.ensure_tab_loaded_for(EngineHostId(0), tab_id, initial_url)
    }

    fn ensure_tab_loaded_for(
        &self,
        host_id: EngineHostId,
        tab_id: TabId,
        initial_url: &str,
    ) -> Result<(), EngineError> {
        if queue_ensure_tab_loaded_for(&self.shared, host_id, tab_id, initial_url) {
            notify_pump_wake_host(&self.pump_wake, host_id);
        }
        Ok(())
    }

    fn set_active_tab(&self, tab_id: Option<TabId>) -> Result<(), EngineError> {
        self.set_active_tab_for(EngineHostId(0), tab_id)
    }

    fn set_active_tab_for(
        &self,
        host_id: EngineHostId,
        tab_id: Option<TabId>,
    ) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            host.active_tab = tab_id;
            state.pending_ops.push(EngineOp::SyncWindows);
        }
        notify_pump_wake_host(&self.pump_wake, host_id);
        Ok(())
    }

    fn set_viewport(&self, rect: ViewportRect) -> Result<(), EngineError> {
        self.set_viewport_for(EngineHostId(0), rect)
    }

    fn set_viewport_for(
        &self,
        host_id: EngineHostId,
        rect: ViewportRect,
    ) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            let host = state.hosts.entry(host_id).or_default();
            if host.viewport == rect {
                return Ok(());
            }
            host.viewport = rect;
            state.pending_ops.push(EngineOp::SyncWindows);
        }
        notify_pump_wake_host(&self.pump_wake, host_id);
        Ok(())
    }

    fn navigate(&self, tab_id: TabId, url: &str) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::Navigate {
                tab_id,
                url: url.to_string(),
            });
        }
        notify_pump_wake_ui(&self.pump_wake);
        Ok(())
    }

    fn go_back(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::GoBack { tab_id });
        }
        notify_pump_wake_ui(&self.pump_wake);
        Ok(())
    }

    fn go_forward(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::GoForward { tab_id });
        }
        notify_pump_wake_ui(&self.pump_wake);
        Ok(())
    }

    fn reload(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::Reload { tab_id });
        }
        notify_pump_wake_ui(&self.pump_wake);
        Ok(())
    }

    fn stop_load(&self, tab_id: TabId) -> Result<(), EngineError> {
        if queue_stop_load(&self.shared, tab_id) {
            notify_pump_wake_ui(&self.pump_wake);
        }
        Ok(())
    }

    fn request_history(&self, tab_id: TabId) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::RequestHistory { tab_id });
        }
        notify_pump_wake_ui(&self.pump_wake);
        Ok(())
    }

    fn go_to_history_delta(&self, tab_id: TabId, delta: isize) -> Result<(), EngineError> {
        if delta == 0 {
            return Ok(());
        }
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state
                .pending_ops
                .push(EngineOp::GoToHistoryDelta { tab_id, delta });
        }
        notify_pump_wake_ui(&self.pump_wake);
        Ok(())
    }

    fn unload_tab(&self, tab_id: TabId) -> Result<(), EngineError> {
        let host_id = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_creates.remove(&tab_id);
            if state.browsers.contains_key(&tab_id) {
                state.pending_unloads.insert(tab_id);
            }
            state.pending_navigations.remove(&tab_id);
            state.tab_loads.remove(&tab_id);
            state.fullscreen_tabs.remove(&tab_id);
            state.remove_tab_from_hide_queues(tab_id);
            state.pending_ops.push(EngineOp::UnloadTab { tab_id });
            state.tab_hosts.get(&tab_id).copied()
        };
        if let Some(hid) = host_id {
            notify_pump_wake_host(&self.pump_wake, hid);
        } else {
            notify_pump_wake_ui(&self.pump_wake);
        }
        Ok(())
    }

    fn focus_host(&self) -> Result<(), EngineError> {
        self.focus_host_for(EngineHostId(0))
    }

    fn focus_host_for(&self, host_id: EngineHostId) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::FocusHost { host_id });
        }
        notify_pump_wake_host(&self.pump_wake, host_id);
        Ok(())
    }

    fn exit_fullscreen(&self, tab_id: TabId, will_cause_resize: bool) -> Result<(), EngineError> {
        {
            let mut state = self.shared.lock().expect("cef state lock");
            state.pending_ops.push(EngineOp::ExitFullscreen {
                tab_id,
                will_cause_resize,
            });
        }
        notify_pump_wake_ui(&self.pump_wake);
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

    fn set_pump_wake_signal(&self, signal: Option<Arc<PumpWakeSignal>>) {
        self.set_pump_wake_signal_for(EngineHostId(0), signal);
    }

    fn set_pump_wake_signal_for(&self, host_id: EngineHostId, signal: Option<Arc<PumpWakeSignal>>) {
        let has_pending = !self
            .shared
            .lock()
            .expect("cef state lock")
            .pending_ops
            .is_empty();
        if let Some(ref sig) = signal
            && has_pending
        {
            sig.wake_ui_now();
        }
        let mut slot = self.pump_wake.lock().expect("pump wake slot lock");
        if let Some(sig) = signal {
            slot.insert(host_id, sig);
        } else {
            slot.remove(&host_id);
        }
    }

    fn tick(&self) {
        if !self.initialized.load(Ordering::Acquire) {
            return;
        }
        const MAX_CEF_WORK_DRAIN_ITERS: usize = 32;
        const MAX_CEF_WORK_DRAIN_BUDGET: std::time::Duration = std::time::Duration::from_millis(6);

        let wake_sigs: Vec<Arc<PumpWakeSignal>> = self
            .pump_wake
            .lock()
            .expect("pump wake slot lock")
            .values()
            .cloned()
            .collect();
        for sig in &wake_sigs {
            sig.begin_tick();
        }
        self.flush_pending_ops();
        if self.has_expired_pending_hides(std::time::Instant::now()) {
            self.sync_windows_now();
        }
        self.flush_pending_destroys();
        let drain_start = std::time::Instant::now();
        let mut drained = 0usize;
        loop {
            do_message_loop_work();
            drained += 1;
            if drained >= MAX_CEF_WORK_DRAIN_ITERS
                || drain_start.elapsed() >= MAX_CEF_WORK_DRAIN_BUDGET
            {
                break;
            }
            let more = wake_sigs
                .iter()
                .any(|sig| sig.take_reentrant_work_pending());
            if !more {
                break;
            }
        }
        if drained >= 8 || drain_start.elapsed() >= MAX_CEF_WORK_DRAIN_BUDGET {
            tracing::debug!(
                drained,
                elapsed_ms = format_args!("{:.1}", drain_start.elapsed().as_secs_f64() * 1000.0),
                "cef tick burst drain"
            );
        }
        self.flush_pending_ops();
        if self.has_expired_pending_hides(std::time::Instant::now()) {
            self.sync_windows_now();
        }
        self.flush_pending_destroys();
        for sig in &wake_sigs {
            sig.end_tick();
        }
    }

    fn drain_events(&self) -> Vec<EngineEvent> {
        self.drain_events_for(EngineHostId(0))
    }

    fn drain_events_for(&self, host_id: EngineHostId) -> Vec<EngineEvent> {
        let mut state = self.shared.lock().expect("cef state lock");
        let mut events = state
            .hosts
            .get_mut(&host_id)
            .map(|h| std::mem::take(&mut h.events))
            .unwrap_or_default();
        if !state.events.is_empty() {
            events.extend(std::mem::take(&mut state.events));
        }
        events
    }

    fn shutdown(&self) {
        if !self.initialized.swap(false, Ordering::AcqRel) {
            return;
        }
        self.pump_wake.lock().expect("pump wake slot lock").clear();
        info!("Shutting down CEF engine");
        let browsers: Vec<Browser> = {
            let mut state = self.shared.lock().expect("cef state lock");
            state.shutting_down = true;
            state.hosts.clear();
            state.tab_hosts.clear();
            state.pending_ops.clear();
            state.pending_creates.clear();
            state.pending_navigations.clear();
            state.favicon_generations.clear();
            state.tab_loads.clear();
            state.fullscreen_tabs.clear();
            state.pending_hide_until.clear();
            state.pending_closes.clear();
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

#[cfg(target_os = "windows")]
fn browser_child_hwnd(browser: &Browser) -> Option<windows_sys::Win32::Foundation::HWND> {
    let host = browser.host()?;
    let hwnd = host.window_handle().0 as windows_sys::Win32::Foundation::HWND;
    if hwnd.is_null() {
        return None;
    }
    if unsafe { IsWindow(hwnd) } == 0 {
        return None;
    }
    Some(hwnd)
}

#[cfg(target_os = "windows")]
fn strip_clip_siblings_style(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        if (style & (WS_CLIPSIBLINGS as isize)) != 0 {
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_CLIPSIBLINGS as isize));
            true
        } else {
            false
        }
    }
}

fn is_browser_window_self_visible(browser: &Browser) -> bool {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return false;
        };
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        (style & (WS_VISIBLE as isize)) != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = browser;
        false
    }
}

#[cfg(target_os = "windows")]
fn evacuate_focus_from_inactive_browser(
    parent_hwnd: windows_sys::Win32::Foundation::HWND,
    browser: &Browser,
) {
    if parent_hwnd.is_null() {
        return;
    }
    let Some(hwnd) = browser_child_hwnd(browser) else {
        return;
    };
    unsafe {
        let focused = GetFocus();
        if !focused.is_null()
            && (focused == hwnd || IsChild(hwnd, focused) != 0)
            && IsWindow(parent_hwnd) != 0
            && GetActiveWindow() == parent_hwnd
        {
            SetFocus(parent_hwnd);
        }
    }
}

fn show_browser_window_top(browser: &Browser, rect: ViewportRect) {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return;
        };
        let style_changed = strip_clip_siblings_style(hwnd);
        let mut flags = SWP_NOACTIVATE | SWP_NOCOPYBITS;
        if style_changed {
            flags |= SWP_FRAMECHANGED;
        }
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOP,
                rect.x,
                rect.y,
                rect.width.max(1) as i32,
                rect.height.max(1) as i32,
                flags,
            );
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if (style & (WS_VISIBLE as isize)) == 0 {
                ShowWindow(hwnd, SW_SHOWNA);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (browser, rect);
    }
}

fn keep_browser_window_underneath(browser: &Browser, rect: ViewportRect, viewport_changed: bool) {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return;
        };
        let style_changed = strip_clip_siblings_style(hwnd);
        if style_changed || viewport_changed {
            let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS;
            if style_changed {
                flags |= SWP_FRAMECHANGED;
            }
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    rect.x,
                    rect.y,
                    rect.width.max(1) as i32,
                    rect.height.max(1) as i32,
                    flags,
                );
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (browser, rect, viewport_changed);
    }
}

fn hide_browser_window(browser: &Browser) {
    #[cfg(target_os = "windows")]
    {
        let Some(hwnd) = browser_child_hwnd(browser) else {
            return;
        };
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if (style & (WS_VISIBLE as isize)) != 0 {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = browser;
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
    if !matches!(
        event.type_,
        KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN
    ) {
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

fn unmodified_escape_keydown_repeat(event: &KeyEvent) -> Option<bool> {
    if !matches!(
        event.type_,
        KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN
    ) {
        return None;
    }
    if event.windows_key_code != 0x1B {
        return None;
    }
    let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;
    let ctrl_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_CONTROL_DOWN.0 as u32;
    let alt_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_ALT_DOWN.0 as u32;
    let cmd_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_COMMAND_DOWN.0 as u32;
    let altgr_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_ALTGR_DOWN.0 as u32;
    let repeat_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_IS_REPEAT.0 as u32;

    if (event.modifiers & (shift_flag | ctrl_flag | alt_flag | cmd_flag | altgr_flag)) != 0 {
        return None;
    }
    Some((event.modifiers & repeat_flag) != 0)
}

fn handle_pre_key_event_inner(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    event: &KeyEvent,
) -> (::std::os::raw::c_int, bool) {
    if let Some(is_repeat) = unmodified_escape_keydown_repeat(event) {
        let mut state = shared.lock().expect("cef state lock");
        if state.fullscreen_tabs.contains(&tab_id) {
            if !is_repeat {
                state.push_event_for_tab(tab_id, EngineEvent::FullscreenExitRequested { tab_id });
            }
            return (1, !is_repeat);
        }
    }
    let Some((shortcut, is_repeat)) = shortcut_from_cef_key_event(event) else {
        return (0, false);
    };
    let mut state = shared.lock().expect("cef state lock");
    if !state.intercepted_shortcuts.contains(&shortcut) {
        return (0, false);
    }
    if !is_repeat {
        debug!(?tab_id, %shortcut, "Intercepted browser shortcut in CEF");
        state.push_event_for_tab(tab_id, EngineEvent::HotkeyIntercepted { shortcut });
    }
    (1, !is_repeat)
}

#[cfg(test)]
fn handle_pre_key_event(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    event: &KeyEvent,
) -> ::std::os::raw::c_int {
    handle_pre_key_event_inner(shared, tab_id, event).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_shared_state(shortcuts: &[&str]) -> Mutex<SharedState> {
        Mutex::new(SharedState {
            shutting_down: false,
            hosts: HashMap::new(),
            tab_hosts: HashMap::new(),
            browsers: HashMap::new(),
            pending_creates: HashSet::new(),
            pending_unloads: HashSet::new(),
            pending_navigations: HashMap::new(),
            favicon_generations: HashMap::new(),
            tab_loads: HashMap::new(),
            fullscreen_tabs: HashSet::new(),
            intercepted_shortcuts: shortcuts.iter().map(|s| (*s).to_string()).collect(),
            pending_hide_until: HashMap::new(),
            pending_closes: HashSet::new(),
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
        let tab = TabId(1);

        // Ctrl+B on RAWKEYDOWN -> intercepted (1) and queued once.
        let ctrl_b = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: ctrl_flag,
            windows_key_code: i32::from(b'B'),
            ..KeyEvent::default()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_b), 1);

        // Held repeat of Ctrl+B -> still consumed (1), no duplicate event queued.
        let ctrl_b_repeat = KeyEvent {
            modifiers: ctrl_flag | repeat_flag,
            ..ctrl_b.clone()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_b_repeat), 1);

        // KEYUP of Ctrl+B -> not intercepted as a second trigger.
        let ctrl_b_up = KeyEvent {
            type_: KeyEventType::KEYUP,
            ..ctrl_b.clone()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_b_up), 0);

        // Ctrl+Shift+B -> intercepted (1).
        let ctrl_shift_b = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: ctrl_flag | shift_flag,
            windows_key_code: i32::from(b'B'),
            ..KeyEvent::default()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_shift_b), 1);

        // Unregistered Ctrl+C -> passed through to web page (0) so copy keeps working.
        let ctrl_c = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: ctrl_flag,
            windows_key_code: i32::from(b'C'),
            ..KeyEvent::default()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &ctrl_c), 0);

        // Function key F9 (VK_F9 = 0x78) without modifiers -> intercepted (1).
        let f9 = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: 0,
            windows_key_code: 0x78,
            ..KeyEvent::default()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &f9), 1);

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
    fn normalizes_favicon_candidates_and_rejects_stale_or_unloaded_favicon_downloads() {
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

        // Once tab is closed/unloaded from CEF state, in-flight callbacks are dropped cleanly.
        {
            let mut st = shared.lock().unwrap();
            st.pending_creates.remove(&tab);
        }
        assert!(!record_downloaded_favicon(&shared, tab, 2, vec![4, 5]));
        assert!(shared.lock().unwrap().events.is_empty());
    }

    #[test]
    fn queues_initial_loading_state_on_new_tab_and_drops_stale_loading_callbacks_after_unload() {
        let shared = test_shared_state(&[]);
        let tab = TabId(11);

        // First creation immediately signals `is_loading: true` so the tab spinner starts on frame 1.
        assert!(queue_ensure_tab_loaded(&shared, tab, "https://example.com"));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::LoadingStateChanged {
                tab_id: tab,
                is_loading: true,
                can_go_back: false,
                can_go_forward: false,
            }]
        );

        // Repeated ensure_tab_loaded while already pending/live must not re-emit spurious `is_loading: true`.
        assert!(!queue_ensure_tab_loaded(
            &shared,
            tab,
            "https://example.com"
        ));
        assert!(shared.lock().unwrap().events.is_empty());

        // Live load completion is recorded normally.
        assert!(record_loading_state_change(
            &shared, tab, false, true, false
        ));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::LoadingStateChanged {
                tab_id: tab,
                is_loading: false,
                can_go_back: true,
                can_go_forward: false,
            }]
        );

        // After unload removes tab from pending_creates/browsers, late CEF callbacks must be dropped.
        {
            let mut st = shared.lock().unwrap();
            st.pending_creates.remove(&tab);
        }
        assert!(!record_loading_state_change(
            &shared, tab, true, false, false
        ));
        assert!(shared.lock().unwrap().events.is_empty());
    }

    #[test]
    fn stop_load_clears_loading_state_and_queues_op_only_for_live_or_pending_tabs() {
        let shared = test_shared_state(&[]);
        let tab = TabId(42);

        // Unknown / unloaded tab is ignored.
        assert!(!queue_stop_load(&shared, tab));
        assert!(shared.lock().unwrap().pending_ops.is_empty());
        assert!(shared.lock().unwrap().events.is_empty());

        // Pending tab loading -> Stop clears `is_loading`, emits transition, and queues StopLoad.
        assert!(queue_ensure_tab_loaded(&shared, tab, "https://example.com"));
        shared.lock().unwrap().events.clear();
        shared.lock().unwrap().pending_ops.clear();

        assert!(queue_stop_load(&shared, tab));
        {
            let mut st = shared.lock().unwrap();
            assert_eq!(
                std::mem::take(&mut st.events),
                vec![EngineEvent::LoadingStateChanged {
                    tab_id: tab,
                    is_loading: false,
                    can_go_back: false,
                    can_go_forward: false,
                }]
            );
            assert!(matches!(
                st.pending_ops.as_slice(),
                [EngineOp::StopLoad { tab_id }] if *tab_id == tab
            ));
        }

        // Subsequent aborted-load callback after Stop does not emit a duplicate idle event.
        assert!(!record_frame_load_error(&shared, tab, true, None));
        assert!(shared.lock().unwrap().events.is_empty());
    }

    #[test]
    fn ignores_subframe_loading_bursts_while_tracking_main_frame_and_history_flags() {
        let shared = test_shared_state(&[]);
        let tab = TabId(12);

        // 1. Initial main-frame load starts immediately on tab creation.
        assert!(queue_ensure_tab_loaded(
            &shared,
            tab,
            "https://www.twitch.tv"
        ));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::LoadingStateChanged {
                tab_id: tab,
                is_loading: true,
                can_go_back: false,
                can_go_forward: false,
            }]
        );

        // Browser-wide OnLoadingStateChange(true), main-frame OnBeforeBrowse, and OnLoadStart
        // keep `is_loading: true` without emitting duplicate events.
        assert!(!record_loading_state_change(
            &shared, tab, true, false, false
        ));
        assert!(!record_frame_before_browse(
            &shared,
            tab,
            true,
            Some((false, false))
        ));
        assert!(!record_frame_load_start(
            &shared,
            tab,
            true,
            Some((false, false))
        ));
        assert!(shared.lock().unwrap().events.is_empty());

        // Main frame finishes (`OnLoadEnd`) while a slow initial subframe is still open ->
        // tab spinner stops immediately without waiting for subframes.
        assert!(record_frame_load_end(
            &shared,
            tab,
            true,
            Some((false, false))
        ));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::LoadingStateChanged {
                tab_id: tab,
                is_loading: false,
                can_go_back: false,
                can_go_forward: false,
            }]
        );

        // 2. Post-hydration SPA mounts a dynamic `<iframe>` (like Twitch auth/telemetry iframes):
        // CEF fires `OnLoadingStateChange(true)`, subframe `OnBeforeBrowse` (`is_main = false`),
        // subframe `OnLoadStart`, subframe `OnLoadEnd`, and `OnLoadingStateChange(false)`.
        // None of these may re-enable `is_loading: true`!
        assert!(!record_loading_state_change(
            &shared, tab, true, false, false
        ));
        assert!(!record_frame_before_browse(
            &shared,
            tab,
            false,
            Some((false, false))
        ));
        assert!(!record_frame_load_start(
            &shared,
            tab,
            false,
            Some((false, false))
        ));
        assert!(!record_frame_load_end(
            &shared,
            tab,
            false,
            Some((false, false))
        ));
        assert!(!record_loading_state_change(
            &shared, tab, false, false, false
        ));
        assert!(shared.lock().unwrap().events.is_empty());

        // If an iframe or SPA `history.pushState` updates `can_go_back = true` while a subframe
        // is loading, history capability still updates with `is_loading: false`.
        assert!(record_loading_state_change(&shared, tab, true, true, false));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::LoadingStateChanged {
                tab_id: tab,
                is_loading: false,
                can_go_back: true,
                can_go_forward: false,
            }]
        );
        assert!(!record_loading_state_change(
            &shared, tab, false, true, false
        ));

        // 3. User clicks a real top-level link (`OnBeforeBrowse` with `is_main = true`) ->
        // spinner turns on immediately before commit.
        assert!(record_frame_before_browse(
            &shared,
            tab,
            true,
            Some((true, false))
        ));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::LoadingStateChanged {
                tab_id: tab,
                is_loading: true,
                can_go_back: true,
                can_go_forward: false,
            }]
        );

        // Overlapping navigation: if previous document fires `OnLoadEnd` before the new pending
        // main-frame navigation commits, spinner must stay `true` without a 1-frame drop.
        assert!(!record_frame_load_end(
            &shared,
            tab,
            true,
            Some((true, false))
        ));
        assert!(shared.lock().unwrap().events.is_empty());

        // Pre-commit abort/failure (`OnLoadError` on main frame) clears pending state cleanly.
        assert!(record_frame_load_error(
            &shared,
            tab,
            true,
            Some((true, false))
        ));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::LoadingStateChanged {
                tab_id: tab,
                is_loading: false,
                can_go_back: true,
                can_go_forward: false,
            }]
        );
    }

    #[test]
    fn tracks_html5_fullscreen_state_and_intercepts_escape_only_while_fullscreen() {
        let shift_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_SHIFT_DOWN.0 as u32;
        let repeat_flag = cef::sys::cef_event_flags_t::CEF_EVENTFLAG_IS_REPEAT.0 as u32;
        let shared = test_shared_state(&["f11"]);
        let tab = TabId(5);
        shared.lock().unwrap().pending_creates.insert(tab);

        let esc_down = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: 0,
            windows_key_code: 0x1B,
            ..KeyEvent::default()
        };

        // Outside fullscreen, Escape passes straight through to the web page (0).
        assert_eq!(handle_pre_key_event(&shared, tab, &esc_down), 0);
        assert!(shared.lock().unwrap().events.is_empty());

        // Entering HTML5 fullscreen emits FullscreenChanged(true) once.
        assert!(record_fullscreen_mode_change(&shared, tab, true));
        assert!(!record_fullscreen_mode_change(&shared, tab, true));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::FullscreenChanged {
                tab_id: tab,
                fullscreen: true,
            }]
        );

        // While fullscreen, unmodified Escape is intercepted (1) in Alloy mode and deduplicated.
        assert_eq!(handle_pre_key_event(&shared, tab, &esc_down), 1);
        let esc_repeat = KeyEvent {
            modifiers: repeat_flag,
            ..esc_down.clone()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &esc_repeat), 1);
        let esc_up = KeyEvent {
            type_: KeyEventType::KEYUP,
            ..esc_down.clone()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &esc_up), 0);
        let shift_esc = KeyEvent {
            modifiers: shift_flag,
            ..esc_down.clone()
        };
        assert_eq!(handle_pre_key_event(&shared, tab, &shift_esc), 0);

        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::FullscreenExitRequested { tab_id: tab }]
        );

        // Exiting HTML5 fullscreen emits FullscreenChanged(false), and Escape passes through again.
        assert!(record_fullscreen_mode_change(&shared, tab, false));
        assert_eq!(
            std::mem::take(&mut shared.lock().unwrap().events),
            vec![EngineEvent::FullscreenChanged {
                tab_id: tab,
                fullscreen: false,
            }]
        );
        assert_eq!(handle_pre_key_event(&shared, tab, &esc_down), 0);

        // Closed/unloaded tabs ignore late fullscreen callbacks.
        shared.lock().unwrap().pending_creates.remove(&tab);
        assert!(!record_fullscreen_mode_change(&shared, tab, true));
        assert!(shared.lock().unwrap().events.is_empty());
    }

    #[test]
    fn cef_build_info_exposes_pinned_cef_and_chromium_versions_and_audited_source_repo() {
        assert_eq!(
            format_cef_display_name("158.0.7+g8900448+chromium-158.0.8127.108"),
            "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)"
        );
        assert_eq!(format_cef_display_name("158.0.7"), "CEF 158.0.7");

        let info = cef_build_info();
        assert!(
            info.display_name.starts_with("CEF ") && info.display_name.contains("(Chromium "),
            "expected formatted CEF + Chromium version, got {:?}",
            info.display_name
        );
        assert_eq!(
            info.source_label.as_deref(),
            Some("github.com/vetra-browser/cef-builds")
        );
        assert_eq!(
            info.source_url.as_deref(),
            Some("https://github.com/vetra-browser/cef-builds")
        );
    }

    #[test]
    fn permanent_scrollbar_disables_overlay_feature_without_overwriting_existing_flags_or_explicit_enables()
     {
        assert_eq!(
            resolve_permanent_scrollbar_disable_features("", ""),
            Some("OverlayScrollbar".to_string())
        );
        assert_eq!(
            resolve_permanent_scrollbar_disable_features("", "BackForwardCache, Foo"),
            Some("BackForwardCache,Foo,OverlayScrollbar".to_string())
        );
        assert_eq!(
            resolve_permanent_scrollbar_disable_features("", "OverlayScrollbar"),
            None
        );
        assert_eq!(
            resolve_permanent_scrollbar_disable_features(
                "Foo,OverlayScrollbar:mode/overlay,Bar",
                ""
            ),
            None
        );
        assert_eq!(
            resolve_permanent_scrollbar_disable_features("Foo", "Bar,OverlayScrollbar"),
            None
        );
    }

    #[test]
    fn overlaps_live_tab_switch_with_z_ordered_grace_and_hides_immediately_for_internal_or_new_tabs()
     {
        let t0 = std::time::Instant::now();
        let grace = std::time::Duration::from_millis(120);
        let mut pending = HashMap::new();
        let tab_a = TabId(1);
        let tab_b = TabId(2);
        let tab_c = TabId(3);

        // 1. Initial single live visible tab: shown at HWND_TOP, nothing underneath or hidden.
        let p = plan_window_visibility_sync(Some(tab_a), &[(tab_a, true)], &mut pending, t0, grace);
        assert_eq!(
            p,
            WindowVisibilityPlan {
                show_top: Some(tab_a),
                keep_underneath: Vec::new(),
                hide_now: Vec::new(),
                next_wakeup_after: None,
            }
        );

        // 2. Switch from visible Tab A to hidden live Tab B: Tab B rises to HWND_TOP immediately,
        //    while Tab A stays visible underneath for `grace` so Viz can commit Tab B's DComp frame.
        let p = plan_window_visibility_sync(
            Some(tab_b),
            &[(tab_a, true), (tab_b, false)],
            &mut pending,
            t0,
            grace,
        );
        assert_eq!(
            p,
            WindowVisibilityPlan {
                show_top: Some(tab_b),
                keep_underneath: vec![tab_a],
                hide_now: Vec::new(),
                next_wakeup_after: Some(grace),
            }
        );

        // 3. Mid-grace resize/sync at +40ms (both HWNDs now visible): Tab A stays underneath with 80ms left.
        let t40 = t0 + std::time::Duration::from_millis(40);
        let p = plan_window_visibility_sync(
            Some(tab_b),
            &[(tab_a, true), (tab_b, true)],
            &mut pending,
            t40,
            grace,
        );
        assert_eq!(
            p,
            WindowVisibilityPlan {
                show_top: Some(tab_b),
                keep_underneath: vec![tab_a],
                hide_now: Vec::new(),
                next_wakeup_after: Some(std::time::Duration::from_millis(80)),
            }
        );

        // 4. Rapid chain switch to hidden Tab C at +50ms: Tab C moves to HWND_TOP and refreshes
        //    the overlap deadline for both Tab A and Tab B so neither blinks out early.
        let t50 = t0 + std::time::Duration::from_millis(50);
        let p = plan_window_visibility_sync(
            Some(tab_c),
            &[(tab_a, true), (tab_b, true), (tab_c, false)],
            &mut pending,
            t50,
            grace,
        );
        assert_eq!(p.show_top, Some(tab_c));
        assert_eq!(p.keep_underneath, vec![tab_a, tab_b]);
        assert!(p.hide_now.is_empty());
        assert_eq!(p.next_wakeup_after, Some(grace));

        // 5. Once grace expires at +170ms, both background tabs hide cleanly.
        let t170 = t50 + grace;
        let p = plan_window_visibility_sync(
            Some(tab_c),
            &[(tab_a, true), (tab_b, true), (tab_c, true)],
            &mut pending,
            t170,
            grace,
        );
        assert_eq!(
            p,
            WindowVisibilityPlan {
                show_top: Some(tab_c),
                keep_underneath: Vec::new(),
                hide_now: vec![tab_a, tab_b],
                next_wakeup_after: None,
            }
        );
        assert!(pending.is_empty());

        // 6. Switching to an internal `vetra://` page (`active_tab = None`) or a brand-new tab
        //    not yet in `live_tabs` hides all visible CEF HWNDs immediately (0ms).
        let _ = plan_window_visibility_sync(
            Some(tab_a),
            &[(tab_a, false), (tab_c, true)],
            &mut pending,
            t170,
            grace,
        );
        assert!(!pending.is_empty());
        let p_internal = plan_window_visibility_sync(
            None,
            &[(tab_a, true), (tab_c, true)],
            &mut pending,
            t170 + std::time::Duration::from_millis(10),
            grace,
        );
        assert_eq!(
            p_internal,
            WindowVisibilityPlan {
                show_top: None,
                keep_underneath: Vec::new(),
                hide_now: vec![tab_a, tab_c],
                next_wakeup_after: None,
            }
        );
        assert!(pending.is_empty());

        let p_new_tab = plan_window_visibility_sync(
            Some(TabId(99)),
            &[(tab_a, true)],
            &mut pending,
            t170,
            grace,
        );
        assert_eq!(
            p_new_tab,
            WindowVisibilityPlan {
                show_top: None,
                keep_underneath: Vec::new(),
                hide_now: vec![tab_a],
                next_wakeup_after: None,
            }
        );
    }

    #[test]
    fn defers_unload_close_only_when_replacing_visible_tab_with_live_browser() {
        let closing = TabId(1);
        let other_live = TabId(2);

        // Visible closing tab replaced by another live browser: defer close so the closing HWND
        // backs the viewport during the 120ms overlap handoff.
        assert!(should_defer_unload_close(
            false,
            closing,
            true,
            Some(other_live),
            true,
        ));

        // Shutting down, hidden tab, closing to internal (`None`), closing to self, or switching
        // to an unloaded/brand-new tab without a browser: close immediately.
        assert!(!should_defer_unload_close(
            true,
            closing,
            true,
            Some(other_live),
            true,
        ));
        assert!(!should_defer_unload_close(
            false,
            closing,
            false,
            Some(other_live),
            true,
        ));
        assert!(!should_defer_unload_close(
            false, closing, true, None, false
        ));
        assert!(!should_defer_unload_close(
            false,
            closing,
            true,
            Some(closing),
            true,
        ));
        assert!(!should_defer_unload_close(
            false,
            closing,
            true,
            Some(other_live),
            false,
        ));
    }

    #[test]
    fn splits_navigation_history_nearest_first_with_signed_deltas() {
        let raw = vec![
            RawNavigationEntry {
                index: 0,
                is_current: false,
                url: "https://a.example".to_string(),
                title: "Page A".to_string(),
            },
            RawNavigationEntry {
                index: 1,
                is_current: false,
                url: "https://b.example".to_string(),
                title: "   ".to_string(),
            },
            RawNavigationEntry {
                index: 2,
                is_current: true,
                url: "https://c.example".to_string(),
                title: "Page C".to_string(),
            },
            RawNavigationEntry {
                index: 3,
                is_current: false,
                url: "https://d.example".to_string(),
                title: "Page D".to_string(),
            },
            RawNavigationEntry {
                index: 4,
                is_current: false,
                url: "https://e.example".to_string(),
                title: "Page E".to_string(),
            },
        ];
        let (back, current, forward) = split_navigation_history(raw);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].delta, -1);
        assert_eq!(back[0].title, "https://b.example");
        assert_eq!(back[1].delta, -2);
        assert_eq!(back[1].title, "Page A");
        assert_eq!(current.unwrap().delta, 0);

        assert_eq!(forward.len(), 2);
        assert_eq!(forward[0].delta, 1);
        assert_eq!(forward[0].title, "Page D");
        assert_eq!(forward[1].delta, 2);
        assert_eq!(forward[1].title, "Page E");

        let (empty_back, empty_cur, empty_fwd) =
            split_navigation_history(vec![RawNavigationEntry {
                index: 0,
                is_current: false,
                url: "https://only.example".to_string(),
                title: "Only".to_string(),
            }]);
        assert!(empty_back.is_empty());
        assert!(empty_cur.is_none());
        assert!(empty_fwd.is_empty());
    }
}
